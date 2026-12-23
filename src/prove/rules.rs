//! Checks 21 to 33: who may do what, what stays private, and who really waits for the person.
//!
//! Like the first twenty they use a real hub, real files in a temp folder, and requests over a real socket. What a tap opens
//! only goes into a list, so nothing ever opens on the screen.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, UNIX_EPOCH};

use super::{hub_config, sample_agent, stop_server, TempFolder};
use crate::agent::{build_push_payload, AgentConfig, Helper};
use crate::hooks::{self, HookChange};
use crate::http::{serve_listener, HttpRequest, HttpResponse};
use crate::json::{self, JsonVal};
use crate::model::{
    now_epoch_s, AgentRecord, AgentState, FleetConfig, FleetState, DEFAULT_DONE_TTL_S,
};
use crate::server::files::ASSETS;
use crate::server::{Hub, ServeConfig, SourceMode};
use crate::sources::demo::{apply_demo_tick, DemoProfile};

const TOKEN: &str = "prove-full-token-51c7";
const VIEW: &str = "prove-view-token-88ab";
const TOUCH: (&str, &str) = ("X-Otherworld", "1");
/// How the hub is called from another computer in the house.
const HOUSE: (&str, &str) = ("Host", "192.168.1.20:8880");

type Check = Result<(), String>;
type Named = (&'static str, fn() -> Check);
/// What the hub opened, one link after the other.
type Opened = Arc<Mutex<Vec<String>>>;

pub fn run() -> Check {
    let checks: &[Named] = &[
        ("access: each caller gets exactly what the table in docs/API.md says", access),
        ("page: every built-in file has its type and version, and is not sent twice", page_files),
        ("web-dir: a folder serves its own files, and no path or link leads out of it", web_dir),
        ("open: a tap opens the agent's own link, of an allowed kind, and only from here", open_link),
        ("link-and-worlds: addresses for other screens, and the person's own worlds", link_and_worlds),
        ("private: text planted all over the transcripts reaches neither the page nor a push", private_by_default),
        ("question: a reply that ends with a question waits, any other reply is finished", questions),
        ("never-asks: a silent command is no wait in a chat that never asks for permission", never_asks),
        ("done-length: a finished chat stays finished for as long as it was told to", done_length),
        ("exact-alert: the hook of Claude Code beats the guess, newer writes beat the hook, and an unconfirmed ask ends", exact_alerts),
        ("hook-settings: our hook comes and goes, every other byte of the settings stays", hook_settings),
        ("state-clock: a wait keeps its start time while its computer is away, and when its clock is wrong", state_clock),
        ("demo: somebody asks and gets an answer, fails and tries again, never more than two wait", demo),
    ];
    for (n, (what, check)) in checks.iter().enumerate() {
        let n = n + super::FIRST_CHECKS + 1;
        check().map_err(|e| format!("check {n} failed: {e}"))?;
        println!("PASS {n:>2}/{} {what}", super::ALL_CHECKS);
    }
    Ok(())
}

fn ensure(ok: bool, or_else: impl FnOnce() -> String) -> Check {
    if ok {
        Ok(())
    } else {
        Err(or_else())
    }
}

fn io_text(e: std::io::Error) -> String {
    e.to_string()
}

// -------------------------------------------------------------------- a hub to talk to

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    fn json(&self) -> Result<JsonVal, String> {
        json::parse(&self.text())
    }

    fn header(&self, name: &str) -> &str {
        self.head
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim())
            .unwrap_or("")
    }
}

/// Answers on a free port of this computer for as long as it is kept.
struct Live {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl Live {
    fn start(
        handler: impl Fn(&HttpRequest) -> HttpResponse + Send + Sync + 'static,
    ) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(io_text)?;
        let port = listener.local_addr().map_err(io_text)?.port();
        let stop = Arc::new(AtomicBool::new(false));
        let server_stop = Arc::clone(&stop);
        let thread =
            thread::spawn(move || serve_listener(listener, server_stop, Arc::new(handler)));
        Ok(Self {
            port,
            stop,
            thread: Some(thread),
        })
    }

    /// Calls like the hub's own browser, unless `headers` say otherwise. The path is sent exactly as it is given.
    fn call(
        &self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Result<Answer, String> {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(io_text)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .map_err(io_text)?;
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nContent-Length: {}\r\n",
            body.len()
        );
        if !headers.iter().any(|(name, _)| *name == "Host") {
            request.push_str(&format!("Host: 127.0.0.1:{}\r\n", self.port));
        }
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        request.push_str(body);
        stream.write_all(request.as_bytes()).map_err(io_text)?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(io_text)?;
        let end = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("an answer without an end of its head")?;
        let head = String::from_utf8_lossy(&raw[..end]).into_owned();
        let status = head
            .split(' ')
            .nth(1)
            .and_then(|s| s.parse().ok())
            .ok_or("an answer without a status")?;
        Ok(Answer {
            status,
            head,
            body: raw[end + 4..].to_vec(),
        })
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            stop_server(self.port, &self.stop, thread);
        }
    }
}

/// A live hub, and the list of what it opened.
fn live_hub(cfg: ServeConfig) -> Result<(Live, Arc<Hub>, Opened), String> {
    let opened = Opened::default();
    let list = Arc::clone(&opened);
    let open = move |url: &str| {
        list.lock().unwrap().push(url.to_string());
        Ok(())
    };
    let hub = Arc::new(Hub::with_opener(cfg, Box::new(open)));
    let answering = Arc::clone(&hub);
    Ok((
        Live::start(move |req| answering.handle_http(req))?,
        hub,
        opened,
    ))
}

/// Both tokens are set, and other computers may call.
fn house_config() -> ServeConfig {
    ServeConfig {
        source: SourceMode::Mesh,
        bind: "0.0.0.0".to_string(),
        token: Some(TOKEN.to_string()),
        view_token: Some(VIEW.to_string()),
        ..hub_config("prove-desk", "Prove Desk")
    }
}

fn bearer(token: &str) -> String {
    format!("Bearer {token}")
}

fn push(live: &Live, agents: &[AgentRecord]) -> Check {
    push_by(live, agents, now_epoch_s())
}

