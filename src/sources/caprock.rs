//! Caprock local HTTP API adapter (`/v1/work` + `/v1/sessions`).
//!
//! Reads live agents, turn counts (for building tier growth), activity phrases, and
//! multi-machine relay tags from a running Caprock daemon without modifying its database.
//!
//! Its names, phrases and descriptions can hold text from a chat. Unless the person asked for text they are only looked at to
//! tell what kind of work it is, and are not kept.

use std::collections::{HashMap, HashSet};

use crate::http::http_get;
use crate::json::{self, JsonVal};
use crate::model::{tidy_text, AgentActivity, AgentRecord, AgentState, FleetState, Why};

pub struct CaprockSnapshot {
    pub groups: Vec<(String, String, Vec<AgentRecord>)>,
    /// All session IDs reported by Caprock (active + ended).
    pub known_session_ids: HashSet<String>,
    /// Map of `session_id -> last timestamp (epoch s) Caprock reported it inactive`
    /// (populated from both `/v1/sessions` `ended`/`idle`/`at_prompt` rows and `/v1/work`
    /// `idle`/`done` rows). Local transcripts are suppressed only when `updated_s <= ts`,
    /// so newer post-outage activity on a resumed session always surfaces.
    pub inactive_until_s: HashMap<String, u64>,
}

fn norm_ts(raw: u64, fallback: u64) -> u64 {
    if raw == 0 {
        fallback
    } else if raw > 10_000_000_000 {
        raw / 1000
    } else {
        raw
    }
}

#[derive(Clone)]
struct SessionExtra {
    turns: u32,
    activity: Option<AgentActivity>,
    /// Empty unless the person asked for text.
    phrase: String,
    relay_from: String,
}

/// One Caprock daemon, and what its slower list said last.
pub struct CaprockReader {
    base_url: String,
    show_text: bool,
    extras: HashMap<String, SessionExtra>,
}

impl CaprockReader {
    pub fn new(base_url: &str, show_text: bool) -> Self {
        Self {
            base_url: base_url.to_string(),
            show_text,
            extras: HashMap::new(),
        }
    }

    /// Poll the daemon and group returned agents by host `(host_id, host_label)`.
    pub fn fetch(
        &mut self,
        default_host_id: &str,
        default_host_label: &str,
        now_s: u64,
    ) -> Result<CaprockSnapshot, String> {
        let base = self.base_url.trim_end_matches('/');
        let work_resp = http_get(&format!("{base}/v1/work"), 2500)?;
        if work_resp.status != 200 {
            return Err(format!("caprock /v1/work HTTP {}", work_resp.status));
        }
        let work_json = json::parse(&work_resp.body)
            .map_err(|e| format!("caprock /v1/work invalid JSON: {e}"))?;

        let sessions_json = match http_get(&format!("{base}/v1/sessions?limit=500"), 2500) {
            Ok(r) if r.status == 200 => json::parse(&r.body).ok(),
            _ => None,
        };

        Ok(self.parse(
            &work_json,
            sessions_json.as_ref(),
            default_host_id,
            default_host_label,
            now_s,
        ))
    }

