//! End-to-end reliability & security proof harness (`otherworld prove`).
//!
//! Spins up real local TCP listeners on ephemeral ports and verifies 33 product guarantees
//! over live HTTP. The first 20 are in this file, the others in `prove/rules.rs`:
//!   1. Auth: unauthenticated push AND empty-token hubs reject POST /api/push (HTTP 401).
//!   2. Alert + Tier 4: remote `needs` push surfaces with machine label and verified Tier 4 spire.
//!   3. Clear: resolving ask clears amber immediately (`waiting = 0`, `needs_cleared = 1`).
//!   4. Stale: silent peer enters timestamped `stale` preserving last-good agents (0 false zeros).
//!   5. Recovery: reconnect returns to `ok` with 0 duplicate `needs_appeared` alerts.
//!   6. Healthy zero: idle peer reports explicit `ok` with `agents = 0`.
//!   7. TTL decay: 6-day-old `needs` ask decays cleanly to `idle` (0 ghost alarms).
//!   8. Header cap: oversized unauthenticated request line is rejected immediately (HTTP 414/431).
//!   9. Codex local: finished Codex session (`function_call_output` + `task_complete`) is `done`, not `needs`.
//!  10. Auto dedup: same session in Caprock + local transcript counts once (0 double-counting).
//!  11. Auto outage: brief Caprock outage preserves asks as `stale` and recovers with 0 duplicate alerts.
//!  12. Caprock offline: sustained outage transitions `stale -> offline` and never bounces back to `stale`.
//!  13. Auto fallback: if Caprock quits past grace, Auto mode falls back to local readers cleanly.
//!  14. Subagents calm: 3-minute-old `Agent` and `wait_agent` calls stay `working` (0 false amber).
//!  15. Parallel tools: `[AskUserQuestion, Read]` + `tool_result(Read)` keeps `needs` active.
//!  16. Ended dedup & immutable `since_s`: ended Caprock sessions don't resurrect, and new turns keep building plots pinned.
//!  17. Codex `exec`: real `custom_tool_call` `exec` pending at 120s surfaces `needs` (plus `request_user_input_async`).
//!  18. Abandoned calls: real typed user prompt clears an abandoned ask/tool call (while `isMeta` does not).
//!  19. String-prompt thinking & `/v1/sessions`-only ended dedup: typed string prompt stays `working`, and an ended session listed only in `/v1/sessions` stays hidden when `/v1/sessions` fails and after Caprock quits.
//!  20. Resumed `at_prompt` session: an open `at_prompt` session that later hits `AskUserQuestion` after Caprock quits immediately surfaces as `needs`.
//!  21. Access: own screen, token, paired screen and strangers get exactly what `docs/API.md` says, and no token works in an address.
//!  22. Page: every built-in file has its type and ETag; `If-None-Match` gives 304, `HEAD` gives no body.
//!  23. Web folder: `..`, encoded paths, hidden files and links never lead out of `web_dir`.
//!  24. Open: a tap sends an id, the hub opens that agent's own link, and only the allowed kinds of link.
//!  25. Link panel and worlds: addresses for other screens, and the person's own worlds.
//!  26. Private by default: a marker in every text field of both transcripts reaches neither the state nor a push.
//!  27. Questions: a reply that ends with a question is `needs`/`question`; any other reply is `done`.
//!  28. Never asks: a silent command is no wait in a chat that never asks for permission.
//!  29. Done length: a finished chat is `done` for `done_ttl_s`, then `idle`.
//!  30. Exact alerts: a hook event beats the guess, newer transcript lines beat the hook event.
//!  31. Hook settings: installing and removing our hook leaves every other byte of the settings as it was.
//!  32. State clock: `state_s` survives a machine that goes stale or offline and comes back.
//!  33. Demo: one asks and gets an answer, one finishes, one fails and tries again, never more than two wait.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::agent::build_push_payload;
use crate::http::{http_get, http_post_json, serve_listener, HttpRequest, HttpResponse};
use crate::json::{self, JsonVal};
use crate::model::{
    now_epoch_s, AgentActivity, AgentRecord, AgentState, FleetConfig, MachineMetrics,
    DEFAULT_DONE_TTL_S,
};
use crate::server::{Hub, ServeConfig, SourceMode};

mod rules;

const FIRST_CHECKS: usize = 20;
const ALL_CHECKS: usize = 33;

/// A hub that reads only what a check gives it: no Caprock, no home folder of a real person, no token.
pub fn hub_config(host_id: &str, host_label: &str) -> ServeConfig {
    ServeConfig {
        bind: "127.0.0.1".to_string(),
        port: 0,
        source: SourceMode::Local,
        caprock_url: String::new(),
        host_id: host_id.to_string(),
        host_label: host_label.to_string(),
        token: None,
        view_token: None,
        public_read: false,
        show_text: false,
        show_titles: true,
        ui_world: "quest".to_string(),
        ui_chime: false,
        web_dir: None,
        worlds_dir: None,
        feeds_dir: None,
        feed_path: None,
        home_override: Some(PathBuf::from("no-such-home")),
        done_ttl_s: DEFAULT_DONE_TTL_S,
        fleet_cfg: FleetConfig::default(),
    }
}

fn sample_agent(id: &str, state: AgentState, updated_s: u64, runs: u32) -> AgentRecord {
    AgentRecord {
        id: id.to_string(),
        host_id: "remote-mac".to_string(),
        host_label: "Remote Mac".to_string(),
        name: "Refactor Engine".to_string(),
        project: "sample-repo".to_string(),
        provider: "claude".to_string(),
        model: "Sonnet".to_string(),
        state,
        activity: AgentActivity::Run,
        line: if state == AgentState::Needs {
            "Approve test run".to_string()
        } else {
            "Running tests".to_string()
        },
        since_s: updated_s.saturating_sub(30),
        updated_s,
        runs,
        cost_usd: 0.42,
        source: "mesh".to_string(),
        ..AgentRecord::default()
    }
}

