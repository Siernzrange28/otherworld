//! Core fleet domain model and 3-state machine reliability engine (`ok` / `stale` / `offline`).
//!
//! Guarantees:
//! 1. Stale "needs you" asks older than `needs_ttl_s` automatically decay to `idle` (no multi-day ghost alarms).
//! 2. Transient disconnects or read errors enter timestamped `stale`, preserve last-good agents, and never false-zero.
//! 3. Recovering from `stale` back to `ok` fires zero duplicate alerts.
//! 4. A healthy machine with zero agents stays explicitly `ok` (`agents = 0`), never conflated with `offline`.
//! 5. When a state began is remembered while a machine is away, so a clock on the screen never starts over by itself.
//! 6. Only the clock of the hub counts. The times in a push are counted from the moment it was sent.

use std::collections::{HashMap, VecDeque};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::json::JsonVal;
use crate::open;

/// How long the hub remembers an agent it no longer hears about.
const MEMORY_S: u64 = 86_400;
const MAX_MEMORIES: usize = 4096;
/// A push is on its way for a moment, and not always for the same one. That does not make a clock wrong.
const CLOCK_SLACK_S: u64 = 5;

pub fn now_epoch_s() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn norm_epoch_s(raw: u64) -> u64 {
    if raw > 10_000_000_000 {
        raw / 1000
    } else {
        raw
    }
}

pub fn canonical_session_key(id: &str) -> &str {
    for prefix in [
        "caprock:",
        "local-claude:",
        "local-codex:",
        "claude:",
        "codex:",
    ] {
        if let Some(rest) = id.strip_prefix(prefix) {
            return rest;
        }
    }
    id
}

pub fn same_session_id(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let ka = canonical_session_key(a);
    let kb = canonical_session_key(b);
    if ka.is_empty() || kb.is_empty() {
        return false;
    }
    if ka == kb {
        return true;
    }
    ka.len() >= 8 && kb.len() >= 8 && (ka.ends_with(kb) || kb.ends_with(ka))
}

/// Text for the screen: one line, no control characters, and not longer than the screen can use.
pub fn tidy_text(raw: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for ch in raw.trim().chars() {
        let ch = if ch.is_control() { ' ' } else { ch };
        if ch == ' ' && out.ends_with(' ') {
            continue;
        }
        if count == max_chars {
            break;
        }
        out.push(ch);
        count += 1;
    }
    out.truncate(out.trim_end().len());
    out
}

/// A command somebody will paste into a terminal must be exactly what it looks like: one line, nothing invisible.
pub fn tidy_command(raw: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let cmd = raw.trim();
    if cmd.len() > 4096 || cmd.chars().any(hidden) {
        return String::new();
    }
    cmd.to_string()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentState {
    Needs,
    Working,
    Failed,
    Done,
    #[default]
    Idle,
}

/// What an agent waits for. Only means something together with `Needs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Question,
    Approval,
    Plan,
    Other,
}

impl Why {
    pub fn as_str(self) -> &'static str {
        match self {
            Why::Question => "question",
            Why::Approval => "approval",
            Why::Plan => "plan",
            Why::Other => "other",
        }
    }

    pub fn from_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "question" | "input" => Why::Question,
            "approval" | "permission" => Why::Approval,
            "plan" => Why::Plan,
            _ => Why::Other,
        }
    }
}

