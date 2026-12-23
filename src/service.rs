//! Running in the background: right now, and again at each login.
//!
//! macOS: a LaunchAgent. Linux: a systemd user service, or without systemd a program the desktop
//! starts. Windows: an entry in the person's own Run key, for `otherworldw`, which has no
//! console window. All of them start `otherworld run`.

use std::env;
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::cli::Args;
use crate::config::{write_whole, Config, Os, Places, Role};
use crate::display::{self, program_word, Spare};
use crate::hooks::{self, HookChange};
use crate::json::JsonVal;
use crate::link;
use crate::metrics::short_hostname;
use crate::model::FleetState;
use crate::server::VERSION;

/// In a LaunchAgent for a Mac where nobody is logged in on the screen, only over SSH.
const NO_SCREEN: &str = "<key>LimitLoadToSessionType</key>\n  <string>Background</string>";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const LOG_LIMIT: u64 = 1024 * 1024;
const BY_HAND: &str = "it runs in a terminal, where somebody started it by hand. \
                       Stop it there first, with Ctrl and C.";
/// A program started at login does not see what the person's shell sets, so these go along.
const CARRIED: [&str; 10] = [
    "OTHERWORLD_HOME",
    "OTHERWORLD_CONFIG",
    "OTHERWORLD_PREFIX",
    "OTHERWORLD_LABEL",
    "OTHERWORLD_SERVICE",
    "OTHERWORLD_BROWSER",
    "OTHERWORLD_DISPLAYS",
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "CAPROCK_URL",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Launchd,
    Systemd,
    /// Started by the desktop at login, and by us now.
    Desktop,
    /// The same on Windows.
    RunKey,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Kind::Launchd => "launchd",
            Kind::Systemd => "systemd",
            Kind::Desktop => "desktop",
            Kind::RunKey => "run-key",
        }
    }
}

pub struct Service {
    kind: Kind,
    /// Its name for the system. `OTHERWORLD_LABEL` gives a test its own.
    label: String,
    places: Places,
    /// What it runs.
    pub program: PathBuf,
}

/// What is in a file, and who may read it. `None` when there is no file.
type Content = Option<(Vec<u8>, u32)>;

/// What was there before a change, so that a failure can put it back.
pub struct Before {
    files: Vec<(PathBuf, Content)>,
    at_login: bool,
    running: bool,
}

/// `OTHERWORLD_NO_SERVICE=1`: write the files and start nothing.
pub fn hands_off() -> bool {
    env::var("OTHERWORLD_NO_SERVICE").is_ok_and(|v| v == "1")
}

impl Service {
    pub fn here(places: &Places) -> Self {
        let kind = match env::var("OTHERWORLD_SERVICE").as_deref() {
            Ok("launchd") => Kind::Launchd,
            Ok("systemd") => Kind::Systemd,
            Ok("desktop") => Kind::Desktop,
            _ => match Os::here() {
                Os::Mac => Kind::Launchd,
                Os::Windows => Kind::RunKey,
                // A small system or a container can have systemd files and no systemd.
                Os::Linux if run("systemctl", &["--user", "show-environment"]).0 => Kind::Systemd,
                Os::Linux => Kind::Desktop,
            },
        };
        let name = if kind == Kind::RunKey {
            "Otherworld"
        } else {
            "otherworld"
        };
        Self {
            kind,
            label: env::var("OTHERWORLD_LABEL").unwrap_or_else(|_| name.to_string()),
            places: places.clone(),
            program: installed_program(places).unwrap_or_else(|| places.bin.join(program_name())),
        }
    }

    /// The file that makes it start at login.
    fn login_file(&self) -> PathBuf {
        let root = &self.places.config_root;
        match self.kind {
            Kind::Launchd => {
                let agents = self.places.home.join("Library").join("LaunchAgents");
                agents.join(format!("{}.plist", self.label))
            }
            Kind::Systemd => root
                .join("systemd")
                .join("user")
                .join(format!("{}.service", self.label)),
            Kind::Desktop | Kind::RunKey => self.desktop_file(),
        }
    }

    fn desktop_file(&self) -> PathBuf {
        self.places
            .config_root
            .join("autostart")
            .join(format!("{}.desktop", self.label))
    }

    /// A LaunchAgent outside the login folder runs until the person logs out, and not again.
    fn plist_for_now(&self) -> PathBuf {
        self.places.state.join(format!("{}.plist", self.label))
    }

    /// The one of the two that is there.
    fn plist_file(&self) -> PathBuf {
        let file = self.login_file();
        if file.exists() {
            file
        } else {
            self.plist_for_now()
        }
    }

    pub fn log_file(&self) -> PathBuf {
        match self.kind {
            Kind::Launchd => self
                .places
                .home
                .join("Library")
                .join("Logs")
                .join("otherworld.log"),
            _ => self.places.state.join("otherworld.log"),
        }
    }

    /// Write what the system needs to start it. With `login` it also starts at each login.
    pub fn write(&self, login: bool) -> Result<(), String> {
        let file = self.login_file();
        let env = carried();
        match self.kind {
            Kind::Launchd => {
                let (yes, no) = if login {
                    (file, self.plist_for_now())
                } else {
                    (self.plist_for_now(), file)
                };
                let log = self.log_file();
                make_dir_for(&log)?;
                let on_screen = hands_off() || launchd_knows(&format!("gui/{}", user_id()));
                write_file(
                    &yes,
                    &plist(&self.label, &self.program, &log, &env, on_screen),
                )?;
                remove_file(&no)?;
            }
            Kind::Systemd => {
                write_file(&file, &unit(&self.program, &env))?;
                // From a time when systemd was not there. Both would start it.
                remove_file(&self.desktop_file())?;
                self.tell_systemd(login)?;
            }
            Kind::Desktop if login => write_file(&file, &desktop_entry(&self.program, &env))?,
            Kind::Desktop => remove_file(&file)?,
            Kind::RunKey => {
                if login {
                    let line = format!("\"{}\" run", self.program_without_window().display());
                    let add = [
                        "add",
                        RUN_KEY,
                        "/v",
                        &self.label,
                        "/t",
                        "REG_SZ",
                        "/d",
                        &line,
                        "/f",
                    ];
                    must("reg", &add)?;
                } else if self.at_login() {
                    must("reg", &["delete", RUN_KEY, "/v", &self.label, "/f"])?;
                }
            }
        }
        Ok(())
    }