/// A push from a computer whose clock says `its_now_s`.
fn push_by(live: &Live, agents: &[AgentRecord], its_now_s: u64) -> Check {
    let body = build_push_payload("prove-box", "Prove Box", None, agents, true, its_now_s);
    let answer = live.call(
        "POST",
        "/api/push",
        &[HOUSE, ("Authorization", &bearer(TOKEN))],
        &body,
    )?;
    ensure(answer.status == 200, || {
        format!("the push was refused: {}", answer.text())
    })
}

fn find_agent(state: &JsonVal, id: &str) -> Result<JsonVal, String> {
    state
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|all| {
            all.iter()
                .find(|a| a.get("id").and_then(JsonVal::as_str) == Some(id))
        })
        .cloned()
        .ok_or_else(|| format!("{id} is not in {}", state.to_json()))
}

fn text_of(v: &JsonVal, key: &str) -> String {
    v.get(key)
        .and_then(JsonVal::as_str)
        .unwrap_or("")
        .to_string()
}

// -------------------------------------------------------------------- transcripts, the way both tools write them

/// `2026-12-20T10:00:00.000Z`
fn iso(ms: u64) -> String {
    let (days, rest) = (ms / 86_400_000, ms % 86_400_000);
    // Howard Hinnant's civil-from-days formula (UTC).
    let z = days + 719_468;
    let (era, doe) = (z / 146_097, z % 146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    let (h, m, s, ms) = (
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000,
    );
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}.{ms:03}Z")
}

fn prompt(at_s: u64, mode: &str) -> String {
    format!(
        r#"{{"type":"user","timestamp":"{}","cwd":"/x/web-api","permissionMode":"{mode}","message":{{"role":"user","content":"MARK a prompt"}}}}"#,
        iso(at_s * 1000)
    )
}

fn reply(at_s: u64, text: &str) -> String {
    let text = JsonVal::s(text).to_json();
    format!(
        r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"m-{at_s}","model":"claude-sonnet-5-6","stop_reason":"end_turn","content":[{{"type":"text","text":{text}}}]}}}}"#,
        iso(at_s * 1000)
    )
}

fn call(at_s: u64, id: &str, tool: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"m-{at_s}","model":"claude-sonnet-5-6","stop_reason":"tool_use","content":[{{"type":"tool_use","id":"{id}","name":"{tool}","input":{{"command":"MARK a command","description":"MARK"}}}}]}}}}"#,
        iso(at_s * 1000)
    )
}

fn result(at_s: u64, id: &str) -> String {
    format!(
        r#"{{"type":"user","timestamp":"{}","toolUseResult":{{"stdout":"MARK output"}},"message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"MARK output"}}]}}}}"#,
        iso(at_s * 1000)
    )
}

fn codex(at_s: u64, kind: &str, payload: &str) -> String {
    format!(
        r#"{{"timestamp":"{}","type":"{kind}","payload":{payload}}}"#,
        iso(at_s * 1000)
    )
}

fn write_lines(path: &Path, lines: &[String]) -> Check {
    fs::create_dir_all(path.parent().unwrap_or(path)).map_err(io_text)?;
    fs::write(path, lines.join("\n") + "\n").map_err(io_text)
}

fn claude_file(home: &Path, id: &str) -> PathBuf {
    home.join(".claude/projects/-x-web-api")
        .join(format!("{id}.jsonl"))
}

fn codex_file(home: &Path, id: &str) -> PathBuf {
    home.join(".codex/sessions/2026/12/20")
        .join(format!("rollout-{id}.jsonl"))
}

fn local_hub(home: &Path, change: impl FnOnce(&mut ServeConfig)) -> Hub {
    let mut cfg = ServeConfig {
        home_override: Some(home.to_path_buf()),
        ..hub_config("prove-desk", "Prove Desk")
    };
    change(&mut cfg);
    Hub::new(cfg)
}

/// State, reason, and since when, after one look at `now_s`.
fn look(hub: &Hub, id: &str, now_s: u64) -> Result<(String, String, u64), String> {
    hub.poll_once(now_s);
    let fleet = hub.fleet.lock().unwrap();
    let agent = fleet
        .find_agent("prove-desk", id)
        .ok_or_else(|| format!("{id} is not on the screen"))?;
    let why = agent.why.map(|w| w.as_str()).unwrap_or("");
    Ok((
        agent.state.as_str().to_string(),
        why.to_string(),
        agent.state_s,
    ))
}

fn expect(found: (String, String, u64), state: &str, why: &str, about: &str) -> Check {
    ensure((found.0.as_str(), found.1.as_str()) == (state, why), || {
        format!(
            "{about}: expected {state} {why}, got {} {}",
            found.0, found.1
        )
    })
}

// -------------------------------------------------------------------- the checks

