//! Minimal zero-dependency HTTP/1.1 client and bounded-concurrency server.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::json::JsonVal;

const MAX_REQ_LINE: usize = 8 * 1024;
const MAX_HEADER_LINE: usize = 8 * 1024;
const MAX_HEADERS_TOTAL: usize = 32 * 1024;
const MAX_HEADERS_COUNT: usize = 64;
const MAX_REQ_BODY: usize = 2 * 1024 * 1024;
const MAX_RESP_BODY: usize = 8 * 1024 * 1024;
const MAX_WORKERS: usize = 16;
const MAX_QUEUED_CONNS: usize = 32;
const MAX_REQ_DURATION: Duration = Duration::from_secs(3);
/// A tablet on weak Wi-Fi may stop reading for a moment. One that stops for longer, or is this slow overall, is dropped.
const MAX_WRITE_STALL: Duration = Duration::from_secs(8);
const MAX_WRITE_DURATION: Duration = Duration::from_secs(60);

const JSON_TYPE: &str = "application/json; charset=utf-8";

/// Sent with every answer. The page may only load its own files and talk to its own hub.
const SECURITY_HEADERS: &str = "X-Content-Type-Options: nosniff\r\n\
X-Frame-Options: SAMEORIGIN\r\n\
Referrer-Policy: no-referrer\r\n\
Cross-Origin-Resource-Policy: same-origin\r\n\
Content-Security-Policy: default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; \
media-src 'self' blob:; connect-src 'self'; frame-ancestors 'self'\r\n";

#[derive(Clone, Debug)]
pub struct HttpRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    /// `HTTP/1.1`, or whatever else the caller speaks.
    pub version: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The caller is on this computer. Comes from the socket, never from anything the caller says.
    pub peer_loopback: bool,
}

impl HttpRequest {
    pub fn header(&self, name: &str) -> Option<&str> {
        let low = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&low))
            .map(|(_, v)| v.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: &'static str,
    /// Built-in files are borrowed, so sending a large one copies nothing.
    pub body: Cow<'static, [u8]>,
    pub cache_control: &'static str,
    pub headers: Vec<(&'static str, String)>,
}

impl HttpResponse {
    pub fn new(
        status: u16,
        content_type: &'static str,
        body: impl Into<Cow<'static, [u8]>>,
    ) -> Self {
        Self {
            status,
            content_type,
            body: body.into(),
            cache_control: "no-store",
            headers: Vec::new(),
        }
    }

    pub fn ok_json(body: String) -> Self {
        Self::new(200, JSON_TYPE, body.into_bytes())
    }

    pub fn err(status: u16, msg: &str) -> Self {
        let body = JsonVal::obj(vec![("error", JsonVal::s(msg))]).to_json();
        Self::new(status, JSON_TYPE, body.into_bytes())
    }

    pub fn with_header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn with_cache(mut self, cache_control: &'static str) -> Self {
        self.cache_control = cache_control;
        self
    }
}

/// Compare a secret with what a caller sent. The time taken depends only on the length of what the caller sent, so it
/// tells them nothing about the secret, not even how long it is.
pub fn constant_time_eq(sent: &[u8], secret: &[u8]) -> bool {
    let mut diff = sent.len() ^ secret.len();
    for (i, b) in sent.iter().enumerate() {
        let want = if secret.is_empty() {
            0
        } else {
            secret[i % secret.len()]
        };
        diff |= usize::from(b ^ want);
    }
    std::hint::black_box(diff) == 0
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Payload Too Large",
        414 => "URI Too Long",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Status",
    }
}