impl AgentState {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentState::Needs => "needs",
            AgentState::Working => "working",
            AgentState::Failed => "failed",
            AgentState::Done => "done",
            AgentState::Idle => "idle",
        }
    }

    pub fn from_str(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "needs" | "waiting" | "waiting_you" | "needs_you" | "permission" | "approval"
            | "input" => AgentState::Needs,
            "working" | "active" | "running" | "building" | "streaming" => AgentState::Working,
            "failed" | "error" | "errored" | "crashed" => AgentState::Failed,
            "done" | "completed" | "finished" | "ended" => AgentState::Done,
            _ => AgentState::Idle,
        }
    }

    pub fn priority(self) -> u8 {
        match self {
            AgentState::Needs => 0,
            AgentState::Failed => 1,
            AgentState::Working => 2,
            AgentState::Done => 3,
            AgentState::Idle => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AgentActivity {
    Edit,
    Read,
    Run,
    Web,
    Think,
    Talk,
    #[default]
    Other,
}

impl AgentActivity {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentActivity::Edit => "edit",
            AgentActivity::Read => "read",
            AgentActivity::Run => "run",
            AgentActivity::Web => "web",
            AgentActivity::Think => "think",
            AgentActivity::Talk => "talk",
            AgentActivity::Other => "other",
        }
    }

    /// Our own seven words mean themselves. Anything else is a hint to read.
    pub fn from_word(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "edit" => AgentActivity::Edit,
            "read" => AgentActivity::Read,
            "run" => AgentActivity::Run,
            "web" => AgentActivity::Web,
            "think" => AgentActivity::Think,
            "talk" => AgentActivity::Talk,
            "other" => AgentActivity::Other,
            hint => Self::classify(hint),
        }
    }

    pub fn classify(text: &str) -> Self {
        let low = text.to_ascii_lowercase();
        if low.contains("edit")
            || low.contains("write")
            || low.contains("patch")
            || low.contains("diff")
            || low.contains("refactor")
            || low.contains("code")
        {
            AgentActivity::Edit
        } else if low.contains("bash")
            || low.contains("shell")
            || low.contains("cargo")
            || low.contains("test")
            || low.contains("build")
            || low.contains("run")
            || low.contains("exec")
            || low.contains("compile")
        {
            AgentActivity::Run
        } else if low.contains("read")
            || low.contains("grep")
            || low.contains("glob")
            || low.contains("search")
            || low.contains("inspect")
            || low.contains("file")
        {
            AgentActivity::Read
        } else if low.contains("web")
            || low.contains("http")
            || low.contains("fetch")
            || low.contains("curl")
            || low.contains("browse")
        {
            AgentActivity::Web
        } else if low.contains("think")
            || low.contains("plan")
            || low.contains("reason")
            || low.contains("review")
            || low.contains("audit")
        {
            AgentActivity::Think
        } else if low.contains("ask")
            || low.contains("chat")
            || low.contains("reply")
            || low.contains("talk")
            || low.contains("message")
        {
            AgentActivity::Talk
        } else {
            AgentActivity::Other
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AgentRecord {
    pub id: String,
    pub host_id: String,
    pub host_label: String,
    pub name: String,
    pub project: String,
    pub provider: String,
    pub model: String,
    pub state: AgentState,
    pub why: Option<Why>,
    pub activity: AgentActivity,
    pub line: String,
    /// When the current state began. 0 means the source does not know, so the hub works it out.
    pub state_s: u64,
    /// When the session began. 0 means the source does not know.
    pub since_s: u64,
    pub updated_s: u64,
    pub runs: u32,
    pub cost_usd: f64,
    pub source: String,
    /// The agent's own link. Stays on the hub, the page only learns that there is one.
    pub open_url: String,
    /// A command that brings the chat back in a terminal.
    pub open_cmd: String,
}

impl AgentRecord {
    /// Civilization building tier (0 = tent, 1 = cottage, 2 = house, 3 = tower, 4 = arcane-tech citadel).
    pub fn tier(&self) -> u8 {
        if self.runs >= 100 {
            4
        } else if self.runs >= 30 {
            3
        } else if self.runs >= 10 {
            2
        } else if self.runs >= 3 {
            1
        } else {
            0
        }
    }

    /// The status line in our own words. It is made from the state and the activity only, never from anything that was
    /// said in the chat.
    pub fn plain_line(&self) -> &'static str {
        match self.state {
            AgentState::Needs => match self.why {
                Some(Why::Question) => "Asked you a question",
                Some(Why::Approval) => "Needs your OK",
                Some(Why::Plan) => "Has a plan for you",
                _ => "Waiting for you",
            },
            AgentState::Working => match self.activity {
                AgentActivity::Edit => "Editing files",
                AgentActivity::Read => "Reading",
                AgentActivity::Run => "Running a command",
                AgentActivity::Web => "Searching the web",
                AgentActivity::Think => "Thinking",
                AgentActivity::Talk => "Writing a reply",
                AgentActivity::Other => "Working",
            },
            AgentState::Failed => "Stopped on an error",
            AgentState::Done => "Finished",
            AgentState::Idle => "Idle",
        }
    }

    /// What an agent without a title is called: after its project, or after its tool when it has none.
    pub fn plain_name(&self) -> &str {
        match (self.project.as_str(), self.provider.as_str()) {
            ("", "claude") => "Claude Code",
            ("", "codex") => "Codex",
            ("", other) => other,
            (project, _) => project,
        }
    }

    /// Our own readers found it. What a feed says, it says on purpose.
    pub fn was_read(&self) -> bool {
        self.source.starts_with("local-") || self.source == "caprock"
    }

    /// Our own readers may have put chat text in `line` (an older helper always does).
    pub fn hide_text(&mut self) {
        if self.was_read() {
            self.line = self.plain_line().to_string();
        }
    }

    fn shared_fields(&self) -> Vec<(&'static str, JsonVal)> {
        let mut fields = vec![
            ("id", JsonVal::s(&self.id)),
            ("host_id", JsonVal::s(&self.host_id)),
            ("host_label", JsonVal::s(&self.host_label)),
            ("name", JsonVal::s(&self.name)),
            ("project", JsonVal::s(&self.project)),
            ("provider", JsonVal::s(&self.provider)),
            ("model", JsonVal::s(&self.model)),
            ("state", JsonVal::s(self.state.as_str())),
        ];
        if self.state == AgentState::Needs {
            fields.push(("why", JsonVal::s(self.why.unwrap_or(Why::Other).as_str())));
        }
        fields.extend([
            ("activity", JsonVal::s(self.activity.as_str())),
            ("line", JsonVal::s(&self.line)),
            ("state_s", JsonVal::u(self.state_s)),
            ("since_s", JsonVal::u(self.since_s)),
            ("updated_s", JsonVal::u(self.updated_s)),
            ("runs", JsonVal::u(self.runs as u64)),
            ("tier", JsonVal::u(self.tier() as u64)),
            (
                "cost_usd",
                JsonVal::n((self.cost_usd * 100.0).round() / 100.0),
            ),
            ("source", JsonVal::s(&self.source)),
        ]);
        fields
    }

    /// From a helper to its hub.
    pub fn to_push_json(&self) -> JsonVal {
        let mut fields = self.shared_fields();
        if !self.open_url.is_empty() {
            fields.push(("open_url", JsonVal::s(&self.open_url)));
        }
        if !self.open_cmd.is_empty() {
            fields.push(("open_cmd", JsonVal::s(&self.open_cmd)));
        }
        JsonVal::obj(fields)
    }

    /// From the hub to the page. The link itself never goes there, and a caller who may not open anything is told nothing.
    pub fn to_page_json(&self, can_open: bool) -> JsonVal {
        let mut fields = self.shared_fields();
        let has_link = !self.open_url.is_empty();
        let open = if can_open && (has_link || !self.open_cmd.is_empty()) {
            let cmd = if self.open_cmd.is_empty() {
                JsonVal::Null
            } else {
                JsonVal::s(&self.open_cmd)
            };
            JsonVal::obj(vec![("link", JsonVal::b(has_link)), ("cmd", cmd)])
        } else {
            JsonVal::Null
        };
        fields.push(("open", open));
        JsonVal::obj(fields)
    }

    /// Reads a record from a push or a feed. Nothing in it is trusted: text is tidied, links and commands are checked.
    pub fn from_json(
        v: &JsonVal,
        default_host_id: &str,
        default_host_label: &str,
        fallback_ts_s: u64,
    ) -> Option<Self> {
        let text = |key: &str| {
            v.get(key)
                .and_then(JsonVal::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
        };
        let time = |key: &str| {
            v.get(key)
                .and_then(JsonVal::as_u64)
                .filter(|&x| x > 0)
                .map(norm_epoch_s)
        };

        let id = text("id")
            .filter(|s| s.len() <= 300 && !s.chars().any(char::is_control))?
            .to_string();
        let raw_state = text("state").unwrap_or("idle");
        let state = AgentState::from_str(raw_state);
        let line = tidy_text(text("line").unwrap_or(""), 200);
        let updated_s = time("updated_s")
            .or_else(|| time("updated"))
            .or_else(|| time("worked_at"))
            .or_else(|| time("since_s"))
            .or_else(|| time("since"))
            .unwrap_or(fallback_ts_s);
        let compat_host = text("host");
        let open_url = text("open_url")
            .filter(|u| open::check_url(u).is_ok())
            .map(str::to_string)
            .or_else(|| {
                // The older feed form: {"open": {"kind": "t3", "env": "<id>", "thread": "<id>"}}
                let o = v.get("open")?;
                let part = |key: &str| o.get(key).and_then(JsonVal::as_str);
                (part("kind")? == "t3").then_some(())?;
                open::t3_thread_url(part("env")?, part("thread")?)
            })
            .unwrap_or_default();
        Some(AgentRecord {
            host_id: text("host_id")
                .or(compat_host)
                .unwrap_or(default_host_id)
                .to_string(),
            host_label: tidy_text(
                text("host_label")
                    .or(compat_host)
                    .unwrap_or(default_host_label),
                80,
            ),
            name: tidy_text(text("name").unwrap_or(&id), 120),
            project: tidy_text(text("project").unwrap_or(""), 120),
            provider: tidy_text(text("provider").unwrap_or("agent"), 40),
            model: tidy_text(text("model").unwrap_or(""), 60),
            state,
            why: (state == AgentState::Needs)
                .then(|| Why::from_str(text("why").unwrap_or(raw_state))),
            activity: match text("activity") {
                Some(word) => AgentActivity::from_word(word),
                None => AgentActivity::classify(&line),
            },
            line,
            state_s: time("state_s").unwrap_or(0),
            since_s: time("since_s").or_else(|| time("since")).unwrap_or(0),
            updated_s,
            runs: v
                .get("runs")
                .and_then(JsonVal::as_u64)
                .unwrap_or(1)
                .min(u32::MAX as u64) as u32,
            cost_usd: v.get("cost_usd").and_then(JsonVal::as_f64).unwrap_or(0.0),
            source: tidy_text(text("source").unwrap_or("mesh"), 40),
            open_url,
            open_cmd: tidy_command(text("open_cmd").unwrap_or("")),
            id,
        })
    }

    /// Asks, finished chats, and feeds nobody updates any more go quiet after a while.
    fn let_time_pass(&mut self, needs_ttl_s: u64, done_ttl_s: u64, now_s: u64) {
        let quiet = now_s.saturating_sub(self.updated_s);
        let too_old = needs_ttl_s > 0 && quiet > needs_ttl_s;
        let ended_s = match self.state {
            AgentState::Needs if too_old => self.updated_s.saturating_add(needs_ttl_s),
            AgentState::Working if too_old && self.source == "feed" => {
                self.updated_s.saturating_add(needs_ttl_s)
            }
            AgentState::Done if now_s.saturating_sub(self.state_s) > done_ttl_s => {
                self.state_s.saturating_add(done_ttl_s)
            }
            _ => return,
        };
        let ours = self.line == self.plain_line();
        if self.state == AgentState::Needs && self.line.is_empty() {
            self.line = "Ask expired".to_string();
        }
        self.state = AgentState::Idle;
        self.why = None;
        self.state_s = ended_s;
        if ours {
            self.line = self.plain_line().to_string();
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MachineMetrics {
    pub os: String,
    pub arch: String,
    pub cpu_pct: Option<f64>,
    pub cpu_cores: usize,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub temp_c: Option<f64>,
    pub gpu_util_pct: Option<f64>,
    pub gpu_temp_c: Option<f64>,
    pub load_1m: f64,
    pub battery_pct: Option<i32>,
}

impl MachineMetrics {
    pub fn to_json(&self) -> JsonVal {
        JsonVal::obj(vec![
            ("os", JsonVal::s(&self.os)),
            ("arch", JsonVal::s(&self.arch)),
            (
                "cpu_pct",
                self.cpu_pct
                    .map(|v| JsonVal::n((v * 10.0).round() / 10.0))
                    .unwrap_or(JsonVal::Null),
            ),
            ("cpu_cores", JsonVal::u(self.cpu_cores as u64)),
            (
                "ram_used_gb",
                JsonVal::n((self.ram_used_gb * 10.0).round() / 10.0),
            ),
            (
                "ram_total_gb",
                JsonVal::n((self.ram_total_gb * 10.0).round() / 10.0),
            ),
            (
                "temp_c",
                self.temp_c
                    .map(|v| JsonVal::n(v.round()))
                    .unwrap_or(JsonVal::Null),
            ),
            (
                "gpu_util_pct",
                self.gpu_util_pct
                    .map(|v| JsonVal::n(v.round()))
                    .unwrap_or(JsonVal::Null),
            ),
            (
                "gpu_temp_c",
                self.gpu_temp_c
                    .map(|v| JsonVal::n(v.round()))
                    .unwrap_or(JsonVal::Null),
            ),
            (
                "load_1m",
                JsonVal::n((self.load_1m * 100.0).round() / 100.0),
            ),
            (
                "battery_pct",
                self.battery_pct
                    .map(|v| JsonVal::i(v as i64))
                    .unwrap_or(JsonVal::Null),
            ),
        ])
    }

    pub fn from_json(v: &JsonVal) -> Self {
        MachineMetrics {
            os: v
                .get("os")
                .and_then(JsonVal::as_str)
                .unwrap_or("")
                .to_string(),
            arch: v
                .get("arch")
                .and_then(JsonVal::as_str)
                .unwrap_or("")
                .to_string(),
            cpu_pct: v.get("cpu_pct").and_then(JsonVal::as_f64),
            cpu_cores: v.get("cpu_cores").and_then(JsonVal::as_u64).unwrap_or(0) as usize,
            ram_used_gb: v
                .get("ram_used_gb")
                .and_then(JsonVal::as_f64)
                .unwrap_or(0.0),
            ram_total_gb: v
                .get("ram_total_gb")
                .and_then(JsonVal::as_f64)
                .unwrap_or(0.0),
            temp_c: v.get("temp_c").and_then(JsonVal::as_f64),
            gpu_util_pct: v.get("gpu_util_pct").and_then(JsonVal::as_f64),
            gpu_temp_c: v.get("gpu_temp_c").and_then(JsonVal::as_f64),
            load_1m: v.get("load_1m").and_then(JsonVal::as_f64).unwrap_or(0.0),
            battery_pct: v
                .get("battery_pct")
                .and_then(JsonVal::as_i64)
                .map(|x| x as i32),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineStatus {
    Ok,
    Stale,
    Offline,
}

impl MachineStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            MachineStatus::Ok => "ok",
            MachineStatus::Stale => "stale",
            MachineStatus::Offline => "offline",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlertEvent {
    pub seq: u64,
    pub at_s: u64,
    pub kind: String,
    pub host_id: String,
    pub host_label: String,
    pub agent_id: String,
    pub agent_name: String,
}

impl AlertEvent {
    pub fn to_json(&self) -> JsonVal {
        JsonVal::obj(vec![
            ("seq", JsonVal::u(self.seq)),
            ("at_s", JsonVal::u(self.at_s)),
            ("kind", JsonVal::s(&self.kind)),
            ("host_id", JsonVal::s(&self.host_id)),
            ("host_label", JsonVal::s(&self.host_label)),
            ("agent_id", JsonVal::s(&self.agent_id)),
            ("agent_name", JsonVal::s(&self.agent_name)),
        ])
    }
}

#[derive(Clone, Debug)]
pub struct HostBucket {
    pub id: String,
    pub label: String,
    pub color_idx: usize,
    pub status: MachineStatus,
    pub last_ok_s: u64,
    pub stale_since_s: Option<u64>,
    pub offline_since_s: Option<u64>,
    pub consecutive_errs: u32,
    pub err: String,
    /// How far its clock is behind ours. Negative when it is ahead.
    clock_diff_s: i64,
    pub metrics: MachineMetrics,
    pub agents: Vec<AgentRecord>,
}

pub const DEFAULT_DONE_TTL_S: u64 = 1800;

#[derive(Clone, Debug)]
pub struct FleetConfig {
    pub stale_after_s: u64,
    pub offline_after_s: u64,
    pub needs_ttl_s: u64,
    pub max_consecutive_errs: u32,
}

impl Default for FleetConfig {
    fn default() -> Self {
        Self {
            stale_after_s: 30,
            offline_after_s: 180,
            needs_ttl_s: 14_400, // 4 hours: older waiting asks decay to idle
            max_consecutive_errs: 3,
        }
    }
}

/// What the hub remembers about an agent, also while its computer is away.
#[derive(Clone, Copy, Debug)]
struct Memory {
    /// As the source gave it, before our own time limits.
    state: AgentState,
    state_s: u64,
    since_s: u64,
    seen_s: u64,
}

#[derive(Debug)]
pub struct FleetState {
    pub cfg: FleetConfig,
    /// How long a finished chat stays `done` before it is `idle`.
    pub done_ttl_s: u64,
    hosts: Vec<HostBucket>,
    last_agent_state: HashMap<String, AgentState>,
    memory: HashMap<String, Memory>,
    alerts: VecDeque<AlertEvent>,
    next_alert_seq: u64,
}

impl FleetState {
    pub fn new(cfg: FleetConfig) -> Self {
        Self {
            cfg,
            done_ttl_s: DEFAULT_DONE_TTL_S,
            hosts: Vec::new(),
            last_agent_state: HashMap::new(),
            memory: HashMap::new(),
            alerts: VecDeque::new(),
            next_alert_seq: 1,
        }
    }

    pub fn normalize_id(raw: &str) -> String {
        let trimmed = raw.trim();
        let mut out = String::with_capacity(trimmed.len());
        let mut dropped = false;
        for ch in trimmed.chars() {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                out.push(ch.to_ascii_lowercase());
            } else if ch.is_whitespace() || ch == '.' {
                out.push('-');
            } else {
                dropped = true;
            }
        }
        let clean = out.trim_matches('-');
        if !dropped && !clean.is_empty() {
            return clean.to_string();
        }
        // Deterministic FNV-1a suffix so non-ASCII or symbol-only host names never collide.
        let mut hash: u32 = 2166136261;
        for b in trimmed.as_bytes() {
            hash ^= *b as u32;
            hash = hash.wrapping_mul(16777619);
        }
        if clean.is_empty() {
            format!("host-{hash:08x}")
        } else {
            format!("{clean}-{hash:08x}")
        }
    }

    fn find_or_insert_host(&mut self, id: &str, label: &str) -> usize {
        let norm = Self::normalize_id(id);
        if let Some(pos) = self.hosts.iter().position(|h| h.id == norm) {
            if !label.trim().is_empty() {
                self.hosts[pos].label = label.trim().to_string();
            }
            return pos;
        }
        let color_idx = self.hosts.len() % 6;
        let clean_label = if label.trim().is_empty() {
            norm.clone()
        } else {
            label.trim().to_string()
        };
        self.hosts.push(HostBucket {
            id: norm,
            label: clean_label,
            color_idx,
            status: MachineStatus::Offline,
            last_ok_s: 0,
            stale_since_s: None,
            offline_since_s: None,
            consecutive_errs: 0,
            err: String::new(),
            clock_diff_s: 0,
            metrics: MachineMetrics::default(),
            agents: Vec::new(),
        });
        self.hosts.len() - 1
    }

    fn push_alert(
        &mut self,
        kind: &str,
        host_id: &str,
        host_label: &str,
        agent: &AgentRecord,
        now_s: u64,
    ) {
        let seq = self.next_alert_seq;
        self.next_alert_seq += 1;
        self.alerts.push_front(AlertEvent {
            seq,
            at_s: now_s,
            kind: kind.to_string(),
            host_id: host_id.to_string(),
            host_label: host_label.to_string(),
            agent_id: agent.id.clone(),
            agent_name: agent.name.clone(),
        });
        while self.alerts.len() > 30 {
            self.alerts.pop_back();
        }
    }

    /// What another computer sent at `sent_at_s` by its own clock. That clock can be wrong by hours.
    pub fn ingest_push(
        &mut self,
        host_id: &str,
        host_label: &str,
        metrics: Option<MachineMetrics>,
        mut agents: Vec<AgentRecord>,
        sent_at_s: u64,
        now_s: u64,
    ) {
        let idx = self.find_or_insert_host(host_id, host_label);
        let known = &mut self.hosts[idx].clock_diff_s;
        let measured = now_s as i64 - sent_at_s as i64;
        // The one we know, or none at all, as long as it fits. A new one would move every time on the screen.
        let fits = |diff: &i64| diff.abs_diff(measured) <= CLOCK_SLACK_S;
        *known = [*known, 0].into_iter().find(fits).unwrap_or(measured);
        for a in &mut agents {
            for time in [&mut a.state_s, &mut a.since_s, &mut a.updated_s] {
                if *time > 0 {
                    *time = time.saturating_add_signed(*known);
                }
            }
        }
        self.ingest_host_ok(host_id, host_label, metrics, agents, now_s);
    }

    pub fn ingest_host_ok(
        &mut self,
        host_id: &str,
        host_label: &str,
        metrics: Option<MachineMetrics>,
        mut agents: Vec<AgentRecord>,
        now_s: u64,
    ) {
        let idx = self.find_or_insert_host(host_id, host_label);
        let canonical_id = self.hosts[idx].id.clone();
        let canonical_label = self.hosts[idx].label.clone();

        let prefix = format!("{canonical_id}::");
        for a in &mut agents {
            a.host_id = canonical_id.clone();
            a.host_label = canonical_label.clone();
            a.updated_s = a.updated_s.min(now_s);

            let key = format!("{prefix}{}", a.id);
            let known = self.memory.get(&key).copied();
            // Nothing began in the future. A clock was wrong, so what we remember is better.
            let past = |time: u64| Some(time).filter(|t| (1..=now_s).contains(t));
            a.since_s = past(a.since_s)
                .or(known.map(|k| k.since_s))
                .unwrap_or(a.updated_s);
            a.state_s = past(a.state_s).unwrap_or(match known {
                Some(k) if k.state == a.state => k.state_s,
                Some(_) => now_s,
                None => a.updated_s,
            });
            self.memory.insert(
                key,
                Memory {
                    state: a.state,
                    state_s: a.state_s,
                    since_s: a.since_s,
                    seen_s: now_s,
                },
            );
            a.let_time_pass(self.cfg.needs_ttl_s, self.done_ttl_s, now_s);
        }
        self.memory
            .retain(|k, m| !k.starts_with(&prefix) || now_s.saturating_sub(m.seen_s) < MEMORY_S);
        if self.memory.len() > MAX_MEMORIES {
            self.memory
                .retain(|_, m| now_s.saturating_sub(m.seen_s) < 600);
        }

        // Compute deduplicated state-transition alerts against previous known state per agent ID.
        // Because stale machines preserve last-good agents, recovering stale -> ok with unchanged
        // states emits zero duplicate alerts.
        let mut new_ids: HashMap<String, AgentState> = HashMap::with_capacity(agents.len());
        let mut transitions: Vec<(&'static str, AgentRecord)> = Vec::new();

        for a in &agents {
            let key = format!("{prefix}{}", a.id);
            let prev = self.last_agent_state.get(&key).copied();
            if a.state == AgentState::Needs && prev != Some(AgentState::Needs) {
                transitions.push(("needs_appeared", a.clone()));
            } else if prev == Some(AgentState::Needs) && a.state != AgentState::Needs {
                transitions.push(("needs_cleared", a.clone()));
            } else if a.state == AgentState::Failed && prev != Some(AgentState::Failed) {
                transitions.push(("agent_failed", a.clone()));
            }
            new_ids.insert(key, a.state);
        }

        // Check if any agent that was previously `Needs` on this host disappeared cleanly.
        let gone_needs: Vec<AgentRecord> = self.hosts[idx]
            .agents
            .iter()
            .filter(|old| {
                old.state == AgentState::Needs
                    && !new_ids.contains_key(&format!("{prefix}{}", old.id))
            })
            .cloned()
            .collect();
        for old in gone_needs {
            transitions.push(("needs_cleared", old));
        }

        // Update state map for this host's agents.
        self.last_agent_state.retain(|k, _| !k.starts_with(&prefix));
        for (k, st) in new_ids {
            self.last_agent_state.insert(k, st);
        }

        {
            let h = &mut self.hosts[idx];
            h.status = MachineStatus::Ok;
            h.last_ok_s = now_s;
            h.stale_since_s = None;
            h.offline_since_s = None;
            h.consecutive_errs = 0;
            h.err.clear();
            if let Some(m) = metrics {
                h.metrics = m;
            }
            h.agents = agents;
        }

        for (kind, agent) in transitions {
            self.push_alert(kind, &canonical_id, &canonical_label, &agent, now_s);
        }
    }

    pub fn ingest_host_err(&mut self, host_id: &str, host_label: &str, err: &str, now_s: u64) {
        let idx = self.find_or_insert_host(host_id, host_label);
        let short_err: String = err.trim().chars().take(48).collect();
        let h = &mut self.hosts[idx];
        h.consecutive_errs = h.consecutive_errs.saturating_add(1);
        h.err = short_err;
        let age = if h.last_ok_s > 0 {
            now_s.saturating_sub(h.last_ok_s)
        } else {
            u64::MAX
        };
        let confirmed_offline = h.last_ok_s == 0
            || h.status == MachineStatus::Offline
            || (h.consecutive_errs >= self.cfg.max_consecutive_errs
                && age >= self.cfg.stale_after_s)
            || age > self.cfg.offline_after_s;
        if confirmed_offline {
            h.status = MachineStatus::Offline;
            if h.offline_since_s.is_none() {
                h.offline_since_s = Some(now_s);
            }
            h.agents.clear();
            let prefix = format!("{}::", h.id);
            self.last_agent_state.retain(|k, _| !k.starts_with(&prefix));
        } else {
            h.status = MachineStatus::Stale;
            if h.stale_since_s.is_none() {
                h.stale_since_s = Some(now_s);
            }
            // Preserve last-good agents while stale.
        }
    }

    pub fn tick(&mut self, now_s: u64) {
        let stale_after = self.cfg.stale_after_s;
        let offline_after = self.cfg.offline_after_s;
        let needs_ttl = self.cfg.needs_ttl_s;
        let done_ttl = self.done_ttl_s;
        let mut clear_prefixes = Vec::new();

        for h in &mut self.hosts {
            if h.last_ok_s == 0 {
                h.status = MachineStatus::Offline;
                if h.offline_since_s.is_none() {
                    h.offline_since_s = Some(now_s);
                }
                continue;
            }
            // Once confirmed offline, never bounce back to stale until a fresh ok sample arrives.
            if h.status == MachineStatus::Offline {
                continue;
            }
            let age = now_s.saturating_sub(h.last_ok_s);
            if age > offline_after {
                h.status = MachineStatus::Offline;
                if h.offline_since_s.is_none() {
                    h.offline_since_s = Some(now_s);
                }
                if h.err.is_empty() {
                    h.err = format!("silent {}s", age);
                }
                if !h.agents.is_empty() {
                    h.agents.clear();
                    clear_prefixes.push(format!("{}::", h.id));
                }
            } else if age > stale_after {
                if h.status == MachineStatus::Ok {
                    h.status = MachineStatus::Stale;
                    h.stale_since_s = Some(h.last_ok_s.saturating_add(stale_after));
                }
                if h.err.is_empty() {
                    h.err = format!("last seen {}s ago", age);
                }
            }

            // Time also passes between two pushes.
            if h.status == MachineStatus::Ok {
                for a in &mut h.agents {
                    a.let_time_pass(needs_ttl, done_ttl, now_s);
                }
            }
        }

        for prefix in clear_prefixes {
            self.last_agent_state.retain(|k, _| !k.starts_with(&prefix));
        }
    }

    #[cfg(test)]
    pub fn hosts(&self) -> &[HostBucket] {
        &self.hosts
    }

    #[cfg(test)]
    pub fn alerts(&self) -> &VecDeque<AlertEvent> {
        &self.alerts
    }

    pub fn find_agent(&self, host_id: &str, id: &str) -> Option<&AgentRecord> {
        self.hosts
            .iter()
            .find(|h| h.id == host_id)?
            .agents
            .iter()
            .find(|a| a.id == id)
    }

    pub fn snapshot_json(&self, now_s: u64, demo: bool, version: &str, can_open: bool) -> JsonVal {
        let mut all_agents: Vec<&AgentRecord> = Vec::new();
        let mut machines_json = Vec::with_capacity(self.hosts.len());
        let mut total_working: u64 = 0;
        let mut total_waiting: u64 = 0;
        let mut total_failed: u64 = 0;
        let mut total_done: u64 = 0;
        let mut hosts_ok: u64 = 0;
        let mut hosts_stale: u64 = 0;
        let mut hosts_offline: u64 = 0;

        for h in &self.hosts {
            match h.status {
                MachineStatus::Ok => hosts_ok += 1,
                MachineStatus::Stale => hosts_stale += 1,
                MachineStatus::Offline => hosts_offline += 1,
            }
            let mut h_work: u64 = 0;
            let mut h_wait: u64 = 0;
            let mut h_fail: u64 = 0;
            let mut h_done: u64 = 0;
            for a in &h.agents {
                all_agents.push(a);
                match a.state {
                    AgentState::Needs => {
                        h_wait += 1;
                        total_waiting += 1;
                    }
                    AgentState::Working => {
                        h_work += 1;
                        total_working += 1;
                    }
                    AgentState::Failed => {
                        h_fail += 1;
                        total_failed += 1;
                    }
                    AgentState::Done => {
                        h_done += 1;
                        total_done += 1;
                    }
                    AgentState::Idle => {}
                }
            }
            let age_s = if h.last_ok_s > 0 {
                now_s.saturating_sub(h.last_ok_s)
            } else {
                0
            };
            machines_json.push(JsonVal::obj(vec![
                ("id", JsonVal::s(&h.id)),
                ("label", JsonVal::s(&h.label)),
                ("color_idx", JsonVal::u(h.color_idx as u64)),
                ("status", JsonVal::s(h.status.as_str())),
                ("up", JsonVal::b(h.status != MachineStatus::Offline)),
                ("last_ok_s", JsonVal::u(h.last_ok_s)),
                (
                    "stale_since_s",
                    h.stale_since_s.map(JsonVal::u).unwrap_or(JsonVal::Null),
                ),
                (
                    "offline_since_s",
                    h.offline_since_s.map(JsonVal::u).unwrap_or(JsonVal::Null),
                ),
                ("age_s", JsonVal::u(age_s)),
                ("err", JsonVal::s(&h.err)),
                ("working", JsonVal::u(h_work)),
                ("waiting", JsonVal::u(h_wait)),
                ("failed", JsonVal::u(h_fail)),
                ("done", JsonVal::u(h_done)),
                ("agents", JsonVal::u(h.agents.len() as u64)),
                ("metrics", h.metrics.to_json()),
            ]));
        }

        // Strict needs-first priority sorting so a waiting agent is never dropped by view slicing.
        all_agents.sort_by(|a, b| {
            a.state
                .priority()
                .cmp(&b.state.priority())
                .then_with(|| b.updated_s.cmp(&a.updated_s))
                .then_with(|| a.id.cmp(&b.id))
        });

        let agents_json: Vec<JsonVal> = all_agents
            .into_iter()
            .map(|a| a.to_page_json(can_open))
            .collect();
        let alerts_json: Vec<JsonVal> = self
            .alerts
            .iter()
            .take(20)
            .map(AlertEvent::to_json)
            .collect();

        JsonVal::obj(vec![
            ("schema", JsonVal::u(1)),
            ("now_s", JsonVal::u(now_s)),
            ("demo", JsonVal::b(demo)),
            ("version", JsonVal::s(version)),
            ("machines", JsonVal::Arr(machines_json)),
            ("agents", JsonVal::Arr(agents_json)),
            ("alerts", JsonVal::Arr(alerts_json)),
            (
                "totals",
                JsonVal::obj(vec![
                    ("waiting", JsonVal::u(total_waiting)),
                    ("working", JsonVal::u(total_working)),
                    ("failed", JsonVal::u(total_failed)),
                    ("done", JsonVal::u(total_done)),
                    (
                        "agents",
                        JsonVal::u(total_waiting + total_working + total_failed + total_done),
                    ),
                    ("hosts_ok", JsonVal::u(hosts_ok)),
                    ("hosts_stale", JsonVal::u(hosts_stale)),
                    ("hosts_offline", JsonVal::u(hosts_offline)),
                ]),
            ),
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_agent(id: &str, state: AgentState, updated_s: u64, runs: u32) -> AgentRecord {
        AgentRecord {
            id: id.to_string(),
            host_id: "mac-a".to_string(),
            host_label: "Studio Mac".to_string(),
            name: format!("Agent {id}"),
            project: "demo-repo".to_string(),
            provider: "claude".to_string(),
            model: "sonnet".to_string(),
            state,
            activity: AgentActivity::Edit,
            line: "Editing src/main.rs".to_string(),
            since_s: updated_s.saturating_sub(60),
            updated_s,
            runs,
            cost_usd: 0.12,
            source: "test".to_string(),
            ..AgentRecord::default()
        }
    }

    #[test]
    fn stale_preserves_agents_and_recovers_with_zero_duplicate_alerts() {
        let mut fleet = FleetState::new(FleetConfig {
            stale_after_s: 30,
            offline_after_s: 180,
            needs_ttl_s: 3600,
            max_consecutive_errs: 3,
        });
        let t0 = 1_700_000_000;
        fleet.ingest_host_ok(
            "mac-a",
            "Studio Mac",
            None,
            vec![mk_agent("a1", AgentState::Needs, t0, 120)],
            t0,
        );
        assert_eq!(fleet.alerts().len(), 1);
        assert_eq!(fleet.alerts()[0].kind, "needs_appeared");
        assert_eq!(fleet.hosts()[0].agents[0].tier(), 4);

        // 50s silence -> timestamped stale, agent preserved (no false zero!)
        fleet.tick(t0 + 50);
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Stale);
        assert_eq!(fleet.hosts()[0].stale_since_s, Some(t0 + 30));
        assert_eq!(fleet.hosts()[0].agents.len(), 1);

        // Machine returns with the same waiting agent -> ok, ZERO duplicate alerts!
        fleet.ingest_host_ok(
            "mac-a",
            "Studio Mac",
            None,
            vec![mk_agent("a1", AgentState::Needs, t0 + 55, 120)],
            t0 + 55,
        );
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Ok);
        assert_eq!(fleet.alerts().len(), 1);

        // Agent resolved -> needs_cleared fires cleanly.
        fleet.ingest_host_ok(
            "mac-a",
            "Studio Mac",
            None,
            vec![mk_agent("a1", AgentState::Working, t0 + 60, 121)],
            t0 + 60,
        );
        assert_eq!(fleet.alerts().len(), 2);
        assert_eq!(fleet.alerts()[0].kind, "needs_cleared");
    }

    #[test]
    fn offline_after_timeout_and_healthy_zero_is_distinct() {
        let mut fleet = FleetState::new(FleetConfig {
            stale_after_s: 30,
            offline_after_s: 120,
            needs_ttl_s: 3600,
            max_consecutive_errs: 3,
        });
        let t0 = 1_700_000_000;
        fleet.ingest_host_ok(
            "mac-a",
            "Mac A",
            None,
            vec![mk_agent("a1", AgentState::Working, t0, 5)],
            t0,
        );
        fleet.ingest_host_ok("node-b", "Node B", None, vec![], t0);

        // Healthy zero-agent host stays explicitly ok.
        assert_eq!(fleet.hosts()[1].status, MachineStatus::Ok);
        assert_eq!(fleet.hosts()[1].agents.len(), 0);

        // After 130s silence on mac-a (while node-b keeps reporting 0), mac-a flips offline & clears.
        fleet.ingest_host_ok("node-b", "Node B", None, vec![], t0 + 130);
        fleet.tick(t0 + 130);
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Offline);
        assert_eq!(fleet.hosts()[0].agents.len(), 0);
        assert_eq!(fleet.hosts()[1].status, MachineStatus::Ok);
        assert_eq!(fleet.hosts()[1].agents.len(), 0);
    }

    #[test]
    fn stale_needs_decays_after_ttl() {
        let mut fleet = FleetState::new(FleetConfig {
            stale_after_s: 30,
            offline_after_s: 180,
            needs_ttl_s: 14_400,
            max_consecutive_errs: 3,
        });
        let now = 1_700_500_000;
        let six_days_ago = now - 6 * 86_400;
        fleet.ingest_host_ok(
            "linux-b",
            "Dev Linux",
            None,
            vec![mk_agent("old-ask", AgentState::Needs, six_days_ago, 15)],
            now,
        );
        assert_eq!(fleet.hosts()[0].agents[0].state, AgentState::Idle);
        assert!(fleet.alerts().is_empty());
    }

    #[test]
    fn non_ascii_host_names_do_not_collide() {
        let mut fleet = FleetState::new(FleetConfig::default());
        let t0 = 1_700_500_000;
        fleet.ingest_host_ok("工作站", "工作站", None, vec![], t0);
        fleet.ingest_host_ok("サーバー", "サーバー", None, vec![], t0);
        assert_eq!(fleet.hosts().len(), 2);
        assert_ne!(fleet.hosts()[0].id, fleet.hosts()[1].id);
        assert_eq!(fleet.hosts()[0].label, "工作站");
        assert_eq!(fleet.hosts()[1].label, "サーバー");
    }

    #[test]
    fn host_err_holds_stale_during_short_outage_and_stays_offline_once_down() {
        let mut fleet = FleetState::new(FleetConfig {
            stale_after_s: 30,
            offline_after_s: 180,
            needs_ttl_s: 3600,
            max_consecutive_errs: 3,
        });
        let t0 = 1_700_500_000;
        fleet.ingest_host_ok(
            "hub",
            "Hub",
            None,
            vec![mk_agent("a1", AgentState::Needs, t0, 10)],
            t0,
        );
        // Errors at +3s, +6s, +9s stay Stale and preserve the waiting ask (no false-zero on quick restart).
        for dt in [3, 6, 9, 15] {
            fleet.ingest_host_err("hub", "Hub", "connection refused", t0 + dt);
            fleet.tick(t0 + dt);
            assert_eq!(fleet.hosts()[0].status, MachineStatus::Stale);
            assert_eq!(fleet.hosts()[0].agents.len(), 1);
        }
        // Sustained error at +31s confirms Offline and clears agents.
        fleet.ingest_host_err("hub", "Hub", "connection refused", t0 + 31);
        fleet.tick(t0 + 31);
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Offline);
        assert_eq!(fleet.hosts()[0].agents.len(), 0);
        // Subsequent ticks must NEVER bounce Offline back to Stale.
        fleet.tick(t0 + 45);
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Offline);
    }

    #[test]
    fn from_json_normalizes_ms_and_compat_fields() {
        let now = 1_700_500_000;
        let six_days_ago = now - 6 * 86_400;
        let v = crate::json::parse(&format!(
            r#"{{"id":"c1","state":"needs","since":{six_days_ago},"host":"other-box"}}"#
        ))
        .unwrap();
        let rec = AgentRecord::from_json(&v, "local", "Local", now).unwrap();
        assert_eq!(rec.host_id, "other-box");
        assert_eq!(rec.host_label, "other-box");
        assert_eq!(rec.updated_s, six_days_ago);

        let v_ms = crate::json::parse(&format!(
            r#"{{"id":"c2","state":"needs","updated_s":{}}}"#,
            six_days_ago * 1000
        ))
        .unwrap();
        let rec_ms = AgentRecord::from_json(&v_ms, "local", "Local", now).unwrap();
        assert_eq!(rec_ms.updated_s, six_days_ago);
    }

    const T0: u64 = 1_700_000_000;

    /// One record as its source gives it at `now`: it does not know when the state began, or the session.
    fn unsure(state: AgentState, now: u64) -> AgentRecord {
        AgentRecord {
            since_s: 0,
            ..mk_agent("a1", state, now, 5)
        }
    }

    #[test]
    fn the_time_of_a_state_survives_stale_and_offline() {
        let mut fleet = FleetState::new(FleetConfig::default());
        let times = |fleet: &FleetState| {
            let a = &fleet.hosts()[0].agents[0];
            (a.state, a.state_s - T0, a.since_s - T0)
        };
        let push = |fleet: &mut FleetState, state, at: u64| {
            fleet.ingest_host_ok(
                "mac-a",
                "Studio Mac",
                None,
                vec![unsure(state, T0 + at)],
                T0 + at,
            );
        };
        push(&mut fleet, AgentState::Needs, 0);
        assert_eq!(times(&fleet), (AgentState::Needs, 0, 0));
        push(&mut fleet, AgentState::Needs, 10);
        assert_eq!(times(&fleet), (AgentState::Needs, 0, 0), "it still waits");

        fleet.tick(T0 + 60);
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Stale);
        assert_eq!(times(&fleet), (AgentState::Needs, 0, 0));
        push(&mut fleet, AgentState::Needs, 65);
        assert_eq!(times(&fleet), (AgentState::Needs, 0, 0));

        fleet.tick(T0 + 400);
        assert_eq!(fleet.hosts()[0].status, MachineStatus::Offline);
        assert!(fleet.hosts()[0].agents.is_empty());
        push(&mut fleet, AgentState::Needs, 500);
        assert_eq!(
            times(&fleet),
            (AgentState::Needs, 0, 0),
            "back after being away, and waiting all the time"
        );

        push(&mut fleet, AgentState::Working, 510);
        assert_eq!(times(&fleet), (AgentState::Working, 510, 0));
        push(&mut fleet, AgentState::Working, 520);
        assert_eq!(times(&fleet), (AgentState::Working, 510, 0));
        push(&mut fleet, AgentState::Needs, 530);
        assert_eq!(times(&fleet), (AgentState::Needs, 530, 0), "a new wait");
    }

    #[test]
    fn a_source_that_knows_the_time_is_believed_but_never_about_the_future() {
        let mut fleet = FleetState::new(FleetConfig::default());
        let mut push = |state_s: u64, at: u64| {
            let rec = AgentRecord {
                state_s,
                since_s: T0 + 9000,
                ..mk_agent("a1", AgentState::Needs, T0 + 9000, 5)
            };
            fleet.ingest_host_ok("mac-a", "Studio Mac", None, vec![rec], at);
            let a = fleet.hosts()[0].agents[0].clone();
            (a.state_s, a.since_s, a.updated_s)
        };
        assert_eq!(
            push(T0 - 300, T0),
            (T0 - 300, T0, T0),
            "it waited before we ever heard of it"
        );
        assert_eq!(push(T0 - 200, T0 + 10), (T0 - 200, T0, T0 + 10));
        assert_eq!(
            push(T0 + 9000, T0 + 20),
            (T0 - 200, T0, T0 + 20),
            "it still waits, whatever the clock over there says"
        );
    }

    #[test]
    fn only_the_clock_of_the_hub_counts() {
        // The same chats on a computer whose clock is right, a little off, behind, or ahead.
        for wrong in [0i64, -3, 3, -60, 60, -9000, 9000] {
            let mut fleet = FleetState::new(FleetConfig::default());
            let there = |at: u64| (T0 + at).saturating_add_signed(wrong);
            let mut seen = Vec::new();
            // Each push is on its way for a moment.
            for (sent, took) in [(100, 0), (103, 2), (106, 1), (109, 0), (400, 2), (403, 0)] {
                let chat = |id: &str, state, at: u64| AgentRecord {
                    state_s: there(at),
                    since_s: there(10),
                    ..mk_agent(id, state, there(at), 5)
                };
                let agents = vec![
                    chat("ask", AgentState::Needs, 40),
                    chat("through", AgentState::Done, 90),
                ];
                let now = T0 + sent + took;
                fleet.ingest_push("mac-a", "Studio Mac", None, agents, there(sent), now);
                seen.push(fleet.hosts()[0].agents.clone());
            }
            seen.dedup();
            assert_eq!(seen.len(), 1, "{wrong}: nothing moves between two pushes");
            for (a, state, began) in [
                (&seen[0][0], AgentState::Needs, T0 + 40),
                (&seen[0][1], AgentState::Done, T0 + 90),
            ] {
                assert_eq!(a.state, state, "{wrong}: it did not get old too early");
                for (time, real) in [
                    (a.state_s, began),
                    (a.updated_s, began),
                    (a.since_s, T0 + 10),
                ] {
                    assert!(time.abs_diff(real) <= 3, "{wrong}: {time}, not {real}");
                }
            }
            assert_eq!(fleet.alerts().len(), 1, "{wrong}");
        }
    }

    #[test]
    fn a_clock_that_is_put_right_moves_nothing() {
        // It was an hour ahead when the chat asked, and the times in its files stay as they were written.
        let ask = || AgentRecord {
            state_s: T0 + 3600,
            since_s: T0 + 3500,
            ..mk_agent("ask", AgentState::Needs, T0 + 3600, 5)
        };
        let mut fleet = FleetState::new(FleetConfig::default());
        for (sent, now) in [
            (T0 + 3610, T0 + 10),
            (T0 + 13, T0 + 13),
            (T0 + 900, T0 + 900),
        ] {
            fleet.ingest_push("mac-a", "Studio Mac", None, vec![ask()], sent, now);
            let a = &fleet.hosts()[0].agents[0];
            assert_eq!((a.state_s, a.since_s), (T0, T0 - 100), "at {sent}");
        }
    }

    #[test]
    fn finished_chats_go_quiet_after_their_time() {
        let mut fleet = FleetState::new(FleetConfig::default());
        fleet.done_ttl_s = 100;
        let done = |at: u64| AgentRecord {
            line: "Finished".to_string(),
            state_s: T0,
            ..mk_agent("a1", AgentState::Done, at, 5)
        };
        let look = |fleet: &FleetState| {
            let a = &fleet.hosts()[0].agents[0];
            (a.state, a.state_s - T0, a.line.clone())
        };
        fleet.ingest_host_ok("mac-a", "Mac A", None, vec![done(T0)], T0 + 90);
        assert_eq!(look(&fleet), (AgentState::Done, 0, "Finished".to_string()));
        fleet.tick(T0 + 100);
        assert_eq!(look(&fleet).0, AgentState::Done);
        fleet.tick(T0 + 101);
        assert_eq!(
            look(&fleet),
            (AgentState::Idle, 100, "Idle".to_string()),
            "also without a new push"
        );
        // The source still calls it done, and touches it now and then.
        fleet.ingest_host_ok("mac-a", "Mac A", None, vec![done(T0 + 110)], T0 + 110);
        assert_eq!(look(&fleet), (AgentState::Idle, 100, "Idle".to_string()));
        assert!(fleet.alerts().is_empty());

        // A feed that says nothing about times.
        let feed = |at: u64| AgentRecord {
            source: "feed".to_string(),
            line: "Built".to_string(),
            ..unsure(AgentState::Done, at)
        };
        fleet.ingest_host_ok("box", "Box", None, vec![feed(T0 + 200)], T0 + 200);
        fleet.ingest_host_ok("box", "Box", None, vec![feed(T0 + 290)], T0 + 290);
        assert_eq!(fleet.hosts()[1].agents[0].state, AgentState::Done);
        fleet.ingest_host_ok("box", "Box", None, vec![feed(T0 + 301)], T0 + 301);
        let a = &fleet.hosts()[1].agents[0];
        assert_eq!(
            (a.state, a.line.as_str()),
            (AgentState::Idle, "Built"),
            "its own line stays"
        );
    }

    #[test]
    fn waits_and_forgotten_feeds_end_between_two_pushes() {
        let mut fleet = FleetState::new(FleetConfig {
            stale_after_s: 100_000,
            offline_after_s: 200_000,
            needs_ttl_s: 1000,
            max_consecutive_errs: 3,
        });
        let agents = vec![
            mk_agent("ask", AgentState::Needs, T0, 1),
            mk_agent("work", AgentState::Working, T0, 1),
            AgentRecord {
                source: "feed".to_string(),
                ..mk_agent("feed", AgentState::Working, T0, 1)
            },
        ];
        fleet.ingest_host_ok("mac-a", "Mac A", None, agents, T0);
        let states = |fleet: &FleetState| {
            fleet.hosts()[0]
                .agents
                .iter()
                .map(|a| a.state)
                .collect::<Vec<_>>()
        };
        fleet.tick(T0 + 1000);
        assert_eq!(
            states(&fleet),
            [AgentState::Needs, AgentState::Working, AgentState::Working]
        );
        fleet.tick(T0 + 1001);
        assert_eq!(
            states(&fleet),
            [AgentState::Idle, AgentState::Working, AgentState::Idle]
        );
        assert_eq!(fleet.hosts()[0].agents[0].state_s, T0 + 1000);
    }

    #[test]
    fn our_own_words_for_every_state() {
        let line = |state, why, activity| {
            AgentRecord {
                state,
                why,
                activity,
                ..AgentRecord::default()
            }
            .plain_line()
        };
        use AgentActivity::*;
        for (activity, text) in [
            (Edit, "Editing files"),
            (Read, "Reading"),
            (Run, "Running a command"),
            (Web, "Searching the web"),
            (Think, "Thinking"),
            (Talk, "Writing a reply"),
        ] {
            assert_eq!(line(AgentState::Working, None, activity), text);
        }
        assert_eq!(
            line(AgentState::Needs, Some(Why::Question), Run),
            "Asked you a question"
        );
        assert_eq!(
            line(AgentState::Needs, Some(Why::Approval), Run),
            "Needs your OK"
        );
        assert_eq!(
            line(AgentState::Needs, Some(Why::Plan), Run),
            "Has a plan for you"
        );
        assert_eq!(line(AgentState::Done, None, Run), "Finished");
        assert_eq!(line(AgentState::Failed, None, Run), "Stopped on an error");
    }

    #[test]
    fn text_from_our_own_readers_is_hidden_and_a_feed_keeps_its_line() {
        for (source, expected) in [
            ("local-claude", "Editing files"),
            ("local-codex", "Editing files"),
            ("caprock", "Editing files"),
            ("feed", "Editing src/main.rs"),
            ("test", "Editing src/main.rs"),
        ] {
            let mut rec = AgentRecord {
                source: source.to_string(),
                ..mk_agent("a1", AgentState::Working, T0, 5)
            };
            rec.hide_text();
            assert_eq!(rec.line, expected, "{source}");
        }
    }

    #[test]
    fn a_push_carries_everything_and_the_page_never_sees_a_link() {
        let full = AgentRecord {
            why: Some(Why::Plan),
            state_s: T0 - 5,
            open_url: "t3code://threads/env-1/thread-1".to_string(),
            open_cmd: "cd '/x/app' && claude --resume abc".to_string(),
            ..mk_agent("a1", AgentState::Needs, T0, 5)
        };
        let raw = full.to_push_json().to_json();
        let back = AgentRecord::from_json(&crate::json::parse(&raw).unwrap(), "x", "X", 1).unwrap();
        assert_eq!(back, full);

        for (url, cmd, open) in [
            (
                true,
                true,
                r#""open":{"link":true,"cmd":"cd '/x/app' && claude --resume abc"}"#,
            ),
            (true, false, r#""open":{"link":true,"cmd":null}"#),
            (
                false,
                true,
                r#""open":{"link":false,"cmd":"cd '/x/app' && claude --resume abc"}"#,
            ),
            (false, false, r#""open":null"#),
        ] {
            let mut rec = full.clone();
            if !url {
                rec.open_url.clear();
            }
            if !cmd {
                rec.open_cmd.clear();
            }
            let page = rec.to_page_json(true).to_json();
            assert!(page.contains(open), "{page}");
            assert!(
                !page.contains("t3code") && !page.contains("open_"),
                "{page}"
            );
            let page = rec.to_page_json(false).to_json();
            assert!(
                page.contains(r#""open":null"#),
                "a screen that may only look: {page}"
            );
        }
        // `why` belongs to a wait only.
        let page = |state| {
            AgentRecord {
                state,
                ..full.clone()
            }
            .to_page_json(true)
            .to_json()
        };
        assert!(page(AgentState::Needs).contains(r#""why":"plan""#));
        assert!(!page(AgentState::Working).contains("why"));
    }

    #[test]
    fn nothing_in_a_push_or_a_feed_is_trusted() {
        let read =
            |raw: &str| AgentRecord::from_json(&crate::json::parse(raw).unwrap(), "box", "Box", T0);
        for bad in [
            r#"{}"#,
            r#"{"id":""}"#,
            r#"{"id":7}"#,
            r#"{"id":"a\nb"}"#,
            r#"[]"#,
            &format!(r#"{{"id":"{}"}}"#, "x".repeat(301)),
        ] {
            assert!(read(bad).is_none(), "{bad}");
        }
        let long = "é".repeat(5000);
        let rec = read(&format!(
            r#"{{"id":"a","name":" two\n lines ","line":"{long}","project":"{long}","model":"{long}","state":"needs","runs":-5,"cost_usd":"x"}}"#
        ))
        .unwrap();
        assert_eq!(
            (rec.name.as_str(), rec.line.chars().count(), rec.runs),
            ("two lines", 200, 1)
        );
        assert!(rec.project.chars().count() <= 120 && rec.model.chars().count() <= 60);
        assert_eq!((rec.updated_s, rec.state_s, rec.since_s), (T0, 0, 0));

        for (given, url, cmd) in [
            (
                r#""open_url":"https://example.com/a?b=c""#,
                "https://example.com/a?b=c",
                "",
            ),
            (r#""open_url":"javascript:alert(1)""#, "", ""),
            (r#""open_url":"file:///etc/passwd""#, "", ""),
            (r#""open_url":"-a Calculator""#, "", ""),
            (r#""open_url":"https://a/ b""#, "", ""),
            (r#""open_url":["https://a/"]"#, "", ""),
            (
                r#""open":{"kind":"t3","env":"e-1","thread":"t-1"}"#,
                "t3code://threads/e-1/t-1",
                "",
            ),
            (
                r#""open":{"kind":"t3","env":"../..","thread":"t-1"}"#,
                "",
                "",
            ),
            (
                r#""open":{"kind":"other","env":"e-1","thread":"t-1"}"#,
                "",
                "",
            ),
            (r#""open":{"link":true,"cmd":"x"}"#, "", ""),
            (
                r#""open_cmd":" cd '/x' && claude ""#,
                "",
                "cd '/x' && claude",
            ),
            (r#""open_cmd":"ls\nrm -r x""#, "", ""),
            (r#""open_cmd":"ls \u202e""#, "", ""),
        ] {
            let rec = read(&format!(r#"{{"id":"a",{given}}}"#)).unwrap();
            assert_eq!(
                (rec.open_url.as_str(), rec.open_cmd.as_str()),
                (url, cmd),
                "{given}"
            );
        }
        for (given, why) in [
            (r#""state":"needs","why":"plan""#, Some(Why::Plan)),
            (r#""state":"needs","why":"Question""#, Some(Why::Question)),
            (r#""state":"needs","why":"because""#, Some(Why::Other)),
            (r#""state":"needs""#, Some(Why::Other)),
            (r#""state":"permission""#, Some(Why::Approval)),
            (r#""state":"working","why":"plan""#, None),
        ] {
            assert_eq!(
                read(&format!(r#"{{"id":"a",{given}}}"#)).unwrap().why,
                why,
                "{given}"
            );
        }
    }

    #[test]
    fn an_agent_is_found_only_on_its_own_computer() {
        let mut fleet = FleetState::new(FleetConfig::default());
        fleet.ingest_host_ok(
            "mac-a",
            "Mac A",
            None,
            vec![mk_agent("a1", AgentState::Working, T0, 5)],
            T0,
        );
        fleet.ingest_host_ok(
            "box",
            "Box",
            None,
            vec![mk_agent("b1", AgentState::Working, T0, 5)],
            T0,
        );
        assert!(fleet.find_agent("mac-a", "a1").is_some());
        for (host, id) in [
            ("box", "a1"),
            ("mac-a", "b1"),
            ("mac-a", ""),
            ("", "a1"),
            ("nowhere", "a1"),
        ] {
            assert!(fleet.find_agent(host, id).is_none(), "{host} {id}");
        }
    }

    #[test]
    fn what_the_hub_remembers_does_not_grow_for_ever() {
        let mut fleet = FleetState::new(FleetConfig::default());
        for day in 0..5u64 {
            let now = T0 + day * MEMORY_S;
            let agents = (0..50)
                .map(|n| mk_agent(&format!("d{day}-{n}"), AgentState::Working, now, 1))
                .collect();
            fleet.ingest_host_ok("mac-a", "Mac A", None, agents, now);
            assert!(fleet.memory.len() <= 100, "{}", fleet.memory.len());
        }
        // Many computers with many agents, all at once.
        for host in 0..20u64 {
            let now = T0 + 6 * MEMORY_S + host * 60;
            let agents = (0..500)
                .map(|n| mk_agent(&format!("{n}"), AgentState::Working, now, 1))
                .collect();
            fleet.ingest_host_ok(&format!("host-{host}"), "", None, agents, now);
        }
        assert!(
            fleet.memory.len() <= MAX_MEMORIES + 500 * 11,
            "{}",
            fleet.memory.len()
        );
    }
}
