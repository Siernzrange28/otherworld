//! Reads what a coding agent writes down about itself: the transcript files of Claude Code and Codex, one JSON object per
//! line.
//!
//! A `Transcript` remembers only what the screen needs: which calls are still open, how the last turn ended, and when.
//! Unless the person asked for text, no word of a prompt, a reply or a command is ever kept here, so none can get out later.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hasher};
use std::io::BufRead;

use super::partial::text_pairs;
use super::signals::Signal;
use crate::json::{self, JsonVal};
use crate::model::{tidy_text, AgentActivity, AgentState, Why};

/// Longer lines hold images or whole files. Only their start is looked at.
const MAX_PARSE_LINE: usize = 256 * 1024;
const LONG_LINE_START: usize = 32 * 1024;
const MAX_OPEN_CALLS: usize = 64;
/// So many numbers about what was typed are kept for one chat. Together they take less than 1 MB.
const MAX_TYPED: usize = 50_000;
/// A title that begins like a prompt for only 8 letters says something of its own.
const SHORT_STEPS: usize = 2;

const SECOND: u64 = 1000;
/// A call that could need permission and says nothing for this long is probably waiting for it.
const GUESS_APPROVAL_AFTER: u64 = 90 * SECOND;
/// The longest an open call may stay silent before we stop believing in it.
const OPEN_CALL_LIMIT: u64 = 1800 * SECOND;
/// The same for a turn in which the model should be writing. In practice it is quiet for under three minutes.
const SILENT_TURN_LIMIT: u64 = 600 * SECOND;
/// The end of a turn, when the tool says so itself. Something may still make it go on, so wait a moment before "done".
const SETTLE_CERTAIN: u64 = 6 * SECOND;
/// The end of a turn, when we only guess it from the last message.
const SETTLE_GUESS: u64 = 45 * SECOND;
const FAILED_SHOWN: u64 = 1800 * SECOND;
/// How long a helper in the background keeps a chat "working" when nothing else is heard.
const BACKGROUND_LIMIT: u64 = 2 * 3600 * SECOND;
/// The hooks are faster than the transcript. If that shows no new turn by then, none began.
const TRANSCRIPT_LAG: u64 = 60 * SECOND;
/// Between two tools the model writes the next step. For this long it still counts as the same kind of work.
const ACTIVITY_HOLDS: u64 = 20 * SECOND;

/// What is on the way when a tool is called.
#[derive(Clone, Debug)]
struct Call {
    id: String,
    tool: String,
    at_ms: u64,
    /// Claude Code notes when a call really starts, so it had its permission by then.
    started: bool,
    /// Codex: does the call want out of its sandbox? None when we could not see what it asks for.
    leaves_sandbox: Option<bool>,
    /// Claude Code: the message of the chat itself that made the call. Empty for a helper's call, or when not known.
    message: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Turn {
    /// Nothing was said yet.
    #[default]
    None,
    Open {
        after_error: bool,
    },
    Ended {
        /// The tool said so itself, or we only guess it.
        certain: bool,
        asks: Option<Why>,
        at_ms: u64,
    },
    /// The person pressed Esc. Their turn, and nothing to wait for.
    Stopped {
        at_ms: u64,
    },
    Failed {
        at_ms: u64,
    },
}

/// Does this chat ever ask for permission?
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Asks {
    #[default]
    Unknown,
    Never,
    /// Edits are allowed, everything else asks.
    NotForEdits,
    /// Codex runs commands in a sandbox without asking, and asks when one wants out.
    OutsideSandbox,
    Anything,
}

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub needs_ttl_s: u64,
    pub done_ttl_s: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub state: AgentState,
    pub why: Option<Why>,
    pub activity: AgentActivity,
    /// When this state began. 0 when the transcript does not tell.
    pub began_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Transcript {
    keep_text: bool,
    pub lines: u32,
    pub first_ts_s: Option<u64>,
    /// The first folder. It decides where the tool looks for the chat, and it never changes.
    pub cwd: String,
    pub model: String,
    /// Codex: the id its own `resume` command wants.
    pub session_id: String,
    /// Codex: a helper another chat started. It is part of that chat's work, not a chat of its own.
    pub is_helper: bool,
    /// Titles the tool itself stored, best first: given by the person, by the tool, by an agent, the older summary.
    titles: [String; 4],
    /// How everything the person typed begins. These are numbers, and no word can be read from them.
    typed: HashSet<u64>,
    calls: Vec<Call>,
    /// Calls that were noted as started before we saw the call itself.
    started_early: Vec<String>,
    turn: Turn,
    turn_began_ms: u64,
    asks: Asks,
    /// What the start of a very long file said about that, for as long as nothing newer was found.
    asks_at_start: Asks,
    /// Codex can ask in passing and work on. The question is still open when the turn ends.
    open_question: bool,
    /// Codex says when a turn begins, so its other messages do not have to be guessed at.
    says_turns: bool,
    activity: AgentActivity,
    /// The newest record of the conversation itself. Tools also write notes to the file that mean nothing here.
    last_ms: u64,
    last_answer_ms: u64,
    last_start_ms: u64,
    text: String,
}

/// Tools that stop and wait for the person by themselves.
fn asks_by_itself(tool: &str) -> Option<Why> {
    match tool {
        "AskUserQuestion" | "ask_question" | "request_user_input" | "request_user_input_async" => {
            Some(Why::Question)
        }
        "ExitPlanMode" | "exit_plan_mode" => Some(Why::Plan),
        "request_permissions" => Some(Why::Approval),
        _ => None,
    }
}

fn is_edit_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Edit"
            | "Write"
            | "MultiEdit"
            | "NotebookEdit"
            | "apply_patch"
            | "write_file"
            | "edit_file"
    )
}

fn is_command_tool(tool: &str) -> bool {
    matches!(
        tool,
        "Bash"
            | "PowerShell"
            | "exec"
            | "shell"
            | "shell_command"
            | "exec_command"
            | "local_shell"
            | "run_command"
    )
}

/// Tools that may stop for permission. Helpers and reading tools are left out on purpose: they can run for a long time
/// without anybody being asked.
fn may_need_permission(tool: &str) -> bool {
    is_edit_tool(tool)
        || is_command_tool(tool)
        || matches!(tool, "WebFetch" | "Skill")
        || tool.starts_with("mcp__")
}

/// What somebody watching would say the agent is doing.
fn tool_activity(tool: &str) -> AgentActivity {
    if is_edit_tool(tool) {
        return AgentActivity::Edit;
    }
    if is_command_tool(tool) {
        return AgentActivity::Run;
    }
    if asks_by_itself(tool).is_some() {
        return AgentActivity::Talk;
    }
    match tool {
        "Read" | "Grep" | "Glob" | "LS" | "NotebookRead" | "LSP" | "ToolSearch" | "view_image"
        | "read_file" | "list_dir" | "grep_files" | "tool_search" => AgentActivity::Read,
        "BashOutput" | "TaskOutput" | "KillShell" | "Monitor" | "write_stdin" => AgentActivity::Run,
        "WebFetch" | "WebSearch" | "web_search" => AgentActivity::Web,
        "Agent" | "Task" | "Workflow" | "TodoWrite" | "EnterPlanMode" | "update_plan"
        | "spawn_agent" | "wait_agent" | "send_input" | "wait" => AgentActivity::Think,
        _ => {
            // `mcp__server__some_tool`: the words of the tool tell more than the name of the server.
            let last = tool
                .rsplit("__")
                .next()
                .unwrap_or(tool)
                .to_ascii_lowercase();
            let has = |words: &[&str]| last.split(['_', '-', '.']).any(|w| words.contains(&w));
            if has(&[
                "browser", "web", "fetch", "scrape", "crawl", "navigate", "url",
            ]) {
                AgentActivity::Web
            } else if has(&["edit", "write", "update", "create", "patch", "replace"]) {
                AgentActivity::Edit
            } else if has(&[
                "read", "get", "list", "find", "search", "query", "view", "lookup",
            ]) {
                AgentActivity::Read
            } else if has(&["run", "exec", "execute", "build", "test", "shell"]) {
                AgentActivity::Run
            } else {
                AgentActivity::Other
            }
        }
    }
}

/// `YYYY-MM-DDTHH:MM:SS[.mmm]Z` as milliseconds since 1970.
fn parse_iso8601_ms(raw: &str) -> Option<u64> {
    let b = raw.as_bytes();
    if b.len() < 19 || b[4] != b'-' || b[7] != b'-' || (b[10] != b'T' && b[10] != b' ') {
        return None;
    }
    let num = |from: usize, to: usize| raw.get(from..to)?.parse::<i64>().ok();
    let (y, m, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (hh, mm, ss) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1970..=2100).contains(&y) || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days-from-civil formula (UTC).
    let yr = if m <= 2 { y - 1 } else { y };
    let era = yr.div_euclid(400);
    let yoe = yr.rem_euclid(400);
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let secs = u64::try_from(days * 86_400 + hh * 3600 + mm * 60 + ss).ok()?;
    let mut ms = 0;
    if b.get(19) == Some(&b'.') {
        let digits = b[20..].iter().take(3).take_while(|c| c.is_ascii_digit());
        let mut unit = 100;
        for c in digits {
            ms += u64::from(c - b'0') * unit;
            unit /= 10;
        }
    }
    Some(secs * 1000 + ms)
}

fn record_time_ms(v: &JsonVal) -> u64 {
    let Some(t) = v.get("timestamp").or_else(|| v.get("ts")) else {
        return 0;
    };
    match t.as_u64() {
        Some(n) if n > 10_000_000_000 => n,
        Some(n) => n * 1000,
        None => t.as_str().and_then(parse_iso8601_ms).unwrap_or(0),
    }
}

/// Does a message end by asking the person something? Only its very end counts: a question that is answered or followed by
/// more text does not wait for anybody.
pub fn ends_with_question(text: &str) -> bool {
    let mut rest = text.trim_end();
    if rest
        .lines()
        .last()
        .is_some_and(|l| l.trim_start().starts_with("```"))
    {
        return false; // The end of a block of code.
    }
    loop {
        let before = rest.len();
        for hint in ["(y/n)", "[y/n]", "(yes/no)", "[yes/no]"] {
            let cut = rest.len().saturating_sub(hint.len());
            if rest
                .get(cut..)
                .is_some_and(|end| end.eq_ignore_ascii_case(hint))
            {
                rest = &rest[..cut];
            }
        }
        // Closing marks and emoji may follow the question mark. A back tick may not: `is_ready?` is the name of something.
        rest = rest.trim_end_matches(|c: char| {
            c.is_whitespace()
                || matches!(
                    c,
                    '*' | '_'
                        | '~'
                        | '"'
                        | '\''
                        | ')'
                        | ']'
                        | '”'
                        | '’'
                        | '»'
                        | '」'
                        | '）'
                        | '\u{200d}'
                        | '\u{fe0f}'
                )
                || ('\u{2190}'..='\u{2bff}').contains(&c)
                || ('\u{1f000}'..='\u{1faff}').contains(&c)
        });
        if rest.len() == before {
            break;
        }
    }
    let last_word = rest.rsplit(char::is_whitespace).next().unwrap_or("");
    rest.ends_with(['?', '？', '؟']) && !last_word.contains("://")
}

