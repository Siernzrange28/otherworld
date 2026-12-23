//! The helper (`otherworld agent`): runs on every other computer and tells the hub what the agents there are doing.
//!
//! It looks at the same places as a hub, and sends the result with `Authorization: Bearer <token>` every few seconds.

use std::path::PathBuf;
use std::thread;
use std::time::Duration;

use crate::http::http_post_json;
use crate::json::JsonVal;
use crate::metrics::{collect_local_metrics, prime_local_metrics, short_hostname};
use crate::model::{now_epoch_s, AgentRecord, FleetState, MachineMetrics};
use crate::sources::gather::{GatherConfig, Gatherer};
use crate::sources::local::{home_dir, ScanConfig};

const CAPROCK_GRACE_S: u64 = 30;
const PUSH_TIMEOUT_MS: u64 = 4000;

#[derive(Clone, Debug)]
pub struct AgentConfig {
    pub hub_url: String,
    pub token: String,
    pub host_id: String,
    pub host_label: String,
    pub interval_s: u64,
    pub caprock_url: Option<String>,
    pub feeds_dir: Option<PathBuf>,
    pub feed_path: Option<PathBuf>,
    pub needs_ttl_s: u64,
    pub once: bool,
    /// Send text from prompts and replies. Off by default.
    pub show_text: bool,
    /// Send the titles of chats, or only their project and a number.
    pub show_titles: bool,
    /// How long a finished chat stays `done` before it is `idle`.
    pub done_ttl_s: u64,
}

/// `own_names`: no name in it is one that Caprock made, which can be text from a prompt.
pub fn build_push_payload(
    host_id: &str,
    host_label: &str,
    metrics: Option<&MachineMetrics>,
    agents: &[AgentRecord],
    own_names: bool,
    sent_at_s: u64,
) -> String {
    let mut fields = vec![
        ("host_id", JsonVal::s(host_id)),
        ("host_label", JsonVal::s(host_label)),
        ("sent_at_s", JsonVal::u(sent_at_s)),
        ("own_names", JsonVal::b(own_names)),
        (
            "agents",
            JsonVal::Arr(agents.iter().map(AgentRecord::to_push_json).collect()),
        ),
    ];
    if let Some(m) = metrics {
        fields.push(("metrics", m.to_json()));
    }
    JsonVal::obj(fields).to_json()
}

/// Remembers what it has read, so every push after the first one is cheap.
pub struct Helper {
    cfg: AgentConfig,
    gatherer: Gatherer,
}

impl Helper {
    pub fn new(cfg: AgentConfig) -> Self {
        Self::with_home(cfg, home_dir())
    }

    /// `home` is where to look for transcripts. Tests have one of their own.
    pub fn with_home(mut cfg: AgentConfig, home: Option<PathBuf>) -> Self {
        if cfg.host_label.trim().is_empty() {
            cfg.host_label = short_hostname();
        }
        if cfg.host_id.trim().is_empty() {
            cfg.host_id = cfg.host_label.clone();
        }
        cfg.host_id = FleetState::normalize_id(&cfg.host_id);
        cfg.token = cfg.token.trim().to_string();
        let gatherer = Gatherer::new(GatherConfig {
            scan: ScanConfig {
                home,
                host_id: cfg.host_id.clone(),
                host_label: cfg.host_label.clone(),
                feeds_dir: cfg.feeds_dir.clone(),
                feed_path: cfg.feed_path.clone(),
                show_text: cfg.show_text,
                show_titles: cfg.show_titles,
                needs_ttl_s: cfg.needs_ttl_s,
                done_ttl_s: cfg.done_ttl_s,
            },
            caprock_url: cfg.caprock_url.clone(),
            read_local: true,
            caprock_grace_s: CAPROCK_GRACE_S,
        });
        Self { cfg, gatherer }
    }

