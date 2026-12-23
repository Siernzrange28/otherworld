//! Exact alerts from Claude Code.
//!
//! `otherworld hook` is a Claude Code hook (https://code.claude.com/docs/en/hooks). Claude Code runs it when something
//! happens and hands it one JSON object. It writes a tiny signal file (a state, a reason, a time) and is gone. It never prints,
//! because Claude Code would read that, and it never fails, because that would get in the way of the person's work.
//!
//! The second half puts the hook into `~/.claude/settings.json` and takes it out again. That file belongs to the person, so it
//! is not written anew from parsed values. Only our own entries are cut in or out, and every other byte stays as it was.

use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crate::json::{self, JsonVal};
use crate::model::{AgentState, Why};
use crate::sources::local::home_dir;
use crate::sources::partial::text_pairs;
use crate::sources::signals::{self, Signal};

// -------------------------------------------------------------------- what happened

/// An event can hold a whole file. Everything is read, so Claude Code never writes into a closed pipe, but only this much of
/// it is looked at.
const MAX_EVENT_BYTES: usize = 1024 * 1024;
const READ_LIMIT: Duration = Duration::from_secs(2);

#[derive(Debug, Default, PartialEq)]
struct Event {
    name: String,
    session: String,
    /// Set when it happened inside a subagent.
    agent: Option<String>,
    tool: String,
    notification: String,
    reason: String,
    /// The turn is over, but a helper it started still works for this chat.
    helper_busy: bool,
}

/// Reads one hook event from stdin and notes what it means. Always fine, always silent.
pub fn run_hook() -> Result<(), String> {
    let at_ms = signals::now_ms();
    if io::stdin().is_terminal() {
        return Ok(()); // Somebody typed the command to see what it does.
    }
    std::panic::set_hook(Box::new(|_| {}));
    let _ = std::panic::catch_unwind(|| {
        if let (Some(home), Some(raw)) = (home_dir(), read_stdin()) {
            let _ = take_event(&home, &raw, at_ms);
        }
    });
    Ok(())
}

/// Reads until the end, or gives up after a moment.
fn read_stdin() -> Option<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut stdin = io::stdin().lock();
        let mut kept = Vec::new();
        let mut buf = [0u8; 64 * 1024];
        while let Ok(n) = stdin.read(&mut buf) {
            if n == 0 {
                break;
            }
            let room = MAX_EVENT_BYTES.saturating_sub(kept.len());
            kept.extend_from_slice(&buf[..n.min(room)]);
        }
        let _ = send.send(kept);
    });
    receive.recv_timeout(READ_LIMIT).ok()
}

/// Notes what one event means. `at_ms` is when it happened.
pub fn take_event(home: &Path, raw: &[u8], at_ms: u64) -> io::Result<()> {
    let event = read_event(&String::from_utf8_lossy(raw));
    if signals::plain_id(&event.session).is_none() {
        return Ok(());
    }
    let folder = signals::folder(home);
    let agent = event.agent.as_deref();
    if event.notification == "permission_prompt"
        && signals::confirm_ask(&folder, &event.session, agent, at_ms)?
    {
        return Ok(());
    }
    let Some(signal) = meaning(&event, at_ms) else {
        return Ok(());
    };
    // Two hooks can run at the same moment. The later event counts, whichever is written last.
    if signals::read(&folder, &event.session, agent).is_some_and(|old| old.at_ms > at_ms) {
        return Ok(());
    }
    signals::write(&folder, &event.session, agent, signal)?;
    if event.name == "SessionEnd" {
        for (path, _) in signals::subagents(&folder, &event.session) {
            let _ = fs::remove_file(path);
        }
    }
    Ok(())
}