/// What an open turn of the assistant leaves behind when it ends with this text.
fn asks_at_the_end(text: &str) -> Option<Why> {
    if text.contains("<proposed_plan>") {
        Some(Why::Plan)
    } else if ends_with_question(text) {
        Some(Why::Question)
    } else {
        None
    }
}

/// `claude-opus-5-6` is long for a small screen. Names we do not know stay as they are.
pub fn model_label(raw: &str) -> String {
    let Some(rest) = raw.strip_prefix("claude-") else {
        return tidy_text(raw, 40);
    };
    let mut family = "";
    let mut version: Vec<&str> = Vec::new();
    for part in rest.split(['-', '[', '@']) {
        if part.bytes().all(|b| b.is_ascii_digit()) {
            // A long number is the date of the release.
            if (1..=2).contains(&part.len()) && version.len() < 2 {
                version.push(part);
            }
        } else if family.is_empty() {
            family = part;
        }
    }
    if family.is_empty() {
        return tidy_text(raw, 40);
    }
    let mut label = String::new();
    label.extend(family.chars().next().map(|c| c.to_ascii_uppercase()));
    label.extend(family.chars().skip(1));
    if !version.is_empty() {
        label.push(' ');
        label.push_str(&version.join("."));
    }
    tidy_text(&label, 40)
}

/// How a text begins, in numbers: one for its first 4 letters, one for its first 8, and so on, and one for all of it.
fn beginnings(text: &str) -> (Vec<u64>, u64) {
    let letters: String = text
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .take(80)
        .collect();
    let mut hash = DefaultHasher::new();
    let mut steps = Vec::new();
    for step in letters.as_bytes().chunks(4) {
        hash.write(step);
        if step.len() == 4 {
            steps.push(hash.finish());
        }
    }
    (steps, hash.finish())
}

/// A text as it stands between quotes in JSON. It can be cut off, even inside of an escape.
fn unescaped(raw: &str) -> String {
    (0..6)
        .filter_map(|cut| raw.get(..raw.len().checked_sub(cut)?))
        .find_map(|part| match json::parse(&format!("\"{part}\"")) {
            Ok(JsonVal::Str(text)) => Some(text),
            _ => None,
        })
        .unwrap_or_else(|| raw.to_string())
}

/// The texts of a message, which is one text or a list of blocks.
fn texts(content: Option<&JsonVal>) -> Vec<&str> {
    match content {
        Some(JsonVal::Str(text)) => vec![text],
        Some(JsonVal::Arr(blocks)) => blocks
            .iter()
            .filter_map(|b| b.get("text")?.as_str())
            .collect(),
        _ => Vec::new(),
    }
}

impl Transcript {
    pub fn new(keep_text: bool) -> Self {
        Self {
            keep_text,
            ..Self::default()
        }
    }

    /// What the start of a very long file tells, for a transcript that then goes on near its end.
    pub fn continue_from(start: &Transcript) -> Self {
        Self {
            keep_text: start.keep_text,
            first_ts_s: start.first_ts_s,
            cwd: start.cwd.clone(),
            model: start.model.clone(),
            session_id: start.session_id.clone(),
            is_helper: start.is_helper,
            titles: start.titles.clone(),
            typed: start.typed.clone(),
            asks_at_start: start.asks,
            says_turns: start.says_turns,
            ..Self::default()
        }
    }

    pub fn title(&self) -> &str {
        self.titles
            .iter()
            .map(String::as_str)
            .find(|t| !t.is_empty() && !self.repeats_a_prompt(t))
            .unwrap_or("")
    }

    /// Most titles are made up by a model or by the person. But anything can name a chat, and some programs just take the
    /// first thing that was typed. Such a title is text from a prompt, so it is never used, also when text is on here: the
    /// computer that shows it can have text off. After too much typing to remember, nobody can say, and then it is not used.
    pub fn repeats_a_prompt(&self, title: &str) -> bool {
        let (steps, whole) = beginnings(title);
        let most = steps.iter().skip(SHORT_STEPS).last();
        self.typed.len() > MAX_TYPED
            || self.typed.contains(&whole)
            || most.is_some_and(|step| self.typed.contains(step))
    }

    fn note_typed(&mut self, text: &str) {
        // `<command-args>fix the build</command-args>` is about the build.
        fn behind_a_tag(line: &str) -> &str {
            let tag = line.trim_start().strip_prefix('<');
            tag.and_then(|t| t.split_once('>'))
                .map_or(line, |(_, rest)| rest)
        }
        // A title can also join the lines of a prompt.
        for part in std::iter::once(text).chain(text.lines().map(behind_a_tag)) {
            if self.typed.len() > MAX_TYPED {
                return;
            }
            let (steps, whole) = beginnings(part);
            self.typed.extend(steps.into_iter().skip(SHORT_STEPS));
            self.typed.insert(whole);
        }
    }

    /// Text from the chat. Always empty unless the person asked for it.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Has anything been said, or is the file only notes so far?
    pub fn has_conversation(&self) -> bool {
        self.turn != Turn::None
    }

    /// Reads every finished line. Returns how many bytes they took, so a line that is still being written is read again next
    /// time. Never loads a very long line, and never stops at an empty or broken one.
    pub fn read_lines<R: BufRead>(&mut self, reader: &mut R, take_unfinished: bool) -> u64 {
        let mut taken: u64 = 0;
        let mut line: Vec<u8> = Vec::with_capacity(4096);
        loop {
            line.clear();
            let mut size: u64 = 0;
            let mut finished = false;
            loop {
                let chunk = match reader.fill_buf() {
                    Ok([]) => break,
                    Ok(b) => b,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => return taken,
                };
                let (part, used) = match chunk.iter().position(|&b| b == b'\n') {
                    Some(nl) => {
                        finished = true;
                        (&chunk[..nl], nl + 1)
                    }
                    None => (chunk, chunk.len()),
                };
                let room = (MAX_PARSE_LINE + 1).saturating_sub(line.len());
                line.extend_from_slice(&part[..part.len().min(room)]);
                reader.consume(used);
                size += used as u64;
                if finished {
                    break;
                }
            }
            if size == 0 || !(finished || take_unfinished) {
                return taken;
            }
            taken += size;
            if line.len() > MAX_PARSE_LINE {
                line.truncate(LONG_LINE_START);
                self.read_long_line(&String::from_utf8_lossy(&line));
            } else {
                let text = String::from_utf8_lossy(&line);
                let text = text.trim();
                if text.starts_with('{') {
                    self.read_line(text);
                }
            }
        }
    }

    fn read_line(&mut self, line: &str) {
        let Ok(v) = json::parse(line) else { return };
        self.lines = self.lines.saturating_add(1);
        let ts = record_time_ms(&v);
        self.note_first_time(ts);
        let kind = v.get("type").and_then(JsonVal::as_str).unwrap_or("");
        match v.get("payload") {
            Some(payload) => self.codex_record(kind, payload, ts),
            None => self.claude_record(kind, &v, ts),
        }
    }

    fn note_first_time(&mut self, ts: u64) {
        if self.first_ts_s.is_none() && ts > 0 {
            self.first_ts_s = Some(ts / 1000);
        }
    }

    /// The conversation went on.
    fn moved(&mut self, ts: u64) {
        self.last_ms = self.last_ms.max(ts);
    }

    fn begin_turn(&mut self, ts: u64) {
        // Whatever was open before was given up.
        self.calls.clear();
        self.started_early.clear();
        self.open_question = false;
        self.turn = Turn::Open { after_error: false };
        self.turn_began_ms = ts;
        self.activity = AgentActivity::Think;
        self.moved(ts);
    }

    fn go_on(&mut self, after_error: bool, ts: u64) {
        // The end was not the end after all. Much later, though, it is a new turn that nobody announced.
        if let Turn::Ended { at_ms, .. } | Turn::Stopped { at_ms } | Turn::Failed { at_ms } =
            self.turn
        {
            if ts > at_ms + 60 * SECOND {
                self.turn_began_ms = ts;
            }
        }
        self.turn = Turn::Open { after_error };
        self.moved(ts);
    }

    fn end_turn(&mut self, certain: bool, asks: Option<Why>, ts: u64) {
        if certain {
            self.calls.clear();
        }
        self.turn = Turn::Ended {
            certain,
            asks,
            at_ms: ts,
        };
        self.activity = AgentActivity::Talk;
        self.moved(ts);
    }

    fn stop(&mut self, ts: u64) {
        self.calls.clear();
        self.open_question = false;
        self.turn = Turn::Stopped { at_ms: ts };
        self.moved(ts);
    }

    fn fail(&mut self, ts: u64) {
        self.calls.clear();
        self.turn = Turn::Failed { at_ms: ts };
        self.moved(ts);
    }

    fn call(&mut self, id: Option<&str>, tool: &str, leaves_sandbox: Option<bool>, ts: u64) {
        let id = match id {
            Some(id) if !id.is_empty() => id.to_string(),
            _ => format!("no-id-{}-{}", self.lines, self.calls.len()),
        };
        let started = match self.started_early.iter().position(|x| *x == id) {
            Some(at) => {
                self.started_early.remove(at);
                true
            }
            None => false,
        };
        self.calls.retain(|c| c.id != id);
        if self.calls.len() == MAX_OPEN_CALLS {
            self.calls.remove(0);
        }
        self.calls.push(Call {
            id,
            tool: tool.to_string(),
            at_ms: ts,
            started,
            leaves_sandbox,
            message: String::new(),
        });
        self.activity = tool_activity(tool);
        self.go_on(false, ts);
    }

    fn call_started(&mut self, id: &str, ts: u64) {
        self.last_start_ms = self.last_start_ms.max(ts);
        self.moved(ts);
        if let Some(c) = self.calls.iter_mut().find(|c| c.id == id) {
            c.started = true;
        } else {
            if self.started_early.len() == MAX_OPEN_CALLS {
                self.started_early.remove(0);
            }
            self.started_early.push(id.to_string());
        }
    }

    fn answer(&mut self, id: Option<&str>, ts: u64) {
        let at = match id.filter(|s| !s.is_empty()) {
            // An id we do not know belongs to a call from before we started reading. It says nothing about the others.
            Some(id) => self.calls.iter().position(|c| c.id == id),
            None => self
                .calls
                .iter()
                .position(|c| asks_by_itself(&c.tool).is_none())
                .or(if self.calls.is_empty() { None } else { Some(0) }),
        };
        let Some(call) = at.map(|i| self.calls.remove(i)) else {
            return;
        };
        if asks_by_itself(&call.tool).is_some() {
            // From here on the agent works again.
            self.turn_began_ms = ts;
        }
        if may_need_permission(&call.tool) {
            self.last_answer_ms = self.last_answer_ms.max(ts);
        }
        if call.tool == "request_user_input_async" {
            self.open_question = true;
        }
    }

    /// Shows the first line of a text, or the last one when that is where the question is.
    fn show(&mut self, text: &str, asks: bool) {
        if !self.keep_text {
            return;
        }
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let line = if asks {
            lines.next_back()
        } else {
            lines.next()
        };
        if let Some(line) = line {
            self.text = tidy_text(line, 96);
        }
    }

    fn set_title(&mut self, rank: usize, title: Option<&str>) {
        if let Some(t) = title {
            self.titles[rank] = tidy_text(t, 80);
        }
    }

    // ---------------------------------------------------------------- Claude Code