    fn parse(
        &mut self,
        work_json: &JsonVal,
        sessions_json: Option<&JsonVal>,
        default_host_id: &str,
        default_host_label: &str,
        now_s: u64,
    ) -> CaprockSnapshot {
        let show_text = self.show_text;
        let extras = &mut self.extras;
        let mut known_session_ids: HashSet<String> = HashSet::new();
        let mut inactive_until_s: HashMap<String, u64> = HashMap::new();

        if let Some(arr) = sessions_json.and_then(JsonVal::as_arr) {
            for item in arr {
                let Some(sid) = item.get("session_id").and_then(JsonVal::as_str) else {
                    continue;
                };
                known_session_ids.insert(sid.to_string());
                let sess_status = item
                    .get("status")
                    .and_then(JsonVal::as_str)
                    .or_else(|| item.get("state").and_then(JsonVal::as_str))
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                if matches!(
                    sess_status.as_str(),
                    "ended" | "done" | "completed" | "idle" | "at_prompt"
                ) {
                    let last_ev = item
                        .get("last_event_at")
                        .and_then(JsonVal::as_u64)
                        .map(|v| norm_ts(v, 0))
                        .unwrap_or(0);
                    let worked = item
                        .get("worked_at")
                        .and_then(JsonVal::as_u64)
                        .map(|v| norm_ts(v, 0))
                        .unwrap_or(0);
                    let ended = item
                        .get("ended_at")
                        .or_else(|| item.get("updated_at"))
                        .and_then(JsonVal::as_u64)
                        .map(|v| norm_ts(v, 0))
                        .unwrap_or(0);
                    let best = last_ev.max(worked).max(ended);
                    let ts = if best > 0 {
                        best.saturating_add(2)
                    } else {
                        now_s
                    };
                    inactive_until_s
                        .entry(sid.to_string())
                        .and_modify(|cur| *cur = (*cur).max(ts))
                        .or_insert(ts);
                }
                let turns = item
                    .get("stats")
                    .and_then(|s| s.get("turns"))
                    .and_then(JsonVal::as_u64)
                    .unwrap_or(1) as u32;
                let phrase = item
                    .get("activity")
                    .and_then(|a| a.get("phrase"))
                    .and_then(JsonVal::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let relay_from = item
                    .get("relay_from")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                extras.insert(
                    sid.to_string(),
                    SessionExtra {
                        turns,
                        activity: (!phrase.is_empty()).then(|| AgentActivity::classify(&phrase)),
                        phrase: if show_text { phrase } else { String::new() },
                        relay_from,
                    },
                );
            }
            if extras.len() > 2000 {
                extras.clear();
            }
        }

        let mut grouped: HashMap<String, (String, Vec<AgentRecord>)> = HashMap::new();
        grouped.insert(
            default_host_id.to_string(),
            (default_host_label.to_string(), Vec::new()),
        );

        let Some(sessions) = work_json.get("sessions").and_then(JsonVal::as_arr) else {
            return CaprockSnapshot {
                groups: grouped
                    .into_iter()
                    .map(|(id, (label, agents))| (id, label, agents))
                    .collect(),
                known_session_ids,
                inactive_until_s,
            };
        };

        for item in sessions {
            let Some(sid) = item.get("session_id").and_then(JsonVal::as_str) else {
                continue;
            };
            known_session_ids.insert(sid.to_string());
            let raw_state = item
                .get("state")
                .and_then(JsonVal::as_str)
                .unwrap_or("idle");
            let state = match raw_state {
                "waiting_you" | "needs_you" | "permission" | "approval" => AgentState::Needs,
                "working" | "building" | "active" | "running" => AgentState::Working,
                "failed" | "error" => AgentState::Failed,
                "done" | "ended" | "completed" => AgentState::Done,
                _ => AgentState::Idle,
            };

            let worked_at = norm_ts(
                item.get("worked_at").and_then(JsonVal::as_u64).unwrap_or(0),
                now_s,
            );
            let started_at = norm_ts(
                item.get("started_at")
                    .and_then(JsonVal::as_u64)
                    .unwrap_or(0),
                worked_at,
            );

            // Keep all active/waiting/failed agents and recent idle/done sessions (last 2 hours)
            // so the display stays calm instead of flooding with hundreds of ancient idle rows.
            if matches!(state, AgentState::Idle | AgentState::Done) {
                let raw_w = item.get("worked_at").and_then(JsonVal::as_u64).unwrap_or(0);
                let ts = if raw_w > 0 {
                    norm_ts(raw_w, now_s).saturating_add(2)
                } else {
                    now_s
                };
                inactive_until_s
                    .entry(sid.to_string())
                    .and_modify(|cur| *cur = (*cur).max(ts))
                    .or_insert(ts);
                if now_s.saturating_sub(worked_at) > 7200 {
                    continue;
                }
            } else {
                // Active session in /v1/work supersedes any stale ended entry.
                inactive_until_s.remove(sid);
            }

            let extra = extras.get(sid);
            let host_label = extra
                .map(|e| e.relay_from.as_str())
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    item.get("relay_from")
                        .and_then(JsonVal::as_str)
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or(default_host_label)
                .to_string();
            let host_id = if host_label == default_host_label {
                default_host_id.to_string()
            } else {
                FleetState::normalize_id(&host_label)
            };

            let project = item.get("project").and_then(JsonVal::as_str);
            let text = |key: &str| {
                item.get(key)
                    .and_then(JsonVal::as_str)
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
            };
            let phrase = extra.map(|e| e.phrase.as_str()).filter(|s| !s.is_empty());
            let activity = match (extra.and_then(|e| e.activity), text("description")) {
                (Some(known), _) => known,
                (None, Some(description)) => AgentActivity::classify(description),
                (None, None) => AgentActivity::Other,
            };
            let provider = text("agent").unwrap_or("claude").to_string();
            let runs = extra.map(|e| e.turns).unwrap_or(1).max(1);
            let model = item
                .get("model_display")
                .and_then(JsonVal::as_str)
                .or_else(|| item.get("model").and_then(JsonVal::as_str))
                .unwrap_or("")
                .to_string();
            let cost_usd = item
                .get("cost_usd")
                .and_then(JsonVal::as_f64)
                .unwrap_or(0.0);

            let mut rec = AgentRecord {
                id: format!("caprock:{sid}"),
                host_id: host_id.clone(),
                host_label: host_label.clone(),
                project: tidy_text(project.unwrap_or(""), 80),
                provider,
                model,
                state,
                why: (state == AgentState::Needs).then(|| Why::from_str(raw_state)),
                activity,
                since_s: started_at,
                updated_s: worked_at,
                runs,
                cost_usd,
                source: "caprock".to_string(),
                ..AgentRecord::default()
            };
            rec.name = match text("name").or(text("description")).filter(|_| show_text) {
                Some(name) => tidy_text(name, 64),
                None => rec.plain_name().to_string(),
            };
            rec.line = match phrase.or(text("description")).filter(|_| show_text) {
                Some(line) => tidy_text(line, 96),
                None => rec.plain_line().to_string(),
            };

            grouped
                .entry(host_id)
                .or_insert_with(|| (host_label, Vec::new()))
                .1
                .push(rec);
        }

        let mut out: Vec<(String, String, Vec<AgentRecord>)> = grouped
            .into_iter()
            .map(|(id, (label, agents))| (id, label, agents))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        CaprockSnapshot {
            groups: out,
            known_session_ids,
            inactive_until_s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_caprock_v1_work_and_sessions_with_relay_and_turns() {
        let now = 1_797_700_000u64;
        let work = json::parse(&format!(
            r#"{{
              "now": {now},
              "sessions": [
                {{
                  "session_id": "s-1",
                  "agent": "claude",
                  "model_display": "Sonnet",
                  "name": "Build API",
                  "description": "Running cargo test",
                  "project": "demo-app",
                  "started_at": {},
                  "worked_at": {},
                  "state": "waiting_you",
                  "cost_usd": 1.45
                }},
                {{
                  "session_id": "s-2",
                  "agent": "codex",
                  "model_display": "Codex",
                  "name": "Refactor UI",
                  "description": "Editing worlds.js",
                  "project": "demo-app",
                  "started_at": {},
                  "worked_at": {},
                  "state": "working",
                  "cost_usd": 0.50
                }},
                {{
                  "session_id": "s-old-idle",
                  "agent": "claude",
                  "name": "Ancient Idle",
                  "started_at": {},
                  "worked_at": {},
                  "state": "at_prompt"
                }}
              ]
            }}"#,
            (now - 600) * 1000,
            (now - 10) * 1000,
            (now - 900) * 1000,
            (now - 5) * 1000,
            (now - 50_000) * 1000,
            (now - 40_000) * 1000,
        ))
        .unwrap();

        let sessions = json::parse(
            r#"[
              {"session_id":"s-1","stats":{"turns":135},"activity":{"phrase":"Approve cargo test"},"relay_from":"Laptop Mac"},
              {"session_id":"s-2","stats":{"turns":24},"activity":{"phrase":"Editing worlds.js"},"relay_from":""}
            ]"#,
        )
        .unwrap();

        let mut reader = CaprockReader::new("", false);
        let snap = reader.parse(&work, Some(&sessions), "workstation", "Workstation", now);
        let groups = snap.groups;
        assert!(snap.known_session_ids.contains("s-old-idle"));
        assert_eq!(groups.len(), 2);

        let laptop = groups
            .iter()
            .find(|g| g.0 == "laptop-mac")
            .expect("relay host");
        assert_eq!(laptop.1, "Laptop Mac");
        assert_eq!(laptop.2.len(), 1);
        assert_eq!(laptop.2[0].state, AgentState::Needs);
        assert_eq!(laptop.2[0].runs, 135);
        assert_eq!(laptop.2[0].tier(), 4);
        assert_eq!(laptop.2[0].activity, AgentActivity::Run);

        let local = groups
            .iter()
            .find(|g| g.0 == "workstation")
            .expect("local host");
        assert_eq!(local.2.len(), 1); // ancient idle filtered out
        assert_eq!(local.2[0].state, AgentState::Working);
        assert_eq!(local.2[0].tier(), 2);
        assert_eq!(local.2[0].activity, AgentActivity::Edit);

        // Caprock's own words stay out unless they were asked for.
        assert_eq!(
            (laptop.2[0].name.as_str(), laptop.2[0].line.as_str()),
            ("demo-app", "Waiting for you")
        );
        assert_eq!(
            (local.2[0].name.as_str(), local.2[0].line.as_str()),
            ("demo-app", "Editing files")
        );
        let mut reader = CaprockReader::new("", true);
        let snap = reader.parse(&work, Some(&sessions), "workstation", "Workstation", now);
        let laptop = snap
            .groups
            .iter()
            .find(|g| g.0 == "laptop-mac")
            .expect("relay host");
        assert_eq!(
            (laptop.2[0].name.as_str(), laptop.2[0].line.as_str()),
            ("Build API", "Approve cargo test")
        );
        // The slower list may fail for a moment. What it said before still counts.
        let snap = reader.parse(&work, None, "workstation", "Workstation", now);
        assert!(snap
            .groups
            .iter()
            .any(|g| g.0 == "laptop-mac" && g.2[0].runs == 135));
    }
}