fn read_event(raw: &str) -> Event {
    let mut event = Event::default();
    let mut take = |key: &str, value: &str| match key {
        "hook_event_name" => event.name = value.to_string(),
        "session_id" => event.session = value.to_string(),
        "agent_id" if !value.is_empty() => event.agent = Some(value.to_string()),
        "tool_name" => event.tool = value.to_string(),
        "notification_type" => event.notification = value.to_string(),
        "reason" => event.reason = value.to_string(),
        _ => {}
    };
    match json::parse(raw.trim()) {
        Ok(v) => {
            if let JsonVal::Obj(fields) = &v {
                for (key, value) in fields {
                    take(key, value.as_str().unwrap_or(""));
                }
            }
            let tasks = v
                .get("background_tasks")
                .and_then(JsonVal::as_arr)
                .unwrap_or_default();
            // A shell or a monitor in the background can run for days. The others come back with a result.
            event.helper_busy = tasks.iter().any(|t| {
                let kind = t
                    .get("type")
                    .and_then(JsonVal::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let over = matches!(
                    t.get("status").and_then(JsonVal::as_str),
                    Some("completed" | "failed" | "killed" | "stopped")
                );
                !over && !kind.is_empty() && kind != "shell" && kind != "monitor"
            });
        }
        // Too long to keep, or not quite JSON. The short fields at the start still tell enough.
        Err(_) => text_pairs(raw)
            .filter(|p| p.depth == 1)
            .for_each(|p| take(p.key, p.value)),
    }
    event
}

fn meaning(event: &Event, at_ms: u64) -> Option<Signal> {
    let says = |state: AgentState, why: Option<Why>| Some(Signal::new(state, why, at_ms));
    match event.name.as_str() {
        "PermissionRequest" => {
            let why = match event.tool.as_str() {
                "AskUserQuestion" => Why::Question,
                "ExitPlanMode" => Why::Plan,
                _ => Why::Approval,
            };
            Some(Signal {
                unsure: true,
                ..Signal::new(AgentState::Needs, Some(why), at_ms)
            })
        }
        "Notification" => match event.notification.as_str() {
            "permission_prompt" => says(AgentState::Needs, Some(Why::Approval)),
            "elicitation_dialog" | "elicitation_url_dialog" => {
                says(AgentState::Needs, Some(Why::Question))
            }
            "elicitation_response" | "elicitation_complete" => says(AgentState::Working, None),
            "idle_prompt" => says(AgentState::Done, None),
            _ => None,
        },
        "UserPromptSubmit" => says(AgentState::Working, None),
        "Stop" if event.helper_busy => Some(Signal {
            background: true,
            ..Signal::new(AgentState::Working, None, at_ms)
        }),
        "Stop" => says(AgentState::Done, None),
        "SessionEnd" => match event.reason.as_str() {
            // The person left this chat.
            "clear" | "resume" | "logout" | "prompt_input_exit" => says(AgentState::Idle, None),
            // It ran by itself and is through, or its terminal was closed.
            _ => Some(Signal {
                closed: true,
                ..Signal::new(AgentState::Done, None, at_ms)
            }),
        },
        _ => None,
    }
}

// -------------------------------------------------------------------- the settings file

/// The smallest set that tells: asked for permission, waits for an answer, got one, is through.
const EVENTS: &[(&str, Option<&str>)] = &[
    ("PermissionRequest", None),
    (
        "Notification",
        Some(
            "permission_prompt|idle_prompt|elicitation_dialog|elicitation_url_dialog|elicitation_response|elicitation_complete",
        ),
    ),
    ("UserPromptSubmit", None),
    ("Stop", None),
    ("SessionEnd", None),
];
const HOOK_TIMEOUT_S: u64 = 5;
const MAX_SETTINGS_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HookChange {
    /// `backup` is empty when there was no settings file before.
    Changed {
        backup: PathBuf,
    },
    AlreadyDone,
    NoClaude,
}

/// Adds our hook to Claude Code's settings. Safe to run again and again.
pub fn install_claude_hooks(home: &Path, exe: &Path) -> Result<HookChange, String> {
    let exe = exe
        .to_str()
        .filter(|e| !e.is_empty() && !e.chars().any(char::is_control))
        .ok_or_else(|| {
            format!(
                "{} is not a path that can stand in a settings file",
                exe.display()
            )
        })?;
    let ours = our_handler(cfg!(windows), exe);
    change_settings(home, |text| add_hooks(text, &ours))
}

/// Takes our hook out of Claude Code's settings, and nothing else.
pub fn remove_claude_hooks(home: &Path) -> Result<HookChange, String> {
    change_settings(home, remove_hooks)
}

/// Is our hook there for every event it needs?
pub fn claude_hooks_installed(home: &Path) -> bool {
    let Ok(text) = fs::read_to_string(settings_path(home)) else {
        return false;
    };
    let Ok(root) = parse_settings(&text) else {
        return false;
    };
    let hooks = root.field("hooks");
    EVENTS.iter().all(|(event, _)| {
        let groups = hooks.and_then(|h| h.field(event));
        groups.is_some_and(|g| !our_places(&text, g).is_empty())
    })
}

fn settings_path(home: &Path) -> PathBuf {
    home.join(".claude").join("settings.json")
}

fn change_settings(
    home: &Path,
    change: impl Fn(&str) -> Result<String, String>,
) -> Result<HookChange, String> {
    if !home.join(".claude").is_dir() {
        return Ok(HookChange::NoClaude);
    }
    let path = settings_path(home);
    let fail = |what: &str, e: io::Error| format!("{what} {}: {e}", path.display());
    // Claude Code can write the file while we work on it. Then start over with what it wrote.
    for _ in 0..3 {
        // People keep their settings elsewhere and link to them. The link must stay a link.
        let is_link = fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
        let real = match fs::canonicalize(&path) {
            Ok(real) => Some(real),
            Err(e) if e.kind() == io::ErrorKind::NotFound && !is_link => None,
            Err(e) => return Err(fail("cannot follow", e)),
        };
        let Some(real) = real else {
            let new = change("{}\n")?;
            if new.trim() == "{}" {
                return Ok(HookChange::AlreadyDone);
            }
            write_whole_file(&path, new.as_bytes(), None).map_err(|e| fail("cannot write", e))?;
            return Ok(HookChange::Changed {
                backup: PathBuf::new(),
            });
        };

        let meta = fs::metadata(&real).map_err(|e| fail("cannot read", e))?;
        if !meta.is_file() || meta.len() > MAX_SETTINGS_BYTES {
            return Err(format!("{} is not a settings file", path.display()));
        }
        let old = fs::read(&real).map_err(|e| fail("cannot read", e))?;
        let text = std::str::from_utf8(&old)
            .map_err(|_| format!("{} is not UTF-8 text", path.display()))?;
        let start = if text.trim_start_matches('\u{feff}').trim().is_empty() {
            "{}\n"
        } else {
            text
        };
        let new = change(start).map_err(|e| format!("{} was left alone: {e}", path.display()))?;
        if new == start {
            return Ok(HookChange::AlreadyDone);
        }
        // The one check that matters most: whatever we did, it is still a settings file.
        parse_settings(&new).map_err(|e| format!("{} was left alone: {e}", path.display()))?;

        let backup = back_up(&path, &old, &meta).map_err(|e| fail("cannot back up", e))?;
        if fs::read(&real).ok().as_deref() != Some(old.as_slice()) {
            let _ = fs::remove_file(&backup);
            continue;
        }
        if let Err(e) = write_whole_file(&real, new.as_bytes(), Some(&meta)) {
            let _ = fs::remove_file(&backup);
            return Err(fail("cannot write", e));
        }
        return Ok(HookChange::Changed { backup });
    }
    Err(format!(
        "{} keeps changing, please try again",
        path.display()
    ))
}

/// A copy next to the file, under a name that is still free.
fn back_up(path: &Path, content: &[u8], meta: &fs::Metadata) -> io::Result<PathBuf> {
    for n in 1..1000 {
        let name = match n {
            1 => "settings.json.otherworld-backup".to_string(),
            n => format!("settings.json.otherworld-backup-{n}"),
        };
        let backup = path.with_file_name(name);
        match create_new(&backup) {
            Ok(mut f) => {
                f.write_all(content)?;
                f.sync_all()?;
                fs::set_permissions(&backup, meta.permissions())?;
                return Ok(backup);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "too many backups",
    ))
}

/// Only the person can read it until its final permissions are set.
fn create_new(path: &Path) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Readers see the old file or the new one, never half of one.
fn write_whole_file(path: &Path, content: &[u8], like: Option<&fs::Metadata>) -> io::Result<()> {
    let tmp = path.with_file_name(format!(
        ".settings.json.otherworld-{}.tmp",
        std::process::id()
    ));
    let _ = fs::remove_file(&tmp);
    let done = create_new(&tmp).and_then(|mut f| {
        f.write_all(content)?;
        f.sync_all()?;
        if let Some(meta) = like {
            fs::set_permissions(&tmp, meta.permissions())?;
        }
        fs::rename(&tmp, path)
    });
    if done.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    done
}

// -------------------------------------------------------------------- our entry

/// Claude Code gives a command to a shell: `sh` on macOS and Linux, Git Bash or PowerShell on Windows. A path that needs
/// quotes is fine for `sh`. The two on Windows do not agree about quotes, so there it is started without a shell.
fn our_handler(windows: bool, exe: &str) -> JsonVal {
    let plain = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"/._-+:@".contains(&b))
    };
    let mut fields = vec![("type", JsonVal::s("command"))];
    if windows {
        let slashes = exe.replace('\\', "/");
        if plain(&slashes) {
            fields.push(("command", JsonVal::s(format!("{slashes} hook"))));
        } else {
            fields.push(("command", JsonVal::s(exe)));
            fields.push(("args", JsonVal::Arr(vec![JsonVal::s("hook")])));
        }
        // Without Git Bash, a hook that cannot start would otherwise refuse what the person was asked about.
        fields.push(("onFailure", JsonVal::s("continue")));
    } else if plain(exe) {
        fields.push(("command", JsonVal::s(format!("{exe} hook"))));
    } else {
        fields.push((
            "command",
            JsonVal::s(format!("'{}' hook", exe.replace('\'', r"'\''"))),
        ));
    }
    fields.push(("timeout", JsonVal::u(HOOK_TIMEOUT_S)));
    JsonVal::obj(fields)
}