/// Serve incoming connections using a fixed-size worker pool and bounded queue.
/// Uses blocking `accept()` for zero idle CPU wakeups. To stop cleanly, set `stop`
/// and connect once to `listener.local_addr()`.
pub fn serve_listener<F>(listener: TcpListener, stop: Arc<AtomicBool>, handler: Arc<F>)
where
    F: Fn(&HttpRequest) -> HttpResponse + Send + Sync + 'static,
{
    let _ = listener.set_nonblocking(false);
    let queue: Arc<(Mutex<VecDeque<Waiting>>, Condvar)> = Arc::new((
        Mutex::new(VecDeque::with_capacity(MAX_QUEUED_CONNS)),
        Condvar::new(),
    ));

    let mut workers = Vec::with_capacity(MAX_WORKERS);
    for _ in 0..MAX_WORKERS {
        let q = Arc::clone(&queue);
        let h = Arc::clone(&handler);
        let st = Arc::clone(&stop);
        if let Ok(handle) = thread::Builder::new().spawn(move || loop {
            let next = {
                let (lock, cv) = &*q;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => return,
                };
                while guard.is_empty() && !st.load(Ordering::Relaxed) {
                    guard = match cv.wait(guard) {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                }
                if let Some(item) = guard.pop_front() {
                    item
                } else if st.load(Ordering::Relaxed) {
                    return;
                } else {
                    continue;
                }
            };
            handle_conn(next, &*h);
        }) {
            workers.push(handle);
        }
    }

    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((mut stream, peer)) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let accepted_at = Instant::now();
                let (lock, cv) = &*queue;
                let mut guard = match lock.lock() {
                    Ok(g) => g,
                    Err(_) => break,
                };
                if guard.len() >= MAX_QUEUED_CONNS {
                    drop(guard);
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));
                    let body = b"{\"error\":\"server busy\"}";
                    let head = format!(
                        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes());
                    let _ = stream.write_all(body);
                    continue;
                }
                guard.push_back(Waiting {
                    stream,
                    accepted_at,
                    peer_loopback: is_loopback_ip(peer.ip()),
                });
                cv.notify_one();
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(Duration::from_millis(25));
            }
        }
    }

    // A worker looks at `stop` and goes to sleep while it holds this lock. Waiting for the lock once means that none of them
    // can miss the call.
    let (lock, cv) = &*queue;
    drop(lock.lock());
    cv.notify_all();
    for w in workers {
        let _ = w.join();
    }
}

struct Waiting {
    stream: TcpStream,
    accepted_at: Instant,
    peer_loopback: bool,
}

/// Also true for an IPv4 loopback caller on an IPv6 socket (`::ffff:127.0.0.1`).
pub fn is_loopback_ip(ip: IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

fn handle_conn<F>(conn: Waiting, handler: &F)
where
    F: Fn(&HttpRequest) -> HttpResponse,
{
    let Waiting {
        stream,
        accepted_at,
        peer_loopback,
    } = conn;
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(MAX_REQ_DURATION));
    let _ = stream.set_write_timeout(Some(MAX_WRITE_STALL));

    match read_request(&stream, accepted_at + MAX_REQ_DURATION, peer_loopback) {
        Ok(req) => {
            // One bad request must not take a worker away from everybody else.
            let resp = catch_unwind(AssertUnwindSafe(|| handler(&req)))
                .unwrap_or_else(|_| HttpResponse::err(500, "internal error"));
            write_response(&stream, &resp, req.method == "HEAD");
        }
        Err((code, msg)) => {
            write_response(&stream, &HttpResponse::err(code, &msg), false);
            // The caller may still be sending. Closing now would throw our answer away, so read a little more first.
            let _ = stream.shutdown(Shutdown::Write);
            let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
            let until = Instant::now() + Duration::from_millis(500);
            let mut sink = [0u8; 8192];
            while Instant::now() < until && matches!((&stream).read(&mut sink), Ok(n) if n > 0) {}
        }
    }
}

