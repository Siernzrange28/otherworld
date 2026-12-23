//! Adding another computer: the join code, and finding the way to the hub.
//!
//! The code is `ck1.` and then base64url of `{"a": ["100.64.0.10:8880", …], "t": "<token>"}`: the
//! hub's private addresses, the best one first, and the token. It is as good as a password.

use std::env;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::Duration;

use crate::cli::Args;
use crate::config::{Config, Places, Role, WHOLE_NETWORK};
use crate::http::{http_request, ClientResponse};
use crate::json::{self, JsonVal};

/// Where people get the program. `OWNER` is a stand-in: no download line is shown until it is real.
const HOME_PAGE: &str = env!("CARGO_PKG_REPOSITORY");
const WAIT: Duration = Duration::from_secs(4);
pub const WRONG_CODE: &str = "it answers, but it does not accept this code";

#[derive(Clone, Debug, PartialEq)]
pub struct JoinCode {
    /// `address:port`, the best one first.
    pub hubs: Vec<SocketAddrV4>,
    pub token: String,
}

impl JoinCode {
    pub fn encode(&self) -> String {
        let hubs = self
            .hubs
            .iter()
            .map(|h| JsonVal::s(h.to_string()))
            .collect();
        let json = JsonVal::obj(vec![
            ("a", JsonVal::Arr(hubs)),
            ("t", JsonVal::s(&self.token)),
        ]);
        format!("ck1.{}", base64url(json.to_json().as_bytes()))
    }

    /// Takes the code alone, or the whole line it was copied with.
    pub fn decode(pasted: &str) -> Result<Self, String> {
        const HALF: &str = "The join code is not complete. Copy all of it and try again.";
        let Some(start) = pasted.find("ck1.") else {
            return Err(if pasted.contains("ck2.") {
                "This join code is from a newer Otherworld. Update this computer first."
            } else {
                "That is not a join code. It starts with ck1. and comes from \
                 \"otherworld link\" on the computer with the spare screen."
            }
            .to_string());
        };
        // A terminal can break a long line, so line breaks do not end the code.
        let code: String = pasted[start + 4..]
            .chars()
            .filter(|c| !matches!(c, '\r' | '\n'))
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .collect();
        let text = from_base64url(&code)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or(HALF)?;
        let v = json::parse(&text).map_err(|_| HALF)?;
        let token = v
            .get("t")
            .and_then(JsonVal::as_str)
            .unwrap_or("")
            .to_string();
        // It goes into a request header, so nothing but plain characters.
        if token.is_empty() || token.len() > 512 || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(HALF.to_string());
        }
        let mut hubs = Vec::new();
        for a in v.get("a").and_then(JsonVal::as_arr).unwrap_or(&[]) {
            let hub: SocketAddrV4 = a.as_str().and_then(|s| s.parse().ok()).ok_or(HALF)?;
            // Our own codes never hold a public address. One that does could send what your
            // agents do to a stranger.
            if !is_private(*hub.ip()) {
                return Err(format!(
                    "This join code points to {hub}, which is outside your own network. \
                     I will not use it."
                ));
            }
            hubs.push(hub);
        }
        if hubs.is_empty() {
            return Err(HALF.to_string());
        }
        Ok(Self { hubs, token })
    }
}

fn is_tailscale(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..128).contains(&b)
}

fn is_private(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || is_tailscale(ip)
}

/// The addresses of this computer that others can use: Tailscale first, then the private ones.
/// A socket that is told where it would send to knows its own address. Nothing is sent.
fn own_addresses() -> Vec<Ipv4Addr> {
    if let Ok(given) = env::var("OTHERWORLD_ADDRESS") {
        return given
            .split(',')
            .filter_map(|a| a.trim().parse().ok())
            .collect();
    }
    let toward = |to: [u8; 4]| -> Option<Ipv4Addr> {
        let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
        socket.connect((Ipv4Addr::from(to), 9)).ok()?;
        match socket.local_addr().ok()?.ip() {
            IpAddr::V4(ip) => Some(ip),
            IpAddr::V6(_) => None,
        }
    };
    // Every computer with Tailscale reaches Tailscale itself at 100.100.100.100.
    let mut found: Vec<Ipv4Addr> = toward([100, 100, 100, 100])
        .into_iter()
        .filter(|ip| is_tailscale(*ip))
        .collect();
    // The way out of the house first (192.0.2.1 is nobody), then each private range.
    for to in [
        [192, 0, 2, 1],
        [10, 255, 255, 254],
        [172, 31, 255, 254],
        [192, 168, 255, 254],
    ] {
        if let Some(ip) = toward(to).filter(|ip| ip.is_private()) {
            if !found.contains(&ip) {
                found.push(ip);
            }
        }
    }
    found
}

