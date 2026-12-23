//! The files of the page. They are built into the program (see `build.rs`). People who change the page can have it served
//! from a folder instead.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::http::HttpResponse;

pub struct Asset {
    /// The address without its first slash.
    pub path: &'static str,
    pub content_type: &'static str,
    pub etag: &'static str,
    pub body: &'static [u8],
}

// ASSETS, CONTENT_TYPES and FALLBACK_TYPE.
include!(concat!(env!("OUT_DIR"), "/web_assets.rs"));

const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// One file of the page. `address` is the path of the request, `known` its `If-None-Match` header.
pub fn page_file(folder: Option<&Path>, address: &str, known: Option<&str>) -> HttpResponse {
    let Some(name) = file_name(address) else {
        return HttpResponse::err(404, "not found");
    };
    if let Some(folder) = folder {
        return from_folder(folder, &name);
    }
    let Some(asset) = ASSETS.iter().find(|a| a.path == name) else {
        return HttpResponse::err(404, "not found");
    };
    let answer = if known.is_some_and(|k| is_same(k, asset.etag)) {
        HttpResponse::new(304, asset.content_type, &b""[..])
    } else {
        HttpResponse::new(200, asset.content_type, asset.body)
    };
    // "no-cache" means: keep it, but ask me first. A new version of the program shows its new page at once.
    answer
        .with_cache("no-cache")
        .with_header("ETag", asset.etag)
}

/// Turns the path of a request into the name of a file. None for anything that is not plainly a file of the page.
fn file_name(address: &str) -> Option<String> {
    let name = decode(address.strip_prefix('/')?)?;
    if name.is_empty() {
        return Some("index.html".to_string());
    }
    // This also refuses "..", hidden files, and the ways in which Windows writes another drive or folder.
    let bad = |part: &str| part.is_empty() || part.starts_with('.') || part.contains(['\\', ':']);
    if name.split('/').any(bad) || name.chars().any(char::is_control) {
        return None;
    }
    Some(name)
}

/// Decodes `%20` and the like, once.
fn decode(raw: &str) -> Option<String> {
    let mut out = Vec::with_capacity(raw.len());
    let mut bytes = raw.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let mut digit = || char::from(bytes.next()?).to_digit(16);
        out.push((digit()? * 16 + digit()?) as u8);
    }
    String::from_utf8(out).ok()
}

/// Does the browser already have this version?
fn is_same(known: &str, etag: &str) -> bool {
    known
        .split(',')
        .map(str::trim)
        .any(|k| k == "*" || k.strip_prefix("W/").unwrap_or(k) == etag)
}

/// The real place of a file, if it really lies inside the folder. A link that leads out of it does not count.
pub fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let folder = fs::canonicalize(folder).ok()?;
    let path = fs::canonicalize(folder.join(name)).ok()?;
    (path.starts_with(&folder) && path.is_file()).then_some(path)
}

/// Read anew every time, so a change shows up with the next reload.
pub fn from_folder(folder: &Path, name: &str) -> HttpResponse {
    let read = || {
        let file = File::open(inside(folder, name)?).ok()?;
        let mut body = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut body).ok()?;
        Some(body)
    };
    match read() {
        Some(body) if body.len() as u64 > MAX_FILE_BYTES => {
            HttpResponse::err(500, "this file is too large to serve")
        }
        Some(body) => HttpResponse::new(200, content_type(name), body),
        None => HttpResponse::err(404, "not found"),
    }
}