fn stop_server(port: u16, stop: &Arc<AtomicBool>, handle: thread::JoinHandle<()>) {
    stop.store(true, Ordering::Relaxed);
    let _ = TcpStream::connect(("127.0.0.1", port));
    let _ = handle.join();
}

fn fetch_state(base: &str) -> Result<JsonVal, String> {
    let r = http_get(&format!("{base}/api/state"), 3000)?;
    if r.status != 200 {
        return Err(format!("GET /api/state returned HTTP {}", r.status));
    }
    json::parse(&r.body)
}

fn count_alerts(state: &JsonVal, kind: &str) -> usize {
    state
        .get("alerts")
        .and_then(JsonVal::as_arr)
        .map(|arr| {
            arr.iter()
                .filter(|a| a.get("kind").and_then(JsonVal::as_str) == Some(kind))
                .count()
        })
        .unwrap_or(0)
}

fn find_machine<'a>(state: &'a JsonVal, id: &str) -> Option<&'a JsonVal> {
    state
        .get("machines")
        .and_then(JsonVal::as_arr)?
        .iter()
        .find(|m| m.get("id").and_then(JsonVal::as_str) == Some(id))
}

struct MockCaprock {
    port: u16,
    healthy: Arc<AtomicBool>,
    sessions_healthy: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockCaprock {
    fn start(session_id: String) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("mock bind: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("mock addr: {e}"))?
            .port();
        let healthy = Arc::new(AtomicBool::new(true));
        let sessions_healthy = Arc::new(AtomicBool::new(true));
        let stop = Arc::new(AtomicBool::new(false));
        let h_flag = Arc::clone(&healthy);
        let sh_flag = Arc::clone(&sessions_healthy);
        let s_flag = Arc::clone(&stop);

        let handle = thread::Builder::new()
            .spawn(move || {
                let handler = Arc::new(move |req: &HttpRequest| {
                    if !h_flag.load(Ordering::Relaxed) {
                        return HttpResponse::err(503, "caprock down");
                    }
                    let now = now_epoch_s();
                    let old_idle = now.saturating_sub(3 * 3600);
                    let open_idle = now.saturating_sub(60);
                    if req.path.contains("/v1/work") {
                        let body = format!(
                            r#"{{"now":{now},"sessions":[{{"session_id":"{session_id}","agent":"claude","name":"Same Session","state":"waiting_you","worked_at":{now},"started_at":{now}}},{{"session_id":"ended-old-sid","agent":"claude","name":"Ended Session","state":"at_prompt","worked_at":{old_idle},"started_at":{old_idle}}},{{"session_id":"open-prompt-sid","agent":"claude","name":"Open Prompt","state":"at_prompt","worked_at":{open_idle},"started_at":{open_idle}}}]}}"#
                        );
                        HttpResponse::ok_json(body)
                    } else {
                        if !sh_flag.load(Ordering::Relaxed) {
                            return HttpResponse::err(500, "sessions endpoint error");
                        }
                        let body = format!(
                            r#"[{{"session_id":"{session_id}","status":"active","stats":{{"turns":120}},"activity":{{"phrase":"Approve run"}}}},{{"session_id":"ended-sessions-only-sid","status":"ended","last_event_at":{now},"worked_at":{now}}}]"#
                        );
                        HttpResponse::ok_json(body)
                    }
                });
                serve_listener(listener, s_flag, handler);
            })
            .map_err(|e| format!("spawn mock caprock: {e}"))?;

        Ok(Self {
            port,
            healthy,
            sessions_healthy,
            stop,
            handle: Some(handle),
        })
    }

    fn url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn set_healthy(&self, ok: bool) {
        self.healthy.store(ok, Ordering::Relaxed);
    }

    fn set_sessions_healthy(&self, ok: bool) {
        self.sessions_healthy.store(ok, Ordering::Relaxed);
    }
}

impl Drop for MockCaprock {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            stop_server(self.port, &self.stop, h);
        }
    }
}

pub fn run_prove() -> Result<(), String> {
    let token = "prove-ephemeral-token-9f4c";
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("addr: {e}"))?
        .port();
    let base = format!("http://127.0.0.1:{port}");

    let cfg = ServeConfig {
        source: SourceMode::Mesh,
        port,
        token: Some(token.to_string()),
        fleet_cfg: FleetConfig {
            stale_after_s: 2,
            offline_after_s: 30,
            needs_ttl_s: 3600,
            max_consecutive_errs: 3,
        },
        ..hub_config("hub-box", "Hub Box")
    };

    let hub = Arc::new(Hub::new(cfg));
    let stop = Arc::new(AtomicBool::new(false));
    let srv_hub = Arc::clone(&hub);
    let srv_stop = Arc::clone(&stop);
    let srv_thread = thread::Builder::new()
        .spawn(move || {
            let handler = Arc::new(move |req: &HttpRequest| srv_hub.handle_http(req));
            serve_listener(listener, srv_stop, handler);
        })
        .map_err(|e| format!("spawn server: {e}"))?;

    let result = execute_mesh_and_security_checks(&base, port, token);
    stop_server(port, &stop, srv_thread);
    result?;

    execute_auto_and_local_checks()?;
    rules::run()?;
    println!("PROVE RESULT: {ALL_CHECKS}/{ALL_CHECKS} PASSED");
    Ok(())
}