fn access() -> Check {
    let (full, view, wrong) = (bearer(TOKEN), bearer(VIEW), bearer("wrong"));
    // The caller, then what it gets for state, link, open and push.
    type Row<'a> = (&'a str, Vec<(&'a str, &'a str)>, [u16; 4]);
    let callers: [Row; 9] = [
        ("the own screen", vec![], [200, 200, 200, 401]),
        ("the token", vec![HOUSE, ("Authorization", &full)], [200; 4]),
        (
            "a paired screen",
            vec![HOUSE, ("Authorization", &view)],
            [200, 403, 403, 403],
        ),
        ("anybody", vec![HOUSE], [401; 4]),
        (
            "a wrong token",
            vec![HOUSE, ("Authorization", &wrong)],
            [401; 4],
        ),
        (
            "an empty token",
            vec![HOUSE, ("Authorization", "Bearer ")],
            [401; 4],
        ),
        (
            "a website with its own name",
            vec![("Host", "evil.example")],
            [401; 4],
        ),
        (
            "a proxy",
            vec![("X-Forwarded-For", "203.0.113.9")],
            [401; 4],
        ),
        (
            "a proxy that says nothing about its caller",
            vec![("Connection", "close")],
            [401; 4],
        ),
    ];
    let which = r#"{"host_id":"prove-box","id":"a-1"}"#;
    for public_read in [false, true] {
        let (live, _, opened) = live_hub(ServeConfig {
            public_read,
            ..house_config()
        })?;
        let mut agent = sample_agent("a-1", AgentState::Working, now_epoch_s(), 5);
        agent.open_url = "https://example.com/run/1".to_string();
        agent.open_cmd = "cd '/x/web-api' && claude --resume a-1".to_string();
        push(&live, &[agent])?;
        for (who, headers, expected) in &callers {
            let [mut state, mut link, mut open, pushes] = *expected;
            if public_read && state == 401 && !who.starts_with("a website") {
                (state, link, open) = (200, 403, 403);
            }
            let touching: Vec<_> = headers.iter().copied().chain([TOUCH]).collect();
            let before = opened.lock().unwrap().len();
            let seen = live.call("GET", "/api/state", headers, "")?;
            ensure(seen.text().contains("/x/web-api") == (open == 200), || {
                format!("{who} (public read: {public_read}): wrong about the command of a chat")
            })?;
            let got = [
                seen.status,
                live.call("GET", "/api/link", &touching, "")?.status,
                live.call("POST", "/api/open", &touching, which)?.status,
                live.call(
                    "POST",
                    "/api/push",
                    headers,
                    r#"{"host_id":"x","agents":[]}"#,
                )?
                .status,
            ];
            let wanted = [state, link, open, pushes];
            ensure(got == wanted, || {
                format!("{who} (public read: {public_read}): expected {wanted:?} for state, link, open, push, got {got:?}")
            })?;
            let count = opened.lock().unwrap().len() - before;
            ensure(count == usize::from(open == 200), || {
                format!("{who} opened {count} links")
            })?;
        }
        for name in ["token", "t", "auth"] {
            let address = format!("/api/state?{name}={TOKEN}");
            let status = live.call("GET", &address, &[HOUSE], "")?.status;
            ensure(status == if public_read { 200 } else { 401 }, || {
                "a token in the address was accepted".to_string()
            })?;
            let text = live.call("GET", &address, &[HOUSE], "")?.text();
            ensure(!text.contains(r#""can_open":true"#), || {
                "a token in the address gave full access".to_string()
            })?;
        }
    }
    // A hub that listens only to itself does not even answer to a foreign name.
    let (live, ..) = live_hub(ServeConfig {
        bind: "127.0.0.1".to_string(),
        ..house_config()
    })?;
    for path in ["/", "/api/state", "/api/health"] {
        let status = live
            .call(
                "GET",
                path,
                &[("Host", "evil.example"), ("Authorization", &full)],
                "",
            )?
            .status;
        ensure(status == 403, || {
            format!("{path} answered to a foreign name with {status}")
        })?;
    }
    Ok(())
}

fn page_files() -> Check {
    let (live, ..) = live_hub(house_config())?;
    let index = live.call("GET", "/", &[HOUSE], "")?;
    ensure(
        index.status == 200 && index.header("Content-Type") == "text/html; charset=utf-8",
        || format!("the page itself: {}", index.head),
    )?;
    for asset in ASSETS {
        let path = format!("/{}", asset.path.replace(' ', "%20"));
        let got = live.call("GET", &path, &[HOUSE], "")?;
        ensure(got.status == 200 && got.body == asset.body, || {
            format!("{path} is not what was built in")
        })?;
        ensure(
            got.header("Content-Type") == asset.content_type && got.header("ETag") == asset.etag,
            || format!("{path}: {}", got.head),
        )?;
        let head = live.call("HEAD", &path, &[HOUSE], "")?;
        let length = head.header("Content-Length") == asset.body.len().to_string();
        ensure(head.status == 200 && head.body.is_empty() && length, || {
            format!("HEAD {path}: {}", head.head)
        })?;
        let known = live.call("GET", &path, &[HOUSE, ("If-None-Match", asset.etag)], "")?;
        ensure(known.status == 304 && known.body.is_empty(), || {
            format!("{path} was sent again: {}", known.head)
        })?;
        let policy = got.header("Content-Security-Policy");
        ensure(
            policy.starts_with("default-src 'self'") && !policy.contains("unsafe-eval"),
            || policy.to_string(),
        )?;
    }
    for path in [
        "/nothing.js",
        "/index",
        "/INDEX.HTML",
        "/index.html/",
        "/web/index.html",
    ] {
        let status = live.call("GET", path, &[HOUSE], "")?.status;
        ensure(status == 404, || format!("{path} gave {status}"))?;
    }
    Ok(())
}

fn web_dir() -> Check {
    let temp = TempFolder::new("prove-web");
    let site = temp.path().join("site");
    fs::create_dir_all(site.join("sub")).map_err(io_text)?;
    for (path, text) in [
        (site.join("index.html"), "my page"),
        (site.join("sub/my file.js"), "my script"),
        (site.join(".hidden.js"), "secret"),
        (temp.path().join("secret.txt"), "secret"),
    ] {
        fs::write(path, text).map_err(io_text)?;
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(temp.path().join("secret.txt"), site.join("link.txt"))
            .map_err(io_text)?;
        std::os::unix::fs::symlink(temp.path(), site.join("up")).map_err(io_text)?;
    }
    let (live, ..) = live_hub(ServeConfig {
        web_dir: Some(site.clone()),
        ..house_config()
    })?;
    for (path, text) in [
        ("/", "my page"),
        ("/index.html", "my page"),
        ("/sub/my%20file.js", "my script"),
    ] {
        let got = live.call("GET", path, &[HOUSE], "")?;
        ensure(
            got.status == 200 && got.text() == text && got.header("Cache-Control") == "no-store",
            || format!("{path}: {} {}", got.head, got.text()),
        )?;
    }
    let outside = temp.path().join("secret.txt").display().to_string();
    let outside = outside.replace(' ', "%20");
    for path in [
        "/../secret.txt",
        "/sub/../../secret.txt",
        "/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/%2e%2e%2fsecret.txt",
        "/..%5csecret.txt",
        "/%252e%252e/secret.txt",
        "//secret.txt",
        "/link.txt",
        "/up/secret.txt",
        "/.hidden.js",
        "/index.html%00.txt",
        "/sub",
        &outside,
        &format!("/{outside}"),
    ] {
        let got = live.call("GET", path, &[HOUSE], "")?;
        ensure(got.status == 404 && !got.text().contains("secret"), || {
            format!("{path} gave {}: {}", got.status, got.text())
        })?;
    }
    Ok(())
}

