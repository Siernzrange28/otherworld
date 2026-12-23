//! Finds the coding agents of this computer: Claude Code and Codex by their transcript files, and anything else by its feed.
//!
//! Cheap enough to run every few seconds. A file is opened again only after it changed, and then only its new lines are
//! read. In a very long file the middle is never read at all.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use super::feeds::FeedReader;
use super::signals::{self, millis, plain_id, Signal, SignalReader};
use super::transcript::{model_label, Limits, Transcript, Verdict};
use crate::json::{self, JsonVal};
use crate::model::{tidy_command, tidy_text, AgentActivity, AgentRecord, AgentState, Why};

/// The newest chats of each tool. More would not fit on a screen.
const MAX_CHATS: usize = 40;
const MAX_FILES_LOOKED_AT: usize = 400;
const MAX_FILES_REMEMBERED: usize = 400;
const FULL_READ_LIMIT: u64 = 4 * 1024 * 1024;
const START_BYTES: u64 = 256 * 1024;
const END_BYTES: u64 = 512 * 1024;
const LOOK_BACK_BYTES: u64 = 8 * 1024 * 1024;
const WALK_EVERY: Duration = Duration::from_secs(12);
/// How long an ask of a subagent counts when its own transcript cannot be found.
const UNSEEN_ASK_MS: u64 = 600_000;

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Claude,
    Codex,
}

impl Tool {
    fn id(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
        }
    }

    /// Where the tool keeps its transcripts, and how many folders deep they lie.
    fn files(self, home: &Path) -> (PathBuf, usize) {
        match self {
            // One folder per project. Deeper ones hold the subagents of a chat, which are part of its work.
            Tool::Claude => (home.join(".claude").join("projects"), 1),
            // Year, month, day.
            Tool::Codex => (home.join(".codex").join("sessions"), 4),
        }
    }

    /// Part of every line that tells whether the chat asks for permission.
    fn permission_mark(self) -> &'static str {
        match self {
            Tool::Claude => "\"permissionMode\":\"",
            Tool::Codex => "\"turn_context\"",
        }
    }
}

// -------------------------------------------------------------------- finding files

#[derive(Clone, Debug)]
struct FoundFile {
    path: PathBuf,
    changed: SystemTime,
    len: u64,
    created: Option<SystemTime>,
}

impl FoundFile {
    fn at(path: &Path) -> Option<Self> {
        let meta = fs::metadata(path).ok()?;
        Some(Self {
            path: path.to_path_buf(),
            changed: meta.modified().ok()?,
            len: meta.len(),
            created: meta.created().ok(),
        })
    }
}

/// A folder tree that was walked, so the next poll does not have to walk it again.
struct Tree {
    walked: Instant,
    folders: Vec<(PathBuf, Option<SystemTime>)>,
    files: Vec<PathBuf>,
}

fn folder_time(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).ok()?.modified().ok()
}

impl Tree {
    fn walk(root: &Path, depth: usize, wanted: &dyn Fn(&FoundFile) -> bool) -> Self {
        let mut tree = Tree {
            walked: Instant::now(),
            folders: Vec::new(),
            files: Vec::new(),
        };
        tree.walk_folder(root, depth, wanted);
        tree
    }

    fn walk_folder(&mut self, folder: &Path, depth: usize, wanted: &dyn Fn(&FoundFile) -> bool) {
        self.folders
            .push((folder.to_path_buf(), folder_time(folder)));
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            let is_folder = match entry.file_type() {
                Ok(t) if t.is_symlink() => path.is_dir(),
                Ok(t) => t.is_dir(),
                Err(_) => continue,
            };
            if is_folder {
                if depth > 0 {
                    self.walk_folder(&path, depth - 1, wanted);
                }
            } else if path.extension().is_some_and(|x| x == "jsonl")
                && FoundFile::at(&path).is_some_and(|f| wanted(&f))
            {
                self.files.push(path);
            }
        }
    }

    /// A new chat changes the time of its folder, so it shows up at the next poll. An old chat that comes back does not, so
    /// the whole tree is walked again now and then.
    fn is_fresh(&self) -> bool {
        self.walked.elapsed() < WALK_EVERY
            && self
                .folders
                .iter()
                .all(|(path, time)| folder_time(path) == *time)
    }
}

// -------------------------------------------------------------------- reading files

struct SeenFile {
    changed: SystemTime,
    len: u64,
    /// Every line before this was read.
    offset: u64,
    /// In a very long file: the first line that was read after the part in the middle.
    skipped_to: u64,
    looked_back: bool,
    chat: Transcript,
}

struct TranscriptReader {
    keep_text: bool,
    files: HashMap<PathBuf, SeenFile>,
}

impl TranscriptReader {
    fn read(&mut self, file: &FoundFile, tool: Tool) -> Option<&Transcript> {
        let seen = self.files.get(&file.path);
        if !seen.is_some_and(|s| s.changed == file.changed && s.len == file.len) {
            let seen = self.read_changes(file, tool)?;
            if self.files.len() >= MAX_FILES_REMEMBERED {
                let oldest = self
                    .files
                    .iter()
                    .min_by_key(|(_, s)| s.changed)
                    .map(|(p, _)| p.clone());
                oldest.and_then(|p| self.files.remove(&p));
            }
            self.files.insert(file.path.clone(), seen);
        }
        self.files.get(&file.path).map(|s| &s.chat)
    }

    fn read_changes(&mut self, file: &FoundFile, tool: Tool) -> Option<SeenFile> {
        let known = self.files.remove(&file.path);
        let mut seen = match known {
            // Nothing in a helper's file is shown, so what it goes on to say does not matter.
            Some(seen) if seen.chat.is_helper => seen,
            known => {
                let mut f = File::open(&file.path).ok()?;
                let mut seen = match known {
                    Some(mut seen)
                        if seen.offset <= file.len && starts_a_line(&mut f, seen.offset) =>
                    {
                        f.seek(SeekFrom::Start(seen.offset)).ok()?;
                        seen.offset += seen
                            .chat
                            .read_lines(&mut BufReader::with_capacity(64 * 1024, &f), false);
                        seen
                    }
                    // New to us, or somebody wrote the file anew.
                    _ => self.read_new(&mut f, file.len, tool)?,
                };
                if seen.skipped_to > 0 && !seen.looked_back && seen.chat.wants_permission_setting()
                {
                    seen.looked_back = true;
                    let chat = &mut seen.chat;
                    look_back(&mut f, seen.skipped_to, tool.permission_mark(), |line| {
                        chat.take_permission_setting(line)
                    });
                }
                seen
            }
        };
        seen.changed = file.changed;
        seen.len = file.len;
        Some(seen)
    }