fn execute_mesh_and_security_checks(base: &str, port: u16, token: &str) -> Result<(), String> {
    let m = MachineMetrics {
        os: "macos".to_string(),
        arch: "aarch64".to_string(),
        cpu_pct: Some(22.0),
        cpu_cores: 8,
        ram_used_gb: 8.5,
        ram_total_gb: 16.0,
        ..MachineMetrics::default()
    };

    // 1. Unauthenticated push rejected (401) + empty-token Hub defensively rejects unauthenticated push (401)
    let bad = http_post_json(&format!("{base}/api/push"), Some("wrong-token"), "{}", 2000)?;
    if bad.status != 401 {
        return Err(format!("check 1 failed: expected 401, got {}", bad.status));
    }
    let empty_tok_hub = Hub::new(ServeConfig {
        source: SourceMode::Mesh,
        token: Some(String::new()),
        ..hub_config("h", "H")
    });
    let no_auth_req = HttpRequest {
        method: "POST".to_string(),
        path: "/api/push".to_string(),
        query: String::new(),
        version: "HTTP/1.1".to_string(),
        headers: Vec::new(),
        body: b"{\"host_id\":\"x\",\"agents\":[]}".to_vec(),
        peer_loopback: true,
    };
    if empty_tok_hub.handle_http(&no_auth_req).status != 401 {
        return Err("check 1 failed: empty token allowed unauthenticated push".to_string());
    }
    println!(
        "PASS  1/{ALL_CHECKS} auth: unauthenticated and empty-token pushes rejected (HTTP 401)"
    );

    // 2. Remote machine pushes a waiting (needs) agent -> amber waiting=1 & verified Tier 4
    let t0 = now_epoch_s();
    let payload1 = build_push_payload(
        "remote-mac",
        "Remote Mac",
        Some(&m),
        &[sample_agent("a-1", AgentState::Needs, t0, 120)],
        true,
        t0,
    );
    let r1 = http_post_json(&format!("{base}/api/push"), Some(token), &payload1, 2000)?;
    if r1.status != 200 {
        return Err(format!("check 2 push failed: HTTP {}", r1.status));
    }
    let st1 = fetch_state(base)?;
    let mac1 = find_machine(&st1, "remote-mac").ok_or("remote-mac missing")?;
    let a1_tier = st1
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("id").and_then(JsonVal::as_str) == Some("a-1"))
        })
        .and_then(|a| a.get("tier"))
        .and_then(JsonVal::as_u64);
    if mac1.get("waiting").and_then(JsonVal::as_u64) != Some(1)
        || mac1.get("status").and_then(JsonVal::as_str) != Some("ok")
        || count_alerts(&st1, "needs_appeared") != 1
        || a1_tier != Some(4)
    {
        return Err(format!(
            "check 2 state/tier mismatch: tier={a1_tier:?} {}",
            st1.to_json()
        ));
    }
    println!("PASS  2/{ALL_CHECKS} alert: remote needs-you surfaced with machine label and verified Tier 4 spire");

    // 3. Remote machine clears the ask -> amber clears
    let t1 = now_epoch_s();
    let payload2 = build_push_payload(
        "remote-mac",
        "Remote Mac",
        Some(&m),
        &[sample_agent("a-1", AgentState::Working, t1, 121)],
        true,
        t1,
    );
    let _ = http_post_json(&format!("{base}/api/push"), Some(token), &payload2, 2000)?;
    let st2 = fetch_state(base)?;
    if st2
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(0)
        || count_alerts(&st2, "needs_cleared") != 1
    {
        return Err("check 3 failed: amber did not clear".to_string());
    }
    println!("PASS  3/{ALL_CHECKS} clear: resolving ask clears amber immediately");

    // 4. Push a new waiting agent, then go silent > 2s -> stale preserves agent (0 false zeros)
    let t2 = now_epoch_s();
    let payload3 = build_push_payload(
        "remote-mac",
        "Remote Mac",
        Some(&m),
        &[sample_agent("a-2", AgentState::Needs, t2, 45)],
        true,
        t2,
    );
    let _ = http_post_json(&format!("{base}/api/push"), Some(token), &payload3, 2000)?;
    let st3a = fetch_state(base)?;
    let alerts_before_stale = count_alerts(&st3a, "needs_appeared");
    thread::sleep(Duration::from_secs(3));
    let st3b = fetch_state(base)?;
    let mac_stale = find_machine(&st3b, "remote-mac").ok_or("remote-mac missing when stale")?;
    if mac_stale.get("status").and_then(JsonVal::as_str) != Some("stale")
        || mac_stale.get("agents").and_then(JsonVal::as_u64) != Some(1)
        || mac_stale
            .get("stale_since_s")
            .and_then(JsonVal::as_u64)
            .is_none()
    {
        return Err(format!("check 4 stale mismatch: {}", mac_stale.to_json()));
    }
    println!("PASS  4/{ALL_CHECKS} stale: silent machine shows timestamped stale and preserves agents (0 false zeros)");

    // 5. Remote machine reconnects with the same waiting agent -> ok with 0 duplicate alerts
    let t3 = now_epoch_s();
    let payload4 = build_push_payload(
        "remote-mac",
        "Remote Mac",
        Some(&m),
        &[sample_agent("a-2", AgentState::Needs, t3, 45)],
        true,
        t3,
    );
    let _ = http_post_json(&format!("{base}/api/push"), Some(token), &payload4, 2000)?;
    let st4 = fetch_state(base)?;
    let mac_rec = find_machine(&st4, "remote-mac").ok_or("remote-mac missing after recovery")?;
    if mac_rec.get("status").and_then(JsonVal::as_str) != Some("ok")
        || count_alerts(&st4, "needs_appeared") != alerts_before_stale
    {
        return Err("check 5 failed: duplicate alert fired on stale->ok recovery".to_string());
    }
    println!("PASS  5/{ALL_CHECKS} recovery: reconnect returns to ok with 0 duplicate alerts");

    // 6. Second machine with 0 agents reports explicit healthy ok
    let payload_zero = build_push_payload("quiet-node", "Quiet Node", Some(&m), &[], true, t3);
    let _ = http_post_json(
        &format!("{base}/api/push"),
        Some(token),
        &payload_zero,
        2000,
    )?;
    let st5 = fetch_state(base)?;
    let quiet = find_machine(&st5, "quiet-node").ok_or("quiet-node missing")?;
    if quiet.get("status").and_then(JsonVal::as_str) != Some("ok")
        || quiet.get("agents").and_then(JsonVal::as_u64) != Some(0)
    {
        return Err(format!("check 6 failed: {}", quiet.to_json()));
    }
    println!("PASS  6/{ALL_CHECKS} healthy-zero: idle machine reports explicit ok with 0 agents");

    // 7. 6-day-old needs-you ask automatically decays to idle (0 ghost alarms)
    let ancient = t3.saturating_sub(6 * 86_400);
    let payload_old = build_push_payload(
        "quiet-node",
        "Quiet Node",
        Some(&m),
        &[sample_agent("old-ask", AgentState::Needs, ancient, 8)],
        true,
        t3,
    );
    let _ = http_post_json(&format!("{base}/api/push"), Some(token), &payload_old, 2000)?;
    let st6 = fetch_state(base)?;
    let quiet2 = find_machine(&st6, "quiet-node").ok_or("quiet-node missing")?;
    if quiet2.get("waiting").and_then(JsonVal::as_u64) != Some(0) {
        return Err("check 7 failed: 6-day-old ask still marked waiting".to_string());
    }
    println!("PASS  7/{ALL_CHECKS} ttl-decay: 6-day-old waiting ask decayed cleanly to idle (0 ghost alarms)");

    // 8. Oversized unauthenticated request line rejected immediately without buffering
    let mut raw_conn =
        TcpStream::connect(("127.0.0.1", port)).map_err(|e| format!("check 8 connect: {e}"))?;
    let _ = raw_conn.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = raw_conn.set_write_timeout(Some(Duration::from_secs(2)));
    let mut big = b"GET /".to_vec();
    big.resize(5 + 64 * 1024, b'a');
    let _ = raw_conn.write_all(&big);
    let mut resp_buf = [0u8; 512];
    let n = raw_conn
        .read(&mut resp_buf)
        .map_err(|e| format!("check 8 read: {e}"))?;
    let resp_head = String::from_utf8_lossy(&resp_buf[..n]);
    if !(resp_head.starts_with("HTTP/1.1 414") || resp_head.starts_with("HTTP/1.1 431")) {
        return Err(format!(
            "check 8 failed: expected 414/431, got '{resp_head}'"
        ));
    }
    println!("PASS  8/{ALL_CHECKS} header-cap: oversized request line rejected immediately without buffering");

    Ok(())
}

