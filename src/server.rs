//! The hub: a small web server for the page and its API, and a poller that keeps the list of agents fresh.
//!
//! Who may do what is written down in `docs/API.md`. `Access` is that table in code.

pub mod files;

use std::collections::HashMap;
use std::fs;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use crate::config::{own_host, ONLY_HERE};
use crate::http::{
    constant_time_eq, format_host_port, is_loopback_ip, serve_listener, HttpRequest, HttpResponse,
};
use crate::json::{self, JsonVal};
use crate::metrics::{collect_local_metrics, prime_local_metrics, short_hostname};
use crate::model::{
    norm_epoch_s, now_epoch_s, tidy_text, AgentRecord, FleetConfig, FleetState, MachineMetrics,
};
use crate::open;
use crate::sources::demo::{self, apply_demo_tick, DemoProfile};
use crate::sources::gather::{GatherConfig, Gatherer};
use crate::sources::local::{home_dir, NameBook, ScanConfig};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const POLL_EVERY: Duration = Duration::from_secs(3);
/// More than anybody has. A helper that went wrong must not fill the hub.
const MAX_AGENTS_PER_PUSH: usize = 500;
const MAX_WORLDS: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceMode {
    Auto,
    Local,
    Caprock,
    Mesh,
    Demo(DemoProfile),
}

#[derive(Clone, Debug)]
pub struct ServeConfig {
    pub bind: String,
    pub port: u16,
    pub source: SourceMode,
    pub caprock_url: String,
    pub host_id: String,
    pub host_label: String,
    /// Full access: push, read, open.
    pub token: Option<String>,
    /// Read only, for paired screens (a tablet or phone).
    pub view_token: Option<String>,
    /// Anybody who can reach the port may read.
    pub public_read: bool,
    /// Show text from prompts and replies. Off by default.
    pub show_text: bool,
    /// Show the titles of chats, or only their project and a number.
    pub show_titles: bool,
    pub ui_world: String,
    pub ui_chime: bool,
    /// Serve the page from this folder instead of the built-in copy (for people who change it).
    pub web_dir: Option<PathBuf>,
    /// The person's own worlds.
    pub worlds_dir: Option<PathBuf>,
    pub feeds_dir: Option<PathBuf>,
    pub feed_path: Option<PathBuf>,
    pub home_override: Option<PathBuf>,
    /// How long a finished chat stays `done` before it is `idle`.
    pub done_ttl_s: u64,
    pub fleet_cfg: FleetConfig,
}

/// What a caller may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Access {
    None,
    /// Look, but not touch.
    View,
    Full,
}

/// Opens a link on this computer. Tests bring their own, so no test ever opens a window.
pub type Opener = Box<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

pub struct Hub {
    pub fleet: Mutex<FleetState>,
    pub cfg: ServeConfig,
    started_s: u64,
    gatherer: Mutex<Gatherer>,
    /// The numbers of the chats of each helper, for when titles are off.
    names: Mutex<HashMap<String, NameBook>>,
    opener: Opener,
}