/// The names this program has: installed, without a window on Windows, and as a download (`scripts/build-release.sh`).
/// On Windows each has `.exe` at its end.
const OUR_NAMES: &[&str] = &[
    "otherworld",
    "otherworldw",
    "otherworld-macos-universal",
    "otherworld-linux-x86_64",
    "otherworld-linux-arm64",
    "otherworld-windows-x86_64",
];

/// Is this the hook of some copy of this program, wherever that copy is or was? It must start a program with one of our
/// names, with the one argument `hook`, and do nothing else.
fn is_ours(handler: &JsonVal) -> bool {
    let Some(command) = handler
        .get("command")
        .and_then(JsonVal::as_str)
        .map(str::trim)
    else {
        return false;
    };
    let program = match handler.get("args").and_then(JsonVal::as_arr) {
        Some([only]) if only.as_str() == Some("hook") => command,
        Some(_) => return false,
        None => {
            let Some(program) = command.strip_suffix(" hook").map(str::trim_end) else {
                return false;
            };
            // One quoted path and nothing else. `'\''` is how `sh` writes a quote inside quotes.
            let quoted = |q: char, inside: &str| {
                let path = program.strip_prefix(q)?.strip_suffix(q)?;
                (!path.replace(inside, "").contains(q)).then_some(path)
            };
            match quoted('\'', r"'\''").or_else(|| quoted('"', "\\\"")) {
                Some(path) => path,
                None if program.contains(char::is_whitespace) => return false, // More than one word before `hook`.
                None => program,
            }
        }
    };
    let file = program.rsplit(['/', '\\']).next().unwrap_or("");
    let name = file.to_ascii_lowercase();
    OUR_NAMES.contains(&name.strip_suffix(".exe").unwrap_or(&name))
}

// -------------------------------------------------------------------- cutting JSON text

/// A value in the text and where it stands.
struct Node {
    start: usize,
    end: usize,
    kind: Kind,
}

enum Kind {
    /// Where the key begins, the key, the value.
    Object(Vec<(usize, String, Node)>),
    List(Vec<Node>),
    Plain,
}

impl Node {
    fn fields(&self) -> &[(usize, String, Node)] {
        match &self.kind {
            Kind::Object(fields) => fields,
            _ => &[],
        }
    }

    fn items(&self) -> &[Node] {
        match &self.kind {
            Kind::List(items) => items,
            _ => &[],
        }
    }

    /// When a key is there twice, the last one counts, as it does for everybody who reads JSON.
    fn field(&self, key: &str) -> Option<&Node> {
        self.fields()
            .iter()
            .rev()
            .find(|(_, k, _)| k == key)
            .map(|(_, _, node)| node)
    }

    /// Where each part begins and ends, keys included.
    fn parts(&self) -> Vec<(usize, usize)> {
        match &self.kind {
            Kind::Object(fields) => fields
                .iter()
                .map(|(start, _, node)| (*start, node.end))
                .collect(),
            Kind::List(items) => items.iter().map(|node| (node.start, node.end)).collect(),
            Kind::Plain => Vec::new(),
        }
    }

    fn value(&self, text: &str) -> JsonVal {
        json::parse(&text[self.start..self.end]).unwrap_or(JsonVal::Null)
    }
}

/// Finds out where everything stands. Refuses anything that is not a JSON object.
fn parse_settings(text: &str) -> Result<Node, String> {
    let from = if text.starts_with('\u{feff}') {
        '\u{feff}'.len_utf8()
    } else {
        0
    };
    match json::parse(&text[from..]) {
        Ok(JsonVal::Obj(_)) => {}
        Ok(_) => return Err("it is not a JSON object".to_string()),
        Err(e) => return Err(format!("it is not valid JSON ({e})")),
    }
    // From here on the text is known to be fine, so finding the places is simple.
    let mut pos = from;
    read_node(text, &mut pos).ok_or_else(|| "it could not be read".to_string())
}

fn skip_space(text: &str, pos: &mut usize) -> Option<u8> {
    let bytes = text.as_bytes();
    while bytes.get(*pos)?.is_ascii_whitespace() {
        *pos += 1;
    }
    Some(bytes[*pos])
}

fn read_node(text: &str, pos: &mut usize) -> Option<Node> {
    let bytes = text.as_bytes();
    let first = skip_space(text, pos)?;
    let start = *pos;
    let kind = match first {
        b'{' | b'[' => {
            let close = if first == b'{' { b'}' } else { b']' };
            let mut fields = Vec::new();
            let mut items = Vec::new();
            *pos += 1;
            loop {
                match skip_space(text, pos)? {
                    b',' => *pos += 1,
                    c if c == close => break,
                    _ if first == b'{' => {
                        let key = read_node(text, pos)?;
                        skip_space(text, pos).filter(|&c| c == b':')?;
                        *pos += 1;
                        let name = key.value(text).as_str()?.to_string();
                        fields.push((key.start, name, read_node(text, pos)?));
                    }
                    _ => items.push(read_node(text, pos)?),
                }
            }
            *pos += 1;
            if first == b'{' {
                Kind::Object(fields)
            } else {
                Kind::List(items)
            }
        }
        b'"' => {
            *pos += 1;
            while *bytes.get(*pos)? != b'"' {
                *pos += if bytes[*pos] == b'\\' { 2 } else { 1 };
            }
            *pos += 1;
            Kind::Plain
        }
        _ => {
            while bytes
                .get(*pos)
                .is_some_and(|b| !b.is_ascii_whitespace() && !b",]}".contains(b))
            {
                *pos += 1;
            }
            Kind::Plain
        }
    };
    Some(Node {
        start,
        end: *pos,
        kind,
    })
}

/// How the file is written, so our part looks like the rest of it.
struct Style {
    /// None: everything stands on one line.
    indent: Option<String>,
    newline: &'static str,
}

impl Style {
    fn of(text: &str, root: &Node) -> Self {
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let indent = match root.fields().first() {
            None => Some("  ".to_string()),
            Some((start, _, _)) => text[root.start..*start]
                .rsplit_once('\n')
                .map(|(_, space)| space.to_string()),
        };
        Self { indent, newline }
    }

    fn line(&self, depth: usize) -> String {
        match &self.indent {
            Some(indent) => format!("{}{}", self.newline, indent.repeat(depth)),
            None => String::new(),
        }
    }

    fn write(&self, value: &JsonVal, depth: usize) -> String {
        let (open, close, parts): (char, char, Vec<String>) = match value {
            JsonVal::Obj(fields) => (
                '{',
                '}',
                fields
                    .iter()
                    .map(|(k, v)| format!("{}{}", self.key(k), self.write(v, depth + 1)))
                    .collect(),
            ),
            JsonVal::Arr(items) => (
                '[',
                ']',
                items.iter().map(|v| self.write(v, depth + 1)).collect(),
            ),
            plain => return plain.to_json(),
        };
        let inner = self.line(depth + 1);
        format!(
            "{open}{inner}{}{}{close}",
            parts.join(&format!(",{inner}")),
            self.line(depth)
        )
    }