    fn read_new(&self, f: &mut File, len: u64, tool: Tool) -> Option<SeenFile> {
        let seen = |chat: Transcript, offset: u64, skipped_to: u64| SeenFile {
            changed: SystemTime::UNIX_EPOCH,
            len: 0,
            offset,
            skipped_to,
            looked_back: false,
            chat,
        };
        f.seek(SeekFrom::Start(0)).ok()?;
        if tool == Tool::Codex {
            // The first line says whether this is a chat at all.
            let mut line = Vec::new();
            BufReader::new((&*f).take(START_BYTES))
                .read_until(b'\n', &mut line)
                .ok()?;
            let mut first = Transcript::new(false);
            first.read_lines(&mut line.as_slice(), true);
            if first.is_helper {
                return Some(seen(first, 0, 0));
            }
            f.seek(SeekFrom::Start(0)).ok()?;
        }
        if len <= FULL_READ_LIMIT {
            let mut chat = Transcript::new(self.keep_text);
            let offset = chat.read_lines(&mut BufReader::with_capacity(64 * 1024, &*f), false);
            return Some(seen(chat, offset, 0));
        }

        // Where the chat began and what it is called stands at the start, what it does now at the end.
        let mut start = Transcript::new(self.keep_text);
        let start_bytes = start.read_lines(&mut BufReader::new((&*f).take(START_BYTES)), false);
        let mut end_bytes = END_BYTES;
        loop {
            f.seek(SeekFrom::Start(len - end_bytes)).ok()?;
            let mut reader = BufReader::with_capacity(64 * 1024, &*f);
            let skipped_to = len - end_bytes + skip_line(&mut reader);
            let mut chat = Transcript::continue_from(&start);
            let taken = chat.read_lines(&mut reader, false);
            // The last lines can be so long that nothing useful fits. Then take a bigger piece, once.
            let bigger = LOOK_BACK_BYTES.min(len);
            if chat.has_conversation() || end_bytes == bigger {
                // How many lines the middle has is worth a guess, not a read.
                let lines = u64::from(start.lines) + u64::from(chat.lines);
                let middle = skipped_to.saturating_sub(start_bytes);
                let guess = middle * lines / (start_bytes + taken).max(1);
                let total = lines.saturating_add(guess);
                chat.lines = u32::try_from(total).unwrap_or(u32::MAX);
                return Some(seen(chat, skipped_to + taken, skipped_to));
            }
            end_bytes = bigger;
        }
    }
}

fn starts_a_line(f: &mut File, offset: u64) -> bool {
    if offset == 0 {
        return true;
    }
    let mut before = [0u8; 1];
    f.seek(SeekFrom::Start(offset - 1)).is_ok()
        && f.read_exact(&mut before).is_ok()
        && before[0] == b'\n'
}

/// Moves to the next line without keeping anything. Returns how many bytes that was.
fn skip_line<R: BufRead>(reader: &mut R) -> u64 {
    let mut skipped = 0;
    loop {
        let (used, found) = match reader.fill_buf() {
            Ok([]) | Err(_) => return skipped,
            Ok(b) => match b.iter().position(|&x| x == b'\n') {
                Some(at) => (at + 1, true),
                None => (b.len(), false),
            },
        };
        reader.consume(used);
        skipped += used as u64;
        if found {
            return skipped;
        }
    }
}

/// Goes backwards from `end` through the lines that hold `mark`, until `take` accepts one or it is too far back.
fn look_back(f: &mut File, end: u64, mark: &str, mut take: impl FnMut(&str) -> bool) {
    let stop = end.saturating_sub(LOOK_BACK_BYTES);
    let mut from = end;
    // The end of a line that begins further back.
    let mut rest: Vec<u8> = Vec::new();
    while from > stop {
        let size = (from - stop).min(END_BYTES);
        from -= size;
        let mut block = vec![0u8; size as usize];
        if f.seek(SeekFrom::Start(from)).is_err() || f.read_exact(&mut block).is_err() {
            return;
        }
        block.append(&mut rest);
        let first = match block.iter().position(|&b| b == b'\n') {
            _ if from == 0 => 0,
            Some(at) => at + 1,
            None => block.len(),
        };
        let text = String::from_utf8_lossy(&block[first..]);
        if text
            .lines()
            .rev()
            .any(|line| line.contains(mark) && take(line.trim()))
        {
            return;
        }
        drop(text);
        block.truncate(first);
        rest = block;
    }
}

// -------------------------------------------------------------------- names

/// Tells chats without a title apart: the folder, then "folder 2", "folder 3". A chat keeps its number for as long as it is
/// on the screen, whatever happens around it.
#[derive(Default)]
pub struct NameBook {
    given: HashMap<String, (String, u32)>,
}

impl NameBook {
    pub fn forget_all_but(&mut self, ids: &[&str]) {
        self.given.retain(|id, _| ids.contains(&id.as_str()));
    }

    /// Calls each of these after its project. The oldest gets the first number, so they come out the same after a restart.
    pub fn name_after_projects(&mut self, mut agents: Vec<&mut AgentRecord>) {
        agents.sort_by(|a, b| a.since_s.cmp(&b.since_s).then_with(|| a.id.cmp(&b.id)));
        let ids: Vec<&str> = agents.iter().map(|a| a.id.as_str()).collect();
        self.forget_all_but(&ids);
        for a in agents {
            a.name = self.name(&a.id, a.plain_name());
        }
    }

    pub fn name(&mut self, id: &str, folder: &str) -> String {
        let known = self
            .given
            .get(id)
            .filter(|(f, _)| f == folder)
            .map(|(_, n)| *n);
        let number = known.unwrap_or_else(|| {
            let used = |n: u32| {
                self.given
                    .iter()
                    .any(|(i, (f, m))| i != id && f == folder && *m == n)
            };
            (1..).find(|&n| !used(n)).unwrap_or(1)
        });
        self.given
            .insert(id.to_string(), (folder.to_string(), number));
        match number {
            1 => folder.to_string(),
            n => format!("{folder} {n}"),
        }
    }
}

/// Codex keeps the names of its chats in one list. The last line about a chat is the newest.
#[derive(Default)]
struct CodexNames {
    changed: Option<SystemTime>,
    len: u64,
    names: HashMap<String, String>,
}

impl CodexNames {
    fn refresh(&mut self, home: &Path) {
        let path = home.join(".codex").join("session_index.jsonl");
        let Some(file) = FoundFile::at(&path) else {
            self.names.clear();
            return;
        };
        if self.changed == Some(file.changed) && self.len == file.len {
            return;
        }
        self.changed = Some(file.changed);
        self.len = file.len;
        self.names.clear();
        let Ok(mut f) = File::open(&path) else { return };
        let mut raw = Vec::new();
        let _ = f.seek(SeekFrom::Start(file.len.saturating_sub(LOOK_BACK_BYTES)));
        let _ = f.take(LOOK_BACK_BYTES).read_to_end(&mut raw);
        for line in String::from_utf8_lossy(&raw).lines() {
            let Ok(v) = json::parse(line) else { continue };
            let text = |key: &str| v.get(key).and_then(JsonVal::as_str);
            if let (Some(id), Some(name)) = (text("id"), text("thread_name")) {
                self.names.insert(id.to_string(), tidy_text(name, 80));
            }
        }
    }
}

impl ScanConfig {
    /// What Caprock calls a chat can be text from a prompt. Unless that may be shown, our own names count.
    pub fn own_names(&self) -> bool {
        !(self.show_text && self.show_titles)
    }
}

/// The last part of a folder path, in the way of either kind of system.
fn folder_name(cwd: &str) -> String {
    let windows = cwd.contains('\\') && !cwd.starts_with('/');
    let name = cwd
        .rsplit(|c| c == '/' || (windows && c == '\\'))
        .find(|part| !part.is_empty());
    tidy_text(name.unwrap_or(""), 80)
}