fn write_response(mut stream: &TcpStream, resp: &HttpResponse, head_only: bool) {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        resp.status,
        reason_phrase(resp.status)
    );
    if resp.status != 304 {
        head.push_str(&format!(
            "Content-Type: {}\r\nContent-Length: {}\r\n",
            resp.content_type,
            resp.body.len()
        ));
    }
    head.push_str(&format!("Cache-Control: {}\r\n", resp.cache_control));
    for (name, value) in &resp.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str(SECURITY_HEADERS);
    head.push_str("Connection: close\r\n\r\n");
    if stream.write_all(head.as_bytes()).is_err() || head_only || resp.status == 304 {
        return;
    }
    let until = Instant::now() + MAX_WRITE_DURATION;
    let mut rest: &[u8] = &resp.body;
    while !rest.is_empty() && Instant::now() < until {
        match stream.write(rest) {
            Ok(0) => return,
            Ok(n) => rest = &rest[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return,
        }
    }
    let _ = stream.flush();
}

/// Read one `\n`-terminated line without ever buffering more than `max_bytes`
/// or exceeding `deadline` (defeats slow-drip attacks).
fn read_line_bounded<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
    too_large_status: u16,
    deadline: Instant,
) -> Result<Option<String>, (u16, String)> {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err((408, "request timeout".to_string()));
        }
        let avail = reader.fill_buf().map_err(|e| {
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) {
                (408, "request timeout".to_string())
            } else {
                (400, "read error".to_string())
            }
        })?;
        if avail.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            return Ok(Some(String::from_utf8_lossy(&buf).into_owned()));
        }
        if let Some(nl) = avail.iter().position(|&b| b == b'\n') {
            let take = nl + 1;
            if buf.len().saturating_add(take) > max_bytes {
                reader.consume(take);
                return Err((
                    too_large_status,
                    "header or request line too large".to_string(),
                ));
            }
            buf.extend_from_slice(&avail[..take]);
            reader.consume(take);
            return Ok(Some(String::from_utf8_lossy(&buf).into_owned()));
        }
        let chunk = avail.len();
        if buf.len().saturating_add(chunk) > max_bytes {
            reader.consume(chunk);
            return Err((
                too_large_status,
                "header or request line too large".to_string(),
            ));
        }
        buf.extend_from_slice(avail);
        reader.consume(chunk);
    }
}

/// What is left until then. Never zero, because that would mean "wait for ever" to a socket.
fn time_left(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(left)
}

/// Wrapper that enforces a hard wall-clock deadline on every underlying socket read and write.
struct DeadlineStream<'a> {
    stream: &'a TcpStream,
    deadline: Instant,
}

impl Read for DeadlineStream<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = time_left(self.deadline)?;
        let _ = self.stream.set_read_timeout(Some(left));
        self.stream.read(buf)
    }
}

impl Write for DeadlineStream<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let left = time_left(self.deadline)?;
        let _ = self.stream.set_write_timeout(Some(left));
        self.stream.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

fn read_request(
    stream: &TcpStream,
    deadline: Instant,
    peer_loopback: bool,
) -> Result<HttpRequest, (u16, String)> {
    let ds = DeadlineStream { stream, deadline };
    let mut reader = BufReader::with_capacity(8192, ds);
    let Some(first) = read_line_bounded(&mut reader, MAX_REQ_LINE, 414, deadline)? else {
        return Err((400, "empty request".to_string()));
    };
    let parts: Vec<&str> = first.split_whitespace().collect();
    if parts.len() < 2 {
        return Err((400, "malformed request line".to_string()));
    }
    let method = parts[0].to_string();
    let raw_target = parts[1];
    let version = parts.get(2).unwrap_or(&"").to_string();
    let (path, query) = match raw_target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (raw_target.to_string(), String::new()),
    };

    let mut headers = Vec::new();
    let mut content_len: usize = 0;
    let mut total_header_bytes: usize = 0;

    while let Some(line) = read_line_bounded(&mut reader, MAX_HEADER_LINE, 431, deadline)? {
        total_header_bytes = total_header_bytes.saturating_add(line.len());
        if total_header_bytes > MAX_HEADERS_TOTAL {
            return Err((431, "headers too large".to_string()));
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if headers.len() >= MAX_HEADERS_COUNT {
            return Err((431, "too many headers".to_string()));
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            // Who may do what depends on this header, so there must be no doubt about which one counts.
            if key.eq_ignore_ascii_case("host")
                && headers
                    .iter()
                    .any(|(k, _): &(String, String)| k.eq_ignore_ascii_case("host"))
            {
                return Err((400, "more than one host header".to_string()));
            }
            if key.eq_ignore_ascii_case("content-length") {
                content_len = val
                    .parse::<usize>()
                    .map_err(|_| (400, "invalid content-length".to_string()))?;
            }
            headers.push((key, val));
        }
    }

    if content_len > MAX_REQ_BODY {
        return Err((413, "payload too large".to_string()));
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 {
        reader.read_exact(&mut body).map_err(|e| {
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) {
                (408, "request timeout".to_string())
            } else {
                (400, "incomplete body".to_string())
            }
        })?;
    }

    Ok(HttpRequest {
        method,
        path,
        query,
        version,
        headers,
        body,
        peer_loopback,
    })
}