/// A request that went wrong must not lock everybody else out.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hub {
    pub fn new(cfg: ServeConfig) -> Self {
        Self::with_opener(cfg, Box::new(open::open_url))
    }

    pub fn with_opener(mut cfg: ServeConfig, opener: Opener) -> Self {
        if cfg.host_label.trim().is_empty() {
            cfg.host_label = short_hostname();
        }
        if cfg.host_id.trim().is_empty() {
            cfg.host_id = cfg.host_label.clone();
        }
        cfg.host_id = FleetState::normalize_id(&cfg.host_id);
        // An empty token would let everybody in who sends an empty token.
        for token in [&mut cfg.token, &mut cfg.view_token] {
            *token = token
                .take()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
        }

        let mut fleet = FleetState::new(cfg.fleet_cfg.clone());
        fleet.done_ttl_s = cfg.done_ttl_s;
        let gatherer = Gatherer::new(GatherConfig {
            scan: ScanConfig {
                home: cfg.home_override.clone().or_else(home_dir),
                host_id: cfg.host_id.clone(),
                host_label: cfg.host_label.clone(),
                feeds_dir: cfg.feeds_dir.clone(),
                feed_path: cfg.feed_path.clone(),
                show_text: cfg.show_text,
                show_titles: cfg.show_titles,
                needs_ttl_s: cfg.fleet_cfg.needs_ttl_s,
                done_ttl_s: cfg.done_ttl_s,
            },
            caprock_url: (cfg.source != SourceMode::Local).then(|| cfg.caprock_url.clone()),
            read_local: cfg.source != SourceMode::Caprock,
            caprock_grace_s: cfg.fleet_cfg.stale_after_s,
        });
        Self {
            fleet: Mutex::new(fleet),
            cfg,
            started_s: now_epoch_s(),
            gatherer: Mutex::new(gatherer),
            names: Mutex::default(),
            opener,
        }
    }

    /// Looks at this computer once.
    pub fn poll_once(&self, now_s: u64) {
        match self.cfg.source {
            SourceMode::Demo(profile) => {
                apply_demo_tick(&mut lock(&self.fleet), now_s, profile, self.cfg.show_text);
            }
            SourceMode::Mesh => lock(&self.fleet).tick(now_s),
            SourceMode::Auto | SourceMode::Local | SourceMode::Caprock => {
                let metrics = collect_local_metrics();
                let found = lock(&self.gatherer).gather(now_s);
                let (id, label) = (&self.cfg.host_id, &self.cfg.host_label);
                let mut fleet = lock(&self.fleet);
                match found {
                    Ok(found) => {
                        fleet.ingest_host_ok(id, label, Some(metrics), found.own, now_s);
                        for (id, label, agents) in found.others {
                            fleet.ingest_host_ok(&id, &label, None, agents, now_s);
                        }
                    }
                    // The last known agents stay on the screen, marked as old.
                    Err(e) => fleet.ingest_host_err(id, label, &e, now_s),
                }
                fleet.tick(now_s);
            }
        }
    }

    // ---------------------------------------------------------------- who may do what

    /// What the token of a request allows. A token counts only in its header, never in the address.
    fn token_access(&self, req: &HttpRequest) -> Access {
        let sent = req.header("authorization").and_then(|v| v.split_once(' '));
        let Some((_, sent)) = sent.filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
        else {
            return Access::None;
        };
        let is = |secret: &Option<String>| {
            secret
                .as_deref()
                .is_some_and(|s| constant_time_eq(sent.trim().as_bytes(), s.as_bytes()))
        };
        match (is(&self.cfg.token), is(&self.cfg.view_token)) {
            (true, _) => Access::Full,
            (_, true) => Access::View,
            _ => Access::None,
        }
    }

    fn access(&self, req: &HttpRequest) -> Access {
        let by_place = if is_own_screen(req) {
            Access::Full
        } else if self.cfg.public_read && req.header("host").is_some_and(is_house_name) {
            Access::View
        } else {
            Access::None
        };
        by_place.max(self.token_access(req))
    }

    pub fn handle_http(&self, req: &HttpRequest) -> HttpResponse {
        self.answer(req).unwrap_or_else(|refused| refused)
    }

    fn answer(&self, req: &HttpRequest) -> Result<HttpResponse, HttpResponse> {
        // A page from elsewhere can point its own name at this computer (DNS rebinding). Its name gives it away.
        let host = req.header("host").unwrap_or("").trim();
        if is_loopback_name(&self.cfg.bind) && !host.is_empty() && !is_loopback_name(host) {
            return Err(HttpResponse::err(403, "invalid host header"));
        }

        let post = matches!(req.path.as_str(), "/api/open" | "/api/push");
        let fits = match req.method.as_str() {
            "GET" | "HEAD" => !post,
            "POST" => post,
            _ => false,
        };
        if !fits {
            let allowed = if post { "POST" } else { "GET, HEAD" };
            return Err(HttpResponse::err(405, "method not allowed").with_header("Allow", allowed));
        }

        let access = self.access(req);
        match req.path.as_str() {
            "/api/health" => Ok(self.health(access)),
            "/api/state" => {
                at_least(Access::View, access)?;
                Ok(HttpResponse::ok_json(
                    self.state(&req.query, access).to_json(),
                ))
            }
            "/api/worlds" => {
                at_least(Access::View, access)?;
                let names = self.worlds().into_iter().map(JsonVal::Str).collect();
                Ok(json_answer(vec![("custom", JsonVal::Arr(names))]))
            }
            "/api/link" => {
                may_touch(req, access)?;
                Ok(self.link())
            }
            "/api/open" => {
                may_touch(req, access)?;
                self.open(req)
            }
            // Being on this computer is not enough here, it always takes the token.
            "/api/push" => {
                if self.cfg.token.is_none() {
                    return Err(unauthorized(
                        "this hub has no token yet, so it takes no agents from other computers",
                    ));
                }
                at_least(Access::Full, self.token_access(req))?;
                self.push(req)
            }
            path if path.starts_with("/api/") => Err(HttpResponse::err(404, "not found")),
            path => Ok(match path.strip_prefix("/custom/") {
                Some(name) if is_world_name(name) => match self.worlds_dir() {
                    Some(folder) => files::from_folder(&folder, name),
                    None => HttpResponse::err(404, "not found"),
                },
                Some(_) => HttpResponse::err(404, "not found"),
                None => files::page_file(
                    self.cfg.web_dir.as_deref(),
                    path,
                    req.header("if-none-match"),
                ),
            }),
        }
    }

    // ---------------------------------------------------------------- the answers

    fn is_demo(&self) -> bool {
        matches!(self.cfg.source, SourceMode::Demo(_))
    }

    fn snapshot(&self, access: Access) -> JsonVal {
        let now_s = now_epoch_s();
        let mut fleet = lock(&self.fleet);
        fleet.tick(now_s);
        fleet.snapshot_json(now_s, self.is_demo(), VERSION, access == Access::Full)
    }

    /// Anybody may ask whether the hub runs. What it knows is for those who may read.
    fn health(&self, access: Access) -> HttpResponse {
        let mut fields = vec![("ok", JsonVal::b(true))];
        if access >= Access::View {
            let up_s = now_epoch_s().saturating_sub(self.started_s);
            let totals = self.snapshot(access).get("totals").cloned();
            fields.push(("version", JsonVal::s(VERSION)));
            fields.push(("uptime_s", JsonVal::u(up_s)));
            fields.push(("totals", totals.unwrap_or(JsonVal::Null)));
        }
        json_answer(fields)
    }

    fn state(&self, query: &str, access: Access) -> JsonVal {
        let profile = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("demo_profile="));
        let snapshot = match profile {
            // One fixed picture, for screenshots and checks.
            Some(profile) if self.is_demo() => {
                let profile = match profile {
                    "calm" => DemoProfile::Calm,
                    "stale" => DemoProfile::Stale,
                    _ => DemoProfile::Active,
                };
                let now_s = now_epoch_s();
                let mut fleet = FleetState::new(self.cfg.fleet_cfg.clone());
                apply_demo_tick(&mut fleet, now_s, profile, self.cfg.show_text);
                fleet.snapshot_json(now_s, true, VERSION, access == Access::Full)
            }
            _ => self.snapshot(access),
        };
        // The demo is there to be shown around, so the name of the real computer stays out of it.
        let (id, label) = if self.is_demo() {
            demo::HUB
        } else {
            (self.cfg.host_id.as_str(), self.cfg.host_label.as_str())
        };
        let hub = JsonVal::obj(vec![("id", JsonVal::s(id)), ("label", JsonVal::s(label))]);
        let ui = JsonVal::obj(vec![
            ("world", JsonVal::s(&self.cfg.ui_world)),
            ("chime", JsonVal::b(self.cfg.ui_chime)),
        ]);
        let mut fields = vec![
            ("hub".to_string(), hub),
            ("can_open".to_string(), JsonVal::b(access == Access::Full)),
            ("show_text".to_string(), JsonVal::b(self.cfg.show_text)),
            ("ui".to_string(), ui),
        ];
        if let JsonVal::Obj(rest) = snapshot {
            fields.extend(rest);
        }
        JsonVal::Obj(fields)
    }

    /// The page names an agent. The link comes from our own list.
    fn open(&self, req: &HttpRequest) -> Result<HttpResponse, HttpResponse> {
        let body = json_body(req)?;
        let text = |key: &str| body.get(key).and_then(JsonVal::as_str).unwrap_or("");
        let url = lock(&self.fleet)
            .find_agent(text("host_id"), text("id"))
            .map(|a| a.open_url.clone())
            .ok_or_else(|| HttpResponse::err(404, "no such agent"))?;
        if url.is_empty() {
            return Err(HttpResponse::err(404, "this agent has no link"));
        }
        (self.opener)(&url).map_err(|e| HttpResponse::err(502, &e))?;
        Ok(json_answer(vec![("ok", JsonVal::b(true))]))
    }

    /// Addresses for another screen in the same house.
    fn link(&self) -> HttpResponse {
        let bind = self.cfg.bind.trim().trim_matches(&['[', ']'][..]);
        let addresses: Vec<IpAddr> = match bind.parse::<IpAddr>() {
            _ if is_loopback_name(bind) => Vec::new(),
            Ok(ip) if ip.is_unspecified() => own_addresses().into_iter().map(IpAddr::V4).collect(),
            Ok(ip) => vec![ip],
            Err(_) => Vec::new(),
        };
        let urls = addresses
            .iter()
            .map(|ip| JsonVal::s(format!("http://{}", SocketAddr::new(*ip, self.cfg.port))))
            .collect();
        json_answer(vec![
            ("lan", JsonVal::b(!is_loopback_name(bind))),
            ("urls", JsonVal::Arr(urls)),
            (
                "view_token",
                self.cfg
                    .view_token
                    .as_ref()
                    .map_or(JsonVal::Null, JsonVal::s),
            ),
        ])
    }

    fn worlds_dir(&self) -> Option<PathBuf> {
        let usual = || {
            let home = self.cfg.home_override.clone().or_else(home_dir)?;
            Some(home.join(".config").join("otherworld").join("worlds"))
        };
        self.cfg.worlds_dir.clone().or_else(usual)
    }

    fn worlds(&self) -> Vec<String> {
        let Some(folder) = self.worlds_dir() else {
            return Vec::new();
        };
        let mut names: Vec<String> = fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter(|name| is_world_name(name) && files::inside(&folder, name).is_some())
            .collect();
        names.sort();
        names.truncate(MAX_WORLDS);
        names
    }

    fn push(&self, req: &HttpRequest) -> Result<HttpResponse, HttpResponse> {
        let body = json_body(req)?;
        let text = |key: &str| {
            body.get(key)
                .and_then(JsonVal::as_str)
                .map(str::trim)
                .filter(|t| !t.is_empty())
        };
        let host_id = text("host_id").ok_or_else(|| HttpResponse::err(400, "missing host_id"))?;
        let host_label = tidy_text(text("host_label").unwrap_or(host_id), 80);
        let now_s = now_epoch_s();
        let sent_at_s = body
            .get("sent_at_s")
            .and_then(JsonVal::as_u64)
            .filter(|&t| t > 0)
            .map_or(now_s, norm_epoch_s);
        let metrics = body.get("metrics").map(MachineMetrics::from_json);
        let mut agents: Vec<AgentRecord> = body
            .get("agents")
            .and_then(JsonVal::as_arr)
            .unwrap_or_default()
            .iter()
            .take(MAX_AGENTS_PER_PUSH)
            .filter_map(|item| AgentRecord::from_json(item, host_id, &host_label, sent_at_s))
            .collect();
        if !self.cfg.show_text {
            // The helper may be set up differently, or be older than this rule.
            agents.iter_mut().for_each(AgentRecord::hide_text);
        }
        if !(self.cfg.show_text && self.cfg.show_titles) {
            // The rule of `ScanConfig::own_names`, for a helper that is set up differently. One that keeps it says so.
            let kept = matches!(body.get("own_names"), Some(JsonVal::Bool(true)));
            let nameless = agents
                .iter_mut()
                .filter(|a| a.was_read())
                .filter(|a| !self.cfg.show_titles || (a.source == "caprock" && !kept))
                .collect();
            let mut names = lock(&self.names);
            let book = names.entry(host_id.to_string()).or_default();
            book.name_after_projects(nameless);
        }
        let count = agents.len();
        lock(&self.fleet).ingest_push(host_id, &host_label, metrics, agents, sent_at_s, now_s);
        Ok(json_answer(vec![
            ("ok", JsonVal::b(true)),
            ("host_id", JsonVal::s(host_id)),
            ("accepted", JsonVal::u(count as u64)),
        ]))
    }
}