/// Where other computers find the hub with these settings. Empty when they cannot.
pub fn addresses_for_others(cfg: &Config) -> Vec<SocketAddrV4> {
    if !cfg.network() {
        return Vec::new();
    }
    let ips = match cfg.bind.parse::<Ipv4Addr>() {
        Ok(one) if cfg.bind != WHOLE_NETWORK => vec![one],
        _ => own_addresses(),
    };
    ips.into_iter()
        .map(|ip| SocketAddrV4::new(ip, cfg.port))
        .collect()
}

/// One small request to a hub. `url` may have a folder of its own, and `path` goes behind it.
fn ask(
    url: &str,
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<&str>,
    wait: Duration,
) -> Result<ClientResponse, String> {
    let address = format!("{}{path}", url.trim_end_matches('/'));
    http_request(method, &address, token, body, wait).map_err(|e| plainly(&e))
}

/// What went wrong with a connection, in words for people.
fn plainly(e: &io::Error) -> String {
    // "No route to host" and its family on macOS, Linux and Windows.
    const NO_WAY: [i32; 9] = [51, 64, 65, 101, 112, 113, 10051, 10064, 10065];
    match e.kind() {
        io::ErrorKind::ConnectionRefused => "it is on, but nothing listens on that port".into(),
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => "no answer".into(),
        io::ErrorKind::InvalidData => "something else answers there, not Otherworld".into(),
        _ if e.raw_os_error().is_some_and(|n| NO_WAY.contains(&n)) => {
            "there is no way to it from here".into()
        }
        _ => e.to_string(),
    }
}

/// What a hub shows, or why not, in words.
pub fn state_of(url: &str, token: Option<&str>, wait: Duration) -> Result<JsonVal, String> {
    let reply = ask(url, "GET", "/api/state", token, None, wait)?;
    match reply.status {
        200 => json::parse(&reply.body)
            .ok()
            .filter(|v| v.get("machines").and_then(JsonVal::as_arr).is_some())
            .ok_or_else(|| "something else answers there, not Otherworld".to_string()),
        401 | 403 => Err(WRONG_CODE.to_string()),
        _ => Err("something else answers there, not Otherworld".to_string()),
    }
}

/// What the hub on this computer shows. It wants no token from here, so it gets none: when it is not running, any other
/// program can sit on its port and listen.
pub fn own_state(cfg: &Config, wait: Duration) -> Result<JsonVal, String> {
    state_of(&cfg.own_url(), None, wait)
}

/// One computer in what a hub shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    pub id: String,
    pub name: String,
    /// `ok`, `stale` or `offline`.
    pub status: String,
}

pub fn computers(state: &JsonVal) -> Vec<Seen> {
    let text = |v: &JsonVal, k: &str| v.get(k).and_then(JsonVal::as_str).unwrap_or("").to_string();
    let all = state
        .get("machines")
        .and_then(JsonVal::as_arr)
        .unwrap_or(&[]);
    all.iter()
        .map(|m| Seen {
            id: text(m, "id"),
            name: text(m, "label"),
            status: text(m, "status"),
        })
        .collect()
}