pub struct ClientResponse {
    pub status: u16,
    pub body: String,
}

fn parse_http_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "the address has to start with http://".to_string())?;
    let (hostport, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], rest[idx..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (host, port) = if let Some(after_open) = hostport.strip_prefix('[') {
        let Some((h, tail)) = after_open.split_once(']') else {
            return Err("invalid IPv6 host".to_string());
        };
        let p = if let Some(ps) = tail.strip_prefix(':') {
            ps.parse::<u16>()
                .map_err(|_| format!("invalid port {ps}"))?
        } else if tail.is_empty() {
            80
        } else {
            return Err("invalid host:port".to_string());
        };
        (h.to_string(), p)
    } else {
        match hostport.rsplit_once(':') {
            Some((h, p)) => (
                h.to_string(),
                p.parse::<u16>().map_err(|_| format!("invalid port {p}"))?,
            ),
            None => (hostport.to_string(), 80),
        }
    };
    if host.is_empty() {
        return Err("empty host".to_string());
    }
    Ok((host, port, path))
}

pub fn http_get(url: &str, timeout_ms: u64) -> Result<ClientResponse, String> {
    let wait = Duration::from_millis(timeout_ms);
    http_request("GET", url, None, None, wait).map_err(|e| format!("{url}: {e}"))
}

pub fn http_post_json(
    url: &str,
    bearer_token: Option<&str>,
    body: &str,
    timeout_ms: u64,
) -> Result<ClientResponse, String> {
    let wait = Duration::from_millis(timeout_ms);
    http_request("POST", url, bearer_token, Some(body), wait).map_err(|e| format!("{url}: {e}"))
}

pub fn format_host_port(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// One request, with one deadline for all of it. It reads as far as the answer says it goes and then hangs up, so nobody
/// can hold us by sending slowly or by staying on the line. Only looking up a name takes as long as the system lets it.
pub fn http_request(
    method: &str,
    url: &str,
    bearer: Option<&str>,
    body: Option<&str>,
    wait: Duration,
) -> io::Result<ClientResponse> {
    let deadline = Instant::now() + wait;
    let (host, port, path) =
        parse_http_url(url).map_err(|why| io::Error::new(io::ErrorKind::InvalidInput, why))?;
    let target = format_host_port(&host, port);
    // No "Connection: close". A hub takes that for a proxy.
    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {target}\r\nAccept: application/json\r\n");
    if let Some(token) = bearer.filter(|t| !t.is_empty()) {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some(body) = body {
        let length = body.len();
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {length}\r\n"
        ));
    }
    request.push_str("\r\n");
    request.push_str(body.unwrap_or(""));

    let stream = connect(&target, deadline)?;
    let mut stream = DeadlineStream {
        stream: &stream,
        deadline,
    };
    stream.write_all(request.as_bytes())?;
    read_answer(BufReader::new(stream))
}