/// A command that brings a chat back, ready to paste into the usual shell of this computer.
fn resume_command(windows: bool, tool: Tool, cwd: &str, id: &str) -> String {
    let Some(id) = plain_id(id).filter(|_| !cwd.is_empty()) else {
        return String::new();
    };
    let resume = match tool {
        Tool::Claude => format!("claude --resume {id}"),
        Tool::Codex => format!("codex resume {id}"),
    };
    tidy_command(&if windows {
        // PowerShell takes curly quotes for quotes too. Inside a quoted text, each one is written twice.
        let mut quoted = String::with_capacity(cwd.len() + 2);
        for c in cwd.chars() {
            quoted.push(c);
            if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}') {
                quoted.push(c);
            }
        }
        format!("cd -LiteralPath '{quoted}'; {resume}")
    } else {
        format!("cd '{}' && {resume}", cwd.replace('\'', r"'\''"))
    })
}

// -------------------------------------------------------------------- the scanner

#[derive(Clone, Debug)]
pub struct ScanConfig {
    /// None means there is nowhere to look.
    pub home: Option<PathBuf>,
    pub host_id: String,
    pub host_label: String,
    /// Where other tools leave their agents. None: the usual place under `home`.
    pub feeds_dir: Option<PathBuf>,
    /// One more feed, from anywhere.
    pub feed_path: Option<PathBuf>,
    pub show_text: bool,
    pub show_titles: bool,
    pub needs_ttl_s: u64,
    pub done_ttl_s: u64,
}

/// Remembers what it read, so the next scan is cheap. Every hub and every helper has its own.
pub struct LocalScanner {
    cfg: ScanConfig,
    trees: HashMap<PathBuf, Tree>,
    transcripts: TranscriptReader,
    signals: SignalReader,
    feeds: FeedReader,
    names: NameBook,
    codex_names: CodexNames,
    /// What we said about each chat last time, and since when.
    said: HashMap<String, (AgentState, u64)>,
}

impl LocalScanner {
    pub fn new(cfg: ScanConfig) -> Self {
        Self {
            transcripts: TranscriptReader {
                keep_text: cfg.show_text,
                files: HashMap::new(),
            },
            cfg,
            trees: HashMap::new(),
            signals: SignalReader::default(),
            feeds: FeedReader::default(),
            names: NameBook::default(),
            codex_names: CodexNames::default(),
            said: HashMap::new(),
        }
    }

    pub fn scan(&mut self, now_s: u64) -> Vec<AgentRecord> {
        let Some(home) = self.cfg.home.clone() else {
            return Vec::new();
        };
        self.signals.refresh(&signals::folder(&home));
        self.codex_names.refresh(&home);

        let mut chats: Vec<(AgentRecord, String)> = Vec::new();
        for tool in [Tool::Claude, Tool::Codex] {
            self.scan_tool(tool, &home, now_s, &mut chats);
        }
        self.said = chats
            .iter()
            .map(|(rec, _)| (rec.id.clone(), (rec.state, rec.state_s * 1000)))
            .collect();

        // Oldest first, so the numbers come out the same after a restart.
        chats.sort_by(|(a, _), (b, _)| a.since_s.cmp(&b.since_s).then_with(|| a.id.cmp(&b.id)));
        let ids: Vec<&str> = chats.iter().map(|(rec, _)| rec.id.as_str()).collect();
        self.names.forget_all_but(&ids);
        let mut out: Vec<AgentRecord> = Vec::with_capacity(chats.len());
        for (mut rec, title) in chats {
            rec.name = if title.is_empty() {
                self.names.name(&rec.id, rec.plain_name())
            } else {
                title
            };
            out.push(rec);
        }
        let usual = || home.join(".config").join("otherworld").join("feeds");
        out.extend(self.feeds.read_all(
            &self.cfg.feeds_dir.clone().unwrap_or_else(usual),
            self.cfg.feed_path.as_deref(),
            &self.cfg.host_id,
            &self.cfg.host_label,
            now_s,
        ));
        out
    }

    fn recent_files(&mut self, tool: Tool, home: &Path, now_s: u64) -> Vec<FoundFile> {
        let (root, depth) = tool.files(home);
        let window_s = self.cfg.needs_ttl_s.max(self.cfg.done_ttl_s).max(6 * 3600);
        let recent = |f: &FoundFile| now_s.saturating_sub(millis(f.changed) / 1000) <= window_s;
        if !self.trees.get(&root).is_some_and(Tree::is_fresh) {
            self.trees
                .insert(root.clone(), Tree::walk(&root, depth, &recent));
        }
        let mut files: Vec<FoundFile> = self
            .trees
            .get(&root)
            .into_iter()
            .flat_map(|t| &t.files)
            .filter_map(|p| FoundFile::at(p))
            .filter(recent)
            .collect();
        files.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.path.cmp(&b.path)));
        files.truncate(MAX_FILES_LOOKED_AT);
        files
    }

    fn scan_tool(
        &mut self,
        tool: Tool,
        home: &Path,
        now_s: u64,
        out: &mut Vec<(AgentRecord, String)>,
    ) {
        let mut count = 0;
        for file in self.recent_files(tool, home, now_s) {
            if count == MAX_CHATS {
                break;
            }
            if let Some(chat) = self.chat_record(tool, &file, now_s) {
                count += 1;
                out.push(chat);
            }
        }
    }

    fn chat_record(
        &mut self,
        tool: Tool,
        file: &FoundFile,
        now_s: u64,
    ) -> Option<(AgentRecord, String)> {
        let stem = file.path.file_stem()?.to_str()?.to_string();
        let id = format!("{}:{stem}", tool.id());
        let changed_ms = millis(file.changed);
        // The end of this second, so something that happened within it is not in the future.
        let now_ms = now_s * 1000 + 999;
        let limits = Limits {
            needs_ttl_s: self.cfg.needs_ttl_s,
            done_ttl_s: self.cfg.done_ttl_s,
        };
        let signal = if tool == Tool::Claude {
            self.signals.own(&stem)
        } else {
            None
        };

        let chat = self.transcripts.read(file, tool)?;
        if chat.is_helper || chat.lines == 0 {
            return None;
        }
        let mut verdict = chat.judge(changed_ms, now_ms, &limits, signal.as_ref());
        if !chat.has_conversation() && verdict.state == AgentState::Idle {
            return None; // Opened, but nothing was ever said.
        }

        let title = match chat.title() {
            _ if !self.cfg.show_titles => String::new(),
            "" if tool == Tool::Codex => self
                .codex_names
                .names
                .get(codex_id(chat, &stem))
                .filter(|name| !chat.repeats_a_prompt(name))
                .cloned()
                .unwrap_or_default(),
            title => title.to_string(),
        };
        let resume_id = if tool == Tool::Codex {
            codex_id(chat, &stem)
        } else {
            &stem
        };
        let created = file.created.map(|t| millis(t) / 1000).filter(|&s| s > 0);
        let mut rec = AgentRecord {
            id,
            host_id: self.cfg.host_id.clone(),
            host_label: self.cfg.host_label.clone(),
            project: folder_name(&chat.cwd),
            provider: tool.id().to_string(),
            model: model_label(&chat.model),
            since_s: chat.first_ts_s.or(created).unwrap_or(changed_ms / 1000),
            updated_s: changed_ms / 1000,
            runs: chat.lines,
            source: format!("local-{}", tool.id()),
            open_cmd: resume_command(cfg!(windows), tool, &chat.cwd, resume_id),
            ..AgentRecord::default()
        };
        let text = chat.text().to_string();
        let moved_ms = chat.last_moved_ms();

        // A subagent that waits makes its chat wait. Only the hooks can tell.
        let over = signal.is_some_and(|s| s.closed || s.state == AgentState::Idle)
            && matches!(verdict.state, AgentState::Done | AgentState::Idle);
        if tool == Tool::Claude && verdict.state != AgentState::Needs && !over {
            let waiting = self.signals.waiting_agents(&stem);
            let stopped: Vec<bool> = waiting
                .iter()
                .map(|(_, s)| chat.stopped_since(s.at_ms))
                .collect();
            for ((agent, ask), stopped) in waiting.into_iter().zip(stopped) {
                if !stopped && self.subagent_waits(&file.path, &agent, &ask, now_ms) {
                    let why = ask.why.unwrap_or(Why::Other);
                    verdict = Verdict {
                        state: AgentState::Needs,
                        why: Some(why),
                        activity: if why == Why::Approval {
                            verdict.activity
                        } else {
                            AgentActivity::Talk
                        },
                        began_ms: ask.at_ms,
                    };
                    break;
                }
            }
        }

        // The clock of a working chat starts when its turn began, or later, when the person last gave it what it waited for.
        if verdict.state == AgentState::Working {
            let freed_ms = match self.said.get(&rec.id) {
                Some((AgentState::Needs, _)) if moved_ms > 0 => moved_ms,
                Some((AgentState::Needs, _)) => now_ms,
                Some((AgentState::Working, since_ms)) => *since_ms,
                _ => 0,
            };
            verdict.began_ms = verdict.began_ms.max(freed_ms);
        }

        rec.state = verdict.state;
        rec.why = verdict.why;
        rec.activity = verdict.activity;
        rec.state_s = verdict.began_ms / 1000;
        rec.line = if text.is_empty() || verdict.why == Some(Why::Approval) {
            rec.plain_line().to_string()
        } else {
            text
        };
        Some((rec, title))
    }

    /// Is this ask of a subagent still open? Its own transcript lies in a folder named after the chat.
    fn subagent_waits(&mut self, chat_file: &Path, agent: &str, ask: &Signal, now_ms: u64) -> bool {
        let age = now_ms.saturating_sub(ask.at_ms);
        if ask.is_void(now_ms) || self.cfg.needs_ttl_s > 0 && age > self.cfg.needs_ttl_s * 1000 {
            return false;
        }
        let name = format!("agent-{agent}.jsonl");
        let folder = chat_file.with_extension("").join("subagents");
        let flows = fs::read_dir(folder.join("workflows"))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path());
        let file = std::iter::once(folder.clone())
            .chain(flows)
            .find_map(|folder| FoundFile::at(&folder.join(&name)));
        match file {
            Some(file) => {
                let changed_ms = millis(file.changed);
                self.transcripts
                    .read(&file, Tool::Claude)
                    .is_some_and(|chat| chat.still_holds(ask, changed_ms, now_ms))
            }
            None => age <= UNSEEN_ASK_MS,
        }
    }
}