    /// systemd reads its files only when it is told to.
    fn tell_systemd(&self, login: bool) -> Result<(), String> {
        if hands_off() {
            return Ok(());
        }
        systemctl(&["daemon-reload"])?;
        systemctl(&[if login { "enable" } else { "disable" }, &self.unit_name()])
    }

    /// Something of it is on this computer.
    pub fn is_there(&self) -> bool {
        self.login_file().exists() || self.plist_for_now().exists() || self.at_login()
    }

    pub fn at_login(&self) -> bool {
        match self.kind {
            Kind::Launchd | Kind::Desktop => self.login_file().exists(),
            Kind::Systemd if hands_off() => self.login_file().exists(),
            Kind::Systemd => run("systemctl", &["--user", "is-enabled", &self.unit_name()]).0,
            Kind::RunKey => run("reg", &["query", RUN_KEY, "/v", &self.label]).0,
        }
    }

    pub fn running(&self) -> bool {
        match self.kind {
            Kind::Launchd => {
                let (known, text) = run("launchctl", &["print", &self.target()]);
                known && text.lines().any(|l| l.trim() == "state = running")
            }
            Kind::Systemd => run("systemctl", &["--user", "is-active", &self.unit_name()]).0,
            Kind::Desktop | Kind::RunKey => !self.own_processes().is_empty(),
        }
    }

    pub fn start(&self) -> Result<(), String> {
        match self.kind {
            Kind::Launchd => {
                self.stop()?;
                let (domain, path) = (
                    self.domain(),
                    self.plist_file().to_string_lossy().into_owned(),
                );
                let (mut ok, mut text) = run("launchctl", &["bootstrap", &domain, &path]);
                if !ok && text.contains("disabled") {
                    // The person switched it off once, in System Settings or with launchctl.
                    run("launchctl", &["enable", &self.target()]);
                    (ok, text) = run("launchctl", &["bootstrap", &domain, &path]);
                }
                if !ok && !launchd_knows(&domain) {
                    text =
                        "nobody is logged in on its screen. Log in there, or run setup here".into();
                }
                if !ok {
                    return Err(format!("macOS did not start it: {}", text.trim()));
                }
            }
            Kind::Systemd => systemctl(&["restart", &self.unit_name()])?,
            Kind::Desktop | Kind::RunKey => {
                self.stop()?;
                let mut cmd = Command::new(self.program_without_window());
                cmd.arg("run")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                make_dir_for(&self.log_file())?;
                let log = OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(self.log_file());
                if let Ok(log) = log {
                    cmd.stderr(log);
                }
                detach(&mut cmd);
                cmd.spawn()
                    .map_err(|e| format!("I cannot start {}: {e}", self.program.display()))?;
            }
        }
        Ok(())
    }

    /// Stop it and wait until it is gone. That it was not running is fine.
    pub fn stop(&self) -> Result<(), String> {
        match self.kind {
            Kind::Launchd => {
                let target = self.target();
                if !launchd_knows(&target) {
                    return Ok(());
                }
                let (_, text) = run("launchctl", &["bootout", &target]);
                for _ in 0..80 {
                    if !launchd_knows(&target) {
                        return Ok(());
                    }
                    thread::sleep(Duration::from_millis(125));
                }
                return Err(format!("macOS did not stop it: {}", text.trim()));
            }
            Kind::Systemd if self.login_file().exists() => {
                systemctl(&["stop", &self.unit_name()])?;
            }
            Kind::Systemd | Kind::Desktop | Kind::RunKey => {}
        }
        // Also with systemd: the desktop may have started it before systemd was there.
        for pid in self.own_processes() {
            end_process(pid);
        }
        if self.own_processes().is_empty() {
            Ok(())
        } else {
            Err("it does not stop".to_string())
        }
    }

    /// Take away everything `write` made.
    pub fn remove(&self) -> Result<(), String> {
        if self.kind == Kind::Systemd && self.login_file().exists() && !hands_off() {
            systemctl(&["disable", &self.unit_name()])?;
        }
        if self.kind == Kind::RunKey && self.at_login() {
            must("reg", &["delete", RUN_KEY, "/v", &self.label, "/f"])?;
        }
        remove_file(&self.login_file())?;
        remove_file(&self.plist_for_now())?;
        remove_file(&self.desktop_file())?;
        if self.kind == Kind::Systemd && !hands_off() {
            systemctl(&["daemon-reload"])?;
        }
        Ok(())
    }

    /// Look at everything a change can touch: our files, and `more`.
    pub fn remember(&self, more: &[PathBuf]) -> Before {
        let ours = [self.login_file(), self.plist_for_now(), self.desktop_file()];
        let files = ours
            .iter()
            .chain(more)
            .map(|p| (p.clone(), read_with_mode(p)))
            .collect();
        Before {
            files,
            at_login: self.at_login(),
            running: !hands_off() && self.running(),
        }
    }

    /// After a failure: everything as it was, and running again if it was running.
    pub fn put_back(&self, before: &Before) -> Result<(), String> {
        if !hands_off() {
            self.stop()?;
        }
        if self.kind == Kind::Systemd && !before.at_login {
            self.remove()?;
        }
        for (path, old) in &before.files {
            if read_with_mode(path) == *old {
                continue;
            }
            match old {
                Some((bytes, mode)) => {
                    make_dir_for(path)?;
                    write_whole(path, bytes, *mode)?;
                }
                None => remove_file(path)?,
            }
        }
        match self.kind {
            Kind::Systemd if self.login_file().exists() => self.tell_systemd(before.at_login)?,
            Kind::RunKey => self.write(before.at_login)?,
            _ => {}
        }
        if before.running {
            self.start()?;
            if let Ok(Some(cfg)) = Config::load(&self.places) {
                self.wait_until_up(&cfg)?;
            }
        }
        Ok(())
    }