/// Tries every address of the name. Each one gets its share of the time that is left.
fn connect(target: &str, deadline: Instant) -> io::Result<TcpStream> {
    let addrs: Vec<SocketAddr> = target.to_socket_addrs()?.collect();
    let mut why = io::Error::new(io::ErrorKind::NotFound, "no address resolved");
    for (tried, addr) in addrs.iter().enumerate() {
        let share = time_left(deadline)? / (addrs.len() - tried) as u32;
        match TcpStream::connect_timeout(addr, share) {
            Ok(stream) => return Ok(stream),
            Err(e) => why = e,
        }
    }
    Err(why)
}

fn not_an_answer() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "not a web answer")
}

fn read_answer(mut from: impl BufRead) -> io::Result<ClientResponse> {
    let status = answer_line(&mut from)?
        .strip_prefix("HTTP/1.")
        .and_then(|rest| rest.split_whitespace().nth(1))
        .and_then(|status| status.parse().ok())
        .ok_or_else(not_an_answer)?;
    let (mut length, mut chunked) = (None, false);
    loop {
        let line = answer_line(&mut from)?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':').unwrap_or((&line, ""));
        if name.eq_ignore_ascii_case("content-length") {
            length = Some(value.trim().parse().map_err(|_| not_an_answer())?);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.to_ascii_lowercase().contains("chunked");
        }
    }

    let mut body = Vec::new();
    if matches!(status, 100..=199 | 204 | 304) {
        // These never have one, whatever they say about its length.
    } else if chunked {
        loop {
            let line = answer_line(&mut from)?;
            let size = line.split(';').next().unwrap_or("").trim();
            let size = usize::from_str_radix(size, 16).map_err(|_| not_an_answer())?;
            if size == 0 {
                break;
            }
            read_part(&mut from, size, &mut body)?;
            if !answer_line(&mut from)?.is_empty() {
                return Err(not_an_answer());
            }
        }
    } else if let Some(size) = length {
        read_part(&mut from, size, &mut body)?;
    } else {
        // Without a length it ends when the other side hangs up.
        from.take(MAX_RESP_BODY as u64 + 1).read_to_end(&mut body)?;
        if body.len() > MAX_RESP_BODY {
            return Err(not_an_answer());
        }
    }
    Ok(ClientResponse {
        status,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn answer_line(from: &mut impl BufRead) -> io::Result<String> {
    let mut line = Vec::new();
    let mut limited = from.by_ref().take(MAX_HEADER_LINE as u64);
    limited.read_until(b'\n', &mut line)?;
    if !line.ends_with(b"\n") {
        return Err(not_an_answer());
    }
    Ok(String::from_utf8_lossy(&line).trim_end().to_string())
}

fn read_part(from: &mut impl BufRead, size: usize, body: &mut Vec<u8>) -> io::Result<()> {
    if size > MAX_RESP_BODY - body.len() {
        return Err(not_an_answer());
    }
    if from.by_ref().take(size as u64).read_to_end(body)? < size {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn constant_time_compare() {
        assert!(constant_time_eq(b"secret-123", b"secret-123"));
        assert!(!constant_time_eq(b"secret-123", b"secret-124"));
        assert!(!constant_time_eq(b"short", b"longer"));
        // A repeat, a prefix and nothing at all are not the secret.
        assert!(!constant_time_eq(b"abcabc", b"abc"));
        assert!(!constant_time_eq(b"ab", b"abc"));
        assert!(!constant_time_eq(b"", b"abc"));
        assert!(!constant_time_eq(b"abc", b""));
    }

    #[test]
    fn bounded_line_rejects_oversized_input() {
        let big = vec![b'a'; 20_000];
        let mut reader = BufReader::new(Cursor::new(big));
        let err = read_line_bounded(
            &mut reader,
            8192,
            414,
            Instant::now() + Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(err.0, 414);
    }

    #[test]
    fn mapped_ipv4_loopback_is_loopback_and_others_are_not() {
        for ip in ["127.0.0.1", "127.9.9.9", "::1", "::ffff:127.0.0.1"] {
            assert!(is_loopback_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "192.168.1.20",
            "100.64.0.10",
            "0.0.0.0",
            "::",
            "::ffff:192.168.1.20",
            "fe80::1",
        ] {
            assert!(!is_loopback_ip(ip.parse().unwrap()), "{ip}");
        }
    }

    /// Sends raw bytes to a throwaway server and returns the raw answer.
    fn raw_exchange(request: &[u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let st = Arc::clone(&stop);
        let server = thread::spawn(move || {
            serve_listener(
                listener,
                st,
                Arc::new(|req: &HttpRequest| {
                    assert!(req.path != "/panic", "a handler bug");
                    let mut r =
                        HttpResponse::ok_json(format!("{{\"loop\":{}}}", req.peer_loopback));
                    if req.path == "/same" {
                        r = HttpResponse::new(304, "", Vec::new()).with_header("ETag", "\"x\"");
                    } else if req.path == "/version" {
                        r = HttpResponse::ok_json(format!("<{}>", req.version));
                    }
                    r
                }),
            )
        });
        let mut c = TcpStream::connect(addr).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        c.write_all(request).unwrap();
        let mut out = String::new();
        let _ = c.read_to_string(&mut out);
        stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(addr);
        server.join().unwrap();
        out
    }

    #[test]
    fn head_has_the_length_but_no_body_and_304_has_neither() {
        let get = raw_exchange(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(get.starts_with("HTTP/1.1 200 OK\r\n"), "{get}");
        assert!(get.ends_with("\r\n\r\n{\"loop\":true}"), "{get}");
        assert!(get.contains("Content-Length: 13\r\n"), "{get}");
        assert!(get.contains("; frame-ancestors 'self'\r\n"), "{get}");
        let head = raw_exchange(b"HEAD / HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(
            head.contains("Content-Length: 13\r\n") && head.ends_with("\r\n\r\n"),
            "{head}"
        );
        let same = raw_exchange(b"GET /same HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(
            same.starts_with("HTTP/1.1 304 Not Modified\r\n") && same.contains("ETag: \"x\"\r\n"),
            "{same}"
        );
        assert!(
            !same.contains("Content-Length") && same.ends_with("\r\n\r\n"),
            "{same}"
        );
    }

    #[test]
    fn two_host_headers_are_refused_and_a_panic_is_a_500() {
        let two = raw_exchange(b"GET / HTTP/1.1\r\nHost: localhost\r\nhost: evil.example\r\n\r\n");
        assert!(two.starts_with("HTTP/1.1 400 "), "{two}");
        let boom = raw_exchange(b"GET /panic HTTP/1.1\r\nHost: localhost\r\n\r\n");
        assert!(boom.starts_with("HTTP/1.1 500 "), "{boom}");
    }

    #[test]
    fn knows_which_version_a_caller_speaks() {
        for version in ["HTTP/1.1", "HTTP/1.0", ""] {
            let answer = raw_exchange(format!("GET /version {version}\r\n\r\n").as_bytes());
            assert!(answer.ends_with(&format!("<{version}>")), "{answer}");
        }
    }

    #[test]
    fn reads_an_address_written_by_hand() {
        let parts = |url| parse_http_url(url).unwrap();
        let is = |host: &str, port, path: &str| (host.to_string(), port, path.to_string());
        assert_eq!(
            parts("http://10.0.0.2:8880/api/state"),
            is("10.0.0.2", 8880, "/api/state")
        );
        assert_eq!(parts("http://studio.local"), is("studio.local", 80, "/"));
        assert_eq!(parts("http://[::1]:9000/x"), is("::1", 9000, "/x"));
        assert_eq!(parts("http://[::1]"), is("::1", 80, "/"));
        for bad in ["https://a", "a:1", "http://", "http://a:b", "http://[::1"] {
            assert!(parse_http_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn an_answer_ends_where_it_says() {
        let read = |raw: &str| read_answer(Cursor::new(raw.to_string()));
        for (raw, body) in [
            ("content-length: 3\r\n\r\nabcdef", "abc"),
            ("Content-Length: 0\r\n\r\n", ""),
            (
                "Transfer-Encoding: Chunked\r\n\r\n4\r\nWiki\r\n5;x=1\r\npedia\r\n0\r\n\r\nmore",
                "Wikipedia",
            ),
            ("A: b\r\n\r\nall of it", "all of it"),
        ] {
            let answer = read(&format!("HTTP/1.1 201 Created\r\n{raw}")).unwrap();
            assert_eq!((answer.status, answer.body.as_str()), (201, body), "{raw}");
        }
        for (raw, kind) in [
            ("", io::ErrorKind::InvalidData),
            ("SSH-2.0-x\r\n\r\n", io::ErrorKind::InvalidData),
            ("HTTP/1.1 200 OK\r\nContent-Le", io::ErrorKind::InvalidData),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: many\r\n\r\n",
                io::ErrorKind::InvalidData,
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n",
                io::ErrorKind::InvalidData,
            ),
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc",
                io::ErrorKind::UnexpectedEof,
            ),
            (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffff\r\n",
                io::ErrorKind::InvalidData,
            ),
            (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nab",
                io::ErrorKind::UnexpectedEof,
            ),
        ] {
            assert_eq!(read(raw).err().map(|e| e.kind()), Some(kind), "{raw}");
        }
        let endless = "x".repeat(MAX_RESP_BODY + 1);
        assert!(read(&format!("HTTP/1.1 200 OK\r\n\r\n{endless}")).is_err());
    }

    /// Somebody who does this with the first caller, and then stays on the line until the caller hangs up.
    fn peer(act: impl FnOnce(&mut TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            act(&mut stream);
            let _ = stream.read_to_end(&mut Vec::new());
        });
        url
    }

    #[test]
    fn a_complete_answer_is_enough_even_when_the_line_stays_open() {
        for (raw, expected) in [
            (
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}",
                (200, "{}"),
            ),
            (
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
                (200, "{}"),
            ),
            ("HTTP/1.1 204 No Content\r\n\r\n", (204, "")),
            (
                "HTTP/1.1 304 Not Modified\r\nContent-Length: 9\r\n\r\n",
                (304, ""),
            ),
        ] {
            let url = peer(move |stream| stream.write_all(raw.as_bytes()).unwrap());
            let started = Instant::now();
            let answer = http_request("GET", &url, None, None, Duration::from_secs(20)).unwrap();
            assert_eq!((answer.status, answer.body.as_str()), expected, "{raw}");
            assert!(started.elapsed() < Duration::from_secs(10), "{raw}");
        }
    }

    #[test]
    fn one_deadline_counts_for_the_whole_request() {
        let drip = |start: &'static str| {
            move |stream: &mut TcpStream| {
                let _ = stream.write_all(start.as_bytes());
                while stream.write_all(b"x").is_ok() {
                    thread::sleep(Duration::from_millis(20));
                }
            }
        };
        // More than fits on the way to somebody who does not read.
        let large = "x".repeat(64 * 1024 * 1024);
        for (what, url, body) in [
            ("a head that never ends", peer(drip("HTTP/1.1 200")), None),
            (
                "a body that never ends",
                peer(drip("HTTP/1.1 200 OK\r\nContent-Length: 9999\r\n\r\n")),
                None,
            ),
            (
                "nobody reads",
                peer(|_| thread::sleep(Duration::from_secs(30))),
                Some(large.as_str()),
            ),
        ] {
            let started = Instant::now();
            let kind = http_request("POST", &url, None, body, Duration::from_millis(300))
                .err()
                .map(|e| e.kind());
            assert!(
                matches!(
                    kind,
                    Some(io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)
                ),
                "{what}: {kind:?}"
            );
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
        }
    }
}