    fn claude_record(&mut self, kind: &str, v: &JsonVal, ts: u64) {
        let text = |key: &str| v.get(key).and_then(JsonVal::as_str);
        if let Some(mode) = text("permissionMode") {
            self.asks = match mode {
                "bypassPermissions" | "dontAsk" | "auto" => Asks::Never,
                "acceptEdits" => Asks::NotForEdits,
                _ => Asks::Anything,
            };
        }
        match kind {
            "custom-title" => return self.set_title(0, text("customTitle")),
            "ai-title" => return self.set_title(1, text("aiTitle")),
            "agent-name" => return self.set_title(2, text("agentName")),
            "summary" => return self.set_title(3, text("summary")),
            "last-prompt" => return self.note_typed(text("lastPrompt").unwrap_or("")),
            "queue-operation" => return self.note_typed(text("content").unwrap_or("")),
            "attachment" => {
                let typed = v.get("attachment").and_then(|a| a.get("prompt"));
                return texts(typed).into_iter().for_each(|t| self.note_typed(t));
            }
            "call-started" => {
                if let Some(id) = text("toolUseId") {
                    self.call_started(id, ts);
                }
                return;
            }
            "error" => return self.fail(ts),
            "turn_aborted" => return self.stop(ts),
            "system" => match text("subtype") {
                // It tries again by itself, so it is not silent.
                Some("api_error") => return self.moved(ts),
                Some("turn_duration") => {
                    if let Turn::Ended { certain, .. } = &mut self.turn {
                        *certain = true;
                    }
                    return;
                }
                _ => return,
            },
            _ => {}
        }
        // Older versions keep a helper's messages in the same file. Its calls can stop for permission like any other, but
        // what it says does not begin or end the chat's own turn.
        let helper = v.get("isSidechain").and_then(JsonVal::as_bool) == Some(true);
        if let Some(cwd) = text("cwd").filter(|c| self.cwd.is_empty() && !c.is_empty() && !helper) {
            self.cwd = cwd.to_string();
        }
        let Some(msg) = v.get("message") else { return };
        let role = msg.get("role").and_then(JsonVal::as_str).unwrap_or(kind);
        match role {
            "assistant" => self.claude_assistant(v, msg, helper, ts),
            "user" => self.claude_user(v, msg, helper, ts),
            _ => {}
        }
    }

    fn claude_assistant(&mut self, v: &JsonVal, msg: &JsonVal, helper: bool, ts: u64) {
        if v.get("isApiErrorMessage").and_then(JsonVal::as_bool) == Some(true) {
            if !helper {
                self.fail(ts);
            }
            return;
        }
        if let Some(m) = msg.get("model").and_then(JsonVal::as_str) {
            if !helper && !m.is_empty() && !m.starts_with('<') {
                self.model = m.to_string();
            }
        }
        // A new message of the chat can only come when every call of the message before it was answered. If one is still
        // open here, its answer was lost.
        let message = msg
            .get("id")
            .and_then(JsonVal::as_str)
            .filter(|_| !helper)
            .unwrap_or("");
        if !message.is_empty() {
            self.calls
                .retain(|c| c.message.is_empty() || c.message == message);
        }
        let mut called = false;
        let mut said: Option<String> = None;
        let mut thought = false;
        for block in blocks(msg) {
            let part = |key: &str| block.get(key).and_then(JsonVal::as_str);
            match part("type") {
                Some("tool_use") => {
                    called = true;
                    self.call(part("id"), part("name").unwrap_or("tool"), None, ts);
                    if let Some(c) = self.calls.last_mut() {
                        c.message = message.to_string();
                    }
                    let questions = block
                        .get("input")
                        .and_then(|i| i.get("questions"))
                        .and_then(JsonVal::as_arr);
                    let first = questions.and_then(|q| q.first()?.get("question")?.as_str());
                    self.show(first.unwrap_or(""), false);
                }
                Some("text") => {
                    said = part("text")
                        .filter(|t| !t.trim().is_empty())
                        .map(str::to_string)
                        .or(said)
                }
                Some("thinking" | "redacted_thinking") => thought = true,
                _ => {}
            }
        }
        if let Some(plain) = msg
            .get("content")
            .and_then(JsonVal::as_str)
            .filter(|t| !t.trim().is_empty())
        {
            said = Some(plain.to_string());
        }
        if called || helper {
            return self.moved(ts);
        }
        let ended = match msg.get("stop_reason").and_then(JsonVal::as_str) {
            Some("end_turn" | "stop_sequence" | "refusal") => Some(true),
            Some("tool_use" | "pause_turn") => None,
            // Older versions do not say. A reply with nothing left to wait for is probably the last one.
            _ => (said.is_some() && self.calls.is_empty()).then_some(false),
        };
        let asks = said.as_deref().and_then(asks_at_the_end);
        if let Some(text) = &said {
            self.show(text, ended.is_some() && asks.is_some());
        }
        match ended {
            Some(certain) => self.end_turn(certain, asks, ts),
            None if said.is_some() || thought => {
                self.activity = if said.is_some() {
                    AgentActivity::Talk
                } else {
                    AgentActivity::Think
                };
                self.go_on(false, ts);
            }
            None => {}
        }
    }

    fn claude_user(&mut self, v: &JsonVal, msg: &JsonVal, helper: bool, ts: u64) {
        let flag = |key: &str| v.get(key).and_then(JsonVal::as_bool) == Some(true);
        let mut answered = false;
        let mut failed = false;
        let mut picture = false;
        let mut said: Option<&str> = msg.get("content").and_then(JsonVal::as_str);
        for block in blocks(msg) {
            match block.get("type").and_then(JsonVal::as_str) {
                Some("tool_result") => {
                    answered = true;
                    failed = block.get("is_error").and_then(JsonVal::as_bool) == Some(true);
                    self.answer(block.get("tool_use_id").and_then(JsonVal::as_str), ts);
                }
                Some("text") => said = said.or_else(|| block.get("text").and_then(JsonVal::as_str)),
                Some("image" | "document") => picture = true,
                _ => {}
            }
        }
        if answered {
            return if helper {
                self.moved(ts)
            } else {
                self.go_on(failed, ts)
            };
        }
        if !helper && !flag("isMeta") {
            let typed = texts(msg.get("content"));
            typed.into_iter().for_each(|t| self.note_typed(t));
        }
        // Notes the tool writes for the model are not something the person said.
        let text = said.unwrap_or("").trim();
        if (text.is_empty() && !picture) || helper || flag("isMeta") || flag("isCompactSummary") {
            return;
        }
        if text.starts_with("[Request interrupted by user") {
            return self.stop(ts);
        }
        // Commands that never reach the model, and what they print.
        let local = [
            "<command-name>",
            "<local-command-",
            "<bash-input>",
            "<bash-stdout>",
            "<bash-stderr>",
        ];
        if local.iter().any(|mark| text.starts_with(mark)) {
            return;
        }
        self.show(text, false);
        self.begin_turn(ts);
    }

    // ---------------------------------------------------------------- Codex

    fn codex_record(&mut self, kind: &str, p: &JsonVal, ts: u64) {
        let text = |key: &str| p.get(key).and_then(JsonVal::as_str);
        match kind {
            // Only the first one is about this chat. Later ones are copied from the chat it was split off from.
            "session_meta" if self.session_id.is_empty() => {
                self.session_id = text("id").unwrap_or("").to_string();
                self.cwd = text("cwd").unwrap_or("").to_string();
                self.is_helper = text("thread_source") == Some("subagent")
                    || p.get("source").is_some_and(|s| s.get("subagent").is_some());
                return;
            }
            "turn_context" => {
                if let Some(m) = text("model").filter(|m| !m.is_empty()) {
                    self.model = m.to_string();
                }
                if self.cwd.is_empty() {
                    self.cwd = text("cwd").unwrap_or("").to_string();
                }
                return self.codex_policy(p);
            }
            "session_meta" | "compacted" => return,
            _ => {}
        }
        let id = text("call_id").or_else(|| text("id"));
        match text("type").unwrap_or("") {
            "task_started" | "turn_started" => {
                self.says_turns = true;
                self.begin_turn(ts);
            }
            "task_complete" | "turn_complete" => self.codex_turn_done(p, ts),
            "turn_aborted" => self.stop(ts),
            "error" => self.fail(ts),
            "user_message" => {
                self.note_typed(text("message").unwrap_or(""));
                self.show(text("message").unwrap_or(""), false);
                self.begin_turn(ts);
            }
            "thread_settings_applied" => {
                if let Some(settings) = p.get("thread_settings") {
                    self.codex_policy(settings);
                }
            }
            "thread_name_updated" => self.set_title(0, text("thread_name")),
            "exec_approval_request" | "apply_patch_approval_request" => {
                self.call(id, "request_permissions", None, ts)
            }
            "elicitation_request" => self.call(id, "request_user_input", None, ts),
            "message" => self.codex_message(p, ts),
            "reasoning" | "agent_reasoning" => {
                if matches!(self.turn, Turn::Open { .. }) && self.calls.is_empty() {
                    self.activity = AgentActivity::Think;
                    self.moved(ts);
                }
            }
            "web_search_call" => {
                self.activity = AgentActivity::Web;
                self.go_on(false, ts);
            }
            "function_call" | "custom_tool_call" | "local_shell_call" => {
                // Look, but do not keep: this is the text of the command.
                let leaves = text("arguments").or_else(|| text("input")).map(|a| {
                    a.contains("require_escalated") || a.contains("with_escalated_permissions")
                });
                self.call(id, text("name").unwrap_or("local_shell"), leaves, ts);
            }
            "agent_message" => {
                let said = text("message").unwrap_or("");
                self.show(said, asks_at_the_end(said).is_some());
            }
            other if other.ends_with("_output") => {
                self.answer(id, ts);
                self.go_on(
                    p.get("is_error").and_then(JsonVal::as_bool) == Some(true),
                    ts,
                );
            }
            _ => {}
        }
    }

    fn codex_turn_done(&mut self, p: &JsonVal, ts: u64) {
        let failed_before = matches!(self.turn, Turn::Failed { .. });
        if p.get("error").is_some_and(|e| *e != JsonVal::Null) || failed_before {
            return self.fail(ts);
        }
        // The message itself came just before. If it was not seen, this record has a copy.
        let asks = match self.turn {
            Turn::Ended { asks, .. } => asks,
            _ => p
                .get("last_agent_message")
                .and_then(JsonVal::as_str)
                .and_then(asks_at_the_end),
        };
        self.end_turn(true, asks, ts);
    }

    fn codex_message(&mut self, p: &JsonVal, ts: u64) {
        let role = p.get("role").and_then(JsonVal::as_str);
        if role == Some("user") {
            let typed = texts(p.get("content"));
            typed.into_iter().for_each(|t| self.note_typed(t));
        }
        match role {
            Some("assistant") => {
                let mut said = None;
                for block in p
                    .get("content")
                    .and_then(JsonVal::as_arr)
                    .unwrap_or_default()
                {
                    said = block.get("text").and_then(JsonVal::as_str).or(said);
                }
                let remark = p.get("phase").and_then(JsonVal::as_str) == Some("commentary");
                let asks = said.and_then(asks_at_the_end);
                self.show(said.unwrap_or(""), !remark && asks.is_some());
                if remark || !self.calls.is_empty() {
                    self.activity = AgentActivity::Talk;
                    self.go_on(false, ts);
                } else {
                    self.end_turn(false, asks, ts);
                }
            }
            // Codex also puts its own notes in here as if the person had said them.
            Some("user") if !self.says_turns => self.begin_turn(ts),
            _ => {}
        }
    }