    /// Wait until it works: a hub has to answer, a helper has to keep running.
    pub fn wait_until_up(&self, cfg: &Config) -> Result<(), String> {
        let (mut up, mut down) = (0, 0);
        // The first look at a big history takes a while, so a slow start is not a failure as long
        // as the program is there.
        for _ in 0..240 {
            thread::sleep(Duration::from_millis(250));
            if self.running() {
                (up, down) = (up + 1, 0);
            } else {
                down += 1;
            }
            match cfg.role {
                Role::Main if answers(cfg).is_some() => return Ok(()),
                Role::Helper if up >= 8 => return Ok(()),
                _ if down >= 12 => break,
                _ => {}
            }
        }
        Err(format!("it does not come up.{}", self.last_words()))
    }

    /// The end of its log, to say why something failed.
    fn last_words(&self) -> String {
        let text = if self.kind == Kind::Systemd {
            let unit = self.unit_name();
            run(
                "journalctl",
                &["--user", "-u", &unit, "-n", "5", "-o", "cat", "--no-pager"],
            )
            .1
        } else {
            fs::read_to_string(self.log_file()).unwrap_or_default()
        };
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            return String::new();
        }
        let last = lines[lines.len().saturating_sub(3)..].join("\n  ");
        format!(" The end of its log:\n  {last}")
    }

    /// Linux ends the services of a person who logs out, unless it is told not to. That matters on
    /// a computer without a screen, where people come and go over SSH.
    pub fn stops_at_logout(&self) -> bool {
        if self.kind != Kind::Systemd {
            return false;
        }
        run("loginctl", &["show-user", &user_id(), "--property=Linger"])
            .1
            .trim()
            == "Linger=no"
    }

    fn unit_name(&self) -> String {
        format!("{}.service", self.label)
    }

    /// The launchd domain it lives in: the session on the screen, or for a Mac where nobody is
    /// logged in there the account itself.
    fn domain(&self) -> String {
        let text = fs::read_to_string(self.plist_file()).unwrap_or_default();
        format!(
            "{}/{}",
            if text.contains(NO_SCREEN) {
                "user"
            } else {
                "gui"
            },
            user_id()
        )
    }

    fn target(&self) -> String {
        format!("{}/{}", self.domain(), self.label)
    }

    fn program_without_window(&self) -> PathBuf {
        if self.kind == Kind::RunKey {
            self.program.with_file_name("otherworldw.exe")
        } else {
            self.program.clone()
        }
    }

    /// Where no system service looks after it, its processes are found by what they run.
    fn own_processes(&self) -> Vec<u32> {
        let program = self.program_without_window().to_string_lossy().into_owned();
        let ours = |line: &str| {
            let rest = line.trim().trim_start_matches('"').strip_prefix(&program);
            rest.is_some_and(|r| r.trim_start_matches('"').trim() == "run")
        };
        processes()
            .into_iter()
            .filter(|(_, line)| ours(line))
            .map(|(pid, _)| pid)
            .collect()
    }
}

/// What the hub with these settings shows, when it runs and it is really ours.
pub fn answers(cfg: &Config) -> Option<JsonVal> {
    let wait = Duration::from_secs(3);
    let state = link::state_of(&cfg.own_url(), cfg.token.as_deref(), wait).ok()?;
    let hub = state
        .get("hub")
        .and_then(|h| h.get("id"))
        .and_then(JsonVal::as_str);
    let id = shown_id(cfg);
    let ours = hub == Some(id.as_str()) || link::computers(&state).iter().any(|c| c.id == id);
    ours.then_some(state)
}

/// The hub of this computer runs, but not as our service.
fn runs_by_hand(service: &Service, places: &Places) -> bool {
    let cfg = Config::load(places).ok().flatten().unwrap_or_default();
    cfg.role == Role::Main && !service.running() && answers(&cfg).is_some()
}

/// The id this computer has in what a hub shows. Settings written by hand may have none, and then
/// it comes from the name, as in the hub itself.
pub fn shown_id(cfg: &Config) -> String {
    let given = [&cfg.id, &cfg.name]
        .into_iter()
        .find(|text| !text.trim().is_empty());
    FleetState::normalize_id(&given.cloned().unwrap_or_else(short_hostname))
}

fn carried() -> Vec<(String, String)> {
    CARRIED
        .iter()
        .filter_map(|key| Some((key.to_string(), env::var(key).ok()?)))
        .filter(|(_, value)| !value.is_empty())
        .collect()
}

fn xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn plist(
    label: &str,
    program: &Path,
    log: &Path,
    env: &[(String, String)],
    on_screen: bool,
) -> String {
    let vars: String = env
        .iter()
        .map(|(k, v)| {
            format!(
                "    <key>{}</key>\n    <string>{}</string>\n",
                xml(k),
                xml(v)
            )
        })
        .collect();
    let vars = if vars.is_empty() {
        String::new()
    } else {
        format!("  <key>EnvironmentVariables</key>\n  <dict>\n{vars}  </dict>\n")
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{}</string>
    <string>run</string>
  </array>
{vars}{session}  <key>RunAtLoad</key>
  <true/>
  <key>KeepAlive</key>
  <dict>
    <key>SuccessfulExit</key>
    <false/>
  </dict>
  <key>StandardOutPath</key>
  <string>{log}</string>
  <key>StandardErrorPath</key>
  <string>{log}</string>
</dict>
</plist>
"#,
        xml(label),
        xml(&program.to_string_lossy()),
        session = if on_screen {
            String::new()
        } else {
            format!("  {NO_SCREEN}\n")
        },
        log = xml(&log.to_string_lossy()),
    )
}

/// A word in a systemd file.
fn unit_word(word: &str) -> String {
    let safe = word
        .replace('\\', r"\\")
        .replace('"', "\\\"")
        .replace('%', "%%");
    format!("\"{}\"", safe.replace('\n', r"\n"))
}

