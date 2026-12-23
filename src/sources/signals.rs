//! Signal files: what Claude Code itself told us through its hooks, one tiny file per chat.
//!
//! `otherworld hook` writes them (see `src/hooks.rs`), the scanner reads them. A file holds a state, a reason, a time
//! and whether an ask is still unsure, and nothing else. `<session>.json` is about the chat, `<session>--<agent>.json` about one of its subagents.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::json::{self, JsonVal};
use crate::model::{AgentState, Why};

const MAX_SIGNAL_BYTES: u64 = 1024;
/// A signal says something about right now. After this long it only takes up space.
const KEEP: Duration = Duration::from_secs(2 * 86_400);
/// Claude Code says `PermissionRequest` before a question is on the screen, and another hook can still answer it. Nothing
/// tells us that, and then a long silent command would look like a question. So an ask counts at once, but it is unsure
/// until Claude Code says `permission_prompt`: the question has waited for about six seconds. When that does not come, the
/// ask ends by itself after this long. It can still come later, because its clock starts when the question is on the screen
/// and each keystroke defers it. Then the ask starts again. A sure one ends when the chat moves on: something new in its
/// transcript, a new prompt, or its end. See https://code.claude.com/docs/en/hooks#notification
const UNSURE_ASK_MS: u64 = 15_000;
/// `permission_prompt` is about a question we heard of, unless that was longer ago than this.
pub const SAME_ASK_MS: u64 = 120_000;
/// The usual time between the two.
const CONFIRMED_AFTER_MS: u64 = 6_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signal {
    pub state: AgentState,
    pub why: Option<Why>,
    /// Working, but not on a turn of its own: a helper it started is still busy.
    pub background: bool,
    /// Done, and nobody can answer it any more without opening it again.
    pub closed: bool,
    /// An ask that may never have reached the person.
    pub unsure: bool,
    pub at_ms: u64,
}

impl Signal {
    pub fn new(state: AgentState, why: Option<Why>, at_ms: u64) -> Self {
        Self {
            state,
            why,
            background: false,
            closed: false,
            unsure: false,
            at_ms,
        }
    }

    /// Nobody confirmed this ask in time.
    pub fn is_void(&self, now_ms: u64) -> bool {
        self.unsure && now_ms.saturating_sub(self.at_ms) > UNSURE_ASK_MS
    }

    fn to_json(self) -> String {
        let why = match self.why {
            _ if self.background => JsonVal::s("background"),
            _ if self.closed => JsonVal::s("closed"),
            Some(w) => JsonVal::s(w.as_str()),
            None => JsonVal::Null,
        };
        let mut fields = vec![
            ("state", JsonVal::s(self.state.as_str())),
            ("why", why),
            ("at_ms", JsonVal::u(self.at_ms)),
        ];
        if self.unsure {
            fields.push(("unsure", JsonVal::b(true)));
        }
        JsonVal::obj(fields).to_json()
    }

    fn parse(raw: &str) -> Option<Self> {
        let v = json::parse(raw).ok()?;
        let word = v.get("state")?.as_str()?;
        let state = AgentState::from_str(word);
        if state.as_str() != word {
            return None; // Not one of our words.
        }
        let why = v.get("why").and_then(JsonVal::as_str);
        Some(Self {
            state,
            why: (state == AgentState::Needs).then(|| Why::from_str(why.unwrap_or(""))),
            background: why == Some("background"),
            closed: why == Some("closed"),
            unsure: v.get("unsure").and_then(JsonVal::as_bool) == Some(true),
            at_ms: v.get("at_ms")?.as_u64()?,
        })
    }
}

pub fn now_ms() -> u64 {
    millis(SystemTime::now())
}

pub fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn folder(home: &Path) -> PathBuf {
    home.join(".config").join("otherworld").join("signals")
}

/// The id becomes part of a file name and later of a command, so only plain ids are accepted.
pub fn plain_id(raw: &str) -> Option<&str> {
    let ok = (1..=128).contains(&raw.len())
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        && !raw.starts_with('-')
        && !raw.contains("--");
    ok.then_some(raw)
}

fn file_for(folder: &Path, session: &str, agent: Option<&str>) -> Option<PathBuf> {
    let session = plain_id(session)?;
    let name = match agent {
        Some(a) => format!("{session}--{}.json", plain_id(a)?),
        None => format!("{session}.json"),
    };
    Some(folder.join(name))
}

pub fn read(folder: &Path, session: &str, agent: Option<&str>) -> Option<Signal> {
    read_file(&file_for(folder, session, agent)?)
}

fn read_file(path: &Path) -> Option<Signal> {
    if fs::metadata(path).ok()?.len() > MAX_SIGNAL_BYTES {
        return None;
    }
    Signal::parse(&fs::read_to_string(path).ok()?)
}