    /// Looks once and tells the hub. Returns how many agents it took, and its answer.
    pub fn push(&mut self) -> Result<(usize, u16), String> {
        // While Caprock is away for a moment nothing is sent, so the hub keeps showing the last known agents as old.
        let found = self.gatherer.gather(now_epoch_s())?;
        let cfg = &self.cfg;
        let url = format!("{}/api/push", cfg.hub_url.trim().trim_end_matches('/'));
        let own_names = self.gatherer.own_names();
        let send =
            |id: &str, label: &str, metrics: Option<&MachineMetrics>, agents: &[AgentRecord]| {
                // The clock is read here, because the look at a big history can take a while.
                let body = build_push_payload(id, label, metrics, agents, own_names, now_epoch_s());
                let answer = http_post_json(&url, Some(&cfg.token), &body, PUSH_TIMEOUT_MS)?;
                match answer.status {
                    200 => Ok((agents.len(), answer.status)),
                    status => Err(format!("hub rejected push: HTTP {status} {}", answer.body)),
                }
            };
        let (mut count, status) = send(
            &cfg.host_id,
            &cfg.host_label,
            Some(&collect_local_metrics()),
            &found.own,
        )?;
        for (id, label, agents) in &found.others {
            count += send(id, label, None, agents)?.0;
        }
        Ok((count, status))
    }
}

/// One look and one push, for a first try or a timer.
pub fn push_once(cfg: &AgentConfig) -> Result<(usize, u16), String> {
    prime_local_metrics();
    Helper::new(cfg.clone()).push()
}

/// Says something when things change, and nothing while they stay as they are.
#[derive(Default)]
struct Diary {
    last: Option<Result<usize, String>>,
}

impl Diary {
    /// The line to write for this push, if it is worth one.
    fn note(&mut self, result: &Result<usize, String>, hub: &str) -> Option<String> {
        if self.last.as_ref() == Some(result) {
            return None;
        }
        let agents = |n: usize| {
            if n == 1 {
                "1 agent".to_string()
            } else {
                format!("{n} agents")
            }
        };
        let line = match (result, &self.last) {
            (Ok(n), None) => format!("connected to {hub}, showing {}", agents(*n)),
            (Ok(n), Some(Ok(_))) => format!("now showing {}", agents(*n)),
            (Ok(n), Some(Err(_))) => format!("connected again, showing {}", agents(*n)),
            (Err(e), _) => format!("push failed: {e} (trying again)"),
        };
        self.last = Some(result.clone());
        Some(line)
    }
}

pub fn run_agent(cfg: AgentConfig) -> Result<(), String> {
    if cfg.token.trim().is_empty() {
        return Err(
            "agent requires a non-empty --token <secret> (or OTHERWORLD_TOKEN)".to_string(),
        );
    }
    if cfg.once {
        let (count, status) = push_once(&cfg)?;
        eprintln!(
            "otherworld agent: pushed {count} agents to {} (HTTP {status})",
            cfg.hub_url
        );
        return Ok(());
    }

    prime_local_metrics();
    thread::sleep(Duration::from_millis(250));
    let hub = cfg.hub_url.clone();
    let interval_s = cfg.interval_s.max(1);
    let longest_s = interval_s.max(30);
    let mut helper = Helper::new(cfg);
    let mut diary = Diary::default();
    let mut wait_s = interval_s;
    loop {
        let result = helper.push().map(|(count, _)| count);
        wait_s = match result {
            Ok(_) => interval_s,
            Err(_) => wait_s.saturating_mul(2).min(longest_s),
        };
        if let Some(line) = diary.note(&result, &hub) {
            eprintln!("otherworld agent: {line}");
        }
        thread::sleep(Duration::from_secs(wait_s));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_has_a_line_for_every_change_and_none_for_the_rest() {
        let mut diary = Diary::default();
        let refused = Err("connect 192.0.2.7:8880: refused".to_string());
        let steps: Vec<Result<usize, String>> = vec![
            Ok(3),
            Ok(3),
            Ok(3),
            Ok(4),
            Ok(4),
            refused.clone(),
            refused.clone(),
            Err("hub rejected push: HTTP 401 {}".to_string()),
            Err("hub rejected push: HTTP 401 {}".to_string()),
            Ok(1),
            Ok(1),
        ];
        let lines: Vec<String> = steps
            .iter()
            .filter_map(|r| diary.note(r, "http://hub:8880"))
            .collect();
        assert_eq!(
            lines,
            [
                "connected to http://hub:8880, showing 3 agents",
                "now showing 4 agents",
                "push failed: connect 192.0.2.7:8880: refused (trying again)",
                "push failed: hub rejected push: HTTP 401 {} (trying again)",
                "connected again, showing 1 agent",
            ]
        );
    }
}