    fn codex_policy(&mut self, p: &JsonVal) {
        let word = |v: Option<&JsonVal>| {
            v.and_then(|v| {
                v.as_str()
                    .or_else(|| v.get("type").or_else(|| v.get("mode"))?.as_str())
            })
            .map(str::to_string)
        };
        let Some(policy) = p.get("approval_policy") else {
            return;
        };
        let no_sandbox = word(p.get("sandbox_policy")).as_deref() == Some("danger-full-access");
        // Somebody else than the person answers: another model reviews what is asked.
        let reviewed = p
            .get("approvals_reviewer")
            .and_then(JsonVal::as_str)
            .is_some_and(|r| r != "user");
        let off = |key: &str| {
            policy
                .get("granular")
                .and_then(|g| g.get(key))
                .and_then(JsonVal::as_bool)
                == Some(false)
        };
        self.asks = match policy.as_str() {
            _ if reviewed => Asks::Never,
            Some("never") => Asks::Never,
            Some("on-request" | "on-failure") if no_sandbox => Asks::Never,
            Some("on-request") => Asks::OutsideSandbox,
            Some("on-failure" | "untrusted" | "unless-trusted") => Asks::Anything,
            None if off("sandbox_approval") && off("rules") => Asks::Never,
            None if policy.get("granular").is_some() => Asks::OutsideSandbox,
            _ => Asks::Unknown,
        };
    }

    // ---------------------------------------------------------------- lines too long to load