/// The id Codex itself uses. It is also the end of the file name.
fn codex_id<'a>(chat: &'a Transcript, stem: &'a str) -> &'a str {
    if !chat.session_id.is_empty() {
        return &chat.session_id;
    }
    stem.len()
        .checked_sub(36)
        .and_then(|at| stem.get(at..))
        .unwrap_or(stem)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::AgentState::{Done, Idle, Needs, Working};
    use crate::prove::TempFolder;

    /// 2026-12-19 17:06:40 UTC.
    const NOW: u64 = 1_797_700_000;
    const DAY: u64 = 1_797_638_400;

    /// A made-up home folder, and a scanner that looks at it.
    struct Home {
        dir: TempFolder,
        scanner: LocalScanner,
    }

    impl Home {
        fn new(show_text: bool) -> Self {
            let dir = TempFolder::new("scan");
            let scanner = scanner_for(dir.path(), show_text);
            Self { dir, scanner }
        }

        fn write(&self, place: &str, age_s: u64, text: &str) -> PathBuf {
            let path = self.dir.path().join(place);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            set_age(&path, age_s);
            path
        }

        fn claude(&self, id: &str, age_s: u64, text: &str) -> PathBuf {
            self.write(&format!(".claude/projects/-x-app/{id}.jsonl"), age_s, text)
        }

        fn codex(&self, id: &str, age_s: u64, text: &str) -> PathBuf {
            self.write(
                &format!(".codex/sessions/2026/12/19/rollout-{id}.jsonl"),
                age_s,
                text,
            )
        }

        fn signal(&self, agent: Option<&str>, state: AgentState, why: Option<Why>, age_s: u64) {
            let signal = Signal::new(state, why, (NOW - age_s) * 1000);
            signals::write(&signals::folder(self.dir.path()), "chat", agent, signal).unwrap();
        }

        fn scan(&mut self) -> Vec<AgentRecord> {
            self.scanner.scan(NOW)
        }

        fn one(&mut self) -> AgentRecord {
            let mut found = self.scan();
            assert_eq!(found.len(), 1, "{found:?}");
            found.remove(0)
        }

        /// Name of every chat, by its id.
        fn names(&mut self) -> Vec<(String, String)> {
            let mut names: Vec<_> = self.scan().into_iter().map(|r| (r.id, r.name)).collect();
            names.sort();
            names
        }
    }

    fn scanner_for(home: &Path, show_text: bool) -> LocalScanner {
        LocalScanner::new(ScanConfig {
            home: Some(home.to_path_buf()),
            host_id: "desk".into(),
            host_label: "Desk".into(),
            feeds_dir: None,
            feed_path: None,
            show_text,
            show_titles: true,
            needs_ttl_s: 14_400,
            done_ttl_s: 1800,
        })
    }

    fn set_age(path: &Path, age_s: u64) {
        let file = File::options().write(true).open(path).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(NOW - age_s))
            .unwrap();
    }

    fn append(path: &Path, age_s: u64, text: &str) {
        use std::io::Write;
        File::options()
            .append(true)
            .open(path)
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        set_age(path, age_s);
    }

    /// The file system notes the time of a folder in steps. This makes sure the next change counts as a new one.
    fn let_the_clock_move() {
        std::thread::sleep(Duration::from_millis(30));
    }

    fn iso(age_s: u64) -> String {
        let s = NOW - age_s - DAY;
        format!(
            "2026-12-19T{:02}:{:02}:{:02}Z",
            s / 3600,
            s / 60 % 60,
            s % 60
        )
    }

    fn prompt(age_s: u64, folder: &str, mode: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{}","cwd":"{folder}","permissionMode":"{mode}","message":{{"role":"user","content":"go"}}}}"#,
            iso(age_s)
        ) + "\n"
    }

    fn says(age_s: u64, text: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","model":"claude-opus-5-6","stop_reason":"end_turn","content":[{{"type":"text","text":"{text}"}}]}}}}"#,
            iso(age_s)
        ) + "\n"
    }

    fn calls(age_s: u64, id: &str, tool: &str) -> String {
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"m-{id}","model":"claude-opus-5-6","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{}}}}]}}}}"#,
            iso(age_s)
        ) + "\n"
    }

    fn answers(age_s: u64, id: &str) -> String {
        format!(
            r#"{{"type":"user","timestamp":"{}","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"ok"}}]}}}}"#,
            iso(age_s)
        ) + "\n"
    }

    fn codex_meta(id: &str, more: &str) -> String {
        format!(
            r#"{{"timestamp":"{}","type":"session_meta","payload":{{"id":"{id}","cwd":"/x/app"{more}}}}}"#,
            iso(900)
        ) + "\n"
    }

    const CODEX_DONE: &str = concat!(
        r#"{"type":"event_msg","payload":{"type":"task_started"}}"#,
        "\n",
        r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#,
        "\n"
    );

    // Lines in the short form of older versions, without times and without the mode of the chat.

    fn old_block(content: &str) -> String {
        format!(
            r#"{{"type":"assistant","cwd":"/x/app","message":{{"role":"assistant","content":[{content}]}}}}"#
        ) + "\n"
    }

    fn old_call(id: &str, tool: &str) -> String {
        format!(r#"{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{}}}}"#)
    }

    fn old_user(more: &str, content: &str) -> String {
        format!(
            r#"{{"type":"user"{more},"cwd":"/x/app","message":{{"role":"user","content":{content}}}}}"#
        ) + "\n"
    }

    fn old_result(id: &str, more: &str) -> String {
        old_user(
            "",
            &format!(r#"[{{"type":"tool_result","tool_use_id":"{id}"{more},"content":"ok"}}]"#),
        )
    }

    #[test]
    fn chats_of_older_versions_are_understood() {
        let bash = old_block(&old_call("t1", "Bash"));
        let two =
            |a: &str, b: &str| old_block(&format!("{},{}", old_call("t1", a), old_call("t2", b)));
        let text = |t: &str| old_block(&format!(r#"{{"type":"text","text":"{t}"}}"#));
        let ask = old_block(&old_call("t1", "AskUserQuestion"));
        let codex =
            |payload: &str| format!(r#"{{"type":"response_item","payload":{payload}}}"#) + "\n";
        let codex_call = codex(r#"{"type":"function_call","call_id":"c1","name":"shell"}"#);
        let codex_end = codex(r#"{"type":"function_call_output","call_id":"c1"}"#)
            + &codex(r#"{"type":"message","role":"assistant"}"#)
            + "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n";
        let big = format!(r#","more":"{}""#, "z".repeat(60_000));
        let recovered = bash.clone()
            + &old_result("t1", r#","is_error":true"#)
            + &old_block(&old_call("t2", "Bash"))
            + &old_result("t2", "")
            + &text("All done.");

        let cases: Vec<(&str, String, u64, AgentState)> = vec![
            ("claude", bash.clone(), 60, Working),
            ("claude", bash.clone(), 31 * 60, Needs),
            ("claude", old_block(&old_call("t1", "Agent")), 180, Working),
            (
                "claude",
                two("AskUserQuestion", "Read") + &old_result("t2", ""),
                120,
                Needs,
            ),
            (
                "claude",
                two("Bash", "Read") + &old_result("t2", ""),
                120,
                Needs,
            ),
            ("claude", recovered, 120, Done),
            (
                "claude",
                ask.clone() + &old_user(r#","isMeta":true"#, "\"a note\""),
                120,
                Needs,
            ),
            (
                "claude",
                ask + &old_user("", "\"skip that and do X\"") + &text("done X"),
                120,
                Done,
            ),
            (
                "claude",
                text("First turn done.") + &old_user("", "\"Now the parser\""),
                100,
                Working,
            ),
            ("claude", bash + &old_result("t1", &big), 2, Working),
            (
                "codex",
                codex(r#"{"type":"function_call","call_id":"c1","name":"wait_agent"}"#),
                180,
                Working,
            ),
            (
                "codex",
                codex(r#"{"type":"custom_tool_call","call_id":"cx-1","name":"exec"}"#),
                120,
                Needs,
            ),
            ("codex", codex_call + &codex_end, 120, Done),
        ];
        for (tool, lines, age, expected) in cases {
            let mut home = Home::new(false);
            match tool {
                "claude" => home.claude("chat", age, &lines),
                _ => home.codex("chat", age, &lines),
            };
            let rec = home.one();
            let about = &lines[..lines.len().min(600)];
            assert_eq!(
                (rec.state, rec.provider.as_str()),
                (expected, tool),
                "{age} s: {about}"
            );
        }
    }

    #[test]
    fn a_record_says_what_the_screen_needs() {
        let mut home = Home::new(false);
        let lines =
            prompt(300, "/x/demo-api", "default") + &calls(45, "t1", "Edit") + &answers(40, "t1");
        home.claude("chat", 40, &lines);
        let rec = home.one();
        assert_eq!(
            (rec.id.as_str(), rec.name.as_str(), rec.project.as_str()),
            ("claude:chat", "demo-api", "demo-api")
        );
        assert_eq!(
            (rec.host_id.as_str(), rec.host_label.as_str()),
            ("desk", "Desk")
        );
        assert_eq!(
            (rec.model.as_str(), rec.source.as_str()),
            ("Opus 5.6", "local-claude")
        );
        assert_eq!(
            (rec.state, rec.why, rec.state_s),
            (Working, None, NOW - 300)
        );
        assert_eq!(
            (rec.since_s, rec.updated_s, rec.runs),
            (NOW - 300, NOW - 40, 3)
        );
        #[cfg(not(windows))]
        assert_eq!(rec.open_cmd, "cd '/x/demo-api' && claude --resume chat");
        #[cfg(windows)]
        assert_eq!(
            rec.open_cmd,
            "cd -LiteralPath '/x/demo-api'; claude --resume chat"
        );
    }

    #[test]
    fn a_long_chat_has_many_runs() {
        let mut home = Home::new(false);
        let line = old_block(&format!(
            r#"{{"type":"text","text":"{}"}}"#,
            "y".repeat(900)
        ));
        home.claude("chat", 2, &line.repeat(500));
        let rec = home.one();
        assert_eq!((rec.runs, rec.tier()), (500, 4));
    }

    #[test]
    fn a_half_written_line_is_read_when_it_is_whole() {
        let mut home = Home::new(false);
        let ask = calls(20, "a1", "AskUserQuestion");
        let (half, rest) = ask.split_at(60);
        let file = home.claude("chat", 120, &(says(600, "hi") + "\n" + half));
        let rec = home.one();
        assert_eq!((rec.state, rec.runs, rec.since_s), (Done, 1, NOW - 600));
        append(&file, 10, rest);
        let rec = home.one();
        assert_eq!(
            (rec.state, rec.why, rec.runs),
            (Needs, Some(Why::Question), 2)
        );
        assert_eq!((rec.since_s, rec.state_s), (NOW - 600, NOW - 20));
    }

    #[test]
    fn unchanged_files_are_not_read_again_and_grown_ones_only_at_the_end() {
        let mut home = Home::new(false);
        let before = prompt(300, "/x/aaa", "default") + &says(200, "Done.");
        let file = home.claude("chat", 200, &before);
        assert_eq!(home.one().project, "aaa");
        // Same length and same time, so nobody has a reason to look inside.
        fs::write(&file, before.replace("/x/aaa", "/x/bbb")).unwrap();
        set_age(&file, 200);
        assert_eq!(home.one().project, "aaa");
        // It grew: only the new line is read.
        append(&file, 100, &calls(100, "a1", "AskUserQuestion"));
        let rec = home.one();
        assert_eq!(
            (rec.project.as_str(), rec.state, rec.runs),
            ("aaa", Needs, 3)
        );
        // It got shorter, so it is another file under the same name.
        home.claude("chat", 50, &prompt(50, "/x/ccc", "default"));
        let rec = home.one();
        assert_eq!(
            (rec.project.as_str(), rec.state, rec.runs),
            ("ccc", Working, 1)
        );
        // The same when it is longer, but the place we stopped at is in the middle of a line now.
        home.claude(
            "chat",
            40,
            &(prompt(50, "/x/a-much-longer-name", "default") + &says(40, "Done.")),
        );
        let rec = home.one();
        assert_eq!((rec.project.as_str(), rec.runs), ("a-much-longer-name", 2));
    }

    #[test]
    #[cfg(unix)]
    fn an_unchanged_file_is_not_even_opened() {
        use std::os::unix::fs::PermissionsExt;
        let mut home = Home::new(false);
        let file = home.claude("chat", 100, &says(100, "Done."));
        assert_eq!(home.one().state, Done);
        // From now on nobody may read it. That changes nothing, because nobody tries.
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        assert_eq!(home.one().state, Done);
    }

    #[test]
    fn a_new_chat_shows_at_once_and_an_old_one_soon_after_it_goes_on() {
        let mut home = Home::new(false);
        home.claude("first", 60, &says(60, "Done."));
        let old = home.claude("old", 90_000, &old_block(r#"{"type":"text","text":"hi"}"#));
        assert_eq!(home.names().len(), 1);
        let_the_clock_move();
        home.claude("second", 30, &says(30, "Done."));
        assert_eq!(home.names().len(), 2);
        let_the_clock_move();
        home.write(
            ".claude/projects/-x-new/third.jsonl",
            20,
            &says(20, "Done."),
        );
        assert_eq!(
            home.names().len(),
            3,
            "in a folder that was not there before"
        );

        append(&old, 10, &says(10, "Done."));
        home.names();
        for tree in home.scanner.trees.values_mut() {
            if let Some(earlier) = tree.walked.checked_sub(WALK_EVERY) {
                tree.walked = earlier;
            }
        }
        assert_eq!(home.names().len(), 4);
    }

    #[test]
    fn only_the_newest_chats_are_shown_and_only_real_ones() {
        let mut home = Home::new(false);
        for n in 0..MAX_CHATS as u64 + 5 {
            home.claude(&format!("c{n:02}"), 100 + n, &says(100 + n, "Done."));
        }
        // None of these is a chat, though some are newer than all others.
        home.claude("empty", 1, "");
        home.claude(
            "notes",
            1,
            "{\"type\":\"last-prompt\",\"lastPrompt\":\"x\",\"sessionId\":\"notes\"}\n",
        );
        home.claude("broken", 1, "not json\n");
        home.write(
            ".claude/projects/-x-app/c00/subagents/agent-1.jsonl",
            1,
            &says(1, "Done."),
        );
        home.write(".claude/projects/-x-app/readme.txt", 1, "x");
        let names = home.names();
        assert_eq!(names.len(), MAX_CHATS);
        assert_eq!(
            (names[0].0.as_str(), names[MAX_CHATS - 1].0.as_str()),
            ("claude:c00", "claude:c39")
        );
    }

    #[test]
    fn chats_without_a_title_keep_their_number() {
        let mut home = Home::new(false);
        let chat = |age| prompt(age, "/x/app", "default");
        home.claude("a", 100, &chat(900));
        home.claude("b", 10, &chat(800));
        let third = home.claude("c", 50, &chat(700));
        home.write(
            ".claude/projects/-y-app/d.jsonl",
            50,
            &prompt(950, "/y/other", "default"),
        );
        let named = |list: &[(&str, &str)]| -> Vec<(String, String)> {
            list.iter()
                .map(|(id, name)| (format!("claude:{id}"), name.to_string()))
                .collect()
        };
        assert_eq!(
            home.names(),
            named(&[("a", "app"), ("b", "app 2"), ("c", "app 3"), ("d", "other")])
        );
        // Which one spoke last changes nothing.
        append(&third, 1, &says(1, "Done."));
        assert_eq!(
            home.names(),
            named(&[("a", "app"), ("b", "app 2"), ("c", "app 3"), ("d", "other")])
        );
        // One goes. The others stay what they were, and a new one takes the free number.
        let_the_clock_move();
        fs::remove_file(home.dir.path().join(".claude/projects/-x-app/a.jsonl")).unwrap();
        assert_eq!(
            home.names(),
            named(&[("b", "app 2"), ("c", "app 3"), ("d", "other")])
        );
        let_the_clock_move();
        home.claude("e", 5, &chat(5));
        assert_eq!(
            home.names(),
            named(&[("b", "app 2"), ("c", "app 3"), ("d", "other"), ("e", "app")])
        );
        // A title wins, and gives the number back.
        append(
            &third,
            0,
            "{\"type\":\"ai-title\",\"aiTitle\":\"Fix the build\",\"sessionId\":\"c\"}\n",
        );
        assert_eq!(home.names()[1].1, "Fix the build");
        // No folder either.
        let_the_clock_move();
        home.claude("f", 3, &says(3, "Done."));
        assert_eq!(home.names()[4].1, "Claude Code");
    }

    #[test]
    fn folder_names_of_every_kind_of_system() {
        for (cwd, name) in [
            ("/x/app", "app"),
            ("/x/app/", "app"),
            ("/", ""),
            ("", ""),
            (r"C:\projects\app", "app"),
            (r"C:\projects\app\", "app"),
            (r"C:/projects/app", "app"),
            (r"/x/odd\name", r"odd\name"),
            ("/x/two words", "two words"),
        ] {
            assert_eq!(folder_name(cwd), name, "{cwd}");
        }
    }

    #[test]
    fn codex_chats_have_the_names_codex_gave_them() {
        let id = "01234567-89ab-7cde-8f01-23456789abcd";
        let mut home = Home::new(false);
        let rollout = home.codex(
            &format!("2026-12-19T10-00-00-{id}"),
            60,
            &(codex_meta(id, r#","source":"cli""#) + CODEX_DONE),
        );
        assert_eq!(home.one().name, "app");
        let index = |name: &str| {
            format!(r#"{{"id":"{id}","thread_name":"{name}","updated_at":"x"}}"#) + "\n"
        };
        let list = home.write(
            ".codex/session_index.jsonl",
            60,
            &(index("First name") + "half a li"),
        );
        assert_eq!(home.one().name, "First name");
        append(&list, 30, &("ne\n".to_string() + &index("Better name")));
        let rec = home.one();
        assert_eq!(rec.name, "Better name");
        assert!(
            rec.open_cmd.ends_with(&format!("codex resume {id}")),
            "{}",
            rec.open_cmd
        );
        // Some programs just take the first prompt for a name.
        append(&list, 20, &index("Fix the login page"));
        assert_eq!(home.one().name, "Fix the login page");
        append(
            &rollout,
            10,
            "{\"type\":\"event_msg\",\"payload\":{\"type\":\"user_message\",\"message\":\"Fix the login page\"}}\n",
        );
        assert_eq!(home.one().name, "app");
        fs::remove_file(list).unwrap();
        assert_eq!(home.one().name, "app");
        // Without the first line, the id is still in the name of the file.
        let mut home = Home::new(false);
        home.write(".codex/session_index.jsonl", 60, &index("By file name"));
        home.codex(&format!("2026-12-19T10-00-00-{id}"), 60, CODEX_DONE);
        assert_eq!(home.one().name, "By file name");
    }

    #[test]
    fn with_titles_off_a_chat_is_called_after_its_project() {
        let id = "01234567-89ab-7cde-8f01-23456789abcd";
        for show_text in [false, true] {
            let mut home = Home::new(show_text);
            let title = r#"{"type":"custom-title","customTitle":"Fix the build"}"#.to_string();
            let lines = prompt(900, "/x/app", "default") + &title + "\n";
            home.claude("chat", 60, &lines);
            home.codex(id, 60, &(codex_meta(id, "") + CODEX_DONE));
            let index = format!(r#"{{"id":"{id}","thread_name":"Better name"}}"#) + "\n";
            home.write(".codex/session_index.jsonl", 60, &index);
            let names = |home: &mut Home| -> Vec<String> {
                home.names().into_iter().map(|(_, name)| name).collect()
            };
            assert_eq!(names(&mut home), ["Fix the build", "Better name"]);
            home.scanner.cfg.show_titles = false;
            assert_eq!(names(&mut home), ["app", "app 2"]);
        }
    }

    #[test]
    fn helpers_of_codex_are_not_chats() {
        let mut home = Home::new(false);
        home.codex(
            "a",
            60,
            &(codex_meta("a", r#","source":"cli""#) + CODEX_DONE),
        );
        let helper = codex_meta(
            "b",
            r#","source":{"subagent":{"thread_spawn":{"depth":1}}}"#,
        ) + CODEX_DONE;
        let file = home.codex("b", 5, &helper);
        assert_eq!(home.one().id, "codex:rollout-a");
        append(&file, 1, CODEX_DONE);
        assert_eq!(home.one().id, "codex:rollout-a");
    }

    #[test]
    fn a_very_long_file_is_read_at_both_ends() {
        const MB: usize = 1024 * 1024;
        let filler = |bytes: usize| {
            let line = answers(500, "x").replace("\"ok\"", &format!("\"{}\"", "z".repeat(20_000)));
            line.repeat(bytes / line.len() + 1)
        };
        let start = |mode: &str| {
            prompt(9000, "/x/app", mode)
                + "{\"type\":\"ai-title\",\"aiTitle\":\"The big one\",\"sessionId\":\"s\"}\n"
        };
        let changes = |from: &str, to: &str| {
            start(from) + &filler(3 * MB) + &prompt(600, "/x/app", to) + &filler(2 * MB)
        };
        let bash = calls(300, "t1", "Bash");
        for (text, expected, about) in [
            (
                start("bypassPermissions") + &filler(5 * MB),
                Working,
                "only the start knows the mode",
            ),
            (
                changes("bypassPermissions", "default"),
                Needs,
                "a newer mode lies in the part that was skipped",
            ),
            (
                changes("default", "bypassPermissions"),
                Working,
                "the same the other way round",
            ),
            (start("default") + &filler(5 * MB), Needs, "it asks"),
        ] {
            let text = text + &bash;
            let mut home = Home::new(false);
            let file = home.claude("chat", 300, &text);
            let rec = home.one();
            assert_eq!(
                (rec.state, rec.name.as_str(), rec.since_s),
                (expected, "The big one", NOW - 9000),
                "{about}"
            );
            let lines = text.lines().count() as u32;
            assert!(
                (lines * 2 / 3..=lines * 3 / 2).contains(&rec.runs),
                "{} is not about {lines}",
                rec.runs
            );
            append(&file, 5, &(answers(100, "t1") + &says(60, "Which one?")));
            let after = home.one();
            assert_eq!(
                (after.state, after.why, after.runs),
                (Needs, Some(Why::Question), rec.runs + 2),
                "{about}"
            );
        }
        // The last lines alone are bigger than the piece that is read at first.
        let mut home = Home::new(false);
        let picture = answers(400, "t0").replace("\"ok\"", &format!("\"{}\"", "z".repeat(3 * MB)));
        let notes = "{\"type\":\"file-history-snapshot\",\"snapshot\":{}}\n".repeat(12_000);
        home.claude(
            "chat",
            60,
            &(start("default") + &picture + &filler(MB) + &says(400, "Shall I?") + &notes),
        );
        let rec = home.one();
        assert_eq!((rec.state, rec.why), (Needs, Some(Why::Question)));
    }

    #[test]
    fn the_wait_of_a_subagent_is_the_wait_of_its_chat() {
        let mut home = Home::new(false);
        let chat = home.claude(
            "chat",
            100,
            &(prompt(600, "/x/app", "default") + &calls(500, "a1", "Agent")),
        );
        assert_eq!(home.one().state, Working);
        home.signal(Some("helper"), Needs, Some(Why::Approval), 90);
        let rec = home.one();
        assert_eq!(
            (rec.state, rec.why, rec.state_s),
            (Needs, Some(Why::Approval), NOW - 90),
            "its own file is not there"
        );
        home.signal(Some("helper"), Needs, Some(Why::Approval), 700);
        assert_eq!(
            home.one().state,
            Working,
            "without that file, nobody believes it for long"
        );

        for (age_s, expected) in [(10, Needs), (20, Working)] {
            let ask = Signal {
                unsure: true,
                ..Signal::new(Needs, Some(Why::Approval), (NOW - age_s) * 1000)
            };
            let folder = signals::folder(home.dir.path());
            signals::write(&folder, "chat", Some("helper"), ask).unwrap();
            assert_eq!(home.one().state, expected, "nobody confirmed it: {age_s}");
        }

        // With its file we know how it went on.
        for place in [
            "subagents/agent-helper.jsonl",
            "subagents/workflows/wf_1/agent-helper.jsonl",
        ] {
            let place = format!(".claude/projects/-x-app/chat/{place}");
            home.signal(Some("helper"), Needs, Some(Why::Approval), 700);
            let file = home.write(&place, 701, &calls(701, "t1", "Bash"));
            let rec = home.one();
            assert_eq!((rec.state, rec.state_s), (Needs, NOW - 700));
            append(&file, 80, &answers(80, "t1"));
            assert_eq!(home.one().state, Working);
            fs::remove_file(file).unwrap();
        }

        // Nobody waits in a chat that was stopped or left.
        home.signal(Some("helper"), Needs, Some(Why::Approval), 90);
        assert_eq!(home.one().state, Needs);
        let stop =
            prompt(80, "/x/app", "default").replace("\"go\"", "\"[Request interrupted by user]\"");
        append(&chat, 80, &stop);
        assert_eq!(home.one().state, Done);
        home.signal(None, Idle, None, 70);
        assert_eq!(home.one().state, Idle);
    }

    #[test]
    fn work_counts_from_the_answer() {
        let mut home = Home::new(false);
        let file = home.claude(
            "chat",
            400,
            &(prompt(600, "/x/app", "default") + &calls(400, "t1", "Bash")),
        );
        let rec = home.one();
        assert_eq!(
            (rec.state, rec.why, rec.state_s),
            (Needs, Some(Why::Approval), NOW - 400)
        );
        append(&file, 50, &answers(50, "t1"));
        let rec = home.one();
        assert_eq!(
            (rec.state, rec.state_s),
            (Working, NOW - 50),
            "not from the start of the turn"
        );
        append(&file, 20, &calls(20, "t2", "Edit"));
        let rec = home.one();
        assert_eq!(
            (rec.state, rec.state_s, rec.activity),
            (Working, NOW - 50, AgentActivity::Edit)
        );
    }

    #[test]
    fn text_shows_only_when_it_was_asked_for() {
        let lines = prompt(60, "/x/app", "default").replace("\"go\"", "\"MARK in a prompt\"")
            + &says(30, "MARK in a reply.");
        for show_text in [false, true] {
            let mut home = Home::new(show_text);
            home.claude("chat", 30, &lines);
            let rec = home.one();
            assert_eq!(rec.name, "app");
            assert_eq!(
                rec.line,
                if show_text {
                    "MARK in a reply."
                } else {
                    "Finished"
                }
            );
        }
    }

    #[test]
    fn no_home_means_nothing_to_look_at() {
        let mut scanner = scanner_for(Path::new("no-such-home"), false);
        assert!(scanner.scan(NOW).is_empty());
        scanner.cfg.home = None;
        assert!(scanner.scan(NOW).is_empty());
    }

    #[test]
    fn the_command_brings_the_right_chat_back() {
        let make = resume_command;
        assert_eq!(
            make(false, Tool::Claude, "/x/app", "abc-1"),
            "cd '/x/app' && claude --resume abc-1"
        );
        assert_eq!(
            make(false, Tool::Codex, "/x/it's", "abc-1"),
            r"cd '/x/it'\''s' && codex resume abc-1"
        );
        assert_eq!(
            make(true, Tool::Claude, r"C:\it's", "abc-1"),
            r"cd -LiteralPath 'C:\it''s'; claude --resume abc-1"
        );
        assert_eq!(
            make(true, Tool::Codex, "C:\\it\u{2019}s", "abc-1"),
            "cd -LiteralPath 'C:\\it\u{2019}\u{2019}s'; codex resume abc-1"
        );
        for (cwd, id) in [
            ("", "abc-1"),
            ("/x", ""),
            ("/x", "a b"),
            ("/x", "a;b"),
            ("/x", "--help"),
            ("/x", "$(id)"),
            ("/x\n/y", "abc-1"),
            ("/x\u{202e}y", "abc-1"),
        ] {
            assert_eq!(make(false, Tool::Claude, cwd, id), "", "{cwd:?} {id:?}");
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_real_shell_ends_up_in_the_right_folder() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempFolder::new("resume");
        let tools = temp.path().join("tools");
        fs::create_dir(&tools).unwrap();
        for tool in ["claude", "codex"] {
            let path = tools.join(tool);
            fs::write(
                &path,
                format!("#!/bin/sh\nprintf '%s|' \"{tool}\" \"$@\"\npwd\n"),
            )
            .unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let base = temp.path().canonicalize().unwrap();
        let odd = [
            "$(touch hacked)",
            "`touch hacked`",
            "a\"b",
            "a;b&&c|d",
            "-n",
            "ü 🚀",
            "a\\b",
            "*",
            "~",
            "''",
        ];
        for name in ["plain", "two words", "it's"].into_iter().chain(odd) {
            let folder = base.join(name);
            fs::create_dir(&folder).unwrap();
            let cwd = folder.to_str().unwrap();
            for (tool, expected) in [
                (Tool::Claude, "claude|--resume|abc-1|"),
                (Tool::Codex, "codex|resume|abc-1|"),
            ] {
                let out = std::process::Command::new("sh")
                    .args(["-c", &resume_command(false, tool, cwd, "abc-1")])
                    .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
                    .current_dir(&base)
                    .output()
                    .unwrap();
                assert_eq!(
                    String::from_utf8_lossy(&out.stdout),
                    format!("{expected}{cwd}\n"),
                    "{name}"
                );
            }
        }
        assert!(!base.join("hacked").exists());
    }

    /// Not a check, a measurement. `cargo test --release -- --ignored --nocapture how_long_one_look_takes`
    #[test]
    #[ignore = "writes 400 MB into the temp folder"]
    fn how_long_one_look_takes() {
        const CHATS: usize = 40;
        const OLD_CHATS: usize = 2000;
        for mb in [3.9, 10.0] {
            let mut home = Home::new(false);
            let mut files = Vec::new();
            for n in 0..CHATS {
                // The usual mix: many short lines, some with a whole file in them.
                let mut text = if n % 4 == 0 {
                    codex_meta("c", r#","source":"cli""#)
                } else {
                    prompt(9000, "/x/app", "default")
                };
                let mut step = 0;
                while (text.len() as f64) < mb * 1024.0 * 1024.0 {
                    step += 1;
                    let output = "a line of code \\n".repeat(20 + (step * 37) % 900);
                    if n % 4 == 0 {
                        text += &format!(
                            r#"{{"timestamp":"{}","type":"response_item","payload":{{"type":"function_call","call_id":"r{step}","name":"exec_command","arguments":"{{}}"}}}}"#,
                            iso(500)
                        );
                        text += &format!(
                            "\n{{\"timestamp\":\"{}\",\"type\":\"response_item\",\"payload\":{{\"type\":\"function_call_output\",\"call_id\":\"r{step}\",\"output\":\"{output}\"}}}}\n",
                            iso(500)
                        );
                    } else {
                        let id = format!("t{step}");
                        text += &calls(500, &id, "Read");
                        text += &answers(500, &id).replace("\"ok\"", &format!("\"{output}\""));
                    }
                }
                let id = format!("big-{n}");
                files.push(if n % 4 == 0 {
                    home.codex(&id, 60, &text)
                } else {
                    home.claude(&id, 60, &text)
                });
            }
            for n in 0..OLD_CHATS {
                let place = format!(".claude/projects/-x-old-{}/old-{n}.jsonl", n / 20);
                home.write(&place, 80_000, &prompt(60_000, "/x/old", "default"));
            }

            let mut look = |before: &dyn Fn(), rounds: usize, walk: bool| {
                let mut times: Vec<Duration> = (0..rounds)
                    .map(|_| {
                        before();
                        if walk {
                            home.scanner.trees.clear();
                        }
                        let start = Instant::now();
                        let found = home.scanner.scan(NOW);
                        let took = start.elapsed();
                        assert_eq!(found.len(), CHATS);
                        took
                    })
                    .collect();
                times.sort();
                times[rounds / 2]
            };
            let nothing = || {};
            let one_line = || {
                for file in &files {
                    let line = "{\"type\":\"system\",\"timestamp\":\"2026-12-19T17:00:00Z\"}\n";
                    append(file, 60, line);
                }
            };
            let first = look(&nothing, 1, false);
            let same = look(&nothing, 21, false);
            let grown = look(&one_line, 21, false);
            let walked = look(&nothing, 21, true);
            println!(
                "{CHATS} chats of {mb} MB beside {OLD_CHATS} old ones: first look {first:.1?}, nothing new {same:.2?}, \
                 one new line in each {grown:.2?}, with a walk through all folders {walked:.2?}"
            );
        }
    }

    #[test]
    #[cfg(unix)]
    fn a_linked_folder_is_looked_at_too() {
        let mut home = Home::new(false);
        let real = home.write("elsewhere/-x-app/chat.jsonl", 60, &says(60, "Done."));
        fs::create_dir_all(home.dir.path().join(".claude")).unwrap();
        let elsewhere = real.parent().unwrap().parent().unwrap();
        std::os::unix::fs::symlink(elsewhere, home.dir.path().join(".claude/projects")).unwrap();
        assert_eq!(home.one().id, "claude:chat");
    }
}