/// An empty folder that is gone again at the end. Checks and tests never touch the person's own files.
pub struct TempFolder(PathBuf);

impl TempFolder {
    pub fn new(name: &str) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "otherworld-{name}-{}-{n}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&path).unwrap_or_else(|e| panic!("make {}: {e}", path.display()));
        Self(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn execute_auto_and_local_checks() -> Result<(), String> {
    let temp = TempFolder::new("prove");
    let home = temp.path().to_path_buf();

    // 9. Finished Codex transcript parses as `done` (not false `needs`)
    let codex_dir = home.join(".codex").join("sessions").join("2026").join("12");
    fs::create_dir_all(&codex_dir).map_err(|e| format!("mkdir codex: {e}"))?;
    let codex_file = codex_dir.join("rollout-finished.jsonl");
    fs::write(
        &codex_file,
        concat!(
            r#"{"type":"response_item","payload":{"type":"function_call","name":"shell"}}"#,
            "\n",
            r#"{"type":"response_item","payload":{"type":"function_call_output"}}"#,
            "\n",
            r#"{"type":"response_item","payload":{"type":"message","role":"assistant"}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"task_complete"}}"#,
            "\n"
        ),
    )
    .map_err(|e| format!("write codex: {e}"))?;

    // Also create a Claude transcript with the SAME session_id as mock Caprock for Check 10.
    let claude_dir = home.join(".claude").join("projects").join("demo");
    fs::create_dir_all(&claude_dir).map_err(|e| format!("mkdir claude: {e}"))?;
    let shared_sid = "11111111-aaaa-prove";
    let claude_file = claude_dir.join(format!("{shared_sid}.jsonl"));
    fs::write(
        &claude_file,
        r#"{"type":"assistant","cwd":"/x/demo","message":{"role":"assistant","content":[{"type":"tool_use","name":"Bash","input":{}}]}}
"#,
    )
    .map_err(|e| format!("write claude: {e}"))?;

    let now = now_epoch_s();
    // Simulate both files last modified 120s ago by passing now_s = now + 120!
    let sim_now = now + 120;

    let local_hub = Hub::new(ServeConfig {
        home_override: Some(home.clone()),
        ..hub_config("prove-local", "Prove Local")
    });
    local_hub.poll_once(sim_now);
    let snap_local = local_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now, false, "test", true);
    let codex_state = snap_local
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("provider").and_then(JsonVal::as_str) == Some("codex"))
        })
        .and_then(|a| a.get("state"))
        .and_then(JsonVal::as_str);
    if codex_state != Some("done") {
        return Err(format!(
            "check 9 failed: finished codex parsed as {codex_state:?}"
        ));
    }
    println!("PASS  9/{ALL_CHECKS} codex-local: finished Codex rollout parsed cleanly as done (0 false amber)");

    // 10. Auto mode deduplicates same session from Caprock + local Claude transcript
    let mock = MockCaprock::start(shared_sid.to_string())?;
    let auto_hub = Hub::new(ServeConfig {
        source: SourceMode::Auto,
        caprock_url: mock.url(),
        home_override: Some(home.clone()),
        ..hub_config("prove-auto", "Prove Auto")
    });
    auto_hub.poll_once(sim_now);
    let snap_auto = auto_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now, false, "test", true);
    let waiting_auto = snap_auto
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64);
    if waiting_auto != Some(1) {
        return Err(format!(
            "check 10 failed: expected 1 waiting after dedup, got {waiting_auto:?} ({})",
            snap_auto.to_json()
        ));
    }
    let alerts_initial = count_alerts(&snap_auto, "needs_appeared");
    println!("PASS 10/{ALL_CHECKS} auto-dedup: same session across Caprock + local counted once (waiting=1)");

    // 11. Auto mode Caprock outage preserves waiting ask as stale & recovers with 0 duplicate alerts
    mock.set_healthy(false);
    auto_hub.poll_once(sim_now + 3);
    auto_hub.poll_once(sim_now + 6);
    let snap_out = auto_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 6, false, "test", true);
    let auto_m = find_machine(&snap_out, "prove-auto").ok_or("prove-auto missing")?;
    if auto_m.get("status").and_then(JsonVal::as_str) != Some("stale")
        || snap_out
            .get("totals")
            .and_then(|t| t.get("waiting"))
            .and_then(JsonVal::as_u64)
            != Some(1)
    {
        return Err(format!(
            "check 11 failed during outage: {}",
            snap_out.to_json()
        ));
    }
    mock.set_healthy(true);
    auto_hub.poll_once(sim_now + 10);
    let snap_back = auto_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 10, false, "test", true);
    let auto_m_back = find_machine(&snap_back, "prove-auto").ok_or("prove-auto missing")?;
    if auto_m_back.get("status").and_then(JsonVal::as_str) != Some("ok")
        || count_alerts(&snap_back, "needs_appeared") != alerts_initial
    {
        return Err(format!(
            "check 11 failed on recovery: {}",
            snap_back.to_json()
        ));
    }
    println!("PASS 11/{ALL_CHECKS} auto-outage: Caprock hiccup holds stale ask and recovers with 0 duplicate alerts");

    // 12. Caprock-only sustained outage transitions stale -> offline and stays offline
    let cap_hub = Hub::new(ServeConfig {
        source: SourceMode::Caprock,
        caprock_url: mock.url(),
        ..hub_config("prove-cap", "Prove Cap")
    });
    cap_hub.poll_once(sim_now);
    mock.set_healthy(false);
    cap_hub.poll_once(sim_now + 3);
    cap_hub.poll_once(sim_now + 6);
    cap_hub.poll_once(sim_now + 9);
    let snap_short = cap_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 9, false, "test", true);
    if find_machine(&snap_short, "prove-cap")
        .and_then(|m| m.get("status"))
        .and_then(JsonVal::as_str)
        != Some("stale")
    {
        return Err("check 12 failed: 9s caprock blip went offline too early".to_string());
    }
    cap_hub.poll_once(sim_now + 35);
    let snap_off = cap_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 45, false, "test", true);
    let m_off = find_machine(&snap_off, "prove-cap").ok_or("prove-cap missing")?;
    if m_off.get("status").and_then(JsonVal::as_str) != Some("offline")
        || m_off.get("agents").and_then(JsonVal::as_u64) != Some(0)
    {
        return Err(format!(
            "check 12 failed: expected offline(0), got {}",
            m_off.to_json()
        ));
    }
    // Tick further at +50s and confirm it never bounces back to stale.
    {
        let mut f = cap_hub.fleet.lock().unwrap();
        f.tick(sim_now + 50);
    }
    let snap_off2 = cap_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 50, false, "test", true);
    if find_machine(&snap_off2, "prove-cap")
        .and_then(|m| m.get("status"))
        .and_then(JsonVal::as_str)
        != Some("offline")
    {
        return Err("check 12 failed: offline machine regressed back to stale".to_string());
    }
    println!("PASS 12/{ALL_CHECKS} caprock-offline: sustained outage moves stale->offline and stays offline");

    // 13. Auto mode falls back to local readers after Caprock quits past grace (never goes blind)
    let fb_home = home.join("fallback_home");
    let fb_claude = fb_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&fb_claude).map_err(|e| format!("mkdir fb: {e}"))?;
    mock.set_healthy(true);
    let fb_hub = Hub::new(ServeConfig {
        source: SourceMode::Auto,
        caprock_url: mock.url(),
        home_override: Some(fb_home.clone()),
        ..hub_config("prove-fb", "Prove FB")
    });
    fb_hub.poll_once(sim_now);
    // Caprock quits; write a brand-new local AskUserQuestion in a fresh subdir so dir cache sees it immediately.
    mock.set_healthy(false);
    let ask_home = home.join("fallback_home2");
    let ask_dir = ask_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&ask_dir).map_err(|e| format!("mkdir fb2: {e}"))?;
    fs::write(
        ask_dir.join("new-local-ask.jsonl"),
        r#"{"timestamp":"2026-12-19T12:00:00Z","type":"assistant","cwd":"/x/demo","message":{"role":"assistant","content":[{"type":"tool_use","id":"ask-live","name":"AskUserQuestion","input":{}}]}}
"#,
    )
    .map_err(|e| format!("write ask: {e}"))?;
    // Seed fb_hub2 with ask_home already containing the local ask, let Caprock fail past 30s grace.
    let fb_hub2 = Hub::new(ServeConfig {
        source: SourceMode::Auto,
        caprock_url: mock.url(),
        home_override: Some(ask_home.clone()),
        ..hub_config("prove-fb2", "Prove FB2")
    });
    mock.set_healthy(true);
    fb_hub2.poll_once(sim_now);
    mock.set_healthy(false);
    fb_hub2.poll_once(sim_now + 5); // within grace -> stale
    fb_hub2.poll_once(sim_now + 35); // past grace -> falls back to local!
    let snap_fb = fb_hub2
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 35, false, "test", true);
    let fb_has_ask = snap_fb
        .get("agents")
        .and_then(JsonVal::as_arr)
        .map(|arr| {
            arr.iter().any(|a| {
                a.get("id").and_then(JsonVal::as_str) == Some("claude:new-local-ask")
                    && a.get("state").and_then(JsonVal::as_str) == Some("needs")
            })
        })
        .unwrap_or(false);
    if !fb_has_ask {
        return Err(format!(
            "check 13 failed: auto fallback missed local AskUserQuestion: {}",
            snap_fb.to_json()
        ));
    }
    println!("PASS 13/{ALL_CHECKS} auto-fallback: Auto mode falls back to local readers after Caprock quits");

    // 14. Subagents (Claude Agent + Codex wait_agent) stay working at 3 min (0 false amber)
    let sub_home = home.join("subagent_home");
    let sub_cl = sub_home.join(".claude").join("projects").join("p");
    let sub_cx = sub_home.join(".codex").join("sessions").join("2026");
    fs::create_dir_all(&sub_cl).map_err(|e| format!("mkdir sub cl: {e}"))?;
    fs::create_dir_all(&sub_cx).map_err(|e| format!("mkdir sub cx: {e}"))?;
    fs::write(
        sub_cl.join("sub-claude.jsonl"),
        r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"tool_use","id":"ag-1","name":"Agent","input":{}}]}}
