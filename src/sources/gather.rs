//! Puts together everything one computer knows about its agents: its own transcripts and feeds, and Caprock if it runs.
//!
//! The hub and every helper use this, so both see the same chats in the same state.

use std::collections::{HashMap, HashSet};

use super::caprock::CaprockReader;
use super::local::{LocalScanner, NameBook, ScanConfig};
use crate::model::{canonical_session_key, same_session_id, AgentRecord, AgentState};

/// Agents of one computer: id, label, agents.
pub type Group = (String, String, Vec<AgentRecord>);

pub struct Gathered {
    pub own: Vec<AgentRecord>,
    /// Agents of other computers that Caprock or a feed told us about.
    pub others: Vec<Group>,
}

pub struct GatherConfig {
    pub scan: ScanConfig,
    pub caprock_url: Option<String>,
    /// False: only Caprock counts, and when it is down there is nothing to say.
    pub read_local: bool,
    /// How long to wait for a Caprock that just stopped before the transcripts take over.
    pub caprock_grace_s: u64,
}

pub struct Gatherer {
    cfg: GatherConfig,
    scanner: LocalScanner,
    caprock: Option<CaprockReader>,
    caprock_last_ok_s: u64,
    /// `session id -> last time Caprock said it was not active`. A hiccup or the end of Caprock must not bring old chats
    /// back, while anything written to a chat after that time shows up at once.
    inactive_until: HashMap<String, u64>,
    names: NameBook,
}

impl Gatherer {
    pub fn new(cfg: GatherConfig) -> Self {
        let caprock = cfg
            .caprock_url
            .as_deref()
            .filter(|url| !url.trim().is_empty())
            .map(|url| CaprockReader::new(url, cfg.scan.show_text));
        Self {
            scanner: LocalScanner::new(cfg.scan.clone()),
            caprock,
            caprock_last_ok_s: 0,
            inactive_until: HashMap::new(),
            names: NameBook::default(),
            cfg,
        }
    }

    /// None of the names is one that Caprock made.
    pub fn own_names(&self) -> bool {
        self.cfg.scan.own_names()
    }

    /// An error means: Caprock is away for a moment, keep what you have.
    pub fn gather(&mut self, now_s: u64) -> Result<Gathered, String> {
        let mut own: Vec<AgentRecord> = Vec::new();
        let mut others: Vec<Group> = Vec::new();
        let mut known_to_caprock: HashSet<String> = HashSet::new();

        if let Some(caprock) = &mut self.caprock {
            let scan = &self.cfg.scan;
            match caprock.fetch(&scan.host_id, &scan.host_label, now_s) {
                Ok(snap) => {
                    self.caprock_last_ok_s = now_s;
                    known_to_caprock = snap.known_session_ids;
                    for (sid, ts) in snap.inactive_until_s {
                        let until = self.inactive_until.entry(sid).or_insert(ts);
                        *until = (*until).max(ts);
                    }
                    for (host_id, label, agents) in snap.groups {
                        for a in &agents {
                            if matches!(
                                a.state,
                                AgentState::Needs | AgentState::Working | AgentState::Failed
                            ) {
                                self.inactive_until.remove(canonical_session_key(&a.id));
                            }
                        }
                        if host_id == scan.host_id {
                            own.extend(agents);
                        } else {
                            others.push((host_id, label, agents));
                        }
                    }
                    if self.inactive_until.len() > 4096 {
                        self.inactive_until.clear();
                    }
                }
                Err(e) if !self.cfg.read_local => return Err(e),
                Err(e) => {
                    let last_ok = self.caprock_last_ok_s;
                    if last_ok > 0 && now_s.saturating_sub(last_ok) < self.cfg.caprock_grace_s {
                        return Err(e);
                    }
                    // It is gone for good, or never ran.
                    self.caprock_last_ok_s = 0;
                }
            }
        }
        let mut named: HashSet<String> = HashSet::new();
        let locals = if self.cfg.read_local {
            self.scanner.scan(now_s)
        } else {
            Vec::new()
        };
        for local in locals {
            let same = own
                .iter_mut()
                .chain(others.iter_mut().flat_map(|g| g.2.iter_mut()))
                .find(|x| same_session_id(&x.id, &local.id));
            if let Some(record) = same {
                named.insert(record.id.clone());
                self.complete(record, local);
                continue;
            }
            if known_to_caprock
                .iter()
                .any(|sid| same_session_id(sid, &local.id))
            {
                continue;
            }
            // Caprock said this chat was over, and nothing was written to it since.
            let over = self
                .inactive_until
                .iter()
                .find(|(sid, _)| same_session_id(sid, &local.id))
                .map(|(sid, ts)| (sid.clone(), *ts));
            match over {
                Some((_, ts)) if local.updated_s <= ts => continue,
                Some((sid, _)) => {
                    self.inactive_until.remove(&sid);
                }
                None => {}
            }
            if local.host_id == self.cfg.scan.host_id {
                own.push(local);
            } else if let Some(group) = others.iter_mut().find(|g| g.0 == local.host_id) {
                group.2.push(local);
            } else {
                others.push((local.host_id.clone(), local.host_label.clone(), vec![local]));
            }
        }
        if self.cfg.scan.own_names() {
            // Chats only Caprock knows are called after their project too, so they need numbers of their own.
            let rest = own
                .iter_mut()
                .chain(others.iter_mut().flat_map(|g| g.2.iter_mut()))
                .filter(|a| a.source == "caprock" && !named.contains(&a.id));
            self.names.name_after_projects(rest.collect());
        }
        Ok(Gathered { own, others })
    }

    /// Caprock knows the state, our own reader knows how to get back to the chat and what it is called.
    fn complete(&self, record: &mut AgentRecord, local: AgentRecord) {
        if record.source != "caprock" {
            return;
        }
        if record.state == local.state {
            record.why = local.why;
            record.state_s = local.state_s;
        }
        record.open_cmd = local.open_cmd;
        if self.cfg.scan.own_names() {
            record.name = local.name;
        }
        if !self.cfg.scan.show_text {
            record.hide_text();
        }
    }
}