fn json_answer(fields: Vec<(&str, JsonVal)>) -> HttpResponse {
    HttpResponse::ok_json(JsonVal::obj(fields).to_json())
}

fn json_body(req: &HttpRequest) -> Result<JsonVal, HttpResponse> {
    std::str::from_utf8(&req.body)
        .ok()
        .and_then(|raw| json::parse(raw).ok())
        .ok_or_else(|| HttpResponse::err(400, "the body must be JSON"))
}

fn unauthorized(why: &str) -> HttpResponse {
    HttpResponse::err(401, why).with_header("WWW-Authenticate", "Bearer")
}

fn at_least(needed: Access, access: Access) -> Result<(), HttpResponse> {
    match access {
        _ if access >= needed => Ok(()),
        Access::None => Err(unauthorized("unauthorized")),
        _ => Err(HttpResponse::err(403, "you may only look here")),
    }
}

/// For things that act or tell a secret. Another website open in the same browser can send a request here, but not with this
/// header.
fn may_touch(req: &HttpRequest, access: Access) -> Result<(), HttpResponse> {
    at_least(Access::Full, access)?;
    match req.header("x-otherworld") {
        Some("1") => Ok(()),
        _ => Err(HttpResponse::err(403, "missing header X-Otherworld: 1")),
    }
}

/// The browser on the hub itself: it calls from this computer, and it calls this computer by a name that can only mean
/// itself. Something in between, such as `tailscale serve`, a tunnel or a web server, also calls from this computer, but for
/// somebody else. What gives it away is something no browser sends: a word about the real caller, HTTP/1.0 (nginx before
/// 1.29.7, unless told otherwise) or `Connection: close` (nginx since then).
fn is_own_screen(req: &HttpRequest) -> bool {
    const PASSED_ON: &[&str] = &[
        "forwarded",
        "via",
        "x-real-ip",
        "x-client-ip",
        "true-client-ip",
        "cf-connecting-ip",
    ];
    let passed_on = |(name, value): &(String, String)| {
        let name = name.to_ascii_lowercase();
        PASSED_ON.contains(&name.as_str())
            || name.starts_with("x-forwarded")
            || name.starts_with("tailscale-user-")
            || (name == "connection"
                && value
                    .split(',')
                    .any(|word| word.trim().eq_ignore_ascii_case("close")))
    };
    req.peer_loopback
        && req.version == "HTTP/1.1"
        && req.header("host").is_some_and(is_loopback_name)
        && !req.headers.iter().any(passed_on)
}

/// `localhost`, `127.0.0.1`, `[::1]` and the like, with or without a port.
fn is_loopback_name(host: &str) -> bool {
    let host = host.trim();
    if let Ok(ip) = host.parse::<IpAddr>() {
        return is_loopback_ip(ip);
    }
    let (name, port) = match host.strip_prefix('[').and_then(|h| h.split_once(']')) {
        Some((ip, rest)) => (
            ip,
            rest.strip_prefix(':').or(rest.is_empty().then_some("0")),
        ),
        None => match host.split_once(':') {
            Some((name, port)) => (name, Some(port)),
            None => (host, Some("0")),
        },
    };
    let is_port = port.is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()));
    is_port
        && (name.eq_ignore_ascii_case("localhost")
            || name.parse::<IpAddr>().is_ok_and(is_loopback_ip))
}

/// An address, or a name that only a network of one's own gives out. A website can make a name of its own lead to this
/// computer (DNS rebinding), but none of these.
fn is_house_name(host: &str) -> bool {
    const ENDINGS: &[&str] = &[
        ".local",
        ".lan",
        ".home",
        ".home.arpa",
        ".internal",
        ".localdomain",
        ".ts.net",
    ];
    let host = host.trim();
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => host,
    };
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    (!name.is_empty() && !name.contains('.'))
        || name.parse::<IpAddr>().is_ok()
        || ENDINGS.iter().any(|end| name.ends_with(end))
}

/// The name goes into an address and into the page, so only plain names count.
fn is_world_name(name: &str) -> bool {
    name.len() <= 100
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.strip_suffix(".js").is_some_and(|stem| {
            stem.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        })
}

/// Which addresses do the others in the house reach us at? Asks the system which one it would use to talk to typical home
/// networks and to Tailscale. Nothing is sent: `connect` on this kind of socket only looks up the way.
fn own_addresses() -> Vec<Ipv4Addr> {
    const TOWARDS: &[[u8; 4]] = &[
        [192, 0, 2, 1], // Reserved for examples, so this is simply the way out.
        [192, 168, 0, 1],
        [192, 168, 1, 1],
        [10, 0, 0, 1],
        [172, 16, 0, 1],
        [100, 100, 100, 100],
    ];
    let way = |target: &[u8; 4]| {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
        socket.connect((Ipv4Addr::from(*target), 9)).ok()?;
        match socket.local_addr() {
            Ok(SocketAddr::V4(own)) => Some(*own.ip()),
            _ => None,
        }
    };
    only_house_addresses(TOWARDS.iter().filter_map(way))
}