"#,
    )
    .map_err(|e| format!("write sub cl: {e}"))?;
    fs::write(
        sub_cx.join("sub-codex.jsonl"),
        r#"{"type":"response_item","payload":{"type":"function_call","call_id":"wa-1","name":"wait_agent"}}
"#,
    )
    .map_err(|e| format!("write sub cx: {e}"))?;
    let sub_hub = Hub::new(ServeConfig {
        home_override: Some(sub_home),
        ..hub_config("prove-sub", "Prove Sub")
    });
    sub_hub.poll_once(now + 180);
    let snap_sub = sub_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(now + 180, false, "test", true);
    if snap_sub
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(0)
        || snap_sub
            .get("totals")
            .and_then(|t| t.get("working"))
            .and_then(JsonVal::as_u64)
            != Some(2)
    {
        return Err(format!(
            "check 14 failed: subagents triggered false amber: {}",
            snap_sub.to_json()
        ));
    }
    println!("PASS 14/{ALL_CHECKS} subagents: 3-min running Agent & wait_agent stay working (0 false amber)");

    // 15. Parallel tool calls: [AskUserQuestion, Read] + tool_result(Read) keeps AskUserQuestion active
    let par_home = home.join("parallel_home");
    let par_cl = par_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&par_cl).map_err(|e| format!("mkdir par: {e}"))?;
    fs::write(
        par_cl.join("par-session.jsonl"),
        concat!(
            r#"{"timestamp":"2026-12-19T11:00:00Z","type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"tool_use","id":"ask-1","name":"AskUserQuestion","input":{}},{"type":"tool_use","id":"rd-1","name":"Read","input":{}}]}}"#,
            "\n",
            r#"{"type":"user","cwd":"/x/p","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"rd-1","content":"ok"}]}}"#,
            "\n"
        ),
    )
    .map_err(|e| format!("write par: {e}"))?;
    let par_hub = Hub::new(ServeConfig {
        home_override: Some(par_home),
        ..hub_config("prove-par", "Prove Par")
    });
    par_hub.poll_once(now + 120);
    let snap_par = par_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(now + 120, false, "test", true);
    if snap_par
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(1)
    {
        return Err(format!(
            "check 15 failed: parallel AskUserQuestion lost: {}",
            snap_par.to_json()
        ));
    }
    println!("PASS 15/{ALL_CHECKS} parallel-tools: finished Read beside AskUserQuestion preserves amber ask");

    // 16. Ended Caprock session (>2h idle) does NOT resurrect from local transcript, & since_s stays immutable
    let end_home = home.join("ended_home");
    let end_cl = end_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&end_cl).map_err(|e| format!("mkdir end: {e}"))?;
    let ended_file = end_cl.join("ended-old-sid.jsonl");
    fs::write(
        &ended_file,
        r#"{"timestamp":"2026-12-19T10:00:00Z","type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"tool_use","id":"b1","name":"Bash","input":{}}]}}
"#,
    )
    .map_err(|e| format!("write ended: {e}"))?;
    mock.set_healthy(true);
    let end_hub = Hub::new(ServeConfig {
        source: SourceMode::Auto,
        caprock_url: mock.url(),
        home_override: Some(end_home.clone()),
        ..hub_config("prove-end", "Prove End")
    });
    end_hub.poll_once(sim_now);
    let snap_end = end_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now, false, "test", true);
    // Only mock's active `shared_sid` should be waiting; `ended-old-sid` must NOT resurrect!
    let waiting_end = snap_end
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64);
    if waiting_end != Some(1) {
        return Err(format!(
            "check 16 failed: ended Caprock session resurrected: {}",
            snap_end.to_json()
        ));
    }
    // Also confirm `since_s` stays immutable across appended lines in local mode
    let stable_hub = Hub::new(ServeConfig {
        home_override: Some(end_home),
        ..hub_config("prove-stable", "Prove Stable")
    });
    stable_hub.poll_once(sim_now);
    let s1 = stable_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now, false, "test", true);
    let since_before = s1
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|a| a.first())
        .and_then(|a| a.get("since_s"))
        .and_then(JsonVal::as_u64);
    let mut f = fs::OpenOptions::new()
        .append(true)
        .open(&ended_file)
        .map_err(|e| format!("open append: {e}"))?;
    writeln!(
        f,
        r#"{{"type":"user","cwd":"/x/p","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"b1","content":"ok"}}]}}}}"#
    )
    .map_err(|e| format!("append: {e}"))?;
    stable_hub.poll_once(sim_now + 60);
    let s2 = stable_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 60, false, "test", true);
    let since_after = s2
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|a| a.first())
        .and_then(|a| a.get("since_s"))
        .and_then(JsonVal::as_u64);
    if since_before.is_none() || since_before != since_after {
        return Err(format!(
            "check 16 failed: since_s drifted {since_before:?} -> {since_after:?}"
        ));
    }
    println!("PASS 16/{ALL_CHECKS} ended-dedup-and-stable-since: ended Caprock sessions stay ended & building plots stay pinned");

    // 17. Codex `custom_tool_call` `exec` (pending 120s) + `request_user_input_async` both turn `needs`
    let cx_home = home.join("codex_exec_home");
    let cx_dir = cx_home.join(".codex").join("sessions").join("2026");
    fs::create_dir_all(&cx_dir).map_err(|e| format!("mkdir cx: {e}"))?;
    fs::write(
        cx_dir.join("rollout-exec.jsonl"),
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","call_id":"cx-e1","name":"exec"}}
"#,
    )
    .map_err(|e| format!("write exec: {e}"))?;
    fs::write(
        cx_dir.join("rollout-ask.jsonl"),
        r#"{"type":"response_item","payload":{"type":"function_call","call_id":"cx-a1","name":"request_user_input_async"}}
"#,
    )
    .map_err(|e| format!("write ask async: {e}"))?;
    let cx_hub = Hub::new(ServeConfig {
        home_override: Some(cx_home),
        ..hub_config("prove-cx", "Prove CX")
    });
    cx_hub.poll_once(now + 120);
    let snap_cx = cx_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(now + 120, false, "test", true);
    if snap_cx
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(2)
    {
        return Err(format!(
            "check 17 failed: codex exec/ask_async did not surface needs: {}",
            snap_cx.to_json()
        ));
    }
    println!("PASS 17/{ALL_CHECKS} codex-exec: Codex custom_tool_call `exec` and `request_user_input_async` surface needs");

    // 18. Real typed string prompt clears an abandoned AskUserQuestion (while isMeta does not)
    let ab_home = home.join("abandoned_home");
    let ab_dir = ab_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&ab_dir).map_err(|e| format!("mkdir ab: {e}"))?;
    fs::write(
        ab_dir.join("resumed-ask.jsonl"),
        concat!(
            r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"tool_use","id":"a1","name":"AskUserQuestion","input":{}}]}}"#,
            "\n",
            r#"{"type":"user","cwd":"/x/p","message":{"role":"user","content":"actually do X instead"}}"#,
            "\n",
            r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"text","text":"done X"}]}}"#,
            "\n"
        ),
    )
    .map_err(|e| format!("write resumed: {e}"))?;
    fs::write(
        ab_dir.join("meta-only.jsonl"),
        concat!(
            r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"tool_use","id":"a2","name":"AskUserQuestion","input":{}}]}}"#,
            "\n",
            r#"{"type":"user","isMeta":true,"cwd":"/x/p","message":{"role":"user","content":"hook note"}}"#,
            "\n"
        ),
    )
    .map_err(|e| format!("write meta: {e}"))?;
    let ab_hub = Hub::new(ServeConfig {
        home_override: Some(ab_home),
        ..hub_config("prove-ab", "Prove AB")
    });
    ab_hub.poll_once(now + 120);
    let snap_ab = ab_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(now + 120, false, "test", true);
    let st_resumed = snap_ab
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("id").and_then(JsonVal::as_str) == Some("claude:resumed-ask"))
        })
        .and_then(|a| a.get("state"))
        .and_then(JsonVal::as_str);
    let st_meta = snap_ab
        .get("agents")
        .and_then(JsonVal::as_arr)
        .and_then(|arr| {
            arr.iter()
                .find(|a| a.get("id").and_then(JsonVal::as_str) == Some("claude:meta-only"))
        })
        .and_then(|a| a.get("state"))
        .and_then(JsonVal::as_str);
    if st_resumed != Some("done") || st_meta != Some("needs") {
        return Err(format!(
            "check 18 failed: resumed={st_resumed:?}, meta={st_meta:?}"
        ));
    }
    println!("PASS 18/{ALL_CHECKS} abandoned-calls: typed prompt clears abandoned ask while isMeta preserves live ask");

    // 19. Typed string prompt stays working at 100s, AND a session ended ONLY in `/v1/sessions`
    //     (with a fresh untouched transcript holding an unanswered AskUserQuestion) stays hidden
    //     both when `/v1/sessions` fails AND after Caprock quits.
    let th_home = home.join("string_think_home");
    let th_dir = th_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&th_dir).map_err(|e| format!("mkdir th: {e}"))?;
    fs::write(
        th_dir.join("thinking-str.jsonl"),
        concat!(
            r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"text","text":"First turn done."}]}}"#,
            "\n",
            r#"{"type":"user","cwd":"/x/p","message":{"role":"user","content":"Now run the deep audit"}}"#,
            "\n"
        ),
    )
    .map_err(|e| format!("write thinking: {e}"))?;
    let th_hub = Hub::new(ServeConfig {
        home_override: Some(th_home),
        ..hub_config("prove-th", "Prove TH")
    });
    th_hub.poll_once(now + 100);
    let snap_th = th_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(now + 100, false, "test", true);
    if snap_th
        .get("totals")
        .and_then(|t| t.get("working"))
        .and_then(JsonVal::as_u64)
        != Some(1)
    {
        return Err(format!(
            "check 19 failed: string prompt thinking was not working: {}",
            snap_th.to_json()
        ));
    }

    let sess_only_home = home.join("sessions_only_ended_home");
    let sess_only_dir = sess_only_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&sess_only_dir).map_err(|e| format!("mkdir so: {e}"))?;
    // Fresh transcript with UNANSWERED AskUserQuestion (never answered!)
    fs::write(
        sess_only_dir.join("ended-sessions-only-sid.jsonl"),
        r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"tool_use","id":"so-1","name":"AskUserQuestion","input":{}}]}}
