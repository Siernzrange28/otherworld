//! A computer of its own for each test: a home folder nobody else uses, a free port, a made-up
//! browser, and a service that is not the real one.
#![allow(dead_code)] // each test program uses only a part of this

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::thread;
use std::time::Duration;

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_otherworld");

/// Stands in for Chrome: it writes down how it was called and stays open.
const BROWSER: &str = "#!/bin/sh\necho \"$*\" >>\"$0.log\"\nwhile :; do sleep 0.2; done\n";

pub struct Computer {
    root: PathBuf,
    pub home: PathBuf,
    /// What `HOME` says. Nothing may ever be written here.
    decoy: PathBuf,
    pub port: u16,
    pub label: String,
    vars: Vec<(String, String)>,
}

#[derive(Debug)]
pub struct Said {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Said {
    /// It ended well, and said each of these.
    pub fn ok(self, parts: &[&str]) -> Self {
        self.ends(0, parts)
    }

    pub fn ends(self, code: i32, parts: &[&str]) -> Self {
        assert_eq!(self.code, code, "{self:#?}");
        for part in parts {
            let there = self.out.contains(part) || self.err.contains(part);
            assert!(there, "{part} is not in {self:#?}");
        }
        self
    }
}

fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let start = 20_000 + (std::process::id() % 4_000) as u16 * 10;
    loop {
        let port = start + NEXT.fetch_add(7, Ordering::Relaxed);
        if TcpListener::bind(("0.0.0.0", port)).is_ok()
            && TcpListener::bind(("127.0.0.1", port)).is_ok()
        {
            return port;
        }
    }
}

impl Computer {
    pub fn new() -> Self {
        let port = free_port();
        let label = format!("otherworld-test-{}-{port}", std::process::id());
        let root = env::temp_dir().join(&label);
        let _ = fs::remove_dir_all(&root);
        let (home, decoy) = (root.join("home dir"), root.join("decoy"));
        for dir in [&home, &decoy] {
            fs::create_dir_all(dir).unwrap();
        }
        let root = fs::canonicalize(root).unwrap();
        let (home, decoy) = (root.join("home dir"), root.join("decoy"));
        let pc = Self {
            root,
            home,
            decoy,
            port,
            label,
            vars: Vec::new(),
        };
        write_program(&pc.browser(), BROWSER);
        pc
    }

    pub fn with(mut self, key: &str, value: &str) -> Self {
        self.vars.push((key.to_string(), value.to_string()));
        self
    }

    fn browser(&self) -> PathBuf {
        self.root.join("browser")
    }

    /// How the made-up browser was started, one line for each time.
    pub fn opened(&self) -> Vec<String> {
        let log = fs::read_to_string(self.root.join("browser.log")).unwrap_or_default();
        log.lines().map(String::from).collect()
    }

    /// A folder next to the home folder.
    pub fn beside(&self, name: &str) -> PathBuf {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub fn command(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        cmd.env_clear().stdin(Stdio::null());
        cmd.env("PATH", env::var_os("PATH").unwrap_or_default());
        cmd.env("HOME", &self.decoy)
            .env("OTHERWORLD_HOME", &self.home);
        cmd.env("OTHERWORLD_LABEL", &self.label)
            .env("OTHERWORLD_SERVICE", "desktop");
        cmd.env("OTHERWORLD_BROWSER", self.browser())
            .env("OTHERWORLD_DISPLAYS", "");
        // A hub on this computer only looks at itself, never at what the person really runs.
        cmd.env("OTHERWORLD_ADDRESS", "127.0.0.1")
            .env("CAPROCK_URL", "http://127.0.0.1:9");
        cmd.envs(self.vars.iter().map(|(k, v)| (k, v)));
        cmd
    }

    /// Run the program that was just built.
    pub fn run(&self, line: &str) -> Said {
        said(
            self.command(Path::new(PROGRAM))
                .args(line.split_whitespace()),
        )
    }

    pub fn setup(&self, line: &str) -> Said {
        self.run(&format!("setup --yes --json --port {} {line}", self.port))
    }

    pub fn status(&self) -> Said {
        self.run("status --json")
    }

    pub fn config(&self) -> PathBuf {
        self.home.join(".config/otherworld/config.json")
    }

    pub fn installed(&self) -> PathBuf {
        self.home.join(".local/bin/otherworld")
    }

    /// Every file in the home folder with what is in it. Logs and browser profiles do not count.
    pub fn files(&self) -> Vec<(String, Vec<u8>)> {
        let mut all = Vec::new();
        walk(&self.home, &mut all);
        let mut files: Vec<_> = all
            .into_iter()
            .map(|p| {
                (
                    p.strip_prefix(&self.home).unwrap().display().to_string(),
                    fs::read(p).unwrap(),
                )
            })
            .filter(|(name, _)| !name.ends_with(".log") && !name.contains("otherworld/browser"))
            .collect();
        files.sort();
        files
    }

    pub fn names(&self) -> Vec<String> {
        self.files().into_iter().map(|(name, _)| name).collect()
    }

    /// What runs from this computer's folders.
    pub fn processes(&self) -> Vec<String> {
        let out = Command::new("ps")
            .args(["-axww", "-o", "pid=,command="])
            .output()
            .unwrap();
        let root = self.root.to_string_lossy().into_owned();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.lines()
            .filter(|l| l.contains(&root))
            .map(|l| l.trim().to_string())
            .collect()
    }

    /// The real home folder of the person who runs the tests was left alone.
    pub fn left_the_real_home_alone(&self) {
        let mut all = Vec::new();
        walk(&self.decoy, &mut all);
        assert!(all.is_empty(), "{all:?}");
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        self.run("uninstall --remove-settings --json");
        for line in self.processes() {
            let pid = line
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_string();
            let _ = Command::new("kill").args(["-9", &pid]).status();
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A program that ends with the test.
pub struct Running(pub Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What a hub on this computer answers, when it answers.
pub fn get(port: u16, path: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let ask = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n");
    stream.write_all(ask.as_bytes()).ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    answer.starts_with("HTTP/1.1 200").then_some(answer)
}

pub fn said(cmd: &mut Command) -> Said {
    let out = cmd.output().unwrap();
    Said {
        code: out.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&out.stdout).into_owned(),
        err: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

pub fn write_program(path: &Path, text: &str) {
    fs::write(path, text).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

fn walk(dir: &Path, all: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap().flatten() {
        if entry.file_type().unwrap().is_dir() {
            walk(&entry.path(), all);
        } else {
            all.push(entry.path());
        }
    }
}

/// Look again and again, for ten seconds at most.
pub fn wait_for(what: &str, ready: impl Fn() -> bool) {
    for _ in 0..100 {
        if ready() {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    panic!("this did not happen: {what}");
}

/// The value of a text key in our own JSON.
pub fn text_of(json: &str, key: &str) -> String {
    let start = json
        .find(&format!("\"{key}\":\""))
        .unwrap_or_else(|| panic!("no {key}: {json}"));
    let rest = &json[start + key.len() + 4..];
    rest[..rest.find('"').unwrap()].to_string()
}