/// The name of the computer a hub runs on.
fn hub_name(state: &JsonVal) -> String {
    let label = state
        .get("hub")
        .and_then(|h| h.get("label"))
        .and_then(JsonVal::as_str);
    label
        .filter(|l| !l.is_empty())
        .unwrap_or("the other computer")
        .to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Joined {
    pub url: String,
    pub token: String,
    /// The name of the computer with the screen.
    pub hub: String,
    pub computers: Vec<Seen>,
}

/// Try each address of the code and keep the first one that answers and accepts the token.
pub fn join(code: &JoinCode) -> Result<Joined, String> {
    let mut tried = String::new();
    for hub in &code.hubs {
        let url = format!("http://{hub}");
        match greet(&url, &code.token) {
            Ok(state) => {
                return Ok(Joined {
                    url,
                    token: code.token.clone(),
                    hub: hub_name(&state),
                    computers: computers(&state),
                })
            }
            Err(why) => tried.push_str(&format!("  {url}: {why}\n")),
        }
    }
    Err(format!(
        "I could not join the computer with the spare screen. I tried:\n{tried}\
         Check that it is on, that both computers are on the same network or on Tailscale, \
         and that no firewall blocks the port. \
         Then run \"otherworld link\" there for a fresh code."
    ))
}

/// Ask a hub for what it shows, and whether it would take something from us.
pub fn greet(url: &str, token: &str) -> Result<JsonVal, String> {
    let state = state_of(url, Some(token), WAIT)?;
    // Reading can be open to everybody, sending never is. An empty message changes nothing and
    // still shows whether the token is right.
    let push = ask(url, "POST", "/api/push", Some(token), Some("{}"), WAIT)?;
    if matches!(push.status, 401 | 403) {
        return Err(WRONG_CODE.to_string());
    }
    Ok(state)
}

pub const LINK_HELP: &str = "otherworld link: add another computer, a tablet or a phone

It shows one line to run on the other computer, and the address for a tablet or phone.

  --json    One JSON object, for scripts and agents";

/// `otherworld link`
pub fn run_link(mut args: Args) -> Result<u8, String> {
    let mut as_json = false;
    while let Some(flag) = args.flag()? {
        match flag.as_str() {
            "--json" => as_json = true,
            other => return Err(args.unknown("link", other)),
        }
    }
    let places = Places::find()?;
    let me = crate::service::command_name(&places);
    let stop = |why: &str, next: &str| {
        if as_json {
            let say = [
                ("ok", JsonVal::b(false)),
                ("error", JsonVal::s(why)),
                ("next", JsonVal::s(next)),
            ];
            println!("{}", JsonVal::obj(say.to_vec()).to_json());
        } else {
            println!("{why}\n\n  {next}");
        }
        Ok(1)
    };
    let Some(cfg) = Config::load(&places)? else {
        return stop(
            "This computer is not set up yet. First run:",
            &format!("{me} setup"),
        );
    };
    if cfg.role == Role::Helper {
        let hub = cfg.hub_url.as_deref().unwrap_or("another computer");
        return stop(
            &format!(
                "This computer sends its agents to {hub}. The line comes from the computer with \
                 the spare screen, so run this there:"
            ),
            "otherworld link",
        );
    }
    let (true, Some(token)) = (cfg.network(), cfg.token.clone()) else {
        return stop(
            "Other computers cannot reach this one yet: it only listens to itself. This turns the \
             network on, and only somebody with your code can connect:",
            &format!("{me} setup --yes --network on"),
        );
    };
    let hubs = addresses_for_others(&cfg);
    if hubs.is_empty() {
        return stop(
            "I cannot find an address of this computer that others can use. Connect it to your \
             network, then run:",
            &format!("{me} link"),
        );
    }

    let code = JoinCode {
        hubs: hubs.clone(),
        token,
    }
    .encode();
    let line = format!("otherworld setup --join {code}");
    let screens: Vec<String> = match &cfg.view_token {
        Some(view) => hubs
            .iter()
            .map(|h| format!("http://{h}/#t={view}"))
            .collect(),
        None => Vec::new(),
    };
    let running = own_state(&cfg, WAIT).is_ok();
    if as_json {
        let all = |list: &[String]| JsonVal::Arr(list.iter().map(JsonVal::s).collect());
        let urls: Vec<String> = hubs.iter().map(|h| format!("http://{h}")).collect();
        let say = JsonVal::obj(vec![
            ("ok", JsonVal::b(true)),
            ("running", JsonVal::b(running)),
            ("line", JsonVal::s(&line)),
            ("code", JsonVal::s(&code)),
            ("urls", all(&urls)),
            ("view_urls", all(&screens)),
            (
                "secret",
                JsonVal::s("The code and the addresses are like a password."),
            ),
        ]);
        println!("{}", say.to_json());
        return Ok(0);
    }
    println!("On the other computer, run this line:\n\n  {line}\n");
    if HOME_PAGE.contains("/OWNER/") {
        println!("Otherworld must be installed there first, the same way as here.\n");
    } else {
        let get = format!("{HOME_PAGE}/releases/latest/download");
        println!(
            "Not installed there yet? This line installs it and joins, on macOS and Linux:\n\n  \
             curl -fsSL {get}/install.sh | sh -s -- --join {code}\n\n\
             And in PowerShell on Windows:\n\n  \
             & ([scriptblock]::Create((irm {get}/install.ps1))) --join {code}\n"
        );
    }
    if !screens.is_empty() {
        println!("On a tablet or phone, open this address. It can look, and nothing else:\n");
        for url in &screens {
            println!("  {url}");
        }
        println!();
    }
    println!(
        "These are like a password: whoever has them can see your agents. Do not post them.\n\
         New ones, if you ever need them: {me} setup --yes --new-token"
    );
    if !running {
        println!("\nOtherworld is not running here now. Start it first: {me} start");
    }
    Ok(0)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Base64 for addresses and command lines (RFC 4648, section 5), without the padding.
fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let all =
            chunk.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(all >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

fn from_base64url(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for chunk in text.as_bytes().chunks(4) {
        if chunk.len() == 1 {
            return None;
        }
        let mut all = 0u32;
        for c in chunk {
            all = (all << 6) | ALPHABET.iter().position(|a| a == c)? as u32;
        }
        all <<= 6 * (4 - chunk.len());
        out.extend_from_slice(&all.to_be_bytes()[1..chunk.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn base64url_follows_the_standard() {
        let pairs = [
            ("", ""),
            ("f", "Zg"),
            ("fo", "Zm8"),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg"),
            ("fooba", "Zm9vYmE"),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, coded) in pairs {
            assert_eq!(base64url(plain.as_bytes()), coded);
            assert_eq!(from_base64url(coded).unwrap(), plain.as_bytes());
        }
        assert_eq!(base64url(&[0xfb, 0xff, 0xfe]), "-__-");
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(from_base64url(&base64url(&all)).unwrap(), all);
        assert!(from_base64url("abc=").is_none());
        assert!(from_base64url("abcde").is_none());
    }

    fn sample() -> JoinCode {
        JoinCode {
            hubs: vec![
                "100.64.0.10:8880".parse().unwrap(),
                "192.168.1.20:8880".parse().unwrap(),
            ],
            token: "ab".repeat(32),
        }
    }

    #[test]
    fn a_join_code_survives_how_people_paste_it() {
        let code = sample().encode();
        assert!(code.starts_with("ck1."));
        assert_eq!(JoinCode::decode(&code).unwrap(), sample());
        let line = format!("  otherworld setup --join {code} --yes\n");
        assert_eq!(JoinCode::decode(&line).unwrap(), sample());
        let (a, b) = code.split_at(60);
        assert_eq!(
            JoinCode::decode(&format!("\"{a}\r\n{b}\"")).unwrap(),
            sample()
        );
    }

    #[test]
    fn a_wrong_join_code_is_refused_in_plain_words() {
        let why = |s: &str| JoinCode::decode(s).unwrap_err();
        let code = sample().encode();
        assert!(why("hello").contains("not a join code"));
        assert!(why("ck2.abc").contains("newer"));
        assert!(why(&code[..code.len() - 9]).contains("not complete"));
        assert!(why("ck1.").contains("not complete"));
        let public = JoinCode {
            hubs: vec!["8.8.4.4:8880".parse().unwrap()],
            ..sample()
        };
        assert!(why(&public.encode()).contains("outside your own network"));
        let bad_token = JoinCode {
            token: "a\r\nX-Evil: 1".to_string(),
            ..sample()
        };
        assert!(why(&bad_token.encode()).contains("not complete"));
        let nobody = JoinCode {
            hubs: Vec::new(),
            ..sample()
        };
        assert!(why(&nobody.encode()).contains("not complete"));
    }

    #[test]
    fn knows_private_and_tailscale_addresses() {
        let ip = |s: &str| s.parse::<Ipv4Addr>().unwrap();
        for private in [
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.20",
            "100.64.0.10",
            "127.0.0.1",
        ] {
            assert!(is_private(ip(private)), "{private}");
        }
        for public in [
            "8.8.8.8",
            "100.128.0.1",
            "100.63.0.1",
            "172.32.0.1",
            "0.0.0.0",
        ] {
            assert!(!is_private(ip(public)), "{public}");
        }
        assert!(is_tailscale(ip("100.127.255.1")) && !is_tailscale(ip("192.168.1.1")));
    }

    #[test]
    fn only_a_hub_on_the_network_has_addresses_for_others() {
        let mut cfg = Config::default();
        assert!(addresses_for_others(&cfg).is_empty());
        cfg.bind = "192.168.1.20".to_string();
        assert_eq!(
            addresses_for_others(&cfg),
            vec!["192.168.1.20:8880".parse().unwrap()]
        );
        for ip in own_addresses() {
            assert!(is_private(ip), "{ip} is not private");
        }
    }

    /// A small web server that gives the same answers to every caller, one per request line.
    fn server(answer: fn(&str) -> (u16, String)) -> SocketAddrV4 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let (status, body) = answer(&String::from_utf8_lossy(&buf[..n]));
                let _ = write!(stream, "HTTP/1.1 {status} X\r\nA: b\r\n\r\n{body}");
            }
        });
        SocketAddrV4::new(Ipv4Addr::LOCALHOST, port)
    }

    fn hub(request: &str) -> (u16, String) {
        let ok = request.contains("Authorization: Bearer right\r\n");
        let state = r#"{"hub":{"id":"studio","label":"Studio"},
            "machines":[{"id":"studio","label":"Studio","status":"ok"}]}"#;
        match (request.starts_with("GET /api/state "), ok) {
            (true, _) => (200, state.to_string()), // a hub that lets everybody read
            (false, true) => (400, "{}".to_string()),
            (false, false) => (401, "{}".to_string()),
        }
    }

    #[test]
    fn whoever_took_the_port_of_our_hub_gets_no_token() {
        // It answers like a hub, and only when it was not told a secret.
        let taken = server(|request| match request.contains("SECRET") {
            true => (500, String::new()),
            false => hub("GET /api/state "),
        });
        let cfg = Config {
            port: taken.port(),
            token: Some("SECRET-full".to_string()),
            view_token: Some("SECRET-view".to_string()),
            ..Config::default()
        };
        for bind in ["127.0.0.1", "0.0.0.0", "100.64.0.10"] {
            let cfg = Config {
                bind: bind.to_string(),
                ..cfg.clone()
            };
            assert!(own_state(&cfg, WAIT).is_ok(), "{bind}");
        }
        assert!(state_of(&cfg.own_url(), cfg.token.as_deref(), WAIT).is_err());
    }

    #[test]
    fn joins_the_first_address_that_answers_with_the_right_token() {
        let nobody = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let nobody = SocketAddrV4::new(Ipv4Addr::LOCALHOST, nobody);
        let other = server(|_| (200, "<html>hello</html>".to_string()));
        let real = server(hub);
        let code = |token: &str| JoinCode {
            hubs: vec![nobody, other, real],
            token: token.to_string(),
        };
        let joined = join(&code("right")).unwrap();
        assert_eq!(
            (joined.url, joined.hub.as_str()),
            (format!("http://{real}"), "Studio")
        );
        assert_eq!(joined.computers[0].id, "studio");

        let why = join(&code("wrong")).unwrap_err();
        assert!(
            why.contains(&format!("{nobody}: it is on, but nothing listens")),
            "{why}"
        );
        assert!(
            why.contains(&format!("{other}: something else answers there")),
            "{why}"
        );
        assert!(
            why.contains(&format!("{real}: it answers, but it does not accept")),
            "{why}"
        );
    }
}