fn unit(program: &Path, env: &[(String, String)]) -> String {
    let vars: String = env
        .iter()
        .map(|(k, v)| format!("Environment={}\n", unit_word(&format!("{k}={v}"))))
        .collect();
    format!(
        "[Unit]\n\
         Description=Otherworld, your AI coding agents on a spare screen\n\n\
         [Service]\n\
         ExecStart={} run\n\
         {vars}Restart=on-failure\n\
         RestartSec=5\n\
         # Stopping it leaves the browser window alone. The page connects again by itself.\n\
         KillMode=process\n\n\
         [Install]\n\
         WantedBy=default.target\n",
        unit_word(&program.to_string_lossy()),
    )
}

/// A word in the `Exec` line of a desktop file: quoted once for the line, once for the file.
fn desktop_word(word: &str) -> String {
    let mut quoted = String::new();
    for c in word.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    let safe = quoted.replace('\\', r"\\").replace('%', "%%");
    format!("\"{}\"", safe.replace('\n', r"\n"))
}

fn desktop_entry(program: &Path, env: &[(String, String)]) -> String {
    let mut exec = String::new();
    if !env.is_empty() {
        exec.push_str("env ");
        for (k, v) in env {
            exec.push_str(&desktop_word(&format!("{k}={v}")));
            exec.push(' ');
        }
    }
    exec.push_str(&desktop_word(&program.to_string_lossy()));
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Otherworld\n\
         Comment=Your AI coding agents on a spare screen\n\
         Exec={exec} run\n\
         Terminal=false\n\
         X-GNOME-Autostart-enabled=true\n"
    )
}

fn make_dir_for(file: &Path) -> Result<(), String> {
    let dir = file.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(|e| format!("I cannot make the folder {}: {e}", dir.display()))
}

fn write_file(path: &Path, text: &str) -> Result<(), String> {
    make_dir_for(path)?;
    write_whole(path, text.as_bytes(), 0o644)
}

fn remove_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("I cannot remove {}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

fn read_with_mode(path: &Path) -> Content {
    let bytes = fs::read(path).ok()?;
    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).ok()?.permissions().mode() & 0o777
    };
    #[cfg(not(unix))]
    let mode = 0;
    Some((bytes, mode))
}

/// Run a small system command. Gives whether it worked, and everything it said.
fn run(program: &str, args: &[&str]) -> (bool, String) {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) => {
            let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
            text.push_str(&String::from_utf8_lossy(&out.stderr));
            (out.status.success(), text)
        }
        Err(e) => (false, format!("{program}: {e}")),
    }
}

fn must(program: &str, args: &[&str]) -> Result<(), String> {
    match run(program, args) {
        (true, _) => Ok(()),
        (false, text) => Err(format!(
            "{program} {} failed: {}",
            args.join(" "),
            text.trim()
        )),
    }
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let mut all = vec!["--user"];
    all.extend(args);
    must("systemctl", &all)
}

fn launchd_knows(what: &str) -> bool {
    run("launchctl", &["print", what]).0
}

pub fn user_id() -> String {
    run("id", &["-u"]).1.trim().to_string()
}

/// Let a program go on after us, whatever happens to this terminal or this service.
pub fn detach(cmd: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(cmd, 0);
    #[cfg(windows)]
    {
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        std::os::windows::process::CommandExt::creation_flags(
            cmd,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
        );
        keep_our_output();
    }
}

/// On Windows a new program gets every handle of ours that may be passed on, also when its own output goes nowhere. When a
/// script reads what we say, that is its pipe: it would wait for the end of a program that never ends.
#[cfg(windows)]
fn keep_our_output() {
    use std::io;
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    extern "system" {
        fn SetHandleInformation(handle: RawHandle, which: u32, to: u32) -> i32;
    }
    const HANDLE_FLAG_INHERIT: u32 = 1;
    let ours = [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ];
    for handle in ours {
        // It fails when there is no such handle, and then there is nothing to keep.
        unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
    }
}

/// The processes of this person, with their whole command line.
pub fn processes() -> Vec<(u32, String)> {
    if Os::here() == Os::Linux {
        return linux_processes();
    }
    let (_, text) = if cfg!(windows) {
        let script = "Get-CimInstance Win32_Process | ForEach-Object { \
                      \"$($_.ProcessId) $($_.CommandLine)\" }";
        run(
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", script],
        )
    } else {
        run("/bin/ps", &["-xww", "-o", "pid=,command="])
    };
    text.lines()
        .filter_map(|line| line.trim().split_once(' '))
        .filter_map(|(pid, line)| Some((pid.parse().ok()?, line.trim().to_string())))
        .collect()
}

#[cfg(unix)]
fn owner(path: &Path) -> Option<u32> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path).ok().map(|m| m.uid())
}

#[cfg(not(unix))]
fn owner(_path: &Path) -> Option<u32> {
    None
}

fn linux_processes() -> Vec<(u32, String)> {
    let me = owner(Path::new("/proc/self"));
    let Ok(list) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    list.flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            if owner(&entry.path()) != me {
                return None;
            }
            let words = fs::read(entry.path().join("cmdline")).ok()?;
            let line = String::from_utf8_lossy(&words)
                .trim_end_matches('\0')
                .replace('\0', " ");
            Some((pid, line))
        })
        .collect()
}