fn open_link() -> Check {
    let (live, _, opened) = live_hub(house_config())?;
    let link = |id: &str, url: &str| AgentRecord {
        open_url: url.to_string(),
        ..sample_agent(id, AgentState::Needs, now_epoch_s(), 5)
    };
    push(
        &live,
        &[
            link("thread", "t3code://threads/env-1/thread-1"),
            link("file", "file:///etc/passwd"),
            link("script", "javascript:alert(1)"),
            link("option", "--help"),
            link("none", ""),
        ],
    )?;
    let state = live.call("GET", "/api/state", &[], "")?;
    ensure(!state.text().contains("t3code"), || {
        "the page was told a link".to_string()
    })?;
    let state = state.json()?;
    ensure(
        find_agent(&state, "thread")?
            .get("open")
            .map(JsonVal::to_json)
            .as_deref()
            == Some(r#"{"link":true,"cmd":null}"#),
        || "the page was not told that there is something to open".to_string(),
    )?;
    let tap = |id: &str, headers: &[(&str, &str)]| {
        live.call(
            "POST",
            "/api/open",
            headers,
            &format!(r#"{{"host_id":"prove-box","id":"{id}"}}"#),
        )
        .map(|a| a.status)
    };
    for id in ["file", "script", "option", "none", "nobody"] {
        let status = tap(id, &[TOUCH])?;
        ensure(status == 404, || format!("a tap on '{id}' gave {status}"))?;
    }
    let status = tap("thread", &[])?;
    ensure(status == 403, || {
        format!("a tap without the header another website cannot send gave {status}")
    })?;
    ensure(opened.lock().unwrap().is_empty(), || {
        format!("opened {:?}", opened.lock().unwrap())
    })?;
    let status = tap("thread", &[TOUCH])?;
    let list = opened.lock().unwrap().clone();
    ensure(
        status == 200 && list == ["t3code://threads/env-1/thread-1"],
        || format!("HTTP {status}, opened {list:?}"),
    )
}

fn link_and_worlds() -> Check {
    let temp = TempFolder::new("prove-worlds");
    fs::write(temp.path().join("my-world.js"), "// mine").map_err(io_text)?;
    fs::write(temp.path().join("notes.txt"), "x").map_err(io_text)?;
    let config = |bind: &str| ServeConfig {
        bind: bind.to_string(),
        port: 8880,
        worlds_dir: Some(temp.path().to_path_buf()),
        ..house_config()
    };
    let (live, ..) = live_hub(config("192.168.1.20"))?;
    let link = live.call("GET", "/api/link", &[TOUCH], "")?.text();
    let wanted =
        format!(r#"{{"lan":true,"urls":["http://192.168.1.20:8880"],"view_token":"{VIEW}"}}"#);
    ensure(link == wanted, || format!("the link panel got {link}"))?;
    let (alone, ..) = live_hub(config("127.0.0.1"))?;
    let link = alone.call("GET", "/api/link", &[TOUCH], "")?.text();
    ensure(link.starts_with(r#"{"lan":false,"urls":[]"#), || {
        format!("a hub on its own said {link}")
    })?;

    let worlds = live.call("GET", "/api/worlds", &[], "")?.text();
    ensure(worlds == r#"{"custom":["my-world.js"]}"#, || worlds.clone())?;
    let world = live.call("GET", "/custom/my-world.js", &[HOUSE], "")?;
    ensure(
        world.text() == "// mine" && world.header("Content-Type").starts_with("text/javascript"),
        || world.head.clone(),
    )?;
    for path in [
        "/custom/notes.txt",
        "/custom/../my-world.js",
        "/custom/%2e%2e/my-world.js",
        "/custom/",
    ] {
        let status = live.call("GET", path, &[HOUSE], "")?.status;
        ensure(status == 404, || format!("{path} gave {status}"))?;
    }
    Ok(())
}

/// Text in every place where either tool writes some. Titles are left out: the tool made them to be shown.
fn chat_lines_full_of_text(at_s: u64) -> (Vec<String>, Vec<String>) {
    let block = |content: &str| {
        format!(
            r#"{{"type":"assistant","timestamp":"{}","message":{{"role":"assistant","id":"m-1","model":"claude-sonnet-5-6","stop_reason":"tool_use","content":[{content}]}}}}"#,
            iso(at_s * 1000)
        )
    };
    let claude = vec![
        prompt(at_s, "default"),
        r#"{"type":"last-prompt","lastPrompt":"MARK","sessionId":"s"}"#.to_string(),
        r#"{"type":"queue-operation","operation":"enqueue","content":"MARK"}"#.to_string(),
        r#"{"type":"attachment","attachment":{"type":"file","filename":"MARK","content":"MARK"}}"#
            .to_string(),
        r#"{"type":"system","subtype":"hook","content":"MARK"}"#.to_string(),
        block(r#"{"type":"thinking","thinking":"MARK a thought"}"#),
        block(r#"{"type":"text","text":"MARK a remark"}"#),
        call(at_s, "t1", "Bash"),
        format!(
            r#"{{"type":"call-started","timestamp":"{}","toolUseId":"t1","name":"Bash","input":{{"command":"MARK"}}}}"#,
            iso(at_s * 1000)
        ),
        result(at_s, "t1"),
        call(at_s, "t2", "Edit"),
        result(at_s, "t2"),
        block(
            r#"{"type":"tool_use","id":"t3","name":"AskUserQuestion","input":{"questions":[{"question":"MARK?","header":"MARK","options":[{"label":"MARK"}]}]}}"#,
        ),
        result(at_s, "t3"),
        block(
            r#"{"type":"tool_use","id":"t4","name":"ExitPlanMode","input":{"plan":"MARK a plan"}}"#,
        ),
        result(at_s, "t4"),
        reply(at_s, "MARK a reply. MARK, is that right?"),
        prompt(at_s, "default"),
        reply(at_s, "MARK all done."),
        reply(at_s, "API Error: MARK").replacen("{", r#"{"isApiErrorMessage":true,"#, 1),
    ];
    let codex = vec![
        codex(
            at_s,
            "session_meta",
            r#"{"id":"c-1","cwd":"/x/web-api","source":"cli","base_instructions":{"text":"MARK"},"instructions":"MARK"}"#,
        ),
        codex(at_s, "event_msg", r#"{"type":"task_started"}"#),
        codex(
            at_s,
            "turn_context",
            r#"{"cwd":"/x/web-api","model":"gpt-6-codex","approval_policy":"on-request","user_instructions":"MARK"}"#,
        ),
        codex(
            at_s,
            "event_msg",
            r#"{"type":"user_message","message":"MARK","text_elements":["MARK"]}"#,
        ),
        codex(
            at_s,
            "response_item",
            r#"{"type":"message","role":"user","content":[{"type":"input_text","text":"MARK"}]}"#,
        ),
        codex(
            at_s,
            "response_item",
            r#"{"type":"reasoning","summary":[{"type":"summary_text","text":"MARK"}]}"#,
        ),
        codex(
            at_s,
            "response_item",
            r#"{"type":"function_call","call_id":"r1","name":"exec_command","arguments":"{\"cmd\":\"MARK\"}"}"#,
        ),
        codex(
            at_s,
            "response_item",
            r#"{"type":"function_call_output","call_id":"r1","output":"MARK"}"#,
        ),
        codex(
            at_s,
            "response_item",
            r#"{"type":"custom_tool_call","call_id":"p1","name":"apply_patch","input":"MARK"}"#,
        ),
        codex(
            at_s,
            "event_msg",
            r#"{"type":"agent_message","message":"MARK, right?"}"#,
        ),
        codex(
            at_s,
            "response_item",
            r#"{"type":"message","role":"assistant","phase":"final_answer","content":[{"type":"output_text","text":"MARK, right?"}]}"#,
        ),
        codex(
            at_s,
            "event_msg",
            r#"{"type":"task_complete","last_agent_message":"MARK, right?"}"#,
        ),
        codex(at_s, "event_msg", r#"{"type":"error","message":"MARK"}"#),
        codex(
            at_s,
            "event_msg",
            r#"{"type":"turn_aborted","reason":"MARK"}"#,
        ),
        codex(
            at_s,
            "compacted",
            r#"{"message":"MARK","replacement_history":[{"text":"MARK"}]}"#,
        ),
    ];
    (claude, codex)
}

fn private_by_default() -> Check {
    let temp = TempFolder::new("prove-private");
    let home = temp.path();
    let now_s = now_epoch_s();
    let (claude, codex) = chat_lines_full_of_text(now_s - 100);
    for line in claude
        .iter()
        .chain(&codex)
        .filter(|l| !l.contains("task_started"))
    {
        json::parse(line).map_err(|e| format!("a planted line is not JSON: {e}: {line}"))?;
        ensure(line.contains("MARK"), || format!("no text in {line}"))?;
    }
    // One chat for every place where a chat can stand, so each line is once the newest one.
    for n in 1..=claude.len() {
        write_lines(&claude_file(home, &format!("chat-{n:02}")), &claude[..n])?;
    }
    for n in 1..=codex.len() {
        write_lines(&codex_file(home, &format!("chat-{n:02}")), &codex[..n])?;
    }
    let title =
        r#"{"type":"ai-title","aiTitle":"Auth migration","sessionId":"titled"}"#.to_string();
    write_lines(
        &claude_file(home, "titled"),
        &[prompt(now_s - 100, "default"), title],
    )?;
    // A program that calls a chat after its first prompt.
    let title = r#"{"type":"custom-title","customTitle":"MARK a prompt"}"#.to_string();
    write_lines(
        &claude_file(home, "repeated"),
        &[prompt(now_s - 100, "default"), title],
    )?;

    // Somebody who writes down everything a helper sends.
    let heard = Arc::new(Mutex::new(String::new()));
    let notes = Arc::clone(&heard);
    let listener = Live::start(move |req| {
        notes
            .lock()
            .unwrap()
            .push_str(&String::from_utf8_lossy(&req.body));
        HttpResponse::ok_json("{}".to_string())
    })?;

    for (show_text, show_titles) in [(false, true), (true, true), (true, false)] {
        let (live, hub, _) = live_hub(ServeConfig {
            source: SourceMode::Local,
            home_override: Some(home.to_path_buf()),
            show_text,
            show_titles,
            ..house_config()
        })?;
        // Once while everything is fresh, and once when silent commands count as waiting.
        for later_s in [0, 60, 600] {
            hub.poll_once(now_s + later_s);
            let state = live.call("GET", "/api/state", &[], "")?;
            let text = state.text();
            ensure(text.contains("MARK") == show_text, || {
                let at = text.find("MARK").unwrap_or(0);
                let around: String = text[..at]
                    .chars()
                    .rev()
                    .take(300)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                format!("show_text is {show_text}, but the page gets: {around}MARK")
            })?;
            let agents = state
                .json()?
                .get("agents")
                .and_then(JsonVal::as_arr)
                .map(<[_]>::len)
                .unwrap_or(0);
            ensure(agents >= claude.len() + codex.len() - 5, || {
                format!("only {agents} chats were on the screen")
            })?;
            ensure(
                text.contains("Auth migration") == show_titles && text.contains("web-api 2"),
                || format!("show_titles is {show_titles}, but the names are not like that"),
            )?;
        }

        heard.lock().unwrap().clear();
        let mut helper = Helper::with_home(
            AgentConfig {
                hub_url: format!("http://127.0.0.1:{}", listener.port),
                token: TOKEN.to_string(),
                host_id: "prove-box".to_string(),
                host_label: "Prove Box".to_string(),
                interval_s: 3,
                caprock_url: None,
                feeds_dir: None,
                feed_path: None,
                needs_ttl_s: FleetConfig::default().needs_ttl_s,
                once: true,
                show_text,
                show_titles,
                done_ttl_s: DEFAULT_DONE_TTL_S,
            },
            Some(home.to_path_buf()),
        );
        let (count, _) = helper.push()?;
        let sent = heard.lock().unwrap().clone();
        ensure(
            count > 20 && sent.contains("Auth migration") == show_titles,
            || format!("the helper sent {count} chats, and show_titles is {show_titles}: {sent}"),
        )?;
        ensure(sent.contains("MARK") == show_text, || {
            format!("show_text is {show_text}, but the push says: {sent}")
        })?;
        let own_names = !(show_text && show_titles);
        ensure(
            sent.contains(&format!(r#""own_names":{own_names}"#)),
            || format!("the helper does not say that own_names is {own_names}: {sent}"),
        )?;
    }

    // An older helper sends text. The hub does not pass it on.
    let (live, ..) = live_hub(house_config())?;
    let mut old = sample_agent("claude:old", AgentState::Working, now_s, 5);
    old.line = "MARK from an older helper".to_string();
    old.source = "local-claude".to_string();
    push(&live, &[old])?;
    let text = live.call("GET", "/api/state", &[], "")?.text();
    ensure(
        !text.contains("MARK") && text.contains("Running a command"),
        || format!("text of an older helper: {text}"),
    )
}

fn questions() -> Check {
    let temp = TempFolder::new("prove-question");
    let now_s = now_epoch_s();
    let start = now_s - 60;
    for (id, text, state, why) in [
        (
            "asks",
            "Two ways are open.\n\n**Which one do you want?**",
            "needs",
            "question",
        ),
        (
            "rhetorical",
            "Why did it fail? The cache was cold. Fixed.",
            "done",
            "",
        ),
        ("code", "I renamed it to `is_ready?`", "done", ""),
        ("address", "It is at https://example.com/?", "done", ""),
        ("finished", "All set.", "done", ""),
    ] {
        write_lines(
            &claude_file(temp.path(), id),
            &[prompt(start, "default"), reply(start + 10, text)],
        )?;
        let hub = local_hub(temp.path(), |_| {});
        expect(
            look(&hub, &format!("claude:{id}"), now_s)?,
            state,
            why,
            text,
        )?;
    }
    // Codex says so in another way.
    let lines = [
        codex(
            start,
            "session_meta",
            r#"{"id":"c-1","cwd":"/x/web-api","source":"cli"}"#,
        ),
        codex(start, "event_msg", r#"{"type":"task_started"}"#),
        codex(
            start + 5,
            "event_msg",
            r#"{"type":"task_complete","last_agent_message":"Shall I go on?"}"#,
        ),
    ];
    write_lines(&codex_file(temp.path(), "asks"), &lines)?;
    let hub = local_hub(temp.path(), |_| {});
    let found = look(&hub, "codex:rollout-asks", now_s)?;
    ensure(found.2 == start + 5, || {
        format!("it waits since {}, not since {}", start + 5, found.2)
    })?;
    expect(found, "needs", "question", "Codex")
}

fn never_asks() -> Check {
    let temp = TempFolder::new("prove-modes");
    let now_s = now_epoch_s();
    let start = now_s - 300;
    let mut cases: Vec<(String, &str, &str)> = Vec::new();
    for (mode, tool, state, why) in [
        ("default", "Bash", "needs", "approval"),
        ("default", "Edit", "needs", "approval"),
        ("acceptEdits", "Edit", "working", ""),
        ("acceptEdits", "Bash", "needs", "approval"),
        ("bypassPermissions", "Bash", "working", ""),
        ("dontAsk", "Bash", "working", ""),
        ("auto", "Edit", "working", ""),
    ] {
        let id = format!("{mode}-{tool}");
        write_lines(
            &claude_file(temp.path(), &id),
            &[prompt(start, mode), call(start + 1, "t1", tool)],
        )?;
        cases.push((format!("claude:{id}"), state, why));
    }
    for (id, policy, state, why) in [
        (
            "asks",
            r#""approval_policy":"untrusted""#,
            "needs",
            "approval",
        ),
        ("never", r#""approval_policy":"never""#, "working", ""),
        (
            "full",
            r#""approval_policy":"on-request","sandbox_policy":{"type":"danger-full-access"}"#,
            "working",
            "",
        ),
    ] {
        let lines = [
            codex(
                start,
                "session_meta",
                r#"{"id":"c-1","cwd":"/x/web-api","source":"cli"}"#,
            ),
            codex(start, "event_msg", r#"{"type":"task_started"}"#),
            codex(
                start,
                "turn_context",
                &format!(r#"{{"cwd":"/x/web-api",{policy}}}"#),
            ),
            codex(
                start + 1,
                "response_item",
                r#"{"type":"function_call","call_id":"r1","name":"exec_command","arguments":"{}"}"#,
            ),
        ];
        write_lines(&codex_file(temp.path(), id), &lines)?;
        cases.push((format!("codex:rollout-{id}"), state, why));
    }
    let hub = local_hub(temp.path(), |_| {});
    for (id, state, why) in cases {
        expect(look(&hub, &id, now_s)?, state, why, &id)?;
    }
    Ok(())
}

fn done_length() -> Check {
    let temp = TempFolder::new("prove-done");
    let now_s = now_epoch_s();
    write_lines(
        &claude_file(temp.path(), "chat"),
        &[prompt(now_s - 60, "default"), reply(now_s - 30, "All set.")],
    )?;
    for ttl_s in [DEFAULT_DONE_TTL_S, 300] {
        let hub = local_hub(temp.path(), |cfg| cfg.done_ttl_s = ttl_s);
        for (later_s, state) in [
            (0, "done"),
            (ttl_s - 31, "done"),
            (ttl_s - 28, "idle"),
            (ttl_s + 3000, "idle"),
        ] {
            let found = look(&hub, "claude:chat", now_s + later_s)?;
            let began = if state == "done" {
                now_s - 30
            } else {
                now_s - 30 + ttl_s
            };
            ensure(found.2 == began, || {
                format!("{state} began at {}, not at {began}", found.2)
            })?;
            expect(
                found,
                state,
                "",
                &format!("{later_s} s later, with {ttl_s} s to stay"),
            )?;
        }
    }
    Ok(())
}

fn exact_alerts() -> Check {
    let temp = TempFolder::new("prove-hook");
    let home = temp.path();
    let now_s = now_epoch_s();
    let file = claude_file(home, "chat");
    let mut lines = vec![
        prompt(now_s - 20, "default"),
        call(now_s - 10, "t1", "Bash"),
    ];
    write_lines(&file, &lines)?;
    let event = |name: &str, more: &str, at_s: u64| {
        let raw = format!(
            r#"{{"session_id":"chat","transcript_path":"/x","cwd":"/x/MARK","hook_event_name":"{name}","tool_input":{{"command":"MARK"}},"prompt":"MARK"{more}}}"#
        );
        hooks::take_event(home, raw.as_bytes(), at_s * 1000).map_err(io_text)
    };
    let hub = local_hub(home, |_| {});
    let id = "claude:chat";
    expect(
        look(&hub, id, now_s)?,
        "working",
        "",
        "a command that runs for ten seconds",
    )?;

    event("PermissionRequest", r#","tool_name":"Bash""#, now_s - 9)?;
    let found = look(&hub, id, now_s)?;
    ensure(found.2 == now_s - 9, || {
        "the wait does not begin when it was asked".to_string()
    })?;
    expect(
        found,
        "needs",
        "approval",
        "Claude Code asked for permission",
    )?;
    let signal = home.join(".config/otherworld/signals/chat.json");
    let text = fs::read_to_string(&signal).map_err(io_text)?;
    let wanted = |more: &str| {
        let at_ms = (now_s - 9) * 1000;
        format!(r#"{{"state":"needs","why":"approval","at_ms":{at_ms}{more}}}"#)
    };
    ensure(text == wanted(r#","unsure":true"#), || {
        format!("the signal file says {text}")
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&signal).map_err(io_text)?.permissions().mode() & 0o777;
        ensure(mode == 0o600, || {
            format!("the signal file has mode {mode:o}")
        })?;
    }

    // Another hook can say yes before the person is asked. Then nobody confirms the ask, and the command just runs.
    let later = |s: u64| look(&local_hub(home, |_| {}), id, now_s + s);
    for s in [10, 600] {
        expect(later(s)?, "working", "", "an ask that nobody confirmed")?;
    }
    event(
        "Notification",
        r#","notification_type":"permission_prompt""#,
        now_s - 3,
    )?;
    let text = fs::read_to_string(&signal).map_err(io_text)?;
    ensure(text == wanted(""), || {
        format!("the signal file says {text}")
    })?;
    for s in [10, 600] {
        let found = later(s)?;
        ensure(found.2 == now_s - 9, || {
            "the confirmed wait begins at another time".to_string()
        })?;
        expect(found, "needs", "approval", "the question is on the screen")?;
    }

    // The person said yes. No hook tells that, but the transcript goes on.
    lines.push(result(now_s - 5, "t1"));
    write_lines(&file, &lines)?;
    expect(
        look(&hub, id, now_s)?,
        "working",
        "",
        "the command came back after the ask",
    )?;

    // The end of a turn shows at once, without the usual moment of doubt.
    lines.push(reply(now_s - 1, "All set."));
    write_lines(&file, &lines)?;
    expect(
        look(&hub, id, now_s)?,
        "working",
        "",
        "one second after a reply it may still go on",
    )?;
    event("Stop", "", now_s)?;
    expect(
        look(&hub, id, now_s)?,
        "done",
        "",
        "Claude Code said that the turn is over",
    )?;
    event("UserPromptSubmit", "", now_s + 5)?;
    expect(
        look(&hub, id, now_s + 6)?,
        "working",
        "",
        "a new prompt, before the transcript has it",
    )?;

    // Old files go away by themselves.
    let old = home.join(".config/otherworld/signals/old.json");
    fs::write(&old, wanted("")).map_err(io_text)?;
    let long_ago = UNIX_EPOCH + Duration::from_secs(now_s - 30 * 86_400);
    fs::File::options()
        .write(true)
        .open(&old)
        .and_then(|f| f.set_modified(long_ago))
        .map_err(io_text)?;
    look(&local_hub(home, |_| {}), id, now_s + 6)?;
    ensure(!old.exists() && signal.exists(), || {
        "the old signal is still there, or the new one is gone".to_string()
    })
}

fn hook_settings() -> Check {
    let temp = TempFolder::new("prove-settings");
    let home = temp.path();
    let exe = Path::new("/opt/two words/otherworld");
    let install = || hooks::install_claude_hooks(home, exe);
    ensure(install()? == HookChange::NoClaude, || {
        "it made settings for a program that is not there".to_string()
    })?;

    let real = home.join("dotfiles").join("settings.json");
    fs::create_dir_all(home.join(".claude")).map_err(io_text)?;
    fs::create_dir_all(home.join("dotfiles")).map_err(io_text)?;
    let settings = home.join(".claude").join("settings.json");
    let awkward = concat!(
        "{\n    \"zeta\": 12345678901234567890123,\n    \"tiny\": 1.50e-7, \"half\": 0.10,\n    \"name\": \"Gr\\u00fc\\u00dfe 🚀 \\/ \\\" \",\n",
        "    \"hooks\": {\n        \"Stop\": [ { \"hooks\": [ { \"type\": \"command\", \"command\": \"say done\" } ] } ],\n",
        "        \"PreToolUse\": []\n    },\n    \"alpha\": [ 1,2 , 3 ]\n}\n"
    );
    fs::write(&real, awkward).map_err(io_text)?;
    #[cfg(unix)]
    std::os::unix::fs::symlink(&real, &settings).map_err(io_text)?;
    #[cfg(not(unix))]
    fs::copy(&real, &settings).map_err(io_text)?;

    let backup = match install()? {
        HookChange::Changed { backup } => backup,
        other => return Err(format!("the first install said {other:?}")),
    };
    let kept = fs::read_to_string(&backup).map_err(io_text)?;
    ensure(kept == awkward, || {
        format!("the backup is not what was there: {kept}")
    })?;
    let now = fs::read_to_string(&settings).map_err(io_text)?;
    ensure(hooks::claude_hooks_installed(home), || {
        format!("our hook is not in {now}")
    })?;
    for part in [
        "12345678901234567890123",
        "1.50e-7",
        "0.10",
        r#""Gr\u00fc\u00dfe 🚀 \/ \" ""#,
        "say done",
        "[ 1,2 , 3 ]",
    ] {
        ensure(now.contains(part), || format!("{part} is gone from {now}"))?;
    }
    json::parse(&now).map_err(|e| format!("the new settings are broken: {e}"))?;
    ensure(install()? == HookChange::AlreadyDone, || {
        "a second install changed something".to_string()
    })?;
    let is_link = fs::symlink_metadata(&settings)
        .map_err(io_text)?
        .file_type()
        .is_symlink();
    ensure(is_link == cfg!(unix), || {
        "the link to the real file is gone".to_string()
    })?;

    ensure(
        matches!(
            hooks::remove_claude_hooks(home)?,
            HookChange::Changed { .. }
        ),
        || "nothing was removed".to_string(),
    )?;
    let after = fs::read_to_string(&settings).map_err(io_text)?;
    ensure(after == awkward, || {
        format!("after taking it out again the file is: {after}")
    })?;
    ensure(!hooks::claude_hooks_installed(home), || {
        "it is still installed".to_string()
    })?;
    ensure(
        hooks::remove_claude_hooks(home)? == HookChange::AlreadyDone,
        || "it removed something else".to_string(),
    )?;

    fs::write(&settings, "{ \"hooks\": { // mine\n } }").map_err(io_text)?;
    let refused = install();
    let text = fs::read_to_string(&settings).map_err(io_text)?;
    ensure(refused.is_err() && text.contains("// mine"), || {
        format!("a file it cannot read was changed: {text}")
    })
}

fn state_clock() -> Check {
    let (live, hub, _) = live_hub(house_config())?;
    let began = |live: &Live| -> Result<(String, u64), String> {
        let state = live.call("GET", "/api/state", &[], "")?.json()?;
        let agent = find_agent(&state, "a-1")?;
        Ok((
            text_of(&agent, "state"),
            agent.get("state_s").and_then(JsonVal::as_u64).unwrap_or(0),
        ))
    };
    let status = |hub: &Hub, now_s: u64| {
        let mut fleet = hub.fleet.lock().unwrap();
        fleet.tick(now_s);
        let state = fleet.snapshot_json(now_s, false, "", true);
        let machine = super::find_machine(&state, "prove-box").map(|m| text_of(m, "status"));
        machine.unwrap_or_default()
    };
    // A source that does not know when its agent began to wait, only that it does.
    let waits = |updated_s: u64| sample_agent("a-1", AgentState::Needs, updated_s, 5);
    let now_s = now_epoch_s();
    push(&live, &[waits(now_s - 100)])?;
    let first = began(&live)?;
    ensure(first == ("needs".to_string(), now_s - 100), || {
        format!("at first: {first:?}")
    })?;
    for (silent_s, name) in [(60, "stale"), (600, "offline")] {
        let is = status(&hub, now_epoch_s() + silent_s);
        ensure(is == name, || {
            format!("after {silent_s} s of silence it is {is}")
        })?;
        push(&live, &[waits(now_s)])?;
        let again = began(&live)?;
        ensure(again == first, || {
            format!(
                "back from {name}, it waits since {}, not since {}",
                again.1, first.1
            )
        })?;
    }
    for its_now_s in [now_s + 7200, now_s - 7200] {
        let agent = AgentRecord {
            state_s: its_now_s - 100,
            ..waits(its_now_s)
        };
        push_by(&live, &[agent], its_now_s)?;
        let (state, since_s) = began(&live)?;
        ensure(state == "needs" && since_s.abs_diff(first.1) <= 5, || {
            format!("the clock over there says {its_now_s}, and here it {state} since {since_s}, not {}", first.1)
        })?;
    }
    push(&live, &[sample_agent("a-1", AgentState::Working, now_s, 5)])?;
    let working = began(&live)?;
    ensure(working.0 == "working" && working.1 >= now_s, || {
        format!("a new state with an old clock: {working:?}")
    })
}

fn demo() -> Check {
    let start = now_epoch_s() / 120 * 120;
    let mut fleet = FleetState::new(FleetConfig::default());
    let mut seen: Vec<(String, Vec<AgentState>)> = Vec::new();
    let (mut most_waiting, mut quiet_seconds, mut with_command) = (0, 0, 0);
    for now_s in start..start + 240 {
        apply_demo_tick(&mut fleet, now_s, DemoProfile::Active, false);
        let state = fleet.snapshot_json(now_s, true, "", true);
        let agents = state
            .get("agents")
            .and_then(JsonVal::as_arr)
            .unwrap_or_default();
        let waiting = agents
            .iter()
            .filter(|a| text_of(a, "state") == "needs")
            .count();
        most_waiting = most_waiting.max(waiting);
        quiet_seconds += usize::from(waiting == 0);
        with_command = agents
            .iter()
            .filter(|a| a.get("open").and_then(|o| o.get("cmd")).is_some())
            .count();
        for agent in agents {
            let (id, now) = (
                text_of(agent, "id"),
                AgentState::from_str(&text_of(agent, "state")),
            );
            match seen.iter_mut().find(|(known, _)| *known == id) {
                Some((_, states)) if states.last() == Some(&now) => {}
                Some((_, states)) => states.push(now),
                None => seen.push((id, vec![now])),
            }
        }
    }
    let happens = |from: AgentState, to: AgentState| {
        seen.iter()
            .any(|(_, s)| s.windows(2).any(|w| w == [from, to]))
    };
    use AgentState::{Done, Failed, Needs, Working};
    for (from, to, what) in [
        (Working, Needs, "nobody asks"),
        (Needs, Working, "nobody gets an answer"),
        (Working, Done, "nobody finishes"),
        (Working, Failed, "nobody fails"),
        (Failed, Working, "nobody tries again"),
    ] {
        ensure(happens(from, to), || what.to_string())?;
    }
    ensure(
        (1..=2).contains(&most_waiting) && quiet_seconds > 60,
        || format!("up to {most_waiting} wait, and nobody waits for {quiet_seconds} of 240 s"),
    )?;
    ensure(with_command == 2, || {
        format!("{with_command} agents have a command, not two")
    })?;
    // The two fixed pictures are the same whenever they are taken.
    for (profile, waiting, stale) in [(DemoProfile::Calm, 0, 0), (DemoProfile::Stale, 1, 1)] {
        for now_s in [start, start + 37, start + 91] {
            let mut fleet = FleetState::new(FleetConfig::default());
            apply_demo_tick(&mut fleet, now_s, profile, false);
            let totals = fleet
                .snapshot_json(now_s, true, "", true)
                .get("totals")
                .cloned()
                .unwrap_or(JsonVal::Null);
            let count = |key: &str| totals.get(key).and_then(JsonVal::as_u64);
            ensure(
                (count("waiting"), count("hosts_stale")) == (Some(waiting), Some(stale)),
                || format!("{profile:?} at {now_s}: {}", totals.to_json()),
            )?;
        }
    }
    Ok(())
}