/// Each one once. A public address of this computer is nobody's business.
fn only_house_addresses(found: impl Iterator<Item = Ipv4Addr>) -> Vec<Ipv4Addr> {
    let mut kept = Vec::new();
    for ip in found {
        if is_house_address(ip) && !kept.contains(&ip) {
            kept.push(ip);
        }
    }
    kept
}

/// A private network, or Tailscale (100.64.0.0/10).
fn is_house_address(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    ip.is_private() || (a == 100 && (64..128).contains(&b))
}

pub fn run_serve(
    mut cfg: ServeConfig,
    on_ready: Option<Box<dyn FnOnce(SocketAddr) + Send>>,
) -> Result<(), String> {
    let token = |t: &Option<String>| {
        t.as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_string)
    };
    let (full, view) = (token(&cfg.token), token(&cfg.view_token));
    if full.is_some() && full == view {
        return Err("the token and the view token must be different, or every paired screen gets full access".to_string());
    }

    let wanted = format_host_port(cfg.bind.trim(), cfg.port);
    let listener = TcpListener::bind(&wanted).map_err(|e| format!("bind {wanted}: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("local_addr: {e}"))?;
    // On one address of the network only, the hub still hears its own computer at 127.0.0.1. So its own screen needs no
    // token, and none ends up in a command line or a log.
    let there = addr.ip().to_canonical();
    let only_there = !there.is_unspecified() && own_host(&cfg.bind) == ONLY_HERE;
    let own_door = if only_there && there != IpAddr::from(Ipv4Addr::LOCALHOST) {
        let own = (ONLY_HERE, addr.port());
        Some(TcpListener::bind(own).map_err(|e| format!("bind {}:{}: {e}", own.0, own.1))?)
    } else {
        None
    };
    // What we really got: a name became an address, and port 0 became a real one.
    cfg.bind = addr.ip().to_string();
    cfg.port = addr.port();

    let hub = Arc::new(Hub::new(cfg));
    prime_local_metrics();
    // If one look goes wrong, this computer turns "stale" on the screen, and the next look may work again.
    let look = |hub: &Hub| {
        drop(catch_unwind(AssertUnwindSafe(|| {
            hub.poll_once(now_epoch_s())
        })))
    };
    look(&hub);
    let poll_hub = Arc::clone(&hub);
    thread::Builder::new()
        .name("poll".to_string())
        .spawn(move || loop {
            thread::sleep(POLL_EVERY);
            look(&poll_hub);
        })
        .map_err(|e| format!("start the poller: {e}"))?;

    eprintln!(
        "otherworld v{VERSION} on http://{addr} (source: {:?})",
        hub.cfg.source
    );
    if !is_loopback_ip(addr.ip()) {
        if hub.cfg.public_read {
            eprintln!(
                "note: anybody who can reach this port can see your agents (public read is on)"
            );
        } else if full.is_none() && view.is_none() {
            eprintln!("note: other computers get no answer until there is a token");
        }
    }
    if let Some(ready) = on_ready {
        // On its own thread, so it can already talk to us.
        thread::spawn(move || ready(addr));
    }

    let handler = Arc::new(move |req: &HttpRequest| hub.handle_http(req));
    if let Some(own_door) = own_door {
        let handler = Arc::clone(&handler);
        thread::Builder::new()
            .name("own door".to_string())
            .spawn(move || serve_listener(own_door, Arc::new(AtomicBool::new(false)), handler))
            .map_err(|e| format!("listen at {ONLY_HERE}: {e}"))?;
    }
    serve_listener(listener, Arc::new(AtomicBool::new(false)), handler);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::http_get;
    use crate::model::{AgentActivity, AgentState};
    use crate::prove::{hub_config, TempFolder};
    use std::sync::mpsc;

    const TOKEN: &str = "full-token-for-tests";
    const VIEW: &str = "view-token-for-tests";
    const HERE: (&str, &str) = ("Host", "127.0.0.1:8880");
    const HOUSE: (&str, &str) = ("Host", "192.168.1.20:8880");
    const TOUCH: (&str, &str) = ("X-Otherworld", "1");
    const LINK: &str = "t3code://threads/env-1/thread-1";
    const WHICH: &str = r#"{"host_id":"desk","id":"with-link"}"#;

    fn request(
        method: &str,
        address: &str,
        peer_loopback: bool,
        headers: &[(&str, &str)],
        body: &str,
    ) -> HttpRequest {
        let (path, query) = address.split_once('?').unwrap_or((address, ""));
        HttpRequest {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            version: "HTTP/1.1".to_string(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
            peer_loopback,
        }
    }

    fn agent(id: &str, open_url: &str) -> AgentRecord {
        AgentRecord {
            id: id.to_string(),
            name: "Agent".to_string(),
            provider: "claude".to_string(),
            state: AgentState::Working,
            activity: AgentActivity::Edit,
            updated_s: now_epoch_s(),
            open_url: open_url.to_string(),
            open_cmd: "cd '/x/app' && claude --resume abc".to_string(),
            ..AgentRecord::default()
        }
    }

    /// A hub the whole house can reach, with both tokens and two agents. What it opens goes into the list.
    fn hub_with(change: impl FnOnce(&mut ServeConfig)) -> (Hub, Arc<Mutex<Vec<String>>>) {
        let mut cfg = ServeConfig {
            bind: "0.0.0.0".to_string(),
            port: 8880,
            token: Some(TOKEN.to_string()),
            view_token: Some(VIEW.to_string()),
            ..hub_config("desk", "Desk")
        };
        change(&mut cfg);
        let opened = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&opened);
        let hub = Hub::with_opener(
            cfg,
            Box::new(move |url| {
                lock(&list).push(url.to_string());
                Ok(())
            }),
        );
        let agents = vec![agent("with-link", LINK), agent("without", "")];
        lock(&hub.fleet).ingest_host_ok("desk", "Desk", None, agents, now_epoch_s());
        (hub, opened)
    }

    fn body(answer: &HttpResponse) -> String {
        String::from_utf8(answer.body.to_vec()).unwrap()
    }

    fn header<'a>(answer: &'a HttpResponse, name: &str) -> &'a str {
        answer
            .headers
            .iter()
            .find(|(k, _)| *k == name)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    }

    /// The table in `docs/API.md`, line by line.
    #[test]
    fn who_may_do_what() {
        let bearer = |token: &str| format!("Bearer {token}");
        let (full, view, wrong) = (bearer(TOKEN), bearer(VIEW), bearer("wrong"));
        let (basic, bare, low) = (
            format!("Basic {TOKEN}"),
            TOKEN.to_string(),
            format!("bearer {TOKEN}"),
        );
        // Each caller, then what it gets for: state and worlds, link, open, push.
        type Row<'a> = (&'a str, bool, Vec<(&'a str, &'a str)>, [u16; 4]);
        let mut callers: Vec<Row> = vec![
            (
                "the hub's own screen",
                true,
                vec![HERE],
                [200, 200, 200, 401],
            ),
            (
                "the same by name",
                true,
                vec![("Host", "localhost:8880")],
                [200, 200, 200, 401],
            ),
            (
                "the same over IPv6",
                true,
                vec![("Host", "[::1]:8880")],
                [200, 200, 200, 401],
            ),
            (
                "the token",
                false,
                vec![HOUSE, ("Authorization", &full)],
                [200, 200, 200, 200],
            ),
            (
                "the token, small letters",
                false,
                vec![HOUSE, ("Authorization", &low)],
                [200, 200, 200, 200],
            ),
            (
                "the token on the hub itself",
                true,
                vec![HERE, ("Authorization", &full)],
                [200, 200, 200, 200],
            ),
            (
                "a paired screen",
                false,
                vec![HOUSE, ("Authorization", &view)],
                [200, 403, 403, 403],
            ),
            (
                "the own screen with a paired token",
                true,
                vec![HERE, ("Authorization", &view)],
                [200, 200, 200, 403],
            ),
            (
                "the own screen with an old token",
                true,
                vec![HERE, ("Authorization", &wrong)],
                [200, 200, 200, 401],
            ),
            ("anybody", false, vec![HOUSE], [401; 4]),
            (
                "a wrong token",
                false,
                vec![HOUSE, ("Authorization", &wrong)],
                [401; 4],
            ),
            (
                "no scheme",
                false,
                vec![HOUSE, ("Authorization", &bare)],
                [401; 4],
            ),
            (
                "another scheme",
                false,
                vec![HOUSE, ("Authorization", &basic)],
                [401; 4],
            ),
            (
                "an empty token",
                false,
                vec![HOUSE, ("Authorization", "Bearer ")],
                [401; 4],
            ),
            (
                "somebody who only says they are here",
                false,
                vec![HERE],
                [401; 4],
            ),
            (
                "a website under its own name",
                true,
                vec![("Host", "evil.example:8880")],
                [401; 4],
            ),
            ("no name at all", true, vec![], [401; 4]),
            (
                "the token through something in between",
                true,
                vec![HERE, ("Via", "1.1 box"), ("Authorization", &full)],
                [200, 200, 200, 200],
            ),
        ];
        // Something in between, by what it adds.
        let added = [
            ("X-Forwarded-For", "203.0.113.9"),
            ("X-Forwarded-Host", "otherworld.example"),
            ("x-forwarded-proto", "https"),
            ("Forwarded", "for=203.0.113.9"),
            ("Via", "1.1 box"),
            ("X-Real-IP", "203.0.113.9"),
            ("X-Client-IP", "203.0.113.9"),
            ("True-Client-IP", "203.0.113.9"),
            ("CF-Connecting-IP", "203.0.113.9"),
            ("Tailscale-User-Login", "someone"),
            ("Tailscale-User-Name", "Some One"),
            ("Connection", "Close"),
            ("connection", "TE, close"),
        ];
        callers.extend(added.map(|header| (header.0, true, vec![HERE, header], [401; 4])));
        for public_read in [false, true] {
            let (hub, opened) = hub_with(|cfg| cfg.public_read = public_read);
            for (who, near, headers, expected) in &callers {
                let [mut look, mut link, mut open, push] = *expected;
                let by_name = !["a website under its own name", "no name at all"].contains(who);
                if public_read && look == 401 && by_name {
                    // They may look. That is all.
                    (look, link, open) = (200, 403, 403);
                }
                let ask = |method: &str, path: &str, text: &str, touch: bool| {
                    let mut headers = headers.clone();
                    headers.extend(touch.then_some(TOUCH));
                    hub.handle_http(&request(method, path, *near, &headers, text))
                };
                let state = ask("GET", "/api/state", "", false);
                assert_eq!(state.status, look, "{who}: state");
                assert_eq!(
                    ask("GET", "/api/worlds", "", false).status,
                    look,
                    "{who}: worlds"
                );
                assert_eq!(
                    ask("GET", "/api/link", "", true).status,
                    link,
                    "{who}: link"
                );
                lock(&opened).clear();
                assert_eq!(
                    ask("POST", "/api/open", WHICH, true).status,
                    open,
                    "{who}: open"
                );
                assert_eq!(lock(&opened).len(), usize::from(open == 200), "{who}");
                let pushed = ask(
                    "POST",
                    "/api/push",
                    r#"{"host_id":"box","agents":[]}"#,
                    false,
                );
                assert_eq!(pushed.status, push, "{who}: push");

                if look == 200 {
                    // The page is told exactly what it can do.
                    let text = body(&state);
                    let may = open == 200;
                    assert!(
                        text.contains(&format!(r#""can_open":{may}"#)),
                        "{who}: {text}"
                    );
                    assert_eq!(text.contains("claude --resume"), may, "{who}: {text}");
                    assert!(!text.contains("t3code"), "{who}: {text}");
                } else {
                    assert_eq!(header(&state, "WWW-Authenticate"), "Bearer", "{who}");
                    assert!(!body(&state).contains("desk"), "{who}");
                }
                // Another website can send these too, but not with our header.
                for (method, path) in [("GET", "/api/link"), ("POST", "/api/open")] {
                    let status = ask(method, path, WHICH, false).status;
                    assert_eq!(
                        status,
                        if look == 401 { 401 } else { 403 },
                        "{who}: {path} without X-Otherworld"
                    );
                }
            }
        }
    }

    #[test]
    fn the_own_screen_speaks_http_1_1() {
        let (hub, _) = hub_with(|_| {});
        for (version, status) in [("HTTP/1.1", 200), ("HTTP/1.0", 401), ("", 401)] {
            let req = HttpRequest {
                version: version.to_string(),
                ..request("GET", "/api/state", true, &[HERE], "")
            };
            assert_eq!(hub.handle_http(&req).status, status, "{version:?}");
        }
    }

    #[test]
    fn a_token_in_the_address_counts_for_nothing() {
        let (hub, _) = hub_with(|_| {});
        for name in ["token", "t", "auth", "access_token", "view_token"] {
            for token in [TOKEN, VIEW] {
                let address = format!("/api/state?{name}={token}");
                assert_eq!(
                    hub.handle_http(&request("GET", &address, false, &[HOUSE], ""))
                        .status,
                    401,
                    "{address}"
                );
            }
        }
    }

    #[test]
    fn a_hub_without_tokens_answers_only_its_own_screen() {
        let empty = Some("  ".to_string());
        let (hub, _) = hub_with(|cfg| (cfg.token, cfg.view_token) = (empty.clone(), empty.clone()));
        let status = |near, headers: &[(&str, &str)]| {
            hub.handle_http(&request("GET", "/api/state", near, headers, ""))
                .status
        };
        assert_eq!(status(true, &[HERE]), 200);
        for sent in ["Bearer ", "Bearer", "Bearer   ", ""] {
            assert_eq!(
                status(false, &[HOUSE, ("Authorization", sent)]),
                401,
                "{sent:?}"
            );
        }
        let push = request(
            "POST",
            "/api/push",
            true,
            &[HERE, TOUCH, ("Authorization", "Bearer ")],
            r#"{"host_id":"x"}"#,
        );
        let answer = hub.handle_http(&push);
        assert_eq!(answer.status, 401);
        assert!(
            body(&answer).contains("no token yet"),
            "it says what is missing: {}",
            body(&answer)
        );
    }

    #[test]
    fn a_hub_that_listens_only_to_itself_knows_only_its_own_names() {
        for bind in ["127.0.0.1", "::1", "localhost"] {
            let (hub, _) = hub_with(|cfg| cfg.bind = bind.to_string());
            let bearer = format!("Bearer {TOKEN}");
            for path in ["/", "/api/state", "/api/health"] {
                let ask = |host: &str| {
                    hub.handle_http(&request(
                        "GET",
                        path,
                        true,
                        &[("Host", host), ("Authorization", &bearer)],
                        "",
                    ))
                    .status
                };
                assert_eq!(ask("evil.example"), 403, "{bind} {path}");
                assert_eq!(ask("127.0.0.1.evil.example"), 403, "{bind} {path}");
                assert_eq!(ask("localhost:8880"), 200, "{bind} {path}");
            }
        }
    }

    #[test]
    fn names_that_can_only_mean_this_computer() {
        for yes in [
            "localhost",
            "LOCALHOST:8880",
            "127.0.0.1",
            "127.0.0.1:80",
            "127.9.9.9",
            "[::1]",
            "[::1]:8880",
            "::1",
            " localhost ",
        ] {
            assert!(is_loopback_name(yes), "{yes}");
        }
        for no in [
            "",
            "0.0.0.0",
            "192.168.1.20",
            "localhost.",
            "localhost.evil.example",
            "evil.example",
            "127.0.0.1.evil.example",
            "127.0.0.1@evil.example",
            "localhost:",
            "localhost:80:80",
            "localhost:8o",
            "[::1]x",
            "[::1",
            "127.1",
            "2130706433",
        ] {
            assert!(!is_loopback_name(no), "{no}");
        }
    }

    #[test]
    fn only_the_right_methods() {
        let (hub, _) = hub_with(|_| {});
        for (method, path, status) in [
            ("GET", "/api/state", 200),
            ("HEAD", "/api/state", 200),
            ("GET", "/api/nothing", 404),
            ("GET", "/api/", 404),
            ("POST", "/api/state", 405),
            ("PUT", "/api/open", 405),
            ("GET", "/api/open", 405),
            ("HEAD", "/api/push", 405),
            ("OPTIONS", "/api/open", 405),
            ("DELETE", "/", 405),
            ("get", "/", 405),
        ] {
            let answer = hub.handle_http(&request(method, path, true, &[HERE, TOUCH], ""));
            assert_eq!(answer.status, status, "{method} {path}");
            let allow = if matches!(path, "/api/open" | "/api/push") {
                "POST"
            } else {
                "GET, HEAD"
            };
            assert_eq!(
                header(&answer, "Allow"),
                if status == 405 { allow } else { "" },
                "{method} {path}"
            );
        }
    }

    #[test]
    fn health_says_little_to_strangers() {
        let (hub, _) = hub_with(|_| {});
        let answer = hub.handle_http(&request("GET", "/api/health", false, &[HOUSE], ""));
        assert_eq!(
            (answer.status, body(&answer).as_str()),
            (200, r#"{"ok":true}"#)
        );
        let text = body(&hub.handle_http(&request("GET", "/api/health", true, &[HERE], "")));
        assert!(
            text.contains(VERSION) && text.contains("uptime_s") && text.contains("\"working\":2"),
            "{text}"
        );
    }

    #[test]
    fn a_tap_opens_the_agents_own_link_and_nothing_else() {
        let (hub, opened) = hub_with(|_| {});
        let tap =
            |text: &str| hub.handle_http(&request("POST", "/api/open", true, &[HERE, TOUCH], text));
        assert_eq!(
            (tap(WHICH).status, lock(&opened).clone()),
            (200, vec![LINK.to_string()])
        );
        for (text, status, says) in [
            (r#"{"host_id":"desk","id":"without"}"#, 404, "no link"),
            (r#"{"host_id":"desk","id":"nobody"}"#, 404, "no such agent"),
            (
                r#"{"host_id":"box","id":"with-link"}"#,
                404,
                "no such agent",
            ),
            (r#"{"host_id":"desk"}"#, 404, "no such agent"),
            (r#"{"url":"https://example.com/"}"#, 404, "no such agent"),
            (
                r#"{"host_id":"desk","id":"without","open_url":"https://example.com/"}"#,
                404,
                "no link",
            ),
            ("", 400, "JSON"),
            ("[1", 400, "JSON"),
        ] {
            let answer = tap(text);
            assert_eq!(answer.status, status, "{text}");
            assert!(body(&answer).contains(says), "{text}: {}", body(&answer));
        }
        assert_eq!(lock(&opened).len(), 1);

        let hub = Hub::with_opener(
            hub.cfg.clone(),
            Box::new(|_| Err("no program for this link".to_string())),
        );
        lock(&hub.fleet).ingest_host_ok(
            "desk",
            "Desk",
            None,
            vec![agent("with-link", LINK)],
            now_epoch_s(),
        );
        let answer = hub.handle_http(&request("POST", "/api/open", true, &[HERE, TOUCH], WHICH));
        assert_eq!(
            (answer.status, body(&answer).as_str()),
            (502, r#"{"error":"no program for this link"}"#)
        );
    }

    #[test]
    fn the_link_panel_gets_addresses_of_the_house() {
        let link = |bind: &str| {
            let (hub, _) = hub_with(|cfg| cfg.bind = bind.to_string());
            let answer = hub.handle_http(&request("GET", "/api/link", true, &[HERE, TOUCH], ""));
            assert_eq!(answer.status, 200);
            json::parse(&body(&answer)).unwrap()
        };
        let urls = |v: &JsonVal| -> Vec<String> {
            let list = v.get("urls").and_then(JsonVal::as_arr).unwrap();
            list.iter()
                .map(|u| u.as_str().unwrap().to_string())
                .collect()
        };
        let alone = link("127.0.0.1");
        assert_eq!(
            (alone.get("lan"), urls(&alone)),
            (Some(&JsonVal::b(false)), vec![])
        );
        assert_eq!(alone.get("view_token"), Some(&JsonVal::s(VIEW)));
        let one = link("192.168.1.20");
        assert_eq!(
            (one.get("lan"), urls(&one)),
            (
                Some(&JsonVal::b(true)),
                vec!["http://192.168.1.20:8880".to_string()]
            )
        );
        assert_eq!(urls(&link("[fd00::20]")), ["http://[fd00::20]:8880"]);
        // Which addresses this computer has depends on where the test runs. None of them may be public.
        let all = link("0.0.0.0");
        assert_eq!(all.get("lan"), Some(&JsonVal::b(true)));
        for url in urls(&all) {
            let ip = url
                .strip_prefix("http://")
                .and_then(|u| u.strip_suffix(":8880"))
                .unwrap();
            assert!(is_house_address(ip.parse().unwrap()), "{url}");
        }
    }

    #[test]
    fn addresses_inside_and_outside_the_house() {
        for (ip, inside) in [
            ("192.168.1.20", true),
            ("10.1.2.3", true),
            ("172.16.0.9", true),
            ("172.31.255.1", true),
            ("100.64.0.1", true),
            ("100.127.255.254", true),
            ("172.32.0.1", false),
            ("100.63.0.1", false),
            ("100.128.0.1", false),
            ("203.0.113.9", false),
            ("127.0.0.1", false),
            ("169.254.1.1", false),
            ("0.0.0.0", false),
        ] {
            assert_eq!(is_house_address(ip.parse().unwrap()), inside, "{ip}");
        }
        let found =
            ["203.0.113.9", "10.1.2.3", "100.64.0.1", "10.1.2.3"].map(|ip| ip.parse().unwrap());
        let kept = only_house_addresses(found.into_iter());
        assert_eq!(
            kept,
            [
                "10.1.2.3".parse::<Ipv4Addr>().unwrap(),
                "100.64.0.1".parse().unwrap()
            ]
        );
    }

    #[test]
    fn the_persons_own_worlds() {
        let temp = TempFolder::new("worlds");
        let folder = temp.path().join("home/.config/otherworld/worlds");
        fs::create_dir_all(folder.join("folder.js")).unwrap();
        for name in [
            "b-world.js",
            "a_b-c.js",
            "a.b.js",
            "notes.txt",
            "two words.js",
            ".hidden.js",
            "-x.js",
            ".js",
            "UPPER.JS",
        ] {
            fs::write(folder.join(name), format!("// {name}")).unwrap();
        }
        fs::write(temp.path().join("home/outside.js"), "secret").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(temp.path().join("home/outside.js"), folder.join("link.js"))
            .unwrap();

        let (hub, _) = hub_with(|cfg| cfg.home_override = Some(temp.path().join("home")));
        let get = |address: &str| hub.handle_http(&request("GET", address, true, &[HERE], ""));
        assert_eq!(
            body(&get("/api/worlds")),
            r#"{"custom":["a_b-c.js","b-world.js"]}"#
        );
        let world = get("/custom/b-world.js");
        assert_eq!(
            (world.status, body(&world).as_str(), world.cache_control),
            (200, "// b-world.js", "no-store")
        );
        assert!(
            world.content_type.starts_with("text/javascript"),
            "{}",
            world.content_type
        );
        // A script tag cannot send a token, so the file itself takes none.
        assert_eq!(
            hub.handle_http(&request("GET", "/custom/b-world.js", false, &[HOUSE], ""))
                .status,
            200
        );
        for name in [
            "none.js",
            "a.b.js",
            "notes.txt",
            "two%20words.js",
            "two words.js",
            ".hidden.js",
            "link.js",
            "folder.js",
            "",
            "../outside.js",
            "..%2foutside.js",
            "%2e%2e/outside.js",
            "x/../b-world.js",
            "b-world.js/",
            "b-world%2ejs",
        ] {
            assert_eq!(get(&format!("/custom/{name}")).status, 404, "{name}");
        }
        // A folder of their choice, or none at all.
        let (hub, _) = hub_with(|cfg| cfg.worlds_dir = Some(folder.clone()));
        assert!(hub.worlds().contains(&"b-world.js".to_string()));
        let (hub, _) = hub_with(|cfg| cfg.worlds_dir = Some(temp.path().join("not-there")));
        assert!(hub.worlds().is_empty());
    }

    fn push(hub: &Hub, text: &str) -> HttpResponse {
        let bearer = format!("Bearer {TOKEN}");
        let headers = [HOUSE, ("Authorization", bearer.as_str())];
        hub.handle_http(&request("POST", "/api/push", false, &headers, text))
    }

    #[test]
    fn a_push_is_checked_and_its_text_is_hidden() {
        let state =
            |hub: &Hub| body(&hub.handle_http(&request("GET", "/api/state", true, &[HERE], "")));
        let record = |source: &str| {
            format!(
                r#"{{"id":"claude:{source}","state":"working","activity":"edit","line":"MARK {source}","source":"{source}"}}"#
            )
        };
        let text = format!(
            r#"{{"host_id":"Box 1","host_label":"Box\n One","agents":[{},{},{{"no":"id"}},7]}}"#,
            record("local-claude"),
            record("feed")
        );
        for show_text in [false, true] {
            let (hub, _) = hub_with(|cfg| cfg.show_text = show_text);
            let answer = push(&hub, &text);
            assert_eq!(
                (answer.status, body(&answer).as_str()),
                (200, r#"{"ok":true,"host_id":"Box 1","accepted":2}"#)
            );
            let seen = state(&hub);
            assert_eq!(seen.contains("MARK local-claude"), show_text, "{seen}");
            assert!(
                seen.contains("MARK feed") && seen.contains(r#""label":"Box One""#),
                "{seen}"
            );
            assert!(seen.contains(r#""id":"box-1""#), "{seen}");
        }
        let (hub, _) = hub_with(|_| {});
        for bad in [
            "",
            "{}",
            "[]",
            r#"{"host_id":" "}"#,
            r#"{"host_id":5}"#,
            "\u{0}",
        ] {
            assert_eq!(push(&hub, bad).status, 400, "{bad:?}");
        }
        let many: Vec<String> = (0..700).map(|n| format!(r#"{{"id":"a{n}"}}"#)).collect();
        let answer = push(
            &hub,
            &format!(r#"{{"host_id":"box","agents":[{}]}}"#, many.join(",")),
        );
        assert!(
            body(&answer).contains(r#""accepted":500"#),
            "{}",
            body(&answer)
        );
    }

    #[test]
    fn a_push_is_counted_from_when_it_was_sent() {
        let (hub, _) = hub_with(|_| {});
        let now_s = now_epoch_s();
        for (host, sent_at, unit) in [
            ("right", now_s, 1),
            ("ahead", now_s + 7200, 1),
            ("behind", now_s - 7200, 1),
            ("in-ms", now_s - 7200, 1000),
        ] {
            let (sent, began) = (sent_at * unit, (sent_at - 60) * unit);
            let text = format!(
                r#"{{"host_id":"{host}","sent_at_s":{sent},"agents":[{{"id":"asks","state":"needs","state_s":{began},"updated_s":{began}}},{{"id":"bare","state":"done"}}]}}"#
            );
            assert_eq!(push(&hub, &text).status, 200);
            let fleet = lock(&hub.fleet);
            let of = |id: &str| fleet.find_agent(host, id).unwrap();
            for (time, real) in [
                (of("asks").state_s, now_s - 60),
                (of("asks").updated_s, now_s - 60),
                (of("bare").state_s, now_s),
                (of("bare").updated_s, now_s),
            ] {
                assert!(time.abs_diff(real) <= 5, "{host}: {time}, not {real}");
            }
        }
    }

    #[test]
    fn a_hub_without_titles_shows_none_from_its_helpers() {
        let chat = |id: &str, source: &str, since_s: u64| {
            format!(
                r#"{{"id":"{id}","name":"MARK {id}","project":"web-api","source":"{source}","state":"working","since_s":{since_s}}}"#
            )
        };
        let (a, b) = (chat("a", "local-claude", 5), chat("b", "local-codex", 9));
        let feed = chat("f", "feed", 1);
        for show_titles in [true, false] {
            let (hub, _) = hub_with(|cfg| cfg.show_titles = show_titles);
            // The first one goes. The other keeps its number.
            for list in [[&b, &a, &feed].as_slice(), &[&b, &feed]] {
                let list: Vec<&str> = list.iter().map(|s| s.as_str()).collect();
                let text = format!(r#"{{"host_id":"box","agents":[{}]}}"#, list.join(","));
                assert_eq!(push(&hub, &text).status, 200);
                let fleet = lock(&hub.fleet);
                let name = |id: &str| fleet.find_agent("box", id).unwrap().name.clone();
                let expected = if show_titles { "MARK b" } else { "web-api 2" };
                assert_eq!(
                    (name("b").as_str(), name("f").as_str()),
                    (expected, "MARK f")
                );
            }
        }
    }

    #[test]
    fn a_name_that_caprock_made_needs_a_yes_to_text_on_the_hub_too() {
        let chat = |source: &str| {
            format!(
                r#"{{"id":"{source}","name":"MARK {source}","project":"web-api","source":"{source}","state":"working"}}"#
            )
        };
        // What the hub shows, what the helper says about its names, and what becomes of them.
        let cases = [
            ((false, true), "", ("web-api", "MARK local-claude")),
            (
                (false, true),
                r#""own_names":false,"#,
                ("web-api", "MARK local-claude"),
            ),
            (
                (false, true),
                r#""own_names":"true","#,
                ("web-api", "MARK local-claude"),
            ),
            (
                (false, true),
                r#""own_names":true,"#,
                ("MARK caprock", "MARK local-claude"),
            ),
            ((true, true), "", ("MARK caprock", "MARK local-claude")),
            (
                (true, false),
                r#""own_names":true,"#,
                ("web-api", "web-api 2"),
            ),
        ];
        for ((show_text, show_titles), says, expected) in cases {
            let (hub, _) = hub_with(|cfg| {
                (cfg.show_text, cfg.show_titles) = (show_text, show_titles);
            });
            let list = [chat("caprock"), chat("local-claude"), chat("feed")].join(",");
            let text = format!(r#"{{"host_id":"box",{says}"agents":[{list}]}}"#);
            assert_eq!(push(&hub, &text).status, 200);
            let fleet = lock(&hub.fleet);
            let name = |id: &str| fleet.find_agent("box", id).unwrap().name.clone();
            assert_eq!(
                (name("caprock").as_str(), name("local-claude").as_str()),
                expected,
                "{show_text} {show_titles} {says}"
            );
            assert_eq!(name("feed"), "MARK feed");
        }
    }

    #[test]
    fn a_public_hub_is_not_public_under_the_name_of_a_website() {
        let (hub, _) = hub_with(|cfg| cfg.public_read = true);
        let ask = |headers: &[(&str, &str)]| {
            let answer = hub.handle_http(&request("GET", "/api/state", false, headers, ""));
            answer.status
        };
        for house in [
            "192.168.1.20:8880",
            "192.168.1.20",
            "[fd7a::1]:8880",
            "studio",
            "studio:8880",
            "Studio.local:8880",
            "studio.local.:8880",
            "nas.home.arpa",
            "box.internal:80",
            "studio.example.ts.net:8880",
        ] {
            assert_eq!(ask(&[("Host", house)]), 200, "{house}");
        }
        let view = format!("Bearer {VIEW}");
        for website in [
            "evil.example",
            "evil.example:8880",
            "192.168.1.20.evil.example:8880",
            "local.evil.example",
            "evillocal.example",
            "ts.net.evil.example:8880",
            "evil.example:8o",
        ] {
            assert_eq!(ask(&[("Host", website)]), 401, "{website}");
            let paired = [("Host", website), ("Authorization", view.as_str())];
            assert_eq!(ask(&paired), 200, "{website} with a token");
        }
        assert_eq!(ask(&[]), 401, "no name");
        for empty in ["", " ", ".", ":8880"] {
            assert_eq!(ask(&[("Host", empty)]), 401, "{empty:?}");
        }
    }

    // A Mac knows no 127.0.0.2.
    #[cfg(not(target_os = "macos"))]
    #[test]
    fn a_hub_on_one_address_hears_its_own_computer_too() {
        let (say, hear) = mpsc::channel();
        thread::spawn(move || {
            run_serve(
                ServeConfig {
                    bind: "127.0.0.2".to_string(),
                    port: 0,
                    ..hub_config("desk", "Desk")
                },
                Some(Box::new(move |addr| say.send(addr).unwrap())),
            )
        });
        let addr = hear.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(addr.ip().to_string(), "127.0.0.2");
        for host in ["127.0.0.1", "127.0.0.2"] {
            let url = format!("http://{host}:{}/api/state", addr.port());
            assert_eq!(http_get(&url, 5000).unwrap().status, 200, "{host}");
        }
    }

    #[test]
    fn the_demo_does_not_name_the_real_computer() {
        let (hub, _) = hub_with(|cfg| cfg.source = SourceMode::Demo(DemoProfile::Active));
        lock(&hub.fleet).ingest_host_err("desk", "Desk", "x", 1);
        let fresh = Hub::new(ServeConfig {
            ui_world: "space".to_string(),
            ui_chime: true,
            ..hub.cfg.clone()
        });
        fresh.poll_once(now_epoch_s());
        let get = |address: &str| {
            let answer = fresh.handle_http(&request("GET", address, true, &[HERE], ""));
            json::parse(&body(&answer)).unwrap()
        };
        let state = get("/api/state");
        let text = state.to_json();
        assert!(!text.contains("Desk") && !text.contains("desk"), "{text}");
        assert_eq!(state.get("demo"), Some(&JsonVal::b(true)));
        let hub_id = state.get("hub").and_then(|h| h.get("id")).cloned();
        let machines = state.get("machines").and_then(JsonVal::as_arr).unwrap();
        assert_eq!(
            hub_id,
            machines[0].get("id").cloned(),
            "the hub is one of the machines"
        );
        assert!(
            text.contains(r#""ui":{"world":"space","chime":true}"#),
            "{text}"
        );

        let of = |state: &JsonVal, key: &str| {
            state
                .get("totals")
                .and_then(|t| t.get(key))
                .and_then(JsonVal::as_u64)
        };
        assert_eq!(of(&get("/api/state?demo_profile=calm"), "waiting"), Some(0));
        assert_eq!(
            of(&get("/api/state?x=1&demo_profile=stale"), "hosts_stale"),
            Some(1)
        );
        // Outside of the demo nobody can switch to made-up agents.
        let (real, _) = hub_with(|_| {});
        let answer = real.handle_http(&request(
            "GET",
            "/api/state?demo_profile=calm",
            true,
            &[HERE],
            "",
        ));
        assert!(body(&answer).contains("with-link"));
    }

    #[test]
    fn two_equal_tokens_are_refused() {
        let same = |token: &str, view: &str| {
            let cfg = ServeConfig {
                bind: "no such address".to_string(),
                token: Some(token.to_string()),
                view_token: Some(view.to_string()),
                ..hub_config("desk", "Desk")
            };
            run_serve(cfg, None).unwrap_err()
        };
        assert!(same("abc", " abc ").contains("must be different"));
        // These get further, to the address that does not exist.
        assert!(same("abc", "def").contains("bind"));
        assert!(same("", "").contains("bind"));
        assert!(
            !same("abc", "abc").contains("abc"),
            "a token never gets into a message"
        );
    }

    #[test]
    fn a_hub_says_where_it_is_once_it_answers() {
        let (say, hear) = mpsc::channel();
        // It runs until the tests end. Nothing outside of this program can tell it to stop.
        thread::spawn(move || {
            run_serve(
                hub_config("desk", "Desk"),
                Some(Box::new(move |addr| {
                    let state = http_get(&format!("http://{addr}/api/state"), 3000);
                    let _ = say.send((addr, state.map(|r| (r.status, r.body))));
                })),
            )
        });
        let (addr, state) = hear.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(addr.ip().is_loopback() && addr.port() > 0);
        let (status, text) = state.unwrap();
        assert_eq!(status, 200);
        assert!(
            text.contains(r#""hub":{"id":"desk","label":"Desk"}"#),
            "{text}"
        );
        assert!(
            text.contains(r#""status":"ok""#),
            "the first look was already done: {text}"
        );
    }
}
