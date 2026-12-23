//! Puts every file of `web/` into the program.
//!
//! The page is split into many files, so no file name appears in the Rust code. This walks the folder and writes a
//! table (path, content type, bytes, ETag) that `src/server.rs` includes. Files whose name starts with a dot are left out.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

/// Written into the generated file too, so a page served from a folder gets the same types.
const TYPES: &[(&str, &str)] = &[
    ("css", "text/css; charset=utf-8"),
    ("gif", "image/gif"),
    ("html", "text/html; charset=utf-8"),
    ("ico", "image/x-icon"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("js", "text/javascript; charset=utf-8"),
    ("json", "application/json; charset=utf-8"),
    ("mp3", "audio/mpeg"),
    ("ogg", "audio/ogg"),
    ("png", "image/png"),
    ("svg", "image/svg+xml; charset=utf-8"),
    ("txt", "text/plain; charset=utf-8"),
    ("wav", "audio/wav"),
    ("webmanifest", "application/manifest+json; charset=utf-8"),
    ("webp", "image/webp"),
    ("woff2", "font/woff2"),
];
const FALLBACK_TYPE: &str = "application/octet-stream";

fn main() {
    // A folder here means "look at everything inside it", so a new file starts a new build.
    println!("cargo:rerun-if-changed=web");
    println!("cargo:rerun-if-changed=build.rs");

    let root =
        PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR")).join("web");
    let mut files = Vec::new();
    walk(&root, "", &mut files);
    files.sort();
    assert!(
        files.iter().any(|(name, _)| name == "index.html"),
        "web/index.html is missing, so there is no page to build in"
    );

    let mut out = String::from("// Made by build.rs from the files in web/. Do not edit.\n\n");
    out.push_str("pub static ASSETS: &[Asset] = &[\n");
    for (name, path) in &files {
        let bytes = fs::read(path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        let _ = writeln!(
            out,
            "    Asset {{ path: {name:?}, content_type: {:?}, etag: {:?}, body: include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), {:?})) }},",
            content_type(name),
            etag(&bytes),
            format!("/web/{name}"),
        );
    }
    out.push_str("];\n\npub static CONTENT_TYPES: &[(&str, &str)] = &[\n");
    for (ext, kind) in TYPES {
        let _ = writeln!(out, "    ({ext:?}, {kind:?}),");
    }
    let _ = writeln!(
        out,
        "];\npub const FALLBACK_TYPE: &str = {FALLBACK_TYPE:?};"
    );

    let target = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("web_assets.rs");
    fs::write(&target, out).unwrap_or_else(|e| panic!("write {}: {e}", target.display()));
}

/// Collects `(path with forward slashes, real path)`. Links are skipped, so the build cannot run in circles.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let entries = fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("read {}: {e}", dir.display()));
        let raw = entry.file_name();
        let name = raw.to_str().unwrap_or_else(|| {
            panic!(
                "{}: file names in web/ must be plain text",
                entry.path().display()
            )
        });
        if name.starts_with('.') {
            continue;
        }
        let kind = entry
            .file_type()
            .unwrap_or_else(|e| panic!("read {}: {e}", entry.path().display()));
        let full = format!("{prefix}{name}");
        if kind.is_dir() {
            walk(&entry.path(), &format!("{full}/"), out);
        } else if kind.is_file() {
            out.push((full, entry.path()));
        } else {
            println!("cargo:warning=web/{full} is a link, so it is not built in");
        }
    }
}

fn content_type(name: &str) -> &'static str {
    let ext = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    TYPES
        .iter()
        .find(|(e, _)| *e == ext)
        .map(|(_, kind)| *kind)
        .unwrap_or(FALLBACK_TYPE)
}

/// FNV-1a over the content, plus its length. It only has to change when the file changes.
fn etag(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("\"{hash:016x}-{:x}\"", bytes.len())
}