/// End a process politely, and after three seconds not.
pub fn end_process(pid: u32) {
    let pid = pid.to_string();
    if cfg!(windows) {
        run("taskkill", &["/PID", &pid, "/F"]);
        return;
    }
    run("kill", &[&pid]);
    for _ in 0..30 {
        if !run("kill", &["-0", &pid]).0 {
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    run("kill", &["-9", &pid]);
}

fn program_name() -> &'static str {
    if cfg!(windows) {
        "otherworld.exe"
    } else {
        "otherworld"
    }
}

fn path_folders() -> Vec<PathBuf> {
    env::var_os("PATH")
        .map(|p| env::split_paths(&p).collect())
        .unwrap_or_default()
}

/// Cargo leaves these next to what it builds.
fn is_build_folder(dir: &Path) -> bool {
    dir.join(".cargo-lock").exists() || dir.join("deps").is_dir()
}

/// This very program, where a person installs programs. `None` when it runs from a build folder,
/// a download folder or an unpacked archive: that can be gone tomorrow.
fn installed_program(places: &Places) -> Option<PathBuf> {
    let me = fs::canonicalize(env::current_exe().ok()?).ok()?;
    let mut folders = vec![places.bin.clone()];
    folders.extend(path_folders());
    // The place in the list, not the real file: Homebrew's link stays when the version changes.
    folders
        .into_iter()
        .filter(|dir| dir.is_absolute() && !is_build_folder(dir))
        .map(|dir| dir.join(program_name()))
        .find(|p| fs::canonicalize(p).is_ok_and(|real| real == me))
}

/// The files of the program in the install folder.
fn program_files(places: &Places) -> Vec<PathBuf> {
    let mut files = vec![places.bin.join(program_name())];
    if cfg!(windows) {
        files.push(places.bin.join("otherworldw.exe"));
    }
    files
}

/// The files setup would replace to install this program. Empty when it is installed already.
pub fn files_to_install(places: &Places) -> Vec<PathBuf> {
    match installed_program(places) {
        Some(_) => Vec::new(),
        None => program_files(places),
    }
}

/// Copy this program to the install folder when it runs from somewhere else.
pub fn install_program(places: &Places) -> Result<Option<PathBuf>, String> {
    let targets = files_to_install(places);
    let me = env::current_exe().map_err(|e| format!("I cannot find my own program file: {e}"))?;
    for target in &targets {
        let from = if target.ends_with("otherworldw.exe") {
            me.with_file_name("otherworldw.exe")
        } else {
            me.clone()
        };
        let bytes =
            fs::read(&from).map_err(|e| format!("I cannot read {}: {e}", from.display()))?;
        make_dir_for(target)?;
        write_whole(target, &bytes, 0o755)?;
    }
    Ok(targets.into_iter().next())
}

/// What a person has to type to run us: the short name when their terminal finds it.
pub fn command_name(places: &Places) -> String {
    if path_folders()
        .iter()
        .any(|dir| dir.join(program_name()).is_file())
    {
        return "otherworld".to_string();
    }
    let installed = places.bin.join(program_name());
    let program = if installed.is_file() {
        installed
    } else {
        env::current_exe().unwrap_or_else(|_| "otherworld".into())
    };
    program_word(&program)
}

/// launchd never shortens a log, and a helper says a line each time it sends. So we do.
pub fn keep_log_small(places: &Places) {
    let log = Service::here(places).log_file();
    thread::spawn(move || loop {
        if fs::metadata(&log).is_ok_and(|m| m.len() > LOG_LIMIT) {
            // It is written with "append", so the next line starts at the top again.
            let _ = OpenOptions::new()
                .write(true)
                .open(&log)
                .and_then(|f| f.set_len(0));
        }
        thread::sleep(Duration::from_secs(600));
    });
}

pub const START_HELP: &str = "otherworld start, stop, restart

  start      Run in the background now
  stop       Stop, and close the window with the world. It starts again at the next login
  restart    Stop and start. The window with the world stays open";

fn no_flags(args: &mut Args, command: &str) -> Result<(), String> {
    match args.flag()? {
        Some(flag) => Err(args.unknown(command, &flag)),
        None => Ok(()),
    }
}

/// The settings, for a command that needs this computer to be set up.
fn need_config(places: &Places) -> Result<Config, String> {
    Config::load(places)?.ok_or_else(|| {
        format!(
            "this computer is not set up yet. First run: {} setup",
            command_name(places)
        )
    })
}

fn where_it_is(cfg: &Config) -> String {
    match (cfg.role, &cfg.hub_url) {
        (Role::Helper, Some(hub)) => format!("It sends this computer's agents to {hub}"),
        _ => format!("{}/", cfg.own_url()),
    }
}

/// `otherworld start`
pub fn run_start(mut args: Args) -> Result<u8, String> {
    no_flags(&mut args, "start")?;
    let places = Places::find()?;
    let cfg = need_config(&places)?;
    let service = Service::here(&places);
    if service.running() && (cfg.role == Role::Helper || answers(&cfg).is_some()) {
        println!("It is running already. {}", where_it_is(&cfg));
        return Ok(0);
    }
    if runs_by_hand(&service, &places) {
        return Err(BY_HAND.to_string());
    }
    if matches!(service.kind, Kind::Launchd | Kind::Systemd) && !service.is_there() {
        let me = command_name(&places);
        return Err(format!(
            "this computer is not set up to run it. First run: {me} setup"
        ));
    }
    service.start()?;
    service.wait_until_up(&cfg)?;
    println!("Started. {}", where_it_is(&cfg));
    Ok(0)
}

/// `otherworld stop`
pub fn run_stop(mut args: Args) -> Result<u8, String> {
    no_flags(&mut args, "stop")?;
    let places = Places::find()?;
    let service = Service::here(&places);
    service.stop()?;
    if runs_by_hand(&service, &places) {
        return Err(BY_HAND.to_string());
    }
    display::close_window(&places);
    if service.at_login() {
        println!(
            "Stopped. It starts again at the next login, or with: {} start",
            command_name(&places)
        );
    } else {
        println!("Stopped.");
    }
    Ok(0)
}

/// `otherworld restart`
pub fn run_restart(mut args: Args) -> Result<u8, String> {
    no_flags(&mut args, "restart")?;
    let places = Places::find()?;
    need_config(&places)?;
    Service::here(&places).stop()?;
    run_start(Args::none())
}

pub const STATUS_HELP: &str = "otherworld status: is it running, where, and what does it see

  --json    One JSON object, for scripts and agents

It ends with 0 when it is running and with 3 when it is not.";

/// Everything `status` tells, looked up once.
struct Status {
    cfg: Option<Config>,
    running: bool,
    at_login: bool,
    kind: Kind,
    log: PathBuf,
    program: PathBuf,
    computers: Vec<link::Seen>,
    /// A helper: whether the hub answers, and whether it sees this computer.
    hub: Option<(bool, bool)>,
    problem: Option<String>,
    spare: Option<display::Display>,
    window: bool,
    claude: bool,
    hooks: bool,
}

fn look(places: &Places) -> Result<Status, String> {
    let cfg = Config::load(places)?;
    let service = Service::here(places);
    let on = service.running();
    let all = display::list().unwrap_or_default();
    let chosen = cfg.as_ref().and_then(|c| c.display.clone());
    let spare = match display::spare(&all, chosen.as_deref()) {
        Spare::Here(d) => Some(d.clone()),
        _ => None,
    };
    let mut status = Status {
        running: on,
        at_login: service.at_login(),
        kind: service.kind,
        log: service.log_file(),
        program: service.program.clone(),
        computers: Vec::new(),
        hub: None,
        problem: None,
        spare,
        window: display::window_is_open(places),
        claude: places.home.join(".claude").is_dir(),
        hooks: hooks::claude_hooks_installed(&places.home),
        cfg,
    };
    match &status.cfg {
        Some(cfg) if cfg.role == Role::Main => {
            let state = answers(cfg);
            // Also when a person started it by hand in a terminal.
            status.running = state.is_some();
            if let Some(state) = state {
                status.computers = link::computers(&state);
            } else if on {
                let said = format!("It runs, but it does not answer at {}.", cfg.own_url());
                status.problem = Some(said);
            }
        }
        Some(cfg) => {
            let url = cfg.hub_url.clone().unwrap_or_default();
            match link::greet(&url, cfg.token.as_deref().unwrap_or("")) {
                Ok(state) => {
                    status.computers = link::computers(&state);
                    let me = shown_id(cfg);
                    let seen = status
                        .computers
                        .iter()
                        .any(|c| c.id == me && c.status == "ok");
                    status.hub = Some((true, seen));
                    if on && !seen {
                        status.problem = Some(not_seen(&url));
                    }
                }
                Err(why) => {
                    status.hub = Some((false, false));
                    let mut said = format!("The computer with the screen ({url}): {why}.");
                    if why == link::WRONG_CODE {
                        said.push_str(" Run \"otherworld link\" there and join again.");
                    }
                    status.problem = Some(said);
                }
            }
        }
        // Nobody has set it up yet, but somebody may have started it by hand.
        None => {
            if let Some(state) = answers(&Config::default()) {
                status.running = true;
                status.computers = link::computers(&state);
            }
        }
    }
    Ok(status)
}

/// A helper runs, but the hub gets nothing from it.
pub fn not_seen(url: &str) -> String {
    let mut said = format!("{url} answers, but it does not get anything from this computer yet.");
    if cfg!(target_os = "macos") {
        said.push_str(
            " If this Mac asks whether otherworld may find devices on your local network, \
             choose Allow (System Settings, Privacy & Security, Local Network).",
        );
    }
    said
}

/// `otherworld status`
pub fn run_status(mut args: Args) -> Result<u8, String> {
    let mut as_json = false;
    while let Some(flag) = args.flag()? {
        match flag.as_str() {
            "--json" => as_json = true,
            other => return Err(args.unknown("status", other)),
        }
    }
    let places = Places::find()?;
    let status = look(&places)?;
    let me = command_name(&places);
    let next = match (&status.cfg, status.running) {
        (None, _) => format!("{me} setup"),
        (_, false) => format!("{me} start"),
        (Some(cfg), _) if cfg.role == Role::Main && cfg.network() => format!("{me} link"),
        _ => String::new(),
    };
    if as_json {
        println!("{}", status_json(&status, &places, &next).to_json());
    } else {
        print!("{}", status_text(&status, &me));
    }
    Ok(if status.running { 0 } else { 3 })
}

fn status_json(s: &Status, places: &Places, next: &str) -> JsonVal {
    let maybe = |v: Option<String>| v.map_or(JsonVal::Null, JsonVal::s);
    let path = |p: &Path| JsonVal::s(p.to_string_lossy());
    let cfg = s.cfg.clone().unwrap_or_default();
    let is_main = cfg.role == Role::Main;
    let computers = s.computers.iter().map(|c| {
        JsonVal::obj(vec![
            ("id", JsonVal::s(&c.id)),
            ("name", JsonVal::s(&c.name)),
            ("status", JsonVal::s(&c.status)),
        ])
    });
    let reachable: Vec<JsonVal> = if is_main {
        let all = link::addresses_for_others(&cfg);
        all.iter()
            .map(|a| JsonVal::s(format!("http://{a}")))
            .collect()
    } else {
        Vec::new()
    };
    let hub = s.hub.map_or(JsonVal::Null, |(answers, sees)| {
        JsonVal::obj(vec![
            ("url", maybe(cfg.hub_url.clone())),
            ("answers", JsonVal::b(answers)),
            ("sees_this_computer", JsonVal::b(sees)),
        ])
    });
    JsonVal::obj(vec![
        ("version", JsonVal::s(VERSION)),
        ("set_up", JsonVal::b(s.cfg.is_some())),
        ("running", JsonVal::b(s.running)),
        ("role", JsonVal::s(cfg.role.as_str())),
        ("name", JsonVal::s(&cfg.name)),
        ("id", JsonVal::s(&cfg.id)),
        (
            "address",
            if is_main {
                JsonVal::s(cfg.own_url() + "/")
            } else {
                JsonVal::Null
            },
        ),
        ("network", JsonVal::b(is_main && cfg.network())),
        ("reachable_at", JsonVal::Arr(reachable)),
        ("hub", hub),
        ("computers", JsonVal::Arr(computers.collect())),
        ("starts_at_login", JsonVal::b(s.at_login)),
        ("claude_code", JsonVal::b(s.claude)),
        ("hooks", JsonVal::b(s.hooks)),
        (
            "spare_screen",
            s.spare
                .as_ref()
                .map_or(JsonVal::Null, display::Display::to_json),
        ),
        ("opens_on_spare_screen", JsonVal::b(cfg.open_on_start)),
        ("world_is_open", JsonVal::b(s.window)),
        ("service", JsonVal::s(s.kind.as_str())),
        ("program", path(&s.program)),
        ("settings_file", path(&places.config)),
        (
            "log",
            if s.log.is_file() {
                path(&s.log)
            } else {
                JsonVal::Null
            },
        ),
        ("problem", maybe(s.problem.clone())),
        (
            "next",
            maybe(Some(next.to_string()).filter(|n| !n.is_empty())),
        ),
    ])
}

fn status_text(s: &Status, me: &str) -> String {
    let Some(cfg) = &s.cfg else {
        let state = if s.running {
            "running, with safe defaults"
        } else {
            "not running"
        };
        return format!(
            "Otherworld {VERSION} is {state}. This computer is not set up yet.\n\n  \
             {me} setup\n"
        );
    };
    let mut rows: Vec<(&str, String)> = Vec::new();
    let is_main = cfg.role == Role::Main;
    let role = if is_main {
        "shows the world"
    } else {
        "sends its agents"
    };
    rows.push(("This computer", format!("{}, {role}", cfg.name)));
    if is_main {
        rows.push(("Address", format!("{}/", cfg.own_url())));
        let others = link::addresses_for_others(cfg);
        let others: Vec<String> = others.iter().map(|a| a.to_string()).collect();
        rows.push((
            "Network",
            match (cfg.network(), others.is_empty()) {
                (true, false) => format!("on, others find it at {}", others.join(" and ")),
                (true, true) => "on, but this computer has no address for others now".to_string(),
                (false, _) => "off, only this computer can open it".to_string(),
            },
        ));
    } else {
        let word = match s.hub {
            Some((true, true)) => "it answers and sees this computer",
            Some((true, false)) => "it answers, and does not see this computer",
            _ => "it does not answer",
        };
        rows.push((
            "Sends to",
            format!("{}, {word}", cfg.hub_url.as_deref().unwrap_or("nobody")),
        ));
    }
    if !s.computers.is_empty() {
        let list: Vec<String> = s
            .computers
            .iter()
            .map(|c| format!("{} ({})", c.name, c.status))
            .collect();
        rows.push((
            "Computers",
            format!("{}: {}", s.computers.len(), list.join(", ")),
        ));
    }
    let login = if s.at_login {
        "starts by itself"
    } else {
        "does not start"
    };
    rows.push(("At login", login.to_string()));
    rows.push((
        "Claude alerts",
        match (s.claude, s.hooks) {
            (_, true) => "on".to_string(),
            (true, false) => format!("off. To turn them on: {me} setup --yes --hooks on"),
            (false, false) => "Claude Code is not on this computer".to_string(),
        },
    ));
    if is_main {
        rows.push((
            "Spare screen",
            match &s.spare {
                Some(d) => format!("{} ({})", d.name, d.size()),
                None => "none connected".to_string(),
            },
        ));
        rows.push((
            "The world",
            match (s.window, &s.spare, cfg.open_on_start) {
                (true, ..) => "open".to_string(),
                (_, Some(_), true) => {
                    format!("not open. It opens at each start, or now with: {me} open")
                }
                _ => format!("not open. To open it: {me} open"),
            },
        ));
    }
    let state = if s.running { "running" } else { "not running" };
    let mut out = format!("Otherworld {VERSION} is {state}.\n\n");
    for (what, value) in rows {
        out.push_str(&format!("  {what:<14} {value}\n"));
    }
    if let Some(problem) = &s.problem {
        out.push_str(&format!("\n{problem}\n"));
    }
    if !s.running {
        out.push_str(&format!("\nStart it: {me} start\n"));
    }
    out
}

pub const UNINSTALL_HELP: &str = "otherworld uninstall: stop it and undo what setup did

It stops Otherworld, takes it out of the login items, and takes our hooks out of the Claude
settings. Then it asks whether to remove your settings too, and says where the program file is.

  --yes               Do not ask, and keep the settings
  --remove-settings   Do not ask, and remove the settings too
  --json              One JSON object, for scripts and agents";

/// `otherworld uninstall`
pub fn run_uninstall(mut args: Args) -> Result<u8, String> {
    let (mut as_json, mut remove_settings) = (false, None);
    while let Some(flag) = args.flag()? {
        match flag.as_str() {
            "--json" => as_json = true,
            "--yes" => remove_settings = remove_settings.or(Some(false)),
            "--remove-settings" => remove_settings = Some(true),
            other => return Err(args.unknown("uninstall", other)),
        }
    }
    let places = Places::find()?;
    let service = Service::here(&places);
    let mut done: Vec<String> = Vec::new();
    let mut wrong: Vec<String> = Vec::new();

    let was_there = service.is_there();
    if !hands_off() {
        let was_running = service.running();
        match service.stop() {
            Ok(()) if was_running => done.push("Stopped Otherworld.".to_string()),
            Ok(()) if runs_by_hand(&service, &places) => wrong.push(BY_HAND.to_string()),
            Ok(()) => {}
            Err(e) => wrong.push(e),
        }
    }
    display::close_window(&places);
    match service.remove() {
        Ok(()) if was_there => done.push("It does not start at login any more.".to_string()),
        Ok(()) => {}
        Err(e) => wrong.push(e),
    }
    match hooks::remove_claude_hooks(&places.home) {
        Ok(HookChange::Changed { backup }) => done.push(format!(
            "Took our hooks out of your Claude settings. A copy from before: {}",
            backup.display()
        )),
        Ok(HookChange::AlreadyDone | HookChange::NoClaude) => {}
        Err(e) => wrong.push(format!("The Claude hooks: {e}")),
    }
    // A browser profile and a log: nothing in them is worth keeping.
    display::forget_profiles(&places);
    for log in [service.log_file(), places.state.join("otherworld.log")] {
        if let Err(e) = remove_file(&log) {
            wrong.push(e);
        }
    }
    let _ = fs::remove_dir(&places.state); // only when it is empty

    let mut kept = None;
    if places.config.is_file() {
        let remove = match remove_settings {
            Some(answer) => answer,
            None if as_json => false,
            None => crate::setup::ask_to_remove_settings(&places.config),
        };
        if remove {
            match remove_file(&places.config) {
                Ok(()) => done.push("Removed your settings.".to_string()),
                Err(e) => wrong.push(e),
            }
            // Worlds and feeds in this folder are the person's own, so it goes only when empty.
            if places
                .config
                .parent()
                .is_some_and(|dir| dir.ends_with("otherworld"))
            {
                let _ = places.config.parent().map(fs::remove_dir);
            }
        } else {
            kept = Some(places.config.clone());
        }
    }
    let program: Vec<PathBuf> = match installed_program(&places) {
        Some(p) => vec![p],
        None => program_files(&places)
            .into_iter()
            .filter(|p| p.is_file())
            .collect(),
    };
    if as_json {
        let texts = |list: &[String]| JsonVal::Arr(list.iter().map(JsonVal::s).collect());
        let files = program
            .iter()
            .map(|p| JsonVal::s(p.to_string_lossy()))
            .collect();
        let kept = kept.map_or(JsonVal::Null, |p| JsonVal::s(p.to_string_lossy()));
        let say = JsonVal::obj(vec![
            ("ok", JsonVal::b(wrong.is_empty())),
            ("did", texts(&done)),
            ("problems", texts(&wrong)),
            ("settings_kept", kept),
            ("program_left", JsonVal::Arr(files)),
        ]);
        println!("{}", say.to_json());
        return Ok(u8::from(!wrong.is_empty()));
    }
    if done.is_empty() && wrong.is_empty() {
        println!("There was nothing to undo.");
    }
    for line in &done {
        println!("{line}");
    }
    for line in &wrong {
        println!("This did not work: {line}");
    }
    if let Some(path) = kept {
        println!("Your settings are still here: {}", path.display());
    }
    for file in &program {
        println!(
            "The program itself is still here, and you can delete it: {}",
            file.display()
        );
    }
    Ok(u8::from(!wrong.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars() -> Vec<(String, String)> {
        vec![("OTHERWORLD_HOME".to_string(), "/tmp/a & b".to_string())]
    }

    #[test]
    fn writes_a_launch_agent() {
        let program = Path::new("/Users/sam/bin/otherworld");
        let text = plist("otherworld", program, Path::new("/l/a.log"), &[], true);
        assert!(
            text.contains("<string>/Users/sam/bin/otherworld</string>\n    <string>run</string>")
        );
        assert!(text.contains("<key>RunAtLoad</key>\n  <true/>"));
        assert!(!text.contains("EnvironmentVariables") && !text.contains(NO_SCREEN));
        let text = plist("x", Path::new("/a<b>/c"), Path::new("/l"), &vars(), false);
        assert!(text.contains(NO_SCREEN));
        assert!(text.contains("<string>/a&lt;b&gt;/c</string>"));
        assert!(text.contains("<key>OTHERWORLD_HOME</key>\n    <string>/tmp/a &amp; b</string>"));
    }

    #[test]
    fn writes_a_systemd_unit() {
        let text = unit(Path::new("/home/sam/my bin/50%/otherworld"), &vars());
        assert!(
            text.contains("ExecStart=\"/home/sam/my bin/50%%/otherworld\" run\n"),
            "{text}"
        );
        assert!(
            text.contains("Environment=\"OTHERWORLD_HOME=/tmp/a & b\"\n"),
            "{text}"
        );
        assert!(
            text.contains("\nKillMode=process\n") && text.contains("\nWantedBy=default.target\n")
        );
        assert!(!text.lines().any(|l| l.starts_with(' ')), "{text}");
        let lines = [(
            "OTHERWORLD_DISPLAYS".to_string(),
            "A \"x\"\nB \\".to_string(),
        )];
        let text = unit(Path::new("/c"), &lines);
        assert!(
            text.contains("Environment=\"OTHERWORLD_DISPLAYS=A \\\"x\\\"\\nB \\\\\"\n"),
            "{text}"
        );
    }

    #[test]
    fn writes_a_desktop_entry() {
        let text = desktop_entry(Path::new("/home/sam/bin/otherworld"), &[]);
        assert!(
            text.contains("\nExec=\"/home/sam/bin/otherworld\" run\n"),
            "{text}"
        );
        let text = desktop_entry(Path::new("/home/$am/c"), &vars());
        let want = "\nExec=env \"OTHERWORLD_HOME=/tmp/a & b\" \"/home/\\\\$am/c\" run\n";
        assert!(text.contains(want), "{text}");
        let text = desktop_entry(Path::new("/c"), &[("K".to_string(), "a\nb".to_string())]);
        assert!(
            text.contains("\nExec=env \"K=a\\nb\" \"/c\" run\n"),
            "{text}"
        );
    }

    #[test]
    fn knows_itself_without_an_id() {
        let mut cfg = Config {
            name: "Den Mac".to_string(),
            ..Config::default()
        };
        assert_eq!(shown_id(&cfg), "den-mac");
        cfg.id = "Old One".to_string();
        assert_eq!(shown_id(&cfg), "old-one");
        assert_eq!(
            shown_id(&Config::default()),
            FleetState::normalize_id(&short_hostname())
        );
    }

    #[test]
    fn sees_processes_and_not_a_build_folder() {
        let me = std::process::id();
        assert!(processes()
            .iter()
            .any(|(pid, line)| *pid == me && !line.is_empty()));
        // Tests run from cargo's own folder, which is never the installed program.
        let dir = env::current_exe().unwrap();
        assert!(dir.ancestors().any(is_build_folder));
        let tmp = crate::config::tests::Tmp::new();
        assert!(!is_build_folder(&tmp.0));
        assert!(installed_program(&tmp.places()).is_none());
    }

    #[test]
    fn ends_a_process() {
        if cfg!(windows) {
            return;
        }
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        let pid = child.id();
        let waiter = thread::spawn(move || child.wait().unwrap());
        end_process(pid);
        assert!(!waiter.join().unwrap().success());
    }
}