/// Readers see the old file or the new one, never half of one. Only the person themself can read it.
pub fn write(folder: &Path, session: &str, agent: Option<&str>, signal: Signal) -> io::Result<()> {
    let path = file_for(folder, session, agent)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "not a plain session id"))?;
    write_file(folder, &path, signal)
}

fn write_file(folder: &Path, path: &Path, signal: Signal) -> io::Result<()> {
    make_private_folder(folder)?;
    let tmp = folder.join(format!(".{}-{}.tmp", std::process::id(), signal.at_ms));
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let done = options
        .open(&tmp)
        .and_then(|mut f| f.write_all(signal.to_json().as_bytes()))
        .and_then(|_| fs::rename(&tmp, path));
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

fn make_private_folder(folder: &Path) -> io::Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    if let Some(parent) = folder.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    let made = {
        use std::os::unix::fs::DirBuilderExt;
        fs::DirBuilder::new().mode(0o700).create(folder)
    };
    #[cfg(not(unix))]
    let made = fs::create_dir(folder);
    match made {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => Err(e),
        _ => Ok(()),
    }
}

/// Every subagent of this chat that has a signal of its own.
pub fn subagents(folder: &Path, session: &str) -> Vec<(PathBuf, Signal)> {
    let prefix = format!("{session}--");
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".json"))
        })
        .filter_map(|e| Some((e.path(), read_file(&e.path())?)))
        .collect()
}

/// A question of this chat, or of one of its subagents, is on the screen. We heard of it before, so it keeps its reason
/// and, unless it had ended by itself, its time. Returns false when we did not.
pub fn confirm_ask(
    folder: &Path,
    session: &str,
    agent: Option<&str>,
    at_ms: u64,
) -> io::Result<bool> {
    let own = file_for(folder, session, agent).and_then(|p| read_file(&p).map(|s| (p, s)));
    // It can say which subagent it is about. If it does not, it can be any of them.
    let others = match agent {
        Some(_) => Vec::new(),
        None => subagents(folder, session),
    };
    let asks: Vec<(PathBuf, Signal)> = own
        .into_iter()
        .chain(others)
        .filter(|(_, s)| s.state == AgentState::Needs)
        .filter(|(_, s)| (s.at_ms..s.at_ms.saturating_add(SAME_ASK_MS)).contains(&at_ms))
        .collect();
    // Each question is confirmed by itself, so an ask beside it can still be a false one.
    let this = asks
        .iter()
        .filter(|(_, s)| s.unsure)
        .min_by_key(|(_, s)| at_ms.abs_diff(s.at_ms.saturating_add(CONFIRMED_AFTER_MS)));
    if let Some((path, s)) = this {
        let sure = Signal {
            unsure: false,
            at_ms: if s.is_void(at_ms) { at_ms } else { s.at_ms },
            ..*s
        };
        write_file(folder, path, sure)?;
    }
    Ok(!asks.is_empty())
}

#[derive(Default)]
struct ChatSignals {
    own: Option<Signal>,
    agents: Vec<(String, Signal)>,
}

/// A file that is written twice within one tick of the clock keeps its time: 16 ms on Windows, 2 s on some USB sticks. So what
/// was read this soon after a change is read once more.
pub const SETTLED: Duration = Duration::from_secs(2);

struct SeenFile {
    changed: SystemTime,
    len: u64,
    settled: bool,
    signal: Option<Signal>,
}

/// Keeps the signals of one computer and reads a file again only after it changed.
#[derive(Default)]
pub struct SignalReader {
    files: HashMap<PathBuf, SeenFile>,
    chats: HashMap<String, ChatSignals>,
}