"#,
    )
    .map_err(|e| format!("write so: {e}"))?;
    let so_hub = Hub::new(ServeConfig {
        source: SourceMode::Auto,
        caprock_url: mock.url(),
        home_override: Some(sess_only_home),
        ..hub_config("prove-so", "Prove SO")
    });
    mock.set_healthy(true);
    mock.set_sessions_healthy(true);
    so_hub.poll_once(sim_now);
    let snap_so1 = so_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now, false, "test", true);
    if snap_so1
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(1)
    {
        return Err(format!("check 19 failed (healthy): {}", snap_so1.to_json()));
    }
    // Now break ONLY `/v1/sessions` (HTTP 500) while `/v1/work` stays 200 -> ended session MUST stay hidden!
    mock.set_sessions_healthy(false);
    so_hub.poll_once(sim_now + 3);
    let snap_so2 = so_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 3, false, "test", true);
    if snap_so2
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(1)
    {
        return Err(format!(
            "check 19 failed (/v1/sessions 500 resurrected ended session): {}",
            snap_so2.to_json()
        ));
    }
    // Now quit Caprock entirely past grace -> ended session MUST STILL stay hidden (`waiting == 0`)!
    mock.set_healthy(false);
    so_hub.poll_once(sim_now + 40);
    let snap_so3 = so_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 40, false, "test", true);
    if snap_so3
        .get("totals")
        .and_then(|t| t.get("waiting"))
        .and_then(JsonVal::as_u64)
        != Some(0)
    {
        return Err(format!(
            "check 19 failed (caprock quit resurrected ended session): {}",
            snap_so3.to_json()
        ));
    }
    println!("PASS 19/{ALL_CHECKS} string-thinking-and-ended-sessions: string prompt stays working & /v1/sessions-only ended session stays hidden");

    // 20. Open `at_prompt` session that continues with a new AskUserQuestion AFTER Caprock quits MUST surface as `needs`!
    let resume_home = home.join("resume_at_prompt_home");
    let resume_dir = resume_home.join(".claude").join("projects").join("p");
    fs::create_dir_all(&resume_dir).map_err(|e| format!("mkdir res: {e}"))?;
    let open_file = resume_dir.join("open-prompt-sid.jsonl");
    fs::write(
        &open_file,
        r#"{"type":"assistant","cwd":"/x/p","message":{"role":"assistant","content":[{"type":"text","text":"Waiting at prompt."}]}}
"#,
    )
    .map_err(|e| format!("write open: {e}"))?;
    let res_hub = Hub::new(ServeConfig {
        source: SourceMode::Auto,
        caprock_url: mock.url(),
        home_override: Some(resume_home),
        ..hub_config("prove-res", "Prove Res")
    });
    mock.set_healthy(true);
    mock.set_sessions_healthy(true);
    // Caprock reports `open-prompt-sid` as `at_prompt` with `worked_at = now - 60` -> inactive_until = now - 58
    res_hub.poll_once(sim_now);
    // Now Caprock quits, and the open session continues into a brand-new AskUserQuestion (mtime = now > now - 58)!
    mock.set_healthy(false);
    let mut of = fs::OpenOptions::new()
        .append(true)
        .open(&open_file)
        .map_err(|e| format!("open append res: {e}"))?;
    writeln!(
        of,
        r#"{{"type":"assistant","cwd":"/x/p","message":{{"role":"assistant","content":[{{"type":"tool_use","id":"res-ask","name":"AskUserQuestion","input":{{}}}}]}}}}"#
    )
    .map_err(|e| format!("append res: {e}"))?;
    drop(of);
    res_hub.poll_once(sim_now + 35);
    let snap_res = res_hub
        .fleet
        .lock()
        .unwrap()
        .snapshot_json(sim_now + 35, false, "test", true);
    let resumed_needs = snap_res
        .get("agents")
        .and_then(JsonVal::as_arr)
        .map(|arr| {
            arr.iter().any(|a| {
                a.get("id").and_then(JsonVal::as_str) == Some("claude:open-prompt-sid")
                    && a.get("state").and_then(JsonVal::as_str) == Some("needs")
            })
        })
        .unwrap_or(false);
    if !resumed_needs {
        return Err(format!(
            "check 20 failed: resumed at_prompt session was hidden after Caprock quit: {}",
            snap_res.to_json()
        ));
    }
    println!("PASS 20/{ALL_CHECKS} resumed-at-prompt: open at_prompt session continuing after Caprock quit surfaces live needs");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_caprock_calls_a_chat_is_shown_only_with_text_and_titles_on() {
        let mock = MockCaprock::start("s-1".to_string()).unwrap();
        let wishes = [(true, true), (true, false), (false, true)];
        for (show_text, show_titles, source) in wishes.into_iter().flat_map(|(text, titles)| {
            [SourceMode::Auto, SourceMode::Caprock].map(|source| (text, titles, source))
        }) {
            let hub = Hub::new(ServeConfig {
                source,
                caprock_url: mock.url(),
                show_text,
                show_titles,
                ..hub_config("desk", "Desk")
            });
            hub.poll_once(now_epoch_s());
            let fleet = hub.fleet.lock().unwrap();
            let name = fleet
                .find_agent("desk", "caprock:s-1")
                .unwrap()
                .name
                .clone();
            let theirs = show_text && show_titles;
            assert_eq!(name == "Same Session", theirs, "{name}");
            assert_eq!(name.starts_with("Claude Code"), !theirs, "{name}");
        }
    }

    #[test]
    fn end_to_end_prove_passes() {
        run_prove().expect("prove harness");
    }
}