    fn key(&self, key: &str) -> String {
        let gap = if self.indent.is_some() { " " } else { "" };
        format!("{}:{gap}", JsonVal::s(key).to_json())
    }
}

/// Adds a part at the end of an object or a list. `depth` is how deep the parts of `inside` are.
fn add_part(text: &str, inside: &Node, part: &str, depth: usize, style: &Style) -> String {
    match inside.parts().last() {
        Some((_, end)) => format!(
            "{},{}{part}{}",
            &text[..*end],
            style.line(depth),
            &text[*end..]
        ),
        None => format!(
            "{}{}{part}{}{}",
            &text[..inside.start + 1],
            style.line(depth),
            style.line(depth - 1),
            &text[inside.end - 1..]
        ),
    }
}

/// Takes one part out, together with the comma that belonged to it.
fn cut_part(text: &str, inside: &Node, index: usize) -> String {
    let parts = inside.parts();
    let (from, to) = match (index, parts.len()) {
        (0, 1) => (inside.start + 1, inside.end - 1),
        (0, _) => (parts[0].0, parts[1].0),
        (i, _) => (parts[i - 1].1, parts[i].1),
    };
    format!("{}{}", &text[..from], &text[to..])
}

/// Where our entries stand among the hooks of one event: the group, and the place in that group.
fn our_places(text: &str, groups: &Node) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (g, group) in groups.items().iter().enumerate() {
        for (h, handler) in group
            .field("hooks")
            .map(Node::items)
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            if is_ours(&handler.value(text)) {
                found.push((g, h));
            }
        }
    }
    found
}

fn add_hooks(text: &str, ours: &JsonVal) -> Result<String, String> {
    // Copies of this program in other places may have left entries of their own. One for each event is enough.
    let root = parse_settings(text)?;
    let events = root.field("hooks").map(Node::fields).unwrap_or_default();
    let mut text = match events
        .iter()
        .any(|(_, _, groups)| our_places(text, groups).len() > 1)
    {
        true => remove_hooks(text)?,
        false => text.to_string(),
    };
    for (event, matcher) in EVENTS {
        let root = parse_settings(&text)?;
        let style = Style::of(&text, &root);
        let mut group = Vec::new();
        if let Some(m) = matcher {
            group.push(("matcher", JsonVal::s(*m)));
        }
        group.push(("hooks", JsonVal::Arr(vec![ours.clone()])));
        let group = JsonVal::obj(group);

        let Some(hooks) = root.field("hooks") else {
            let value = JsonVal::obj(vec![(*event, JsonVal::Arr(vec![group]))]);
            let part = format!("{}{}", style.key("hooks"), style.write(&value, 1));
            text = add_part(&text, &root, &part, 1, &style);
            continue;
        };
        if !matches!(hooks.kind, Kind::Object(_)) {
            return Err("its \"hooks\" are not an object".to_string());
        }
        let Some(groups) = hooks.field(event) else {
            let part = format!(
                "{}{}",
                style.key(event),
                style.write(&JsonVal::Arr(vec![group]), 2)
            );
            text = add_part(&text, hooks, &part, 2, &style);
            continue;
        };
        if !matches!(groups.kind, Kind::List(_)) {
            return Err(format!("its \"{event}\" hooks are not a list"));
        }
        let known: Vec<&Node> = our_places(&text, groups)
            .into_iter()
            .filter_map(|(g, h)| groups.items()[g].field("hooks")?.items().get(h))
            .collect();
        let starts_us = |node: &&Node| {
            let there = node.value(&text);
            there.get("command") == ours.get("command") && there.get("args") == ours.get("args")
        };
        if known.iter().any(starts_us) {
            continue;
        }
        text = match known.first() {
            // The program was moved. Its entry stays where it is and learns the new place.
            Some(old) => format!(
                "{}{}{}",
                &text[..old.start],
                style.write(ours, 5),
                &text[old.end..]
            ),
            None => add_part(&text, groups, &style.write(&group, 3), 3, &style),
        };
    }
    Ok(text)
}