    /// Ids, names and types come before the long part, so the start is enough to keep the calls straight.
    fn read_long_line(&mut self, start: &str) {
        self.lines = self.lines.saturating_add(1);
        let mut field: [&str; 10] = [""; 10];
        const TOP: usize = 0;
        const TIME: usize = 1;
        const ROLE: usize = 2;
        const INNER: usize = 3;
        const CALL_ID: usize = 4;
        const NAME: usize = 5;
        const BLOCK: usize = 6;
        const BLOCK_ID: usize = 7;
        const BLOCK_NAME: usize = 8;
        const RESULT_ID: usize = 9;
        let mut pairs = text_pairs(start);
        for pair in &mut pairs {
            if matches!(pair.key, "text" | "content" | "message") {
                self.note_typed(&unescaped(pair.value));
            }
            let slot = match (pair.depth, pair.key) {
                (1, "type") => TOP,
                (1, "timestamp") => TIME,
                (2, "role") => ROLE,
                (2, "type") => INNER,
                (2, "call_id") => CALL_ID,
                (2, "name") => NAME,
                (4, "type") => BLOCK,
                (4, "id") => BLOCK_ID,
                (4, "name") => BLOCK_NAME,
                (4, "tool_use_id") => RESULT_ID,
                _ => continue,
            };
            if field[slot].is_empty() {
                field[slot] = pair.value;
            }
        }
        // The text that made the line so long is cut off. It can be the prompt.
        if let Some(text) = pairs.rest().strip_prefix('"') {
            self.note_typed(&unescaped(text));
        }
        let ts = parse_iso8601_ms(field[TIME]).unwrap_or(0);
        self.note_first_time(ts);
        let id = |slot: usize| Some(field[slot]).filter(|s| !s.is_empty());
        match (field[TOP], field[INNER]) {
            ("response_item", inner) if inner.ends_with("_output") => {
                self.answer(id(CALL_ID), ts);
                self.go_on(false, ts);
            }
            ("response_item", "function_call" | "custom_tool_call") => {
                self.call(id(CALL_ID), id(NAME).unwrap_or("tool"), None, ts)
            }
            ("response_item", "message") if field[ROLE] == "assistant" => self.go_on(false, ts),
            ("event_msg", "user_message") => self.begin_turn(ts),
            ("event_msg", "task_complete") => self.end_turn(true, None, ts),
            ("assistant", _) if field[BLOCK] == "tool_use" => {
                self.call(id(BLOCK_ID), id(BLOCK_NAME).unwrap_or("tool"), None, ts)
            }
            ("assistant", _) if self.calls.is_empty() => self.end_turn(false, None, ts),
            ("user", _) if field[RESULT_ID].is_empty() && field[BLOCK] != "tool_result" => {
                self.begin_turn(ts)
            }
            ("user", _) => {
                self.answer(id(RESULT_ID), ts);
                self.go_on(false, ts);
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- what it all means

    /// Would it matter now whether this chat asks for permission, and did we not see it? Then it is worth looking further back.
    pub fn wants_permission_setting(&self) -> bool {
        self.asks == Asks::Unknown
            && self
                .calls
                .iter()
                .any(|c| !c.started && may_need_permission(&c.tool))
    }

    /// Takes over the permission setting from an earlier line of the same file. True when the line has one.
    pub fn take_permission_setting(&mut self, line: &str) -> bool {
        let mut other = Transcript::default();
        other.read_line(line);
        self.asks = other.asks;
        self.asks != Asks::Unknown
    }

    fn may_wait_for_permission(&self, c: &Call) -> bool {
        let asks = match self.asks {
            Asks::Unknown => self.asks_at_start,
            known => known,
        };
        !c.started
            && may_need_permission(&c.tool)
            && match asks {
                Asks::Never => false,
                Asks::NotForEdits => !is_edit_tool(&c.tool),
                Asks::OutsideSandbox => {
                    !is_command_tool(&c.tool) || c.leaves_sandbox != Some(false)
                }
                Asks::Unknown | Asks::Anything => true,
            }
    }

    /// The newest thing that was said or done. 0 when the file has no times.
    pub fn last_moved_ms(&self) -> u64 {
        self.last_ms
    }

    /// Did the person stop the chat after this moment?
    pub fn stopped_since(&self, ms: u64) -> bool {
        matches!(self.turn, Turn::Stopped { at_ms } if at_ms >= ms)
    }

    /// Does a signal still say something, or did the chat move on after it?
    pub fn still_holds(&self, s: &Signal, changed_ms: u64, now_ms: u64) -> bool {
        if s.is_void(now_ms) {
            return false;
        }
        if self.last_ms == 0 {
            // No times in this file. Its own time is only good to about a second or two.
            return s.at_ms + 2 * SECOND >= changed_ms;
        }
        if s.at_ms >= self.last_ms {
            return true;
        }
        // Calls that run side by side: another one finished, but the one that was asked about is still waiting.
        s.state == AgentState::Needs
            && s.why == Some(Why::Approval)
            && self.last_answer_ms <= s.at_ms
            && self.last_start_ms <= s.at_ms
            && self
                .calls
                .iter()
                .any(|c| c.at_ms <= s.at_ms && self.may_wait_for_permission(c))
    }

    /// `changed_ms` is when the file last changed. `signal` is what Claude Code's own hooks said last, if they are installed.
    pub fn judge(
        &self,
        changed_ms: u64,
        now_ms: u64,
        limits: &Limits,
        signal: Option<&Signal>,
    ) -> Verdict {
        let or_changed = |ts: u64| if ts > 0 { ts } else { changed_ms };
        let since = |ts: u64| now_ms.saturating_sub(or_changed(ts));
        let quiet = since(self.last_ms);
        let ask_limit = match limits.needs_ttl_s {
            0 => u64::MAX,
            s => s.saturating_mul(SECOND),
        };
        let done_limit = limits.done_ttl_s.saturating_mul(SECOND);
        // A tool that says when a turn ends has not ended this one. It may think for longer than others.
        let silent_limit = if self.says_turns {
            OPEN_CALL_LIMIT
        } else {
            SILENT_TURN_LIMIT
        };

        let working = |activity: AgentActivity| Verdict {
            state: AgentState::Working,
            why: None,
            activity,
            began_ms: self.turn_began_ms,
        };
        let needs = |why: Why, activity: AgentActivity, at_ms: u64| Verdict {
            state: AgentState::Needs,
            why: Some(why),
            activity,
            began_ms: at_ms,
        };
        let idle = |at_ms: u64| Verdict {
            state: AgentState::Idle,
            why: None,
            activity: AgentActivity::Other,
            began_ms: at_ms,
        };
        let done = |at_ms: u64| {
            if now_ms.saturating_sub(at_ms) > done_limit {
                return idle(at_ms.saturating_add(done_limit));
            }
            Verdict {
                state: AgentState::Done,
                why: None,
                activity: AgentActivity::Talk,
                began_ms: at_ms,
            }
        };

        // 1. What Claude Code told us itself.
        let mut said_done = false;
        if let Some(s) = signal.filter(|s| self.still_holds(s, changed_ms, now_ms)) {
            let age = now_ms.saturating_sub(s.at_ms);
            let busy_limit = if s.background {
                BACKGROUND_LIMIT
            } else {
                TRANSCRIPT_LAG
            };
            let asked = matches!(self.turn, Turn::Ended { asks: Some(_), .. });
            match s.state {
                AgentState::Needs if age <= ask_limit => {
                    let why = s.why.unwrap_or(Why::Other);
                    let activity = match why {
                        Why::Approval => self.activity,
                        _ => AgentActivity::Talk,
                    };
                    return needs(why, activity, s.at_ms);
                }
                AgentState::Idle => return idle(s.at_ms),
                // A helper goes on in the background, but the chat itself has a question.
                AgentState::Working if s.background && asked => said_done = true,
                AgentState::Working if age <= busy_limit => {
                    let open = matches!(self.turn, Turn::Open { .. }) && self.turn_began_ms > 0;
                    return Verdict {
                        began_ms: if open { self.turn_began_ms } else { s.at_ms },
                        ..working(AgentActivity::Think)
                    };
                }
                AgentState::Done if s.closed => return done(s.at_ms),
                AgentState::Done => said_done = true,
                _ => {}
            }
        }

        // 2. A tool that asks by itself.
        if let Some(c) = self
            .calls
            .iter()
            .find(|c| asks_by_itself(&c.tool).is_some())
        {
            if now_ms.saturating_sub(changed_ms) <= ask_limit {
                let why = asks_by_itself(&c.tool).unwrap_or(Why::Other);
                return needs(why, AgentActivity::Talk, or_changed(c.at_ms));
            }
            return idle(changed_ms.saturating_add(ask_limit));
        }

        // 3. A call that may be waiting for permission. This is a guess, so it needs silence, and it is not made at all when
        // the hooks work (they would have said so) or when another call of the same message is still running.
        if !self.calls.is_empty() && !said_done {
            let hooks_work = signal.is_some_and(|s| s.at_ms + 5 * SECOND >= self.turn_began_ms);
            let one_runs = self.calls.iter().any(|c| c.started);
            let waiting = self.calls.iter().find(|c| self.may_wait_for_permission(c));
            if let Some(c) =
                waiting.filter(|_| !hooks_work && !one_runs && quiet >= GUESS_APPROVAL_AFTER)
            {
                if quiet <= ask_limit {
                    return needs(Why::Approval, tool_activity(&c.tool), or_changed(c.at_ms));
                }
                return idle(or_changed(self.last_ms).saturating_add(ask_limit));
            }
            if quiet <= OPEN_CALL_LIMIT {
                return working(self.activity);
            }
            return idle(or_changed(self.last_ms).saturating_add(OPEN_CALL_LIMIT));
        }

        // 4. No call is open, so it is about the turn.
        match self.turn {
            Turn::Ended {
                certain,
                asks,
                at_ms,
            } => {
                let settle = match (said_done, certain) {
                    (true, _) => 0,
                    (_, true) => SETTLE_CERTAIN,
                    (_, false) => SETTLE_GUESS,
                };
                if since(at_ms) < settle {
                    return working(AgentActivity::Talk);
                }
                let asks = asks.or(self.open_question.then_some(Why::Question));
                match asks {
                    Some(why) if since(at_ms) <= ask_limit => {
                        needs(why, AgentActivity::Talk, or_changed(at_ms))
                    }
                    Some(_) => idle(or_changed(at_ms).saturating_add(ask_limit)),
                    None => done(or_changed(at_ms)),
                }
            }
            Turn::Stopped { at_ms } => done(or_changed(at_ms)),
            Turn::Failed { at_ms } if since(at_ms) <= FAILED_SHOWN => Verdict {
                state: AgentState::Failed,
                why: None,
                activity: self.activity,
                began_ms: or_changed(at_ms),
            },
            Turn::Failed { at_ms } => idle(or_changed(at_ms).saturating_add(FAILED_SHOWN)),
            _ if said_done => done(signal.map(|s| s.at_ms).unwrap_or(changed_ms)),
            Turn::Open { .. } if quiet <= silent_limit => working(if quiet <= ACTIVITY_HOLDS {
                self.activity
            } else {
                AgentActivity::Think
            }),
            Turn::Open { after_error: true } if quiet <= FAILED_SHOWN => Verdict {
                state: AgentState::Failed,
                why: None,
                activity: self.activity,
                began_ms: or_changed(self.last_ms),
            },
            Turn::Open { .. } => idle(or_changed(self.last_ms).saturating_add(silent_limit)),
            // Opened, but nothing was said yet.
            Turn::None => idle(changed_ms),
        }
    }
}

fn blocks(msg: &JsonVal) -> &[JsonVal] {
    msg.get("content")
        .and_then(JsonVal::as_arr)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AgentState::{Done, Failed, Idle, Needs, Working};

    /// 2026-12-20 10:00:00 UTC.
    const T0: u64 = 1_797_760_800_000;
    const LIMITS: Limits = Limits {
        needs_ttl_s: 14_400,
        done_ttl_s: 1800,
    };

    fn at(s: u64) -> u64 {
        T0 + s * SECOND
    }

    fn iso(s: u64) -> String {
        format!(
            "2026-12-20T{:02}:{:02}:{:02}.000Z",
            10 + s / 3600,
            s / 60 % 60,
            s % 60
        )
    }

    fn quoted(text: &str) -> String {
        JsonVal::s(text).to_json()
    }

    // Lines as Claude Code writes them, `s` seconds after the start.

    fn prompt_in(s: u64, mode: &str, text: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{}","cwd":"/x/app","permissionMode":"{mode}","message":{{"role":"user","content":{}}}}}"#,
            iso(s),
            quoted(text)
        )
    }

    fn prompt(s: u64) -> String {
        prompt_in(s, "default", "do it")
    }

    fn says(s: u64, stop: &str, text: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"m-{s}","model":"claude-opus-5-6","stop_reason":{stop},"content":[{{"type":"text","text":{}}}]}}}}"#,
            iso(s),
            quoted(text)
        )
    }

    fn ends(s: u64, text: &str) -> String {
        says(s, r#""end_turn""#, text)
    }

    fn calls_in(s: u64, message: &str, id: &str, tool: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"{message}","model":"claude-opus-5-6","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{"command":"ls"}}}}]}}}}"#,
            iso(s)
        )
    }

    fn calls(s: u64, id: &str, tool: &str) -> String {
        calls_in(s, &format!("m-{s}"), id, tool)
    }

    fn starts(s: u64, id: &str) -> String {
        format!(
            r#"{{"type":"call-started","timestamp":"{}","toolUseId":"{id}","name":"x","input":{{}}}}"#,
            iso(s)
        )
    }

    fn answers(s: u64, id: &str, is_error: bool) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","is_error":{is_error},"content":"ok"}}]}}}}"#,
            iso(s)
        )
    }

    /// One line of a Codex transcript.
    fn codex(s: u64, kind: &str, payload: &str) -> String {
        format!(
            r#"{{"timestamp":"{}","type":"{kind}","payload":{payload}}}"#,
            iso(s)
        )
    }

    fn read<S: AsRef<str>>(lines: &[S]) -> Transcript {
        read_with(false, lines)
    }

    fn read_with<S: AsRef<str>>(keep_text: bool, lines: &[S]) -> Transcript {
        let mut t = Transcript::new(keep_text);
        let text: String = lines.iter().map(|l| format!("{}\n", l.as_ref())).collect();
        assert_eq!(t.read_lines(&mut text.as_bytes(), false), text.len() as u64);
        t
    }

    fn look_with(t: &Transcript, s: u64, signal: Option<&Signal>) -> Verdict {
        t.judge(t.last_moved_ms().max(T0), at(s), &LIMITS, signal)
    }

    /// State and reason `s` seconds after the start.
    fn look(t: &Transcript, s: u64) -> (AgentState, Option<Why>) {
        let v = look_with(t, s, None);
        (v.state, v.why)
    }

    const QUESTION: (AgentState, Option<Why>) = (Needs, Some(Why::Question));
    const APPROVAL: (AgentState, Option<Why>) = (Needs, Some(Why::Approval));
    const PLAN: (AgentState, Option<Why>) = (Needs, Some(Why::Plan));
    const BUSY: (AgentState, Option<Why>) = (Working, None);
    const READY: (AgentState, Option<Why>) = (Done, None);
    const QUIET: (AgentState, Option<Why>) = (Idle, None);

    #[test]
    fn a_turn_from_the_prompt_to_the_end() {
        let mut lines = vec![prompt(0)];
        let v = look_with(&read(&lines), 5, None);
        assert_eq!(
            (v.state, v.activity, v.began_ms),
            (Working, AgentActivity::Think, at(0))
        );
        lines.push(calls(10, "t1", "Edit"));
        let v = look_with(&read(&lines), 12, None);
        assert_eq!(
            (v.state, v.activity, v.began_ms),
            (Working, AgentActivity::Edit, at(0))
        );
        lines.push(answers(20, "t1", false));
        assert_eq!(look(&read(&lines), 21), BUSY);
        lines.push(ends(30, "All set."));
        let t = read(&lines);
        assert_eq!(look(&t, 33), BUSY, "it may still go on");
        let v = look_with(&t, 36, None);
        assert_eq!((v.state, v.began_ms), (Done, at(30)));
        assert_eq!(look(&t, 30 + 1800), READY);
        let v = look_with(&t, 30 + 1801, None);
        assert_eq!(
            (v.state, v.began_ms),
            (Idle, at(30 + 1800)),
            "finished chats go quiet"
        );
        lines.push(prompt(3000));
        let v = look_with(&read(&lines), 3010, None);
        assert_eq!((v.state, v.began_ms), (Working, at(3000)));
    }

    #[test]
    fn a_reply_that_ends_with_a_question_waits_for_an_answer() {
        let mut lines = vec![
            prompt(0),
            ends(10, "There are two ways.\n\nShall I take the first one?"),
        ];
        let v = look_with(&read(&lines), 16, None);
        assert_eq!(
            (v.state, v.why, v.began_ms),
            (Needs, Some(Why::Question), at(10))
        );
        assert_eq!(look(&read(&lines), 10 + 14_400), QUESTION);
        assert_eq!(
            look(&read(&lines), 10 + 14_401),
            QUIET,
            "nobody waits for days"
        );
        lines.push(prompt(100));
        assert_eq!(look(&read(&lines), 110), BUSY);
        // A question in the middle was only rhetorical.
        let t = read(&[
            prompt(0),
            ends(10, "Why did it fail? The cache was cold. Fixed."),
        ]);
        assert_eq!(look(&t, 20), READY);
    }

    #[test]
    fn only_the_very_end_of_a_message_can_ask() {
        for yes in [
            "Shall I go on?",
            "Shall I go on? ",
            "**Which one do you want?**",
            "(Or should I stop?)",
            "Go on? (y/n)",
            "Ready? 🚀",
            "続けますか？",
            "First line.\n- a\n- b\n\nWhich one?",
            "Really?!?",
        ] {
            assert!(ends_with_question(yes), "{yes}");
        }
        for no in [
            "",
            "?!",
            "Done.",
            "Is it done? Yes.",
            "See https://example.com/?",
            "I renamed it to `is_ready?`",
            "```\nwhat?\n```",
            "Let me know if you have any questions.",
        ] {
            assert!(!ends_with_question(no), "{no}");
        }
    }

    #[test]
    fn tools_that_ask_wait_at_once_and_work_again_after_the_answer() {
        for (tool, expected) in [("AskUserQuestion", QUESTION), ("ExitPlanMode", PLAN)] {
            let mut lines = vec![
                prompt_in(0, "bypassPermissions", "x"),
                calls(10, "a1", tool),
            ];
            let v = look_with(&read(&lines), 11, None);
            assert_eq!(((v.state, v.why), v.began_ms), (expected, at(10)), "{tool}");
            assert_eq!(look(&read(&lines), 4000), expected);
            // A call beside it that is answered does not answer the question.
            lines.push(calls_in(10, "m-10", "r1", "Read"));
            lines.push(answers(12, "r1", false));
            assert_eq!(look(&read(&lines), 13), expected);
            lines.push(answers(600, "a1", false));
            let v = look_with(&read(&lines), 610, None);
            assert_eq!((v.state, v.began_ms), (Working, at(600)));
        }
    }

    #[test]
    fn a_silent_call_waits_for_permission_only_if_the_chat_ever_asks() {
        let after = |mode: &str, tool: &str, s: u64| {
            look(
                &read(&[prompt_in(0, mode, "x"), calls(10, "t1", tool)]),
                10 + s,
            )
        };
        assert_eq!(after("default", "Bash", 60), BUSY);
        assert_eq!(after("default", "Bash", 90), APPROVAL);
        assert_eq!(after("default", "Bash", 14_401), QUIET);
        for mode in ["default", "plan", "manual", "something-new"] {
            assert_eq!(after(mode, "Edit", 100), APPROVAL, "{mode}");
        }
        for mode in ["bypassPermissions", "dontAsk", "auto"] {
            for tool in ["Bash", "Edit", "Write", "WebFetch", "mcp__db__query"] {
                assert_eq!(after(mode, tool, 1000), BUSY, "{mode} {tool}");
            }
            assert_eq!(
                after(mode, "Bash", 1801),
                QUIET,
                "after half an hour nobody believes in it"
            );
        }
        assert_eq!(after("acceptEdits", "Edit", 1000), BUSY);
        assert_eq!(after("acceptEdits", "Bash", 1000), APPROVAL);
        // These can run for long without anybody being asked.
        for tool in [
            "Read",
            "Grep",
            "Agent",
            "Task",
            "Workflow",
            "TaskOutput",
            "WebSearch",
        ] {
            assert_eq!(after("default", tool, 1000), BUSY, "{tool}");
        }
        let began = look_with(&read(&[prompt(0), calls(10, "t1", "Bash")]), 200, None).began_ms;
        assert_eq!(began, at(10), "it has waited since it asked");
        // The mode can change with every prompt.
        let t = read(&[
            prompt_in(0, "bypassPermissions", "x"),
            ends(5, "ok"),
            prompt(20),
            calls(30, "t1", "Bash"),
        ]);
        assert_eq!(look(&t, 200), APPROVAL);
    }

    #[test]
    fn a_call_that_has_started_had_its_permission() {
        for lines in [
            vec![prompt(0), calls(10, "t1", "Bash"), starts(40, "t1")],
            // The note about the start can come first.
            vec![prompt(0), starts(9, "t1"), calls(10, "t1", "Bash")],
            // Two calls of one message: the second one waits for the first, not for the person.
            vec![
                prompt(0),
                calls_in(10, "m", "t1", "Bash"),
                calls_in(10, "m", "t2", "Edit"),
                starts(11, "t1"),
            ],
        ] {
            assert_eq!(look(&read(&lines), 1000), BUSY, "{lines:?}");
        }
        let t = read(&[
            prompt(0),
            starts(9, "t1"),
            calls(10, "t1", "Bash"),
            answers(20, "t1", false),
            calls(30, "t2", "Bash"),
        ]);
        assert_eq!(look(&t, 200), APPROVAL);
    }

    #[test]
    fn stopping_failing_and_recovering() {
        let stop = |s: u64| {
            format!(
                r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":[{{"type":"text","text":"[Request interrupted by user for tool use]"}}]}}}}"#,
                iso(s)
            )
        };
        let api_error = format!(
            r#"{{"type":"assistant","timestamp":"{}","isApiErrorMessage":true,"message":{{"role":"assistant","model":"<synthetic>","stop_reason":"stop_sequence","content":[{{"type":"text","text":"API Error: is it down?"}}]}}}}"#,
            iso(30)
        );
        let t = read(&[
            prompt(0),
            calls(10, "t1", "Bash"),
            answers(12, "t1", true),
            stop(12),
        ]);
        assert_eq!(look(&t, 13), READY);
        let t = read(&[prompt(0), calls(10, "a1", "AskUserQuestion"), stop(20)]);
        assert_eq!(
            look(&t, 21),
            READY,
            "a question that was sent away is not open"
        );

        let mut lines = vec![prompt(0), api_error];
        let t = read(&lines);
        assert_eq!(t.model, "");
        let v = look_with(&t, 31, None);
        assert_eq!((v.state, v.began_ms), (Failed, at(30)));
        assert_eq!(look(&t, 30 + 1801), QUIET);
        lines.push(prompt(60));
        assert_eq!(look(&read(&lines), 61), BUSY);

        // A tool that failed is part of the work, unless nothing at all comes after it.
        let mut lines = vec![prompt(0), calls(10, "t1", "Bash"), answers(20, "t1", true)];
        assert_eq!(look(&read(&lines), 60), BUSY);
        assert_eq!(look(&read(&lines), 20 + 700), (Failed, None));
        lines.push(ends(40, "Fixed."));
        assert_eq!(look(&read(&lines), 60), READY);
    }

    #[test]
    fn notes_for_the_model_are_not_prompts() {
        let note = |more: &str, text: &str| {
            format!(
                r#"{{"type":"user","timestamp":"{}"{more},"message":{{"role":"user","content":{}}}}}"#,
                iso(50),
                quoted(text)
            )
        };
        let notes = [
            note(r#","isMeta":true"#, "a hook says hi"),
            note(r#","isCompactSummary":true"#, "what happened so far"),
            note(r#","isSidechain":true"#, "a helper gets its task"),
            note("", "<command-name>/clear</command-name>"),
            note("", "<local-command-stdout>ok</local-command-stdout>"),
            note("", "<bash-input>ls</bash-input>"),
            note("", "  "),
        ];
        for line in &notes {
            let t = read(&[prompt(0), ends(10, "Done."), line.clone()]);
            assert_eq!(look(&t, 70), READY, "{line}");
            let t = read(&[prompt(0), calls(10, "a1", "AskUserQuestion"), line.clone()]);
            assert_eq!(look(&t, 70), QUESTION, "{line}");
        }
        // These do start a turn.
        for text in [
            "<command-message>review</command-message>",
            "<task-notification>x</task-notification>",
            "plain",
        ] {
            let t = read(&[prompt(0), ends(10, "Done."), note("", text)]);
            assert_eq!(look(&t, 70), BUSY, "{text}");
        }
    }

    #[test]
    fn older_versions_do_not_say_when_a_turn_ends() {
        let t = read(&[prompt(0), says(10, "null", "Here it is.")]);
        assert_eq!(look(&t, 40), BUSY);
        assert_eq!(look(&t, 56), READY);
        // More comes after a while: it was not the end.
        let t = read(&[
            prompt(0),
            says(10, "null", "Let me look."),
            calls(20, "t1", "Read"),
            answers(21, "t1", false),
        ]);
        assert_eq!(look(&t, 60), BUSY);
        let v = look_with(&t, 60, None);
        assert_eq!(v.began_ms, at(0), "still the same turn");
        // No times at all.
        let t = read(&[
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","input":{}}]}}"#,
        ]);
        assert_eq!(look(&t, 60), BUSY);
        assert_eq!(look(&t, 120), APPROVAL);
    }

    // ---------------------------------------------------------------- Codex

    fn codex_turn(policy: &str) -> Vec<String> {
        vec![
            codex(
                0,
                "session_meta",
                r#"{"id":"c-1","cwd":"/x/app","source":"cli"}"#,
            ),
            codex(1, "event_msg", r#"{"type":"task_started"}"#),
            codex(
                2,
                "turn_context",
                &format!(r#"{{"cwd":"/x/app","model":"gpt-6-codex",{policy}}}"#),
            ),
            codex(
                3,
                "event_msg",
                r#"{"type":"user_message","message":"do it"}"#,
            ),
        ]
    }

    const FULL_ACCESS: &str =
        r#""approval_policy":"never","sandbox_policy":{"type":"danger-full-access"}"#;
    const ASKS: &str = r#""approval_policy":"untrusted","sandbox_policy":{"type":"read-only"}"#;

    fn codex_says(s: u64, phase: &str, text: &str) -> String {
        let text = quoted(text);
        codex(
            s,
            "response_item",
            &format!(
                r#"{{"type":"message","role":"assistant","phase":"{phase}","content":[{{"type":"output_text","text":{text}}}]}}"#
            ),
        )
    }

    fn codex_runs(s: u64, id: &str, arguments: &str) -> String {
        codex(
            s,
            "response_item",
            &format!(
                r#"{{"type":"function_call","call_id":"{id}","name":"exec_command","arguments":{}}}"#,
                quoted(arguments)
            ),
        )
    }

    #[test]
    fn a_codex_turn_from_start_to_end() {
        let mut lines = codex_turn(FULL_ACCESS);
        assert_eq!(
            look(&read(&lines), 1000),
            BUSY,
            "it said the turn began, so silence means thinking"
        );
        lines.push(codex_says(5, "commentary", "Shall we see?"));
        let v = look_with(&read(&lines), 6, None);
        assert_eq!((v.state, v.activity), (Working, AgentActivity::Talk));
        lines.push(codex_runs(10, "r1", r#"{"cmd":"cargo test"}"#));
        let v = look_with(&read(&lines), 1000, None);
        assert_eq!((v.state, v.activity), (Working, AgentActivity::Run));
        lines.push(codex(
            20,
            "response_item",
            r#"{"type":"function_call_output","call_id":"r1","output":"ok"}"#,
        ));
        lines.push(codex_says(30, "final_answer", "All green."));
        lines.push(codex(
            31,
            "event_msg",
            r#"{"type":"task_complete","last_agent_message":"All green."}"#,
        ));
        let t = read(&lines);
        assert_eq!(
            (t.session_id.as_str(), t.cwd.as_str(), t.model.as_str()),
            ("c-1", "/x/app", "gpt-6-codex")
        );
        let v = look_with(&t, 40, None);
        assert_eq!((v.state, v.began_ms), (Done, at(31)));
    }

    #[test]
    fn codex_asks_plans_fails_and_is_stopped() {
        let ending = |more: &[String], s: u64| {
            let mut lines = codex_turn(FULL_ACCESS);
            lines.extend_from_slice(more);
            look(&read(&lines), s)
        };
        let complete = |s: u64, more: &str| {
            codex(
                s,
                "event_msg",
                &format!(r#"{{"type":"task_complete"{more}}}"#),
            )
        };
        assert_eq!(
            ending(
                &[
                    codex_says(30, "final_answer", "Which one?"),
                    complete(31, "")
                ],
                40
            ),
            QUESTION
        );
        assert_eq!(
            ending(&[complete(31, r#","last_agent_message":"Which one?""#)], 40),
            QUESTION
        );
        let plan = "<proposed_plan>\n1. This\n</proposed_plan>";
        assert_eq!(
            ending(
                &[codex_says(30, "final_answer", plan), complete(31, "")],
                40
            ),
            PLAN
        );
        assert_eq!(
            ending(&[complete(31, r#","error":{"message":"x"}"#)], 40),
            (Failed, None)
        );
        assert_eq!(ending(&[complete(31, r#","error":null"#)], 40), READY);
        assert_eq!(
            ending(
                &[
                    codex(30, "event_msg", r#"{"type":"error","message":"x"}"#),
                    complete(31, "")
                ],
                40
            ),
            (Failed, None)
        );
        assert_eq!(
            ending(&[codex(30, "event_msg", r#"{"type":"turn_aborted"}"#)], 40),
            READY
        );
        for tool in ["request_user_input", "request_user_input_async"] {
            let ask = codex(
                10,
                "response_item",
                &format!(r#"{{"type":"function_call","call_id":"q","name":"{tool}"}}"#),
            );
            assert_eq!(ending(&[ask], 11), QUESTION);
        }
        // Asked in passing: the call is over at once, the question is not.
        let ask = codex(
            10,
            "response_item",
            r#"{"type":"function_call","call_id":"q","name":"request_user_input_async"}"#,
        );
        let sent = codex(
            10,
            "response_item",
            r#"{"type":"function_call_output","call_id":"q","output":"sent"}"#,
        );
        assert_eq!(ending(&[ask.clone(), sent.clone()], 20), BUSY);
        assert_eq!(
            ending(
                &[
                    ask,
                    sent,
                    codex_says(30, "final_answer", "Done so far."),
                    complete(31, "")
                ],
                40
            ),
            QUESTION
        );
    }

    #[test]
    fn codex_waits_for_permission_only_under_a_policy_that_asks() {
        let plain = r#"{"cmd":"cargo test"}"#;
        let escalated = r#"{"cmd":"git push","sandbox_permissions":"require_escalated"}"#;
        let silent = |policy: &str, arguments: &str| {
            let mut lines = codex_turn(policy);
            lines.push(codex_runs(10, "r1", arguments));
            look(&read(&lines), 200)
        };
        let on_request =
            r#""approval_policy":"on-request","sandbox_policy":{"type":"workspace-write"}"#;
        let granular = |on: bool| {
            format!(
                r#""approval_policy":{{"granular":{{"sandbox_approval":{on},"rules":{on},"mcp_elicitations":true}}}},"sandbox_policy":{{"type":"workspace-write"}}"#
            )
        };
        assert_eq!(silent(ASKS, plain), APPROVAL);
        assert_eq!(silent(FULL_ACCESS, escalated), BUSY);
        // Inside its sandbox it runs without asking. Only a command that wants out asks.
        assert_eq!(silent(on_request, plain), BUSY);
        assert_eq!(silent(on_request, escalated), APPROVAL);
        assert_eq!(silent(&granular(false), escalated), BUSY);
        assert_eq!(silent(&granular(true), escalated), APPROVAL);
        assert_eq!(
            silent(
                &on_request.replace("workspace-write", "danger-full-access"),
                escalated
            ),
            BUSY
        );
        assert_eq!(
            silent(
                &format!(r#"{on_request},"approvals_reviewer":"guardian""#),
                escalated
            ),
            BUSY
        );
        assert_eq!(
            silent(
                &format!(r#"{on_request},"approvals_reviewer":"user""#),
                escalated
            ),
            APPROVAL
        );
        // An edit under the same policy can ask too, when it leaves the project.
        let mut lines = codex_turn(on_request);
        lines.push(codex(
            10,
            "response_item",
            r#"{"type":"custom_tool_call","call_id":"p1","name":"apply_patch","input":"x"}"#,
        ));
        assert_eq!(look(&read(&lines), 200), APPROVAL);
        // The setting can change without a new turn.
        let mut lines = codex_turn(ASKS);
        lines.push(codex(
            5,
            "event_msg",
            &format!(r#"{{"type":"thread_settings_applied","thread_settings":{{{FULL_ACCESS}}}}}"#),
        ));
        lines.push(codex_runs(10, "r1", plain));
        assert_eq!(look(&read(&lines), 200), BUSY);
    }

    #[test]
    fn codex_helpers_and_copied_history_are_told_apart() {
        let helper = r#"{"id":"h","cwd":"/x","source":{"subagent":{"thread_spawn":{}}}}"#;
        assert!(read(&[codex(0, "session_meta", helper)]).is_helper);
        assert!(
            read(&[codex(
                0,
                "session_meta",
                r#"{"id":"h","thread_source":"subagent"}"#
            )])
            .is_helper
        );
        let t = read(&[
            codex(
                0,
                "session_meta",
                r#"{"id":"own","cwd":"/x","source":"cli"}"#,
            ),
            codex(1, "session_meta", helper),
        ]);
        assert_eq!((t.is_helper, t.session_id.as_str()), (false, "own"));
    }

    // ---------------------------------------------------------------- signals

    fn sig(state: AgentState, why: Option<Why>, s: u64) -> Signal {
        Signal::new(state, why, at(s))
    }

    #[test]
    fn a_newer_signal_beats_the_guess_and_newer_writes_beat_the_signal() {
        let mut lines = vec![prompt(0), calls(10, "t1", "Bash")];
        let ask = sig(Needs, Some(Why::Approval), 11);
        let v = look_with(&read(&lines), 12, Some(&ask));
        assert_eq!(
            (v.state, v.why, v.began_ms),
            (Needs, Some(Why::Approval), at(11)),
            "no need to wait and guess"
        );
        assert_eq!(v.activity, AgentActivity::Run);
        lines.push(starts(30, "t1"));
        assert_eq!(
            look_with(&read(&lines), 31, Some(&ask)).state,
            Working,
            "the person said yes"
        );
        assert_eq!(look_with(&read(&lines), 1000, Some(&ask)).state, Working);

        // Where the hooks work they would have told, so silence means it runs.
        let t = read(&[prompt(100), calls(110, "t1", "Bash")]);
        assert_eq!(
            look_with(&t, 400, Some(&sig(Working, None, 100))).state,
            Working
        );
        assert_eq!(
            look_with(&t, 400, Some(&sig(Done, None, 50))).state,
            Needs,
            "that was about the turn before"
        );
        // An ask from long ago is over.
        assert_eq!(
            look_with(&t, 111 + 14_401, Some(&sig(Needs, Some(Why::Plan), 111))).state,
            Idle
        );
    }

    #[test]
    fn an_ask_that_never_reached_the_person_ends_by_itself() {
        let sure = sig(Needs, Some(Why::Approval), 11);
        let unsure = Signal {
            unsure: true,
            ..sure
        };
        // Another hook said yes, and now the command runs for long without a word.
        let t = read(&[prompt(0), calls(10, "t1", "Bash")]);
        for (s, expected) in [(11, Needs), (26, Needs), (27, Working), (1000, Working)] {
            assert_eq!(look_with(&t, s, Some(&unsure)).state, expected, "{s}");
            assert_eq!(look_with(&t, s, Some(&sure)).state, Needs, "{s}");
        }
        // What the transcript says itself needs no word from anybody.
        let t = read(&[prompt(0), calls(10, "t1", "AskUserQuestion")]);
        let v = look_with(&t, 1000, Some(&unsure));
        assert_eq!((v.state, v.why), (Needs, Some(Why::Question)));
    }

    #[test]
    fn the_end_of_a_turn_shows_at_once_with_a_signal() {
        let t = read(&[prompt(0), ends(10, "All set.")]);
        assert_eq!(look_with(&t, 11, Some(&sig(Done, None, 10))).state, Done);
        let t = read(&[prompt(0), ends(10, "Which one?")]);
        assert_eq!(
            look_with(&t, 11, Some(&sig(Done, None, 10))).why,
            Some(Why::Question)
        );
        // The transcript is a little late. The hook knows already.
        let t = read(&[prompt(0)]);
        assert_eq!(look_with(&t, 11, Some(&sig(Done, None, 10))).state, Done);
        let t = read(&[prompt(0), ends(10, "All set.")]);
        let v = look_with(&t, 100, Some(&sig(Working, None, 99)));
        assert_eq!((v.state, v.began_ms), (Working, at(99)));
        // But a prompt that never got anywhere does not count for long.
        assert_eq!(
            look_with(&t, 99 + 61, Some(&sig(Working, None, 99))).state,
            Done
        );
    }

    #[test]
    fn a_helper_in_the_background_keeps_a_chat_busy_and_a_closed_one_waits_for_nobody() {
        let busy = Signal {
            background: true,
            ..sig(Working, None, 11)
        };
        let closed = Signal {
            closed: true,
            ..sig(Done, None, 20)
        };
        let done = read(&[prompt(0), ends(10, "It runs in the background.")]);
        let asks = read(&[prompt(0), ends(10, "It runs. What else?")]);
        let open = read(&[prompt(0), calls(10, "a1", "AskUserQuestion")]);
        assert_eq!(look_with(&done, 3600, Some(&busy)).state, Working);
        assert_eq!(look_with(&done, 11 + 7300, Some(&busy)).state, Idle);
        assert_eq!(look_with(&asks, 60, Some(&busy)).why, Some(Why::Question));
        for t in [&done, &asks, &open] {
            assert_eq!(look_with(t, 60, Some(&closed)).state, Done);
            assert_eq!(
                look_with(t, 60, Some(&sig(Idle, None, 20))).state,
                Idle,
                "the person left"
            );
        }
    }

    #[test]
    fn an_ask_beside_other_calls_stays_open_until_it_is_answered() {
        let ask = sig(Needs, Some(Why::Approval), 12);
        let mut lines = vec![
            prompt(0),
            calls_in(10, "m", "r1", "Read"),
            calls_in(10, "m", "t1", "Edit"),
        ];
        lines.push(answers(15, "r1", false));
        assert_eq!(
            look_with(&read(&lines), 16, Some(&ask)).state,
            Needs,
            "only the read is back"
        );
        lines.push(answers(40, "t1", false));
        assert_eq!(look_with(&read(&lines), 41, Some(&ask)).state, Working);
    }

    // ---------------------------------------------------------------- reading

    #[test]
    fn half_lines_wait_and_odd_lines_are_skipped() {
        let text = format!(
            "{}\n\n   \nnot json\n[1]\n{{\"broken\":\n{}\n{}",
            prompt(0),
            ends(10, "ok"),
            &prompt(20)[..50]
        );
        let mut t = Transcript::new(false);
        let taken = t.read_lines(&mut text.as_bytes(), false);
        assert_eq!(taken, text.len() as u64 - 50);
        assert_eq!(look(&t, 30), READY);
        let rest = format!("{}\n", prompt(20));
        assert_eq!(t.read_lines(&mut rest.as_bytes(), false), rest.len() as u64);
        assert_eq!(look(&t, 30), BUSY);
        assert_eq!(t.first_ts_s, Some(T0 / 1000));
    }

    #[test]
    fn lines_too_long_to_load_still_count() {
        let big = "x".repeat(MAX_PARSE_LINE);
        let result = answers(20, "t1", false).replace("\"ok\"", &quoted(&big));
        let t = read(&[prompt(0), calls(10, "t1", "Bash"), result]);
        assert_eq!(
            look(&t, 1000),
            QUIET,
            "the call was answered, and then nothing came for long"
        );
        assert_eq!(look(&t, 200), BUSY);
        let write = calls(10, "t1", "Write").replace("\"ls\"", &quoted(&big));
        assert_eq!(look(&read(&[prompt(0), write]), 200), APPROVAL);
        let t = read(&[prompt(0), ends(10, "ok"), prompt_in(20, "default", &big)]);
        assert_eq!(look(&t, 30), BUSY);
        assert_eq!(t.lines, 3);
        let output = codex(
            20,
            "response_item",
            &format!(r#"{{"type":"function_call_output","call_id":"r1","output":"{big}"}}"#),
        );
        let mut lines = codex_turn(ASKS);
        lines.extend([codex_runs(10, "r1", "{}"), output]);
        assert_eq!(look(&read(&lines), 200), BUSY);
    }

    #[test]
    fn the_best_title_wins() {
        let line = |kind: &str, key: &str, text: &str| {
            format!(r#"{{"type":"{kind}","{key}":"{text}","sessionId":"s"}}"#)
        };
        let mut lines = vec![prompt(0)];
        assert_eq!(read(&lines).title(), "");
        for (kind, key, text) in [
            ("summary", "summary", "Old summary"),
            ("agent-name", "agentName", "By an agent"),
            ("ai-title", "aiTitle", "By the tool"),
            ("custom-title", "customTitle", "By the person"),
        ] {
            lines.push(line(kind, key, text));
            assert_eq!(read(&lines).title(), text);
        }
        lines.push(line("ai-title", "aiTitle", "Later"));
        assert_eq!(read(&lines).title(), "By the person");
        let t = read(&[codex(
            0,
            "event_msg",
            r#"{"type":"thread_name_updated","thread_name":"Named"}"#,
        )]);
        assert_eq!(t.title(), "Named");
    }

    #[test]
    fn a_title_that_repeats_a_prompt_is_never_used() {
        for (typed, title, repeats) in [
            ("Fix the login page", "fix the login page.", true),
            (
                "Fix the login page, the form is blank",
                "Fix the login page",
                true,
            ),
            (
                "Fix the login page, the form is blank",
                "Fix the login page, the fo…",
                true,
            ),
            ("Hello.\n\nFix the login page", "Fix the login page", true),
            ("Fix the\nlogin page", "Fix the login page", true),
            ("<b>Fix the login page</b>", "Fix the login page", true),
            ("修复登录页面的错误并添加测试", "修复登录页面的错误", true),
            ("go", "Go", true),
            ("Fix the login page", "Repair of the login page", false),
            ("Fix the login page", "Fix the logout page", false),
            ("web-api is slow", "web-api", false),
        ] {
            let title_line = format!(r#"{{"type":"ai-title","aiTitle":{}}}"#, quoted(title));
            let older = r#"{"type":"summary","summary":"Login"}"#.to_string();
            let lines = [prompt_in(0, "default", typed), older, title_line];
            let expected = if repeats { "Login" } else { title };
            for show_text in [false, true] {
                assert_eq!(read_with(show_text, &lines).title(), expected, "{typed:?}");
            }
        }
        // Far down in a long prompt, and between escapes in one that is too long to load.
        let deep = "a line of a log\n".repeat(400) + "Fix the login page";
        assert!(read(&[prompt_in(0, "default", &deep)]).repeats_a_prompt("Fix the login page"));
        let big = "x".repeat(MAX_PARSE_LINE);
        let text = format!(r#""\"Caf\u00e9\"\tone\u0020two\n{big}""#);
        let t = read(&[prompt(0).replace("\"do it\"", &text)]);
        assert!(t.repeats_a_prompt("Café one two") && t.lines == 1);
        // More than we remember.
        let flood: Vec<String> = (0..=MAX_TYPED).map(|n| format!("{n}\n")).collect();
        let lines: Vec<String> = flood
            .chunks(5_000)
            .map(|part| prompt_in(0, "default", &part.concat()))
            .collect();
        assert!(!read(&lines[1..]).repeats_a_prompt("Login repair"));
        assert!(read(&lines).repeats_a_prompt("Login repair"));
        for (raw, text) in [(r"a\n", "a\n"), (r"a\", "a"), (r"a\u00e", "a"), ("", "")] {
            assert_eq!(unescaped(raw), text, "{raw}");
        }
    }

    #[test]
    fn everything_the_person_typed_is_compared_with_a_title() {
        let big = "x".repeat(MAX_PARSE_LINE);
        let text = r#"{"type":"text","text":"Fix the login page"}"#;
        let user = |content: &str| prompt(0).replace("\"do it\"", content);
        let command = r#"<command-name>/go</command-name>\n  <command-args>Fix the login page</command-args>"#;
        for line in [
            user(&format!(r#"[{{"type":"text","text":"Look."}},{text}]"#)),
            user(&format!(
                r#"[{text},{{"type":"image","source":{{"data":"{big}"}}}}]"#
            )),
            user(&format!(r#""Hi.\nFix the login page\n{big}""#)),
            user(&format!(r#""{command}""#)),
            r#"{"type":"last-prompt","lastPrompt":"Fix the login page"}"#.to_string(),
            r#"{"type":"queue-operation","operation":"enqueue","content":"Fix the login page"}"#
                .to_string(),
            format!(r#"{{"type":"attachment","attachment":{{"prompt":[{text}]}}}}"#),
            codex(
                0,
                "event_msg",
                r#"{"type":"user_message","message":"Fix the login page"}"#,
            ),
            codex(
                0,
                "response_item",
                &format!(r#"{{"type":"message","role":"user","content":[{text}]}}"#),
            ),
        ] {
            let t = Transcript::continue_from(&read(&[&line]));
            assert!(t.repeats_a_prompt("Fix the login page"), "{line:.200}");
            assert!(!t.repeats_a_prompt("Login repair"), "{line:.200}");
        }
    }

    #[test]
    fn models_get_short_names() {
        for (raw, label) in [
            ("claude-opus-5-6", "Opus 5.6"),
            ("claude-sonnet-4-20250514", "Sonnet 4"),
            ("claude-3-5-haiku-20241022", "Haiku 3.5"),
            ("claude-opus-4-6[1m]", "Opus 4.6"),
            ("claude-", "claude-"),
            ("gpt-6-codex", "gpt-6-codex"),
            ("", ""),
        ] {
            assert_eq!(model_label(raw), label);
        }
    }

    #[test]
    fn times_are_read_to_the_millisecond() {
        assert_eq!(parse_iso8601_ms("2026-12-20T10:00:00.000Z"), Some(T0));
        assert_eq!(parse_iso8601_ms("2026-12-20T10:00:00Z"), Some(T0));
        assert_eq!(parse_iso8601_ms("2026-12-20T10:00:01.25Z"), Some(T0 + 1250));
        assert_eq!(parse_iso8601_ms("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_ms("2024-02-29T12:00:00.123456Z"),
            Some(1_709_208_000_123)
        );
        for bad in [
            "",
            "yesterday",
            "2026-13-01T00:00:00Z",
            "2026-12-20",
            "2026-12-20Txx:00:00Z",
            "日本語日本語日本語",
        ] {
            assert_eq!(parse_iso8601_ms(bad), None, "{bad}");
        }
    }

    // ---------------------------------------------------------------- privacy

    /// Text in every place where either tool writes some. Titles are left out: the tool made them to be shown.
    fn lines_full_of_text() -> Vec<String> {
        let block = |kind: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"m1","model":"claude-opus-5-6","stop_reason":"tool_use","content":[{kind}]}}}}"#,
                iso(10)
            )
        };
        let mut lines = vec![
            prompt_in(0, "default", "MARK prompt"),
            r#"{"type":"last-prompt","lastPrompt":"MARK last prompt","sessionId":"s"}"#.to_string(),
            r#"{"type":"queue-operation","operation":"enqueue","content":"MARK queued"}"#
                .to_string(),
            r#"{"type":"attachment","attachment":{"type":"file","content":"MARK file"}}"#
                .to_string(),
            r#"{"type":"system","subtype":"local_command","content":"MARK system"}"#.to_string(),
            r#"{"type":"file-history-snapshot","snapshot":{"x":"MARK snapshot"}}"#.to_string(),
            block(r#"{"type":"thinking","thinking":"MARK thought"}"#),
            block(r#"{"type":"text","text":"MARK remark"}"#),
            block(
                r#"{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"MARK command","description":"MARK why"}}"#,
            ),
            block(
                r#"{"type":"tool_use","id":"t2","name":"AskUserQuestion","input":{"questions":[{"question":"MARK question?","header":"MARK","options":[{"label":"MARK a"}]}]}}"#,
            ),
            block(
                r#"{"type":"tool_use","id":"t3","name":"ExitPlanMode","input":{"plan":"MARK plan"}}"#,
            ),
            format!(
                r#"{{"type":"call-started","timestamp":"{}","toolUseId":"t1","name":"Bash","input":{{"command":"MARK"}}}}"#,
                iso(11)
            ),
            answers(20, "t1", true)
                .replace("\"ok\"", "\"MARK output\"")
                .replace(
                    "\"timestamp\"",
                    "\"toolUseResult\":{\"stdout\":\"MARK\"},\"timestamp\"",
                ),
            ends(30, "MARK reply, is it ok?"),
        ];
        lines.extend([
            codex(40, "session_meta", r#"{"id":"c-1","cwd":"/x/app","source":"cli","base_instructions":{"text":"MARK base"},"instructions":"MARK"}"#),
            codex(41, "event_msg", r#"{"type":"user_message","message":"MARK prompt","text_elements":["MARK"]}"#),
            codex(42, "response_item", r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"MARK prompt"}]}"#),
            codex(43, "response_item", r#"{"type":"reasoning","summary":[{"text":"MARK thought"}]}"#),
            codex_runs(44, "r1", r#"{"cmd":"MARK command require_escalated"}"#),
            codex(45, "response_item", r#"{"type":"function_call_output","call_id":"r1","output":"MARK output"}"#),
            codex(46, "response_item", r#"{"type":"custom_tool_call","call_id":"p1","name":"apply_patch","input":"MARK patch"}"#),
            codex(47, "event_msg", r#"{"type":"agent_message","message":"MARK remark?"}"#),
            codex_says(48, "final_answer", "MARK answer?"),
            codex(49, "event_msg", r#"{"type":"task_complete","last_agent_message":"MARK answer?"}"#),
            codex(50, "event_msg", r#"{"type":"error","message":"MARK error"}"#),
            codex(51, "compacted", r#"{"message":"MARK summary","replacement_history":[{"text":"MARK"}]}"#),
        ]);
        lines
    }

    #[test]
    fn no_text_is_kept_unless_it_was_asked_for() {
        let lines = lines_full_of_text();
        let mut t = Transcript::new(false);
        let mut shown = Transcript::new(true);
        let mut texts = 0;
        for line in &lines {
            assert!(line.contains("MARK"), "{line}");
            json::parse(line).unwrap_or_else(|e| panic!("{e}: {line}"));
            t.read_lines(&mut format!("{line}\n").as_bytes(), false);
            shown.read_lines(&mut format!("{line}\n").as_bytes(), false);
            // The whole memory of the reader, at every step.
            let all = format!("{t:?} {:?}", Transcript::continue_from(&t));
            assert!(!all.contains("MARK"), "after {line}\n{all}");
            texts += usize::from(shown.text().contains("MARK"));
        }
        assert!(
            t.lines as usize == lines.len() && texts > 10,
            "the lines were read, and with text on it is there"
        );
        // The same when a line is too long to be loaded whole.
        for line in &lines {
            let long = line.replacen(
                "MARK",
                &format!("MARK {}", "MARK".repeat(MAX_PARSE_LINE / 4)),
                1,
            );
            t.read_lines(&mut format!("{long}\n").as_bytes(), false);
            assert!(
                !format!("{t:?}").contains("MARK"),
                "after a long version of {line}"
            );
        }
    }

    // ---------------------------------------------------------------- anything can be in a file

    #[test]
    fn broken_and_random_input_never_stops_the_reader() {
        // A small random generator, so every run is the same.
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        let mut random = |below: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % below as u64) as usize
        };
        let mut lines = lines_full_of_text();
        lines.extend(codex_turn(ASKS));
        lines.extend([
            prompt(0),
            calls(1, "é", "Bash"),
            starts(2, "é"),
            ends(3, "é?"),
        ]);
        let parts = [
            "\"", "{", "}", "[", "]", ":", ",", "\\", "é", "🚀", "null", "0", "-1", "1e999",
            "\u{0}", "\u{2028}", "?",
        ];
        for round in 0..6000 {
            let mut t = Transcript::new(round % 2 == 0);
            for _ in 0..1 + random(6) {
                let mut line: Vec<char> = lines[random(lines.len())].chars().collect();
                for _ in 0..random(4) {
                    let place = random(line.len());
                    match random(3) {
                        0 => line.truncate(place),
                        1 => drop(line.splice(place..place, parts[random(parts.len())].chars())),
                        _ => drop(line.splice(place..(place + random(9)).min(line.len()), [])),
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                let text: String = line.into_iter().collect::<String>() + "\n";
                t.read_lines(&mut text.as_bytes(), true);
                t.read_long_line(&text);
                t.take_permission_setting(&text);
            }
            let states = [Needs, Working, Failed, Done, Idle];
            let signal = Signal::new(states[random(5)], None, at(random(100) as u64));
            let now = at(random(20_000) as u64);
            t.judge(
                at(random(100) as u64),
                now,
                &LIMITS,
                (round % 3 == 0).then_some(&signal),
            );
            // A clock that was set back must not hurt either.
            t.judge(now, 0, &LIMITS, Some(&signal));
        }
    }
}
