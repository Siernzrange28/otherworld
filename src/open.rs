//! Opens an agent's own link with the system's opener.
//!
//! The page only ever sends an id. The link comes from the hub's own list, is checked here, and reaches the opener as one
//! argument, never through a shell.

use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// The only kinds of link a tap may open.
pub const SCHEMES: &[&str] = &[
    "t3code",
    "vscode",
    "vscode-insiders",
    "cursor",
    "windsurf",
    "zed",
    "https",
    "http",
];
const MAX_URL_LEN: usize = 2048;
/// An opener that cannot do its job says so at once. One that is still running after this has started something.
const QUICK_FAILURE: Duration = Duration::from_millis(1200);

/// Is this a link we are willing to hand to the system?
pub fn check_url(url: &str) -> Result<(), String> {
    if url.is_empty() || url.len() > MAX_URL_LEN {
        return Err("the link is empty or too long".to_string());
    }
    // Visible ASCII only, without the characters a shell, a script or a command line could read as something else.
    // A real link writes all of these as %xx.
    let bad = |b: u8| !(0x21..=0x7e).contains(&b) || b"\"'`\\<>{}|^".contains(&b);
    if url.bytes().any(bad) {
        return Err("the link has characters that are not allowed".to_string());
    }
    let Some((scheme, rest)) = url.split_once("://") else {
        return Err("the link has no type, such as https://".to_string());
    };
    if !SCHEMES.iter().any(|s| s.eq_ignore_ascii_case(scheme)) {
        return Err("this type of link is not allowed".to_string());
    }
    // `https:///path` has no computer to go to.
    let web = scheme.to_ascii_lowercase().starts_with("http");
    if rest.is_empty() || (web && rest.starts_with(['/', '?', '#', ':'])) {
        return Err("the link leads nowhere".to_string());
    }
    Ok(())
}

/// The older feed form names a T3 Code thread instead of giving a link. A thread id may hold a colon or a percent sign,
/// so everything that is not a plain letter, digit or mark goes into the link as %xx and can never end its part of it.
pub fn t3_thread_url(env: &str, thread: &str) -> Option<String> {
    let part = |id: &str| {
        let usable = !id.is_empty()
            && id.len() <= 256
            && !id.starts_with(['.', '-'])
            && !id.contains(|c: char| c.is_control() || "/\\?#".contains(c));
        usable.then(|| {
            id.bytes().fold(String::new(), |mut out, b| {
                if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                    out.push(b as char);
                } else {
                    out.push_str(&format!("%{b:02X}"));
                }
                out
            })
        })
    };
    let url = format!("t3code://threads/{}/{}", part(env)?, part(thread)?);
    check_url(&url).is_ok().then_some(url)
}

/// Program and arguments for one system. The link is always the last argument, whole.
fn opener_for(os: &str, url: &str) -> Vec<String> {
    let words: &[&str] = match os {
        "macos" => &["/usr/bin/open"],
        "windows" => &["rundll32.exe", "url.dll,FileProtocolHandler"],
        _ => &["xdg-open"],
    };
    words
        .iter()
        .map(|w| w.to_string())
        .chain([url.to_string()])
        .collect()
}

/// Open a link on this computer.
pub fn open_url(url: &str) -> Result<(), String> {
    check_url(url)?;
    let words = opener_for(std::env::consts::OS, url);
    let mut child = Command::new(&words[0])
        .args(&words[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", words[0]))?;
    let until = Instant::now() + QUICK_FAILURE;
    while Instant::now() < until {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                return Err(format!("{} could not open the link ({status})", words[0]))
            }
            Ok(None) => thread::sleep(Duration::from_millis(25)),
            Err(e) => return Err(format!("{}: {e}", words[0])),
        }
    }
    // Some openers stay around as long as the program they started. Wait for them out of the way.
    let _ = thread::Builder::new().spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_listed_link_types_pass() {
        for ok in [
            "https://ci.example.com/run/1?a=b&c=%20d#top",
            "http://127.0.0.1:3000/x",
            "HTTPS://example.com",
            "t3code://threads/env-1/thread-2",
            "vscode://file/projects/app/src/main.rs:12",
            "vscode-insiders://file/x",
            "cursor://file/x",
            "windsurf://file/x",
            "zed://file/x",
        ] {
            assert_eq!(check_url(ok), Ok(()), "{ok}");
        }
        for bad in [
            "",
            "example.com",
            "javascript:alert(1)",
            "javascript://example.com/%0aalert(1)",
            "file:///etc/passwd",
            "ssh://host",
            "ms-settings://x",
            "https:/example.com",
            "https://",
            "https:///etc/passwd",
            "vscode://",
            "://x",
            "-https://example.com",
            "--help",
            " https://example.com",
            "https://example.com/a b",
            "https://example.com/\n",
            "https://example.com/\u{7f}",
            "https://example.com/\"",
            "https://example.com/'",
            "https://example.com/`id`",
            "https://example.com\\@evil.example",
            "https://example.com/<x>",
            "https://ex\u{e4}mple.com",
        ] {
            assert!(check_url(bad).is_err(), "{bad:?}");
        }
        assert!(check_url(&format!("https://example.com/{}", "a".repeat(3000))).is_err());
    }

    #[test]
    fn the_link_is_one_argument_on_every_system() {
        let url = "https://example.com/?a=1&b=$(id);c";
        assert_eq!(opener_for("macos", url), ["/usr/bin/open", url]);
        assert_eq!(opener_for("linux", url), ["xdg-open", url]);
        assert_eq!(
            opener_for("windows", url),
            ["rundll32.exe", "url.dll,FileProtocolHandler", url]
        );
    }

    #[test]
    fn a_refused_link_never_starts_anything() {
        assert!(open_url("file:///etc/passwd").is_err());
        assert!(open_url("-a Calculator").is_err());
    }

    #[test]
    fn t3_form_becomes_a_link_that_keeps_every_id_in_its_place() {
        for (env, thread, url) in [
            ("3f-a", "b_7", "t3code://threads/3f-a/b_7"),
            ("e", "mcp:6c-1", "t3code://threads/e/mcp%3A6c-1"),
            ("e", "task:a%3Ab", "t3code://threads/e/task%3Aa%253Ab"),
            ("e", "b c\"'`$", "t3code://threads/e/b%20c%22%27%60%24"),
            ("e", "é", "t3code://threads/e/%C3%A9"),
        ] {
            assert_eq!(t3_thread_url(env, thread).as_deref(), Some(url));
        }
        let (long, longest) = ("a".repeat(257), ":".repeat(256));
        for (env, thread) in [
            ("", "b"),
            ("a", ""),
            ("../x", "b"),
            ("a", ".."),
            ("a", "b/../c"),
            ("a", "b\\c"),
            ("a", "b?c"),
            ("a", "b#c"),
            ("a", "-b"),
            ("a", "b\nc"),
            ("a", long.as_str()),
        ] {
            assert_eq!(t3_thread_url(env, thread), None, "{env:?} {thread:?}");
        }
        assert!(t3_thread_url(&longest, &longest).is_some_and(|url| url.len() < MAX_URL_LEN));
    }
}