fn remove_hooks(text: &str) -> Result<String, String> {
    let mut text = text.to_string();
    loop {
        let root = parse_settings(&text)?;
        // Any event, not only the ones we use today.
        let found = root
            .fields()
            .iter()
            .enumerate()
            .filter(|(_, (_, key, _))| key == "hooks")
            .find_map(|(at, (_, _, hooks))| {
                hooks
                    .fields()
                    .iter()
                    .enumerate()
                    .find_map(|(e, (_, _, groups))| {
                        let (g, h) = *our_places(&text, groups).first()?;
                        Some((at, hooks, e, groups, g, h))
                    })
            });
        let Some((at, hooks, e, groups, g, h)) = found else {
            return Ok(text);
        };
        // What would be left empty goes too. Otherwise the file would keep traces of us.
        text = match groups.items()[g].field("hooks") {
            Some(handlers) if handlers.items().len() > 1 => cut_part(&text, handlers, h),
            _ if groups.items().len() > 1 => cut_part(&text, groups, g),
            _ if hooks.fields().len() > 1 => cut_part(&text, hooks, e),
            _ => cut_part(&text, &root, at),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prove::TempFolder;
    #[cfg(unix)]
    use std::process::Command;

    const T0: u64 = 1_790_000_000_000;

    // ---------------------------------------------------------------- events

    /// Runs events one second apart and returns the signal the chat has at the end.
    fn after(home: &Path, events: &[&str]) -> Option<Signal> {
        for (i, raw) in events.iter().enumerate() {
            take_event(home, raw.as_bytes(), T0 + 1000 * i as u64).unwrap();
        }
        signals::read(&signals::folder(home), "s-1", None)
    }

    fn event(name: &str, more: &str) -> String {
        format!(
            r#"{{"session_id":"s-1","transcript_path":"/x/s-1.jsonl","cwd":"/x/app","permission_mode":"default","hook_event_name":"{name}"{more}}}"#
        )
    }

    #[test]
    fn every_event_becomes_the_right_signal() {
        let needs = |why: Why| (AgentState::Needs, Some(why));
        let note = |kind: &str| {
            event(
                "Notification",
                &format!(r#","message":"MARK","notification_type":"{kind}""#),
            )
        };
        let tasks = |list: &str| {
            event(
                "Stop",
                &format!(r#","last_assistant_message":"MARK","background_tasks":[{list}]"#),
            )
        };
        let cases = [
            (
                event(
                    "PermissionRequest",
                    r#","tool_name":"Bash","tool_input":{"command":"MARK"}"#,
                ),
                needs(Why::Approval),
            ),
            (
                event(
                    "PermissionRequest",
                    r#","tool_name":"AskUserQuestion","tool_input":{}"#,
                ),
                needs(Why::Question),
            ),
            (
                event(
                    "PermissionRequest",
                    r#","tool_name":"ExitPlanMode","tool_input":{"plan":"MARK"}"#,
                ),
                needs(Why::Plan),
            ),
            (note("permission_prompt"), needs(Why::Approval)),
            (note("elicitation_dialog"), needs(Why::Question)),
            (note("elicitation_url_dialog"), needs(Why::Question)),
            (note("elicitation_response"), (AgentState::Working, None)),
            (note("elicitation_complete"), (AgentState::Working, None)),
            (note("idle_prompt"), (AgentState::Done, None)),
            (
                event("UserPromptSubmit", r#","prompt":"MARK""#),
                (AgentState::Working, None),
            ),
            (tasks(""), (AgentState::Done, None)),
            // A shell in the background may run for days. It does not keep the chat busy.
            (
                tasks(r#"{"id":"1","type":"shell","status":"running","command":"MARK"}"#),
                (AgentState::Done, None),
            ),
            (
                tasks(r#"{"id":"1","type":"monitor","status":"running"}"#),
                (AgentState::Done, None),
            ),
            (
                tasks(r#"{"id":"1","type":"subagent","status":"completed"}"#),
                (AgentState::Done, None),
            ),
            (
                tasks(r#"{"id":"1","type":"subagent","status":"running"}"#),
                (AgentState::Working, None),
            ),
            (
                tasks(r#"{"id":"1","type":"workflow","status":"running"}"#),
                (AgentState::Working, None),
            ),
            (
                event("SessionEnd", r#","reason":"prompt_input_exit""#),
                (AgentState::Idle, None),
            ),
            (
                event("SessionEnd", r#","reason":"clear""#),
                (AgentState::Idle, None),
            ),
            (
                event("SessionEnd", r#","reason":"other""#),
                (AgentState::Done, None),
            ),
        ];
        for (raw, expected) in cases {
            let home = TempFolder::new("hook-event");
            let signal =
                after(home.path(), &[&raw]).unwrap_or_else(|| panic!("no signal for {raw}"));
            assert_eq!((signal.state, signal.why), expected, "{raw}");
            assert_eq!(signal.at_ms, T0);
            assert_eq!(signal.closed, raw.contains(r#""other""#));
            assert_eq!(signal.unsure, raw.contains("PermissionRequest"));
            // Nothing but state, reason and time is written down.
            let folder = signals::folder(home.path());
            let files: Vec<PathBuf> = fs::read_dir(&folder)
                .unwrap()
                .flatten()
                .map(|e| e.path())
                .collect();
            assert_eq!(files.len(), 1);
            let written = fs::read_to_string(&files[0]).unwrap();
            assert!(
                !written.contains("MARK") && written.len() < 100,
                "{written}"
            );
        }
    }

    #[test]
    fn events_that_mean_nothing_leave_no_trace() {
        let home = TempFolder::new("hook-nothing");
        for raw in [
            "",
            "not json",
            "[]",
            "{}",
            r#"{"hook_event_name":"Stop"}"#,
            r#"{"session_id":"../../evil","hook_event_name":"Stop"}"#,
            r#"{"session_id":"s-1","hook_event_name":"PreToolUse","tool_name":"Bash"}"#,
            r#"{"session_id":"s-1","hook_event_name":"Notification","notification_type":"auth_success"}"#,
        ] {
            take_event(home.path(), raw.as_bytes(), T0).unwrap();
        }
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
        // An id that is no file name cannot be written, and is not written anywhere else.
        let odd = r#"{"session_id":"s-1","agent_id":"../x","hook_event_name":"PermissionRequest"}"#;
        assert!(take_event(home.path(), odd.as_bytes(), T0).is_err());
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_huge_or_cut_off_event_still_counts() {
        let home = TempFolder::new("hook-huge");
        let huge = event(
            "PermissionRequest",
            r#","tool_name":"Write","tool_input":{"content":""#,
        )
        .replace("}", "")
            + &"x".repeat(5000);
        assert!(json::parse(&huge).is_err());
        let signal = after(home.path(), &[&huge]).unwrap();
        assert_eq!(
            (signal.state, signal.why),
            (AgentState::Needs, Some(Why::Approval))
        );
    }

    #[test]
    fn the_word_that_a_question_is_on_the_screen_makes_it_sure_and_does_not_start_it_again() {
        let ask = event("PermissionRequest", r#","tool_name":"ExitPlanMode""#);
        let remind = event(
            "Notification",
            r#","notification_type":"permission_prompt""#,
        );
        let home = TempFolder::new("hook-remind");
        for (events, unsure) in [(vec![&*ask], true), (vec![&*ask, &*remind], false)] {
            let signal = after(home.path(), &events).unwrap();
            assert_eq!((signal.why, signal.at_ms), (Some(Why::Plan), T0));
            assert_eq!(signal.unsure, unsure);
        }

        // The same when a subagent asked. Its signal is its own, and the chat has none.
        let home = TempFolder::new("hook-remind-agent");
        let ask = event(
            "PermissionRequest",
            r#","agent_id":"a7","agent_type":"Explore","tool_name":"Bash""#,
        );
        assert_eq!(after(home.path(), &[&ask, &remind]), None);
        let folder = signals::folder(home.path());
        assert_eq!(
            signals::read(&folder, "s-1", Some("a7")).map(|s| (s.at_ms, s.unsure)),
            Some((T0, false))
        );
        // The person was typing for so long that the ask had ended by itself. It starts again.
        let home = TempFolder::new("hook-remind-late");
        assert_eq!(after(home.path(), &[&ask]), None);
        take_event(home.path(), remind.as_bytes(), T0 + 40_000).unwrap();
        let late = signals::folder(home.path());
        assert_eq!(signals::read(&late, "s-1", None), None);
        assert_eq!(
            signals::read(&late, "s-1", Some("a7")).map(|s| (s.at_ms, s.unsure)),
            Some((T0 + 40_000, false))
        );
        // Long after a question it is about something new.
        let home = TempFolder::new("hook-remind-new");
        assert_eq!(after(home.path(), &[&ask, &remind]), None);
        let folder = signals::folder(home.path());
        take_event(home.path(), remind.as_bytes(), T0 + signals::SAME_ASK_MS).unwrap();
        assert_eq!(
            signals::read(&folder, "s-1", None).map(|s| s.why),
            Some(Some(Why::Approval))
        );
        // When the chat ends, its subagents have nothing to ask any more.
        take_event(
            home.path(),
            event("SessionEnd", "").as_bytes(),
            T0 + signals::SAME_ASK_MS + 1,
        )
        .unwrap();
        assert_eq!(signals::read(&folder, "s-1", Some("a7")), None);
    }

    #[test]
    fn only_the_question_on_the_screen_becomes_sure() {
        let ask = |agent: &str| {
            let more = format!(r#","agent_id":"{agent}","tool_name":"Bash""#);
            event("PermissionRequest", &more)
        };
        let word = |more: &str| {
            let more = format!(r#"{more},"notification_type":"permission_prompt""#);
            event("Notification", &more)
        };
        let named = |agent: &str| word(&format!(r#","agent_id":"{agent}""#));
        // What we know of each subagent: since when it asks, and whether that is sure.
        let asks = |name: &str, events: &[(u64, String)]| {
            let home = TempFolder::new(name);
            for (after_ms, raw) in events {
                take_event(home.path(), raw.as_bytes(), T0 + after_ms).unwrap();
            }
            let folder = signals::folder(home.path());
            assert_eq!(signals::read(&folder, "s-1", None), None, "{name}");
            ["a7", "a8", "a9"].map(|agent| {
                signals::read(&folder, "s-1", Some(agent)).map(|s| (s.at_ms - T0, !s.unsure))
            })
        };
        let (a7, a8) = ((0, ask("a7")), (50_000, ask("a8")));
        // Another hook allowed what the first one asked for. Then the second one really asks.
        let events = [a7.clone(), a8, (56_400, word(""))];
        let expected = [Some((0, false)), Some((50_000, true)), None];
        assert_eq!(asks("hook-two-asks", &events), expected);
        // The second question comes on the screen when the first one is answered, long after it was asked.
        let a8 = (20_000, ask("a8"));
        let events = [a7.clone(), (6_000, word("")), a8, (46_000, word(""))];
        let expected = [Some((0, true)), Some((46_000, true)), None];
        assert_eq!(asks("hook-queued-asks", &events), expected);
        // The word can say which one it is about, also one that we never heard of.
        let a8 = (5_000, ask("a8"));
        let events = [a7, a8, (11_400, named("a7")), (12_000, named("a7"))];
        let expected = [Some((0, true)), Some((5_000, false)), None];
        assert_eq!(asks("hook-named-ask", &events), expected);
        let events = [(5_000, ask("a8")), (11_000, named("a9"))];
        let expected = [None, Some((5_000, false)), Some((11_000, true))];
        assert_eq!(asks("hook-unknown-ask", &events), expected);
        // A word from before the question is not about it.
        let events = [(5_000, ask("a8")), (4_999, named("a8"))];
        assert_eq!(
            asks("hook-old-word", &events),
            [None, Some((5_000, false)), None]
        );
    }

    #[test]
    fn an_older_event_never_covers_a_newer_one() {
        let home = TempFolder::new("hook-order");
        take_event(home.path(), event("Stop", "").as_bytes(), T0 + 50).unwrap();
        take_event(home.path(), event("UserPromptSubmit", "").as_bytes(), T0).unwrap();
        let signal = signals::read(&signals::folder(home.path()), "s-1", None).unwrap();
        assert_eq!((signal.state, signal.at_ms), (AgentState::Done, T0 + 50));
    }

    // ---------------------------------------------------------------- settings

    const EXE: &str = "/opt/tools/otherworld";

    fn home_with(settings: Option<&str>) -> TempFolder {
        let home = TempFolder::new("hook-settings");
        fs::create_dir(home.path().join(".claude")).unwrap();
        if let Some(text) = settings {
            fs::write(settings_path(home.path()), text).unwrap();
        }
        home
    }

    fn install(home: &TempFolder, exe: &str) -> Result<HookChange, String> {
        install_claude_hooks(home.path(), Path::new(exe))
    }

    fn text_of(home: &TempFolder) -> String {
        fs::read_to_string(settings_path(home.path())).unwrap()
    }

    /// How many files are in the folder of the settings.
    fn file_count(home: &TempFolder) -> usize {
        fs::read_dir(home.path().join(".claude")).unwrap().count()
    }

    /// The person's own hooks for events we use too, and all kinds of values that are easy to spoil.
    const FULL: &str = r#"{
  "$schema": "https://json.schemastore.org/claude-code-settings.json",
  "model": "opus",
  "big": 12345678901234567890123,
  "money": 1.10,
  "tiny": 1e-7,
  "float": 3.0,
  "minus": -0,
  "name": "Zo\u00eb Größe 日本語 🚀",
  "path": "C:\\temp\\x \"quoted\" \/ end",
  "empty": {},
  "none": [],
  "hooks": {
    "PreToolUse": [
      { "matcher": "Bash", "hooks": [ { "type": "command", "command": "check.sh" } ] }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "say 'done, } ] \" really'",
            "timeout": 10
          }
        ]
      }
    ],
    "Notification": [{"matcher":"","hooks":[{"type":"http","url":"http://127.0.0.1:9/x"}]}],
    "UserPromptSubmit": [
      {
        "hooks": [
          { "type": "command", "command": "/usr/local/bin/my-notes add" },
          { "type": "command", "command": "echo otherworld hook" },
          { "type": "command", "command": "/home/sam/bin/otherworld-report hook" }
        ]
      }
    ]
  },
  "permissions": {
    "allow": ["Bash(ls:*)"],
    "deny": []
  }
}
"#;

    /// Every key of `old` stands in `new` in the same order with the same text as value, however deep. Lists and objects may
    /// have grown at their end.
    fn assert_kept(old: &str, a: &Node, new: &str, b: &Node) {
        match (&a.kind, &b.kind) {
            (Kind::Object(xs), Kind::Object(ys)) => {
                for ((_, key, x), (_, same_key, y)) in xs.iter().zip(ys) {
                    assert_eq!(key, same_key);
                    assert_kept(old, x, new, y);
                }
                assert!(xs.len() <= ys.len());
            }
            (Kind::List(xs), Kind::List(ys)) => {
                xs.iter()
                    .zip(ys)
                    .for_each(|(x, y)| assert_kept(old, x, new, y));
                assert!(xs.len() <= ys.len());
            }
            _ => assert_eq!(&old[a.start..a.end], &new[b.start..b.end]),
        }
    }

    #[test]
    fn our_entries_come_and_go_and_nothing_else_changes() {
        let texts = [
            FULL.to_string(),
            FULL.replace('\n', "\r\n"),
            FULL.replace("  ", "\t"),
            FULL.replace("  ", "        "),
            FULL.trim_end().to_string(),
            format!("\u{feff}{FULL}"),
            json::parse(FULL).unwrap().to_json(),
            r#"{"model":"opus"}"#.to_string(),
            r#"{ "model" : "opus" , "hooks" : { "Stop" : [ ] , "Other" : [ ] } }"#
                .replace(r#""Stop" : [ ] , "#, ""),
            "{\n    \"model\": \"opus\"\n}\n".to_string(),
            "{\n\"model\": \"opus\"\n}".to_string(),
            "\n\n{}\n\n".to_string(),
        ];
        for text in texts {
            let home = home_with(Some(&text));
            assert!(!claude_hooks_installed(home.path()));
            let Ok(HookChange::Changed { backup }) = install(&home, EXE) else {
                panic!("nothing changed in {text}");
            };
            assert_eq!(fs::read_to_string(&backup).unwrap(), text);
            assert_eq!(backup.parent(), settings_path(home.path()).parent());
            assert!(claude_hooks_installed(home.path()));

            let new = text_of(&home);
            let root = parse_settings(&new).unwrap();
            assert_kept(&text, &parse_settings(&text).unwrap(), &new, &root);
            for (event, matcher) in EVENTS {
                let groups = root.field("hooks").unwrap().field(event).unwrap();
                let places = our_places(&new, groups);
                assert_eq!(places.len(), 1, "{event} in {new}");
                let group = groups.items()[places[0].0].value(&new);
                assert_eq!(group.get("matcher").and_then(JsonVal::as_str), *matcher);
                assert_eq!(
                    group.get("hooks").unwrap().to_json(),
                    our_list(&[EXE]).to_json(),
                    "our entry stands alone in its group"
                );
            }

            // Twice is the same as once.
            assert_eq!(install(&home, EXE), Ok(HookChange::AlreadyDone));
            assert_eq!((text_of(&home), file_count(&home)), (new, 2));
            // And after taking it out, the file is what it was, byte for byte.
            assert!(matches!(
                remove_claude_hooks(home.path()),
                Ok(HookChange::Changed { .. })
            ));
            assert_eq!(text_of(&home), text);
            assert!(!claude_hooks_installed(home.path()));
            assert_eq!(
                remove_claude_hooks(home.path()),
                Ok(HookChange::AlreadyDone)
            );
        }
    }

    fn our_list(exes: &[&str]) -> JsonVal {
        JsonVal::Arr(exes.iter().map(|e| our_handler(cfg!(windows), e)).collect())
    }

    #[test]
    fn our_part_is_written_like_the_rest_of_the_file() {
        if cfg!(windows) {
            return; // There an entry has one more field.
        }
        let home = home_with(Some("{\n  \"model\": \"opus\"\n}\n"));
        install(&home, EXE).unwrap();
        let start = r#"{
  "model": "opus",
  "hooks": {
    "PermissionRequest": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "/opt/tools/otherworld hook",
            "timeout": 5
          }
        ]
      }
    ],
    "Notification": [
      {
        "matcher": "permission_prompt|"#;
        assert!(text_of(&home).starts_with(start), "{}", text_of(&home));
        assert!(
            text_of(&home).ends_with("      }\n    ]\n  }\n}\n"),
            "{}",
            text_of(&home)
        );
        let home = home_with(Some(r#"{"model":"opus"}"#));
        install(&home, EXE).unwrap();
        let start = r#"{"model":"opus","hooks":{"PermissionRequest":[{"hooks":[{"type":"command","command":"/opt/tools/otherworld hook","timeout":5}]}],"Notification":["#;
        assert!(text_of(&home).starts_with(start), "{}", text_of(&home));
    }

    #[test]
    fn empty_and_missing_files_are_fine_and_no_claude_means_no_file() {
        for text in ["", "  \n", "\u{feff}", "{}"] {
            let home = home_with(Some(text));
            assert!(
                matches!(install(&home, EXE), Ok(HookChange::Changed { .. })),
                "{text:?}"
            );
            assert!(claude_hooks_installed(home.path()));
            remove_claude_hooks(home.path()).unwrap();
            assert_eq!(text_of(&home).trim(), "{}");
        }
        let home = home_with(None);
        assert_eq!(
            remove_claude_hooks(home.path()),
            Ok(HookChange::AlreadyDone)
        );
        let nothing_to_back_up = HookChange::Changed {
            backup: PathBuf::new(),
        };
        assert_eq!(install(&home, EXE), Ok(nothing_to_back_up));
        assert!(claude_hooks_installed(home.path()));
        assert_eq!(file_count(&home), 1);

        let home = TempFolder::new("hook-no-claude");
        assert_eq!(install(&home, EXE), Ok(HookChange::NoClaude));
        assert_eq!(remove_claude_hooks(home.path()), Ok(HookChange::NoClaude));
        assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_file_we_do_not_understand_is_left_alone() {
        for text in [
            "{",
            "null",
            "[]",
            "\"text\"",
            "{\"a\":1,}",
            "{\"a\":1} x",
            "{ // my notes\n \"a\": 1 }",
            "{\"hooks\":[]}",
            "{\"hooks\":null}",
            "{\"hooks\":{\"Stop\":{}}}",
            "{\"hooks\":{\"Notification\":\"x\"}}",
        ] {
            let home = home_with(Some(text));
            assert!(install(&home, EXE).is_err(), "{text}");
            assert_eq!(
                (text_of(&home), file_count(&home)),
                (text.to_string(), 1),
                "{text}"
            );
            assert!(!claude_hooks_installed(home.path()));
        }
        let home = home_with(None);
        fs::write(settings_path(home.path()), b"{\"a\":\"\xff\"}").unwrap();
        assert!(install(&home, EXE).is_err());
        assert_eq!(
            fs::read(settings_path(home.path())).unwrap(),
            b"{\"a\":\"\xff\"}"
        );
        let home = home_with(None);
        fs::create_dir(settings_path(home.path())).unwrap();
        assert!(install(&home, EXE).is_err());
    }

    #[test]
    fn odd_shapes_inside_the_hooks_are_kept() {
        // Entries nobody understands, the same key twice, and lists that hold something else.
        let text = r#"{"hooks":{"Stop":[1,null,{"hooks":"x"},{"hooks":[1,{"command":5},{}]}],"X":7,"X":[]},"hooks":{"Stop":[]},"z":0}"#;
        let home = home_with(Some(text));
        install(&home, EXE).unwrap();
        let new = text_of(&home);
        assert_kept(
            text,
            &parse_settings(text).unwrap(),
            &new,
            &parse_settings(&new).unwrap(),
        );
        assert!(claude_hooks_installed(home.path()));
        remove_claude_hooks(home.path()).unwrap();
        assert!(!text_of(&home).contains("otherworld"));
        assert!(text_of(&home).contains(
            r#"{"Stop":[1,null,{"hooks":"x"},{"hooks":[1,{"command":5},{}]}],"X":7,"X":[]}"#
        ));
    }

    #[test]
    fn a_moved_program_keeps_its_place_and_copies_become_one() {
        let theirs = r#"{"type":"command","command":"mine.sh"}"#;
        let old = our_handler(false, "/old/place/otherworld").to_json();
        let other = our_handler(false, "/other/otherworldw.exe").to_json();
        let text = format!(r#"{{"hooks":{{"Stop":[{{"hooks":[{old},{theirs}]}}]}}}}"#);
        let home = home_with(Some(&text));
        install(&home, EXE).unwrap();
        let groups = json::parse(&text_of(&home)).unwrap();
        let stop = groups.get("hooks").unwrap().get("Stop").unwrap();
        let ours = our_handler(cfg!(windows), EXE).to_json();
        assert_eq!(
            stop.to_json(),
            format!(r#"[{{"hooks":[{ours},{theirs}]}}]"#)
        );

        let text = format!(
            r#"{{"hooks":{{"Stop":[{{"hooks":[{old},{theirs},{other}]}},{{"hooks":[{ours}]}}]}}}}"#
        );
        let home = home_with(Some(&text));
        install(&home, EXE).unwrap();
        let groups = json::parse(&text_of(&home)).unwrap();
        let stop = groups.get("hooks").unwrap().get("Stop").unwrap();
        assert_eq!(
            stop.to_json(),
            format!(r#"[{{"hooks":[{theirs}]}},{{"hooks":[{ours}]}}]"#)
        );
        remove_claude_hooks(home.path()).unwrap();
        assert_eq!(
            text_of(&home),
            format!(r#"{{"hooks":{{"Stop":[{{"hooks":[{theirs}]}}]}}}}"#)
        );
    }

    #[test]
    fn a_backup_never_covers_an_older_one() {
        let home = home_with(Some("{\"a\":1}"));
        let mut backups = Vec::new();
        for _ in 0..3 {
            for change in [install(&home, EXE), remove_claude_hooks(home.path())] {
                let Ok(HookChange::Changed { backup }) = change else {
                    panic!("no change")
                };
                backups.push((backup.clone(), fs::read_to_string(backup).unwrap()));
            }
        }
        for (path, text) in &backups {
            assert_eq!(&fs::read_to_string(path).unwrap(), text);
        }
        assert_eq!(
            file_count(&home),
            1 + backups.len(),
            "no other file is left behind"
        );
    }

    #[test]
    #[cfg(unix)]
    fn links_and_file_modes_stay_as_they_are() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        for wanted in [0o600, 0o644, 0o640] {
            let home = home_with(Some(FULL));
            let path = settings_path(home.path());
            fs::set_permissions(&path, fs::Permissions::from_mode(wanted)).unwrap();
            let Ok(HookChange::Changed { backup }) = install(&home, EXE) else {
                panic!()
            };
            assert_eq!((mode(&path), mode(&backup)), (wanted, wanted));
        }

        let home = home_with(None);
        let real = home.path().join("dotfiles/claude.json");
        fs::create_dir(real.parent().unwrap()).unwrap();
        fs::write(&real, FULL).unwrap();
        let link = settings_path(home.path());
        symlink("../dotfiles/claude.json", &link).unwrap();
        let Ok(HookChange::Changed { backup }) = install(&home, EXE) else {
            panic!()
        };
        assert_eq!(
            fs::read_link(&link).unwrap(),
            Path::new("../dotfiles/claude.json")
        );
        assert!(fs::symlink_metadata(&real).unwrap().is_file());
        assert!(fs::read_to_string(&real).unwrap().contains(EXE));
        assert_eq!(backup.parent(), link.parent());
        assert_eq!(fs::read_dir(real.parent().unwrap()).unwrap().count(), 1);

        // A place where nobody can write: everything stays, and there is no new backup.
        let taken = format!(".settings.json.otherworld-{}.tmp", std::process::id());
        fs::create_dir(real.with_file_name(taken)).unwrap();
        let (text, files) = (text_of(&home), file_count(&home));
        assert!(remove_claude_hooks(home.path()).is_err());
        assert_eq!((text_of(&home), file_count(&home)), (text, files));

        // A link that leads nowhere: better to say so than to guess where the file should be.
        fs::remove_file(&real).unwrap();
        assert!(install(&home, EXE).is_err());
        assert!(!real.exists());
    }

    #[test]
    fn only_our_own_entry_counts_as_ours() {
        let entry = |command: &str| {
            JsonVal::obj(vec![
                ("type", JsonVal::s("command")),
                ("command", JsonVal::s(command)),
            ])
        };
        for ours in [
            "otherworld hook",
            "/usr/local/bin/otherworld hook",
            "'/home/it'\\''s me/my apps/otherworld' hook",
            "\"/my apps/otherworld\" hook",
            "C:/Tools/otherworld.exe hook",
            "C:/Tools/OtherWorldW.exe hook",
            "/tmp/otherworld-linux-x86_64 hook",
            "  /x/otherworld  hook ",
        ] {
            assert!(is_ours(&entry(ours)), "{ours}");
        }
        for theirs in [
            "",
            "hook",
            "otherworld",
            "otherworld serve",
            "otherworld hook --verbose",
            "otherworld hook; notify-send hi",
            "otherworld hook && ./mine.sh",
            "notify-send hi; otherworld hook",
            "echo otherworld hook",
            "my-otherworld hook",
            "otherworld-report hook",
            "/home/sam/bin/otherworld-report.exe hook",
            "otherworld2 hook",
            "otherworld.sh hook",
            "/opt/otherworld/mine hook",
            "'/a/otherworld' run 'x' hook",
        ] {
            assert!(!is_ours(&entry(theirs)), "{theirs}");
        }
        for exe in [
            EXE,
            "/my apps/otherworld",
            "C:\\Tools\\otherworld.exe",
            "C:\\My Tools\\otherworld.exe",
        ] {
            for windows in [false, true] {
                assert!(is_ours(&our_handler(windows, exe)), "{exe} {windows}");
            }
        }
        let with_args = |args: Vec<JsonVal>| {
            JsonVal::obj(vec![
                ("command", JsonVal::s("/x/otherworld")),
                ("args", JsonVal::Arr(args)),
            ])
        };
        // The names of the downloads stand in one other place, and both have to agree.
        let script = include_str!("../scripts/build-release.sh");
        let downloads = script.split("\nall=\"").nth(1).unwrap();
        for system in downloads.split('"').next().unwrap().split(' ') {
            let command = format!("/tmp/otherworld-{system} hook");
            assert!(is_ours(&entry(&command)), "{command}");
        }
        assert!(is_ours(&with_args(vec![JsonVal::s("hook")])));
        assert!(!is_ours(&with_args(vec![])));
        assert!(!is_ours(&with_args(vec![
            JsonVal::s("hook"),
            JsonVal::s("-v")
        ])));
    }

    #[test]
    fn the_command_fits_the_system() {
        let plain = our_handler(true, "C:\\Users\\me\\otherworld.exe");
        assert_eq!(
            plain.to_json(),
            r#"{"type":"command","command":"C:/Users/me/otherworld.exe hook","onFailure":"continue","timeout":5}"#
        );
        let spaces = our_handler(true, "C:\\My Tools\\otherworld.exe");
        assert_eq!(
            spaces.get("command").and_then(JsonVal::as_str),
            Some("C:\\My Tools\\otherworld.exe")
        );
        assert_eq!(
            spaces.get("args").map(JsonVal::to_json).as_deref(),
            Some(r#"["hook"]"#)
        );
        for bad in ["", "/x/a\nb/otherworld"] {
            let home = home_with(Some("{}"));
            assert!(install(&home, bad).is_err());
            assert_eq!(text_of(&home), "{}");
        }
    }

    /// The real thing: a shell runs what we wrote, from a folder with every character that shells care about.
    #[test]
    #[cfg(unix)]
    fn a_shell_starts_the_program_from_any_folder() {
        use std::os::unix::fs::PermissionsExt;
        let temp = TempFolder::new("hook-shell");
        for name in ["plain", "it's a \"dir\" $HOME `id` \\ *;&", "日本"] {
            let exe = temp.path().join(name).join("otherworld");
            fs::create_dir(exe.parent().unwrap()).unwrap();
            fs::write(&exe, "#!/bin/sh\nprintf '%s|' \"$0\" \"$@\"\n").unwrap();
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o755)).unwrap();
            let handler = our_handler(false, exe.to_str().unwrap());
            let command = handler.get("command").and_then(JsonVal::as_str).unwrap();
            let out = Command::new("sh").args(["-c", command]).output().unwrap();
            assert_eq!(
                String::from_utf8_lossy(&out.stdout),
                format!("{}|hook|", exe.display()),
                "{command}"
            );
        }
    }
}