impl SignalReader {
    pub fn refresh(&mut self, folder: &Path) {
        let mut files = HashMap::new();
        self.chats.clear();
        let now = SystemTime::now();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let Ok(meta) = entry.metadata() else { continue };
            let Ok(changed) = meta.modified() else {
                continue;
            };
            let left_over = name.starts_with('.') && name.ends_with(".tmp");
            if !meta.is_file() || !(name.ends_with(".json") || left_over) {
                continue;
            }
            let older_than = |age: Duration| now.duration_since(changed).is_ok_and(|a| a > age);
            if older_than(KEEP) {
                let _ = fs::remove_file(&path);
                continue;
            }
            let Some(stem) = name.strip_suffix(".json") else {
                continue;
            };
            let len = meta.len();
            let signal = match self.files.get(&path) {
                Some(f) if f.settled && f.changed == changed && f.len == len => f.signal,
                _ => read_file(&path),
            };
            let seen = SeenFile {
                changed,
                len,
                settled: older_than(SETTLED),
                signal,
            };
            files.insert(path, seen);
            let Some(signal) = signal else { continue };
            match stem.split_once("--") {
                Some((session, agent)) => self
                    .chats
                    .entry(session.to_string())
                    .or_default()
                    .agents
                    .push((agent.to_string(), signal)),
                None => self.chats.entry(stem.to_string()).or_default().own = Some(signal),
            }
        }
        self.files = files;
    }

    pub fn own(&self, session: &str) -> Option<Signal> {
        self.chats.get(session)?.own
    }

    /// Subagents of this chat that are waiting for the person.
    pub fn waiting_agents(&self, session: &str) -> Vec<(String, Signal)> {
        self.chats
            .get(session)
            .map(|c| {
                c.agents
                    .iter()
                    .filter(|(_, s)| s.state == AgentState::Needs)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signal_survives_the_trip_through_its_file() {
        let home = crate::prove::TempFolder::new("signals");
        let dir = folder(home.path());
        let ask = Signal::new(AgentState::Needs, Some(Why::Plan), 1_790_000_000_123);
        write(&dir, "s-1", None, ask).unwrap();
        let busy = Signal {
            background: true,
            ..Signal::new(AgentState::Working, None, 5)
        };
        write(&dir, "s-1", Some("a1"), busy).unwrap();
        let over = Signal {
            closed: true,
            ..Signal::new(AgentState::Done, None, 6)
        };
        write(&dir, "s-2", None, over).unwrap();
        let unsure = Signal {
            unsure: true,
            ..ask
        };
        write(&dir, "s-3", None, unsure).unwrap();
        assert_eq!(read(&dir, "s-3", None), Some(unsure));
        assert_eq!(read(&dir, "s-1", None), Some(ask));
        assert_eq!(read(&dir, "s-1", Some("a1")), Some(busy));
        assert_eq!(read(&dir, "s-2", None), Some(over));
        assert_eq!(
            fs::read_to_string(dir.join("s-1.json")).unwrap(),
            r#"{"state":"needs","why":"plan","at_ms":1790000000123}"#
        );
        // No temporary file is left behind.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir.join("s-1.json")), 0o600);
            assert_eq!(mode(&dir), 0o700);
        }
    }

    #[test]
    fn ids_that_are_not_plain_never_become_a_path() {
        let home = crate::prove::TempFolder::new("signal-ids");
        let dir = folder(home.path());
        let sig = Signal::new(AgentState::Done, None, 1);
        for bad in [
            "", "../x", "a/b", "a\\b", ".hidden", "a b", "-rf", "a--b", "ä",
        ] {
            assert!(write(&dir, bad, None, sig).is_err(), "{bad:?}");
            assert!(write(&dir, "ok", Some(bad), sig).is_err(), "{bad:?}");
        }
        assert!(!dir.exists());
    }

    #[test]
    fn the_reader_sees_changes_and_clears_out_old_files() {
        let home = crate::prove::TempFolder::new("signal-reader");
        let dir = folder(home.path());
        let ask = Signal::new(AgentState::Needs, Some(Why::Approval), 10);
        write(&dir, "s-1", None, Signal::new(AgentState::Working, None, 5)).unwrap();
        write(&dir, "s-1", Some("a1"), ask).unwrap();
        write(&dir, "old", None, ask).unwrap();
        fs::write(dir.join("broken.json"), "{").unwrap();
        fs::write(dir.join("notes.txt"), "mine").unwrap();
        let long_ago = SystemTime::now() - KEEP - Duration::from_secs(60);
        for name in ["old.json", "notes.txt"] {
            let f = fs::File::options()
                .write(true)
                .open(dir.join(name))
                .unwrap();
            f.set_modified(long_ago).unwrap();
        }

        let mut reader = SignalReader::default();
        reader.refresh(&dir);
        assert_eq!(
            reader.own("s-1").map(|s| s.state),
            Some(AgentState::Working)
        );
        assert_eq!(reader.waiting_agents("s-1"), [("a1".to_string(), ask)]);
        assert_eq!(reader.own("old"), None);
        assert_eq!(reader.own("broken"), None);
        assert!(!dir.join("old.json").exists());
        assert!(
            dir.join("notes.txt").exists(),
            "only our own files are cleaned up"
        );

        write(&dir, "s-1", None, Signal::new(AgentState::Done, None, 20)).unwrap();
        fs::remove_file(dir.join("s-1--a1.json")).unwrap();
        reader.refresh(&dir);
        assert_eq!(reader.own("s-1").map(|s| s.state), Some(AgentState::Done));
        assert!(reader.waiting_agents("s-1").is_empty());
    }

    #[test]
    fn two_signals_in_one_tick_of_the_clock_are_both_seen() {
        let home = crate::prove::TempFolder::new("signal-tick");
        let dir = folder(home.path());
        let mut reader = SignalReader::default();
        let tick = SystemTime::now();
        for at_ms in [10, 20] {
            write(
                &dir,
                "s-1",
                None,
                Signal::new(AgentState::Done, None, at_ms),
            )
            .unwrap();
            let file = fs::File::options()
                .write(true)
                .open(dir.join("s-1.json"))
                .unwrap();
            file.set_modified(tick).unwrap();
            reader.refresh(&dir);
            assert_eq!(reader.own("s-1").map(|s| s.at_ms), Some(at_ms));
        }
    }
}