fn content_type(name: &str) -> &'static str {
    let ending = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    CONTENT_TYPES
        .iter()
        .find(|(e, _)| *e == ending)
        .map(|(_, kind)| *kind)
        .unwrap_or(FALLBACK_TYPE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prove::TempFolder;

    #[test]
    fn every_built_in_file_is_served_with_its_type() {
        assert!(ASSETS.iter().any(|a| a.path == "index.html"));
        for a in ASSETS {
            let r = page_file(None, &format!("/{}", a.path), None);
            assert_eq!((r.status, r.body.as_ref()), (200, a.body), "{}", a.path);
            assert_ne!(
                r.content_type, FALLBACK_TYPE,
                "{} has a type nobody knows",
                a.path
            );
            assert_eq!(r.content_type, content_type(a.path));
        }
        let start = page_file(None, "/", None);
        assert_eq!(start.content_type, "text/html; charset=utf-8");
        assert_eq!(start.body, page_file(None, "/index.html", None).body);
    }

    #[test]
    fn a_known_version_is_not_sent_again() {
        let etag = ASSETS[0].etag;
        let address = format!("/{}", ASSETS[0].path);
        for known in [
            etag.to_string(),
            format!("W/{etag}"),
            format!("\"old\", {etag}"),
            "*".to_string(),
        ] {
            let r = page_file(None, &address, Some(&known));
            assert_eq!((r.status, r.body.len()), (304, 0), "{known}");
            assert!(r.headers.iter().any(|(k, v)| *k == "ETag" && v == etag));
        }
        for known in ["", "\"old\"", etag.trim_matches('"')] {
            assert_eq!(
                page_file(None, &address, Some(known)).status,
                200,
                "{known:?}"
            );
        }
    }

    #[test]
    fn odd_addresses_name_no_file() {
        assert_eq!(file_name("/").as_deref(), Some("index.html"));
        assert_eq!(file_name("/js/app.js").as_deref(), Some("js/app.js"));
        assert_eq!(file_name("/a%20b.txt").as_deref(), Some("a b.txt"));
        // Decoded once, so this is a file with a percent sign in its name.
        assert_eq!(file_name("/%252e%252e/x").as_deref(), Some("%2e%2e/x"));
        for bad in [
            "",
            "index.html",
            "//index.html",
            "/js//app.js",
            "/js/",
            "/../secret",
            "/js/../../secret",
            "/%2e%2e/secret",
            "/..%2fsecret",
            "/js/%2E%2E/%2e%2e/secret",
            "/..\\secret",
            "/..%5csecret",
            "/c:/secret",
            "/c%3a%5csecret",
            "/.git/config",
            "/a%00.js",
            "/a%0a.js",
            "/%",
            "/%2",
            "/%zz",
            "/%+1",
            "/%ff",
        ] {
            assert_eq!(file_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn a_folder_serves_its_own_files_only() {
        let temp = TempFolder::new("web-dir");
        let web = temp.path().join("web");
        fs::create_dir_all(web.join("js")).unwrap();
        fs::write(web.join("index.html"), "<p>mine").unwrap();
        fs::write(web.join("js/app.js"), "1").unwrap();
        fs::write(temp.path().join("secret.txt"), "secret").unwrap();

        let get = |address: &str| page_file(Some(&web), address, Some("*"));
        let r = get("/");
        assert_eq!(
            (r.status, r.body.as_ref(), r.cache_control),
            (200, &b"<p>mine"[..], "no-store")
        );
        assert_eq!(
            get("/js/app.js").content_type,
            "text/javascript; charset=utf-8"
        );
        fs::write(web.join("index.html"), "<p>changed").unwrap();
        assert_eq!(get("/").body.as_ref(), b"<p>changed");
        // The folder stands on its own. A file that is only in the built-in copy is not there.
        for address in [
            "/js",
            "/none.js",
            "/style.css",
            "/../secret.txt",
            "/%2e%2e/secret.txt",
            "/js/..%2f..%2fsecret.txt",
        ] {
            assert_eq!(get(address).status, 404, "{address}");
        }
        assert_eq!(
            page_file(Some(&temp.path().join("nowhere")), "/", None).status,
            404
        );

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            symlink(temp.path().join("secret.txt"), web.join("out.txt")).unwrap();
            symlink(temp.path(), web.join("up")).unwrap();
            symlink("index.html", web.join("same.html")).unwrap();
            assert_eq!(get("/out.txt").status, 404);
            assert_eq!(get("/up/secret.txt").status, 404);
            assert_eq!(get("/same.html").status, 200);
        }
    }
}
