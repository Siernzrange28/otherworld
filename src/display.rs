//! The spare screen: which one it is, and putting the world on it.
//!
//! The world opens in a browser that is already there, but in a profile of our own. So it never
//! touches the person's tabs, and a window of ours can be told from theirs.

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use crate::cli::Args;
use crate::config::{Config, Os, Places, Role};
use crate::json::JsonVal;
use crate::link;
use crate::service;

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
    pub main: bool,
}

impl Display {
    pub fn size(&self) -> String {
        format!("{} x {}", self.w, self.h)
    }

    pub fn to_json(&self) -> JsonVal {
        JsonVal::obj(vec![
            ("name", JsonVal::s(&self.name)),
            ("x", JsonVal::i(self.x.into())),
            ("y", JsonVal::i(self.y.into())),
            ("width", JsonVal::u(self.w.into())),
            ("height", JsonVal::u(self.h.into())),
            ("main", JsonVal::b(self.main)),
        ])
    }
}

/// Settings of the desktop session that a program started by systemd does not have by itself.
type Session = Vec<(String, String)>;

/// The screens that are on, in the order the system gives them.
pub fn list() -> Result<Vec<Display>, String> {
    list_in(&session())
}

fn list_in(session: &Session) -> Result<Vec<Display>, String> {
    // For tests, and for a system that cannot tell: the same text `xrandr --query` prints.
    match env::var("OTHERWORLD_DISPLAYS") {
        Ok(text) => Ok(parse_xrandr(&text)),
        Err(_) => system_displays(session),
    }
}

#[cfg(target_os = "macos")]
fn system_displays(_session: &Session) -> Result<Vec<Display>, String> {
    #[repr(C)]
    struct Rect {
        x: f64,
        y: f64,
        w: f64,
        h: f64,
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGGetActiveDisplayList(max: u32, ids: *mut u32, count: *mut u32) -> i32;
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(id: u32) -> Rect;
    }
    let mut ids = [0u32; 16];
    let mut count = 0u32;
    // SAFETY: the list has room for 16 numbers and the call writes no more than that.
    let error = unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut count) };
    if error != 0 {
        return Err("I cannot see the screens. Nobody is logged in on this Mac.".to_string());
    }
    // SAFETY: it takes nothing and gives back a number.
    let main = unsafe { CGMainDisplayID() };
    let names = Command::new("/usr/sbin/system_profiler")
        .args(["-json", "SPDisplaysDataType"])
        .output()
        .map(|out| mac_names(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or_default();
    let all = ids[..(count as usize).min(ids.len())].iter().map(|&id| {
        // SAFETY: a number in, four numbers out. A screen that just left gives an empty one.
        let r = unsafe { CGDisplayBounds(id) };
        Display {
            name: names
                .iter()
                .find(|(n, _)| *n == id)
                .map_or_else(|| "Screen".to_string(), |(_, name)| name.clone()),
            x: r.x as i32,
            y: r.y as i32,
            w: r.w as u32,
            h: r.h as u32,
            main: id == main,
        }
    });
    Ok(all.filter(|d| d.w > 0).collect())
}

/// Screen numbers and their names from `system_profiler -json SPDisplaysDataType`.
#[cfg(any(target_os = "macos", test))]
fn mac_names(text: &str) -> Vec<(u32, String)> {
    let Ok(v) = crate::json::parse(text) else {
        return Vec::new();
    };
    let list = |v: &JsonVal, key: &str| -> Vec<JsonVal> {
        v.get(key).and_then(JsonVal::as_arr).unwrap_or(&[]).to_vec()
    };
    let screens = list(&v, "SPDisplaysDataType")
        .iter()
        .flat_map(|card| list(card, "spdisplays_ndrvs"))
        .collect::<Vec<_>>();
    screens
        .iter()
        .filter_map(|s| {
            let id = s.get("_spdisplays_displayID")?.as_str()?;
            let id = u32::from_str_radix(id, 16).ok()?;
            let kind = s
                .get("spdisplays_connection_type")
                .and_then(JsonVal::as_str);
            let name = if kind == Some("spdisplays_internal") {
                "Built-in screen"
            } else {
                s.get("_name").and_then(JsonVal::as_str).unwrap_or("Screen")
            };
            Some((id, name.to_string()))
        })
        .collect()
}

#[cfg(windows)]
fn system_displays(_session: &Session) -> Result<Vec<Display>, String> {
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        screen: Rect,
        work: Rect,
        flags: u32,
        name: [u16; 32],
    }
    const PRIMARY: u32 = 1;
    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            dc: isize,
            clip: *const Rect,
            each: unsafe extern "system" fn(isize, isize, *mut Rect, isize) -> i32,
            data: isize,
        ) -> i32;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }
    unsafe extern "system" fn each(monitor: isize, _: isize, _: *mut Rect, data: isize) -> i32 {
        let zero = || Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let mut info = MonitorInfo {
            size: std::mem::size_of::<MonitorInfo>() as u32,
            screen: zero(),
            work: zero(),
            flags: 0,
            name: [0; 32],
        };
        // SAFETY: `size` says how much room `info` has, as the call asks.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            let end = info.name.iter().position(|c| *c == 0).unwrap_or(32);
            let name = String::from_utf16_lossy(&info.name[..end]);
            // SAFETY: `data` is the list below, and it outlives the walk over the screens.
            let all = unsafe { &mut *(data as *mut Vec<Display>) };
            all.push(Display {
                name: name.trim_start_matches(r"\\.\").to_string(),
                x: info.screen.left,
                y: info.screen.top,
                w: (info.screen.right - info.screen.left).max(0) as u32,
                h: (info.screen.bottom - info.screen.top).max(0) as u32,
                main: info.flags & PRIMARY != 0,
            });
        }
        1 // go on with the next one
    }
    let mut all: Vec<Display> = Vec::new();
    // SAFETY: `each` gets the address of `all` and is not called after this returns.
    let ok = unsafe { EnumDisplayMonitors(0, std::ptr::null(), each, &mut all as *mut _ as isize) };
    if ok == 0 {
        return Err("I cannot see the screens of this computer.".to_string());
    }
    Ok(all)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system_displays(session: &Session) -> Result<Vec<Display>, String> {
    let out = Command::new("xrandr")
        .arg("--query")
        .envs(session.iter().cloned())
        .output();
    match out {
        Ok(out) if out.status.success() => Ok(parse_xrandr(&String::from_utf8_lossy(&out.stdout))),
        Ok(_) => Err("I cannot see the screens. No desktop is running here.".to_string()),
        Err(_) => {
            let why = "I cannot see the screens, because xrandr is not installed. \
                       With it, the world can open on a spare screen by itself.";
            Err(why.to_string())
        }
    }
}

/// The screens in the text of `xrandr --query`. It works under Wayland too, through XWayland.
fn parse_xrandr(text: &str) -> Vec<Display> {
    let mut all: Vec<Display> = Vec::new();
    for line in text.lines() {
        let mut words = line.split_whitespace();
        let (Some(name), Some("connected")) = (words.next(), words.next()) else {
            continue; // the picture sizes, and sockets with nothing in them
        };
        let mut word = words.next();
        let main = word == Some("primary");
        if main {
            word = words.next();
        }
        // A screen that is connected but switched off has no place here.
        if let Some((w, h, x, y)) = word.and_then(size_and_place) {
            all.push(Display {
                name: name.to_string(),
                x,
                y,
                w,
                h,
                main,
            });
        }
    }
    // Some desktops name no main screen. Then it is the one in the top left corner.
    if !all.iter().any(|d| d.main) {
        let corner = all.iter().position(|d| (d.x, d.y) == (0, 0)).unwrap_or(0);
        if let Some(d) = all.get_mut(corner) {
            d.main = true;
        }
    }
    all
}

/// `2560x1440+1920+0`
fn size_and_place(word: &str) -> Option<(u32, u32, i32, i32)> {
    let mut parts = word.split('+');
    let (w, h) = parts.next()?.split_once('x')?;
    let (x, y) = (parts.next()?, parts.next()?);
    Some((
        w.parse().ok()?,
        h.parse().ok()?,
        x.parse().ok()?,
        y.parse().ok()?,
    ))
}

#[derive(Debug, PartialEq)]
pub enum Spare<'a> {
    Here(&'a Display),
    /// The one the person chose is not connected now.
    Away,
    None,
}

/// The screen for the world: the chosen one, or else the smallest that is not the main one.
pub fn spare<'a>(all: &'a [Display], chosen: Option<&str>) -> Spare<'a> {
    if let Some(chosen) = chosen {
        return find(all, chosen).map_or(Spare::Away, Spare::Here);
    }
    let main = all.iter().find(|d| d.main);
    all.iter()
        .filter(|d| !d.main)
        // Two screens in the same place show the same picture. That is not a spare one.
        .filter(|d| main.map_or(true, |m| (m.x, m.y) != (d.x, d.y)))
        .min_by_key(|d| u64::from(d.w) * u64::from(d.h))
        .map_or(Spare::None, Spare::Here)
}

/// A screen by its number in `otherworld displays`, its name, or a part of its name.
fn find<'a>(all: &'a [Display], chosen: &str) -> Option<&'a Display> {
    let want = chosen.trim().to_lowercase();
    if let Ok(n) = want.parse::<usize>() {
        return n.checked_sub(1).and_then(|i| all.get(i));
    }
    let named = |d: &&Display| d.name.to_lowercase() == want;
    let partly = |d: &&Display| !want.is_empty() && d.name.to_lowercase().contains(&want);
    all.iter().find(named).or_else(|| all.iter().find(partly))
}

/// How to remember a choice: by name, because the numbers can change. By number only when two
/// screens have the same name.
pub fn remember(all: &[Display], chosen: &str) -> Option<String> {
    let found = find(all, chosen)?;
    if all.iter().filter(|d| d.name == found.name).count() == 1 {
        return Some(found.name.clone());
    }
    all.iter()
        .position(|d| d == found)
        .map(|i| (i + 1).to_string())
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Family {
    Chrome,
    Firefox,
    /// Whatever opens web pages here. It cannot be told which screen to use.
    Default,
}

#[derive(Clone, Debug)]
pub struct Browser {
    name: &'static str,
    family: Family,
    program: PathBuf,
}

impl Browser {
    /// It can open full screen on a screen we name.
    pub fn can_place(&self) -> bool {
        self.family != Family::Default
    }
}

/// Name, macOS app and program, Linux commands, Windows path.
type Known = (
    &'static str,
    &'static str,
    &'static [&'static str],
    &'static str,
);
const BROWSERS: [Known; 6] = [
    (
        "Chrome",
        "Google Chrome.app/Contents/MacOS/Google Chrome",
        &["google-chrome", "google-chrome-stable"],
        r"Google\Chrome\Application\chrome.exe",
    ),
    (
        "Edge",
        "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        &["microsoft-edge", "microsoft-edge-stable"],
        r"Microsoft\Edge\Application\msedge.exe",
    ),
    (
        "Brave",
        "Brave Browser.app/Contents/MacOS/Brave Browser",
        &["brave-browser", "brave"],
        r"BraveSoftware\Brave-Browser\Application\brave.exe",
    ),
    (
        "Chromium",
        "Chromium.app/Contents/MacOS/Chromium",
        &["chromium", "chromium-browser"],
        r"Chromium\Application\chrome.exe",
    ),
    (
        "Vivaldi",
        "Vivaldi.app/Contents/MacOS/Vivaldi",
        &["vivaldi", "vivaldi-stable"],
        r"Vivaldi\Application\vivaldi.exe",
    ),
    (
        "Firefox",
        "Firefox.app/Contents/MacOS/firefox",
        &["firefox"],
        r"Mozilla Firefox\firefox.exe",
    ),
];

/// The browser for the world. `OTHERWORLD_BROWSER` names one (it must understand Chrome's options).
pub fn browser(places: &Places) -> Browser {
    if let Some(program) = env::var_os("OTHERWORLD_BROWSER").filter(|p| !p.is_empty()) {
        return Browser {
            name: "Chrome",
            family: Family::Chrome,
            program: program.into(),
        };
    }
    let dirs: Vec<PathBuf> = match Os::here() {
        Os::Mac => vec!["/Applications".into(), places.home.join("Applications")],
        Os::Windows => ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(env::var_os)
            .map(PathBuf::from)
            .collect(),
        // A program started at login has a short PATH, so the usual folders are always looked at.
        Os::Linux => env::var_os("PATH")
            .map(|p| env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .chain(["/usr/local/bin", "/usr/bin", "/snap/bin"].map(PathBuf::from))
            .collect(),
    };
    find_browser(Os::here(), &dirs, &|p| p.is_file())
}

fn find_browser(os: Os, dirs: &[PathBuf], there: &dyn Fn(&Path) -> bool) -> Browser {
    for (name, mac, linux, windows) in BROWSERS {
        let programs: Vec<&str> = match os {
            Os::Mac => vec![mac],
            Os::Linux => linux.to_vec(),
            Os::Windows => vec![windows],
        };
        let mut paths = programs
            .iter()
            .flat_map(|p| dirs.iter().map(move |d| d.join(p)));
        if let Some(program) = paths.find(|p| there(p)) {
            let family = if name == "Firefox" {
                Family::Firefox
            } else {
                Family::Chrome
            };
            return Browser {
                name,
                family,
                program,
            };
        }
    }
    let program = match os {
        Os::Mac => "/usr/bin/open",
        Os::Linux => "xdg-open",
        Os::Windows => "rundll32.exe",
    };
    Browser {
        name: "your browser",
        family: Family::Default,
        program: program.into(),
    }
}

/// The profile for our window. Browsers from the Snap store may only write in their own folder.
fn profile(places: &Places, browser: &Browser) -> PathBuf {
    let slug = browser.name.to_lowercase();
    if Os::here() == Os::Linux && is_snap(&browser.program) {
        return places
            .home
            .join("snap")
            .join(slug)
            .join("common")
            .join("otherworld");
    }
    places.state.join("browser").join(slug)
}

fn is_snap(program: &Path) -> bool {
    let real = fs::canonicalize(program).unwrap_or_default();
    // Ubuntu puts a small script in /usr/bin that starts the Snap one.
    let script = || {
        fs::metadata(&real).is_ok_and(|m| m.len() < 8192)
            && fs::read_to_string(&real).is_ok_and(|text| text.contains("/snap/bin/"))
    };
    program.starts_with("/snap") || real == Path::new("/usr/bin/snap") || script()
}

/// A program and its options.
#[derive(Clone, Debug, PartialEq)]
struct Launch {
    program: PathBuf,
    args: Vec<String>,
}

impl Launch {
    /// The command as a person would type it.
    fn line(&self) -> String {
        let mut words = vec![program_word(&self.program)];
        words.extend(self.args.iter().map(|a| shell_word(a)));
        words.join(" ")
    }
}

/// The command that shows `url` in `browser`: full screen on `screen`, or in a normal window.
fn launch(
    browser: &Browser,
    profile: &Path,
    url: &str,
    screen: Option<(usize, &Display)>,
    os: Os,
    wayland: bool,
) -> Launch {
    let mut args: Vec<String> = Vec::new();
    match browser.family {
        Family::Chrome => {
            args.push(format!("--app={url}"));
            args.push(format!("--user-data-dir={}", profile.display()));
            if let Some((_, d)) = screen {
                args.push(format!("--window-position={},{}", d.x, d.y));
                args.push(format!("--window-size={},{}", d.w, d.h));
                args.push("--start-fullscreen".to_string());
            }
            let always = [
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-session-crashed-bubble",
                "--autoplay-policy=no-user-gesture-required",
            ];
            args.extend(always.map(String::from));
            if os == Os::Linux {
                // Our profile keeps no passwords. Without this a new one asks for the keyring.
                args.push("--password-store=basic".to_string());
                if wayland {
                    // Wayland gives a program no say in where its window goes. XWayland does.
                    args.push("--ozone-platform=x11".to_string());
                }
            }
        }
        Family::Firefox => {
            args.push("--new-instance".to_string());
            args.push("--profile".to_string());
            args.push(profile.display().to_string());
            if let Some((number, _)) = screen {
                args.push("--kiosk".to_string());
                args.push("--kiosk-monitor".to_string());
                args.push(number.to_string());
            }
            args.push(url.to_string());
        }
        Family::Default => {
            if os == Os::Windows {
                args.push("url.dll,FileProtocolHandler".to_string());
            }
            args.push(url.to_string());
        }
    }
    Launch {
        program: browser.program.clone(),
        args,
    }
}

fn start(run: &Launch, browser: &Browser, profile: &Path, session: &Session) -> Result<(), String> {
    if browser.can_place() {
        fs::create_dir_all(profile)
            .map_err(|e| format!("I cannot make the folder {}: {e}", profile.display()))?;
    }
    if browser.family == Family::Firefox {
        // A new Firefox profile greets with pages of its own, over ours.
        const CALM: &str = "user_pref(\"browser.aboutwelcome.enabled\", false);\n\
            user_pref(\"browser.shell.checkDefaultBrowser\", false);\n\
            user_pref(\"browser.sessionstore.resume_from_crash\", false);\n\
            user_pref(\"datareporting.policy.dataSubmissionPolicyBypassNotification\", true);\n\
            user_pref(\"media.autoplay.default\", 0);\n";
        let _ = fs::write(profile.join("user.js"), CALM);
    }
    let mut cmd = Command::new(&run.program);
    cmd.args(&run.args).envs(session.iter().cloned());
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    service::detach(&mut cmd);
    let failed = |why: String| format!("{} did not start: {why}", browser.name);
    let mut child = cmd.spawn().map_err(|e| failed(e.to_string()))?;
    // It goes on by itself. Only a browser that gives up at once is worth a word.
    for _ in 0..10 {
        thread::sleep(Duration::from_millis(150));
        match child.try_wait() {
            Ok(Some(status)) if !status.success() => return Err(failed(status.to_string())),
            Ok(None) => {}
            _ => break,
        }
    }
    Ok(())
}

/// Browsers that run with our own profile. Their helper processes have a `--type=`.
fn windows(places: &Places) -> Vec<u32> {
    let ours = places.state.join("browser").to_string_lossy().into_owned();
    let snaps = places.home.join("snap").to_string_lossy().into_owned();
    service::processes()
        .into_iter()
        .filter(|(_, line)| !line.contains("--type="))
        .filter(|(_, line)| {
            let snap = line.contains(&snaps) && line.contains("/common/otherworld");
            (line.contains(&ours) || snap)
                && (line.contains("--user-data-dir=") || line.contains("--profile"))
        })
        .map(|(pid, _)| pid)
        .collect()
}

pub fn window_is_open(places: &Places) -> bool {
    !windows(places).is_empty()
}

/// Close our own window, and nothing else.
pub fn close_window(places: &Places) {
    for pid in windows(places) {
        service::end_process(pid);
    }
}

/// Remove the browser profiles we made. The next `open` makes a new one.
pub fn forget_profiles(places: &Places) {
    let _ = fs::remove_dir_all(places.state.join("browser"));
    if Os::here() == Os::Linux {
        for (name, ..) in BROWSERS {
            let common = places
                .home
                .join("snap")
                .join(name.to_lowercase())
                .join("common");
            let _ = fs::remove_dir_all(common.join("otherworld"));
        }
    }
}

/// The address of the world on this computer's own screen. When the hub listens on one network
/// address only, the page needs a token, and after `#` a browser keeps it to itself.
fn page(cfg: &Config) -> String {
    let url = cfg.own_url();
    match &cfg.view_token {
        Some(view) if !cfg.needs_no_token() => format!("{url}/#t={view}"),
        _ => format!("{url}/"),
    }
}

/// With `open_on_start` the hub opens the world itself, as soon as it answers.
pub fn when_ready(cfg: &Config, places: &Places) -> Option<Box<dyn FnOnce(SocketAddr) + Send>> {
    if !cfg.open_on_start {
        return None;
    }
    let (mut cfg, places) = (cfg.clone(), places.clone());
    Some(Box::new(move |addr| {
        cfg.port = addr.port();
        thread::spawn(move || {
            // At login the desktop and the screens can come up after us, so look for a while.
            for _ in 0..40 {
                let session = session();
                let all = list_in(&session).unwrap_or_default();
                if let Spare::Here(screen) = spare(&all, cfg.display.as_deref()) {
                    match open_on(&cfg, &places, &all, screen, &session) {
                        Ok(said) => eprintln!("{said}"),
                        Err(e) => eprintln!("I could not open the world: {e}"),
                    }
                    return;
                }
                thread::sleep(Duration::from_secs(3));
            }
            eprintln!("No spare screen is connected. To open the world: otherworld open");
        });
    }))
}

fn open_on(
    cfg: &Config,
    places: &Places,
    all: &[Display],
    screen: &Display,
    session: &Session,
) -> Result<String, String> {
    if window_is_open(places) {
        return Ok("The world is open already.".to_string());
    }
    let browser = browser(places);
    if !browser.can_place() {
        // It would only add one more tab at each start.
        return Ok(format!(
            "Open {} on the spare screen and press F.",
            page(cfg)
        ));
    }
    let profile = profile(places, &browser);
    let number = all.iter().position(|d| d == screen).unwrap_or(0);
    let run = launch(
        &browser,
        &profile,
        &page(cfg),
        Some((number, screen)),
        Os::here(),
        wayland(session),
    );
    start(&run, &browser, &profile, session)?;
    Ok(format!("The world is open on {}.", screen.name))
}

fn session() -> Session {
    let have = |key: &str| env::var_os(key).is_some_and(|v| !v.is_empty());
    if Os::here() != Os::Linux || have("DISPLAY") || have("WAYLAND_DISPLAY") {
        return Session::new();
    }
    // The hub can be older than the desktop. systemd learns these when the desktop comes up.
    Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .map(|out| desktop_settings(&String::from_utf8_lossy(&out.stdout)))
        .unwrap_or_default()
}

fn desktop_settings(text: &str) -> Session {
    const NEEDED: [&str; 5] = [
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XAUTHORITY",
        "XDG_SESSION_TYPE",
        "DBUS_SESSION_BUS_ADDRESS",
    ];
    text.lines()
        .filter_map(|line| line.split_once('='))
        .filter(|(key, _)| NEEDED.contains(key))
        // systemd writes a value with special characters as $'…'.
        .map(|(key, v)| {
            (
                key.to_string(),
                v.trim_start_matches("$'").trim_matches('\'').to_string(),
            )
        })
        .collect()
}

fn wayland(session: &Session) -> bool {
    let value = |key: &str| {
        let theirs = session
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone());
        theirs.or_else(|| env::var(key).ok()).unwrap_or_default()
    };
    !value("WAYLAND_DISPLAY").is_empty() || value("XDG_SESSION_TYPE") == "wayland"
}

/// A program as the first word of a command. PowerShell takes a quoted path for a text, unless
/// there is an & in front of it.
pub fn program_word(program: &Path) -> String {
    let word = shell_word(&program.to_string_lossy());
    if cfg!(windows) && word.starts_with('"') {
        format!("& {word}")
    } else {
        word
    }
}

/// A word as it can be typed in a terminal.
fn shell_word(word: &str) -> String {
    // For PowerShell a comma makes two words.
    let more = if cfg!(windows) {
        "_+=:./-\\"
    } else {
        "_@%+=:,./-"
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || more.contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else if cfg!(windows) {
        format!("\"{word}\"")
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

pub const OPEN_HELP: &str = "otherworld open: put the world full screen on the spare screen

It uses a browser you have, in a profile of its own, so your tabs stay as they are.
Without a spare screen it opens in a normal window.

  --display <n or name>   This screen, not the one from the settings (see: displays)
  --dry-run               Show the exact command and open nothing";

/// `otherworld open`
pub fn run_open(mut args: Args) -> Result<u8, String> {
    let (mut dry, mut wanted) = (false, None);
    while let Some(flag) = args.flag()? {
        match flag.as_str() {
            "--dry-run" => dry = true,
            "--display" => wanted = Some(args.value(&flag)?),
            other => return Err(args.unknown("open", other)),
        }
    }
    let places = Places::find()?;
    let me = service::command_name(&places);
    let cfg = Config::load(&places)?.unwrap_or_default();
    if cfg.role == Role::Helper {
        let hub = cfg.hub_url.as_deref().unwrap_or("another computer");
        return Err(format!(
            "the world is on the computer this one sends to ({hub}). Open it there."
        ));
    }
    let wait = Duration::from_secs(3);
    if !dry && link::state_of(&cfg.own_url(), cfg.token.as_deref(), wait).is_err() {
        return Err(format!(
            "Otherworld is not running. Start it first: {me} start"
        ));
    }
    let session = session();
    let mut said = Vec::new();
    let all = list_in(&session).unwrap_or_else(|why| {
        said.push(why);
        Vec::new()
    });
    let screen = match spare(&all, wanted.as_deref().or(cfg.display.as_deref())) {
        Spare::Here(d) => Some(d),
        Spare::None => None,
        Spare::Away if wanted.is_some() => {
            return Err(format!(
                "there is no such screen. To see them: {me} displays"
            ));
        }
        Spare::Away => {
            said.push("The screen you chose is not connected now.".to_string());
            match spare(&all, None) {
                Spare::Here(d) => Some(d),
                _ => None,
            }
        }
    };
    let browser = browser(&places);
    let profile = profile(&places, &browser);
    let place = screen.map(|d| (all.iter().position(|x| x == d).unwrap_or(0), d));
    let run = launch(
        &browser,
        &profile,
        &page(&cfg),
        place,
        Os::here(),
        wayland(&session),
    );
    if dry {
        println!("{}", run.line());
        return Ok(0);
    }
    // A running browser would ignore the new place, so our old window goes first.
    close_window(&places);
    start(&run, &browser, &profile, &session)?;
    said.push(match screen {
        _ if !browser.can_place() => {
            format!(
                "It is open in your browser: {}\nPress F there for full screen.",
                page(&cfg)
            )
        }
        Some(d) => format!(
            "The world is on {} ({}), in {}.",
            d.name,
            d.size(),
            browser.name
        ),
        None => "I see no spare screen, so it is in a normal window. Press F for full screen."
            .to_string(),
    });
    println!("{}", said.join("\n"));
    Ok(0)
}

pub const DISPLAYS_HELP: &str = "otherworld displays: the screens of this computer

  --json    One JSON object, for scripts and agents";

/// `otherworld displays`
pub fn run_displays(mut args: Args) -> Result<u8, String> {
    let mut as_json = false;
    while let Some(flag) = args.flag()? {
        match flag.as_str() {
            "--json" => as_json = true,
            other => return Err(args.unknown("displays", other)),
        }
    }
    let places = Places::find()?;
    let cfg = Config::load(&places)?.unwrap_or_default();
    let all = list()?;
    let chosen = match spare(&all, cfg.display.as_deref()) {
        Spare::Here(d) => Some(d),
        _ => None,
    };
    if as_json {
        let list = all.iter().map(|d| {
            let mut v = d.to_json();
            if let JsonVal::Obj(entries) = &mut v {
                entries.push(("for_the_world".to_string(), JsonVal::b(Some(d) == chosen)));
            }
            v
        });
        let say = JsonVal::obj(vec![("displays", JsonVal::Arr(list.collect()))]);
        println!("{}", say.to_json());
        return Ok(0);
    }
    for (i, d) in all.iter().enumerate() {
        let role = match (Some(d) == chosen, d.main) {
            (true, _) => "the world goes here",
            (false, true) => "your main screen",
            (false, false) => "",
        };
        println!("{}  {:<24} {:<12} {role}", i + 1, d.name, d.size());
    }
    if all.is_empty() {
        println!("I see no screens here.");
    } else if chosen.is_none() {
        println!("There is no spare screen.");
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP_AND_TWO: &str = "\
Screen 0: minimum 320 x 200, current 5504 x 1440, maximum 16384 x 16384
eDP-1 connected primary 1920x1200+0+240 (normal left inverted right x axis y axis) 302mm x 189mm
   1920x1200     60.00*+  59.95    48.00
   1920x1080     60.00
HDMI-1 disconnected (normal left inverted right x axis y axis)
DP-1 connected 2560x1440+1920+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95*+ 143.97
DP-2 connected 1024x600+4480+0 left (normal left inverted right x axis y axis) 154mm x 86mm
   600x1024      60.00*+
DP-3 connected (normal left inverted right x axis y axis)
   1920x1080     60.00 +
";

    fn screens(text: &str) -> Vec<String> {
        parse_xrandr(text)
            .iter()
            .map(|d| format!("{} {}x{} {},{} {}", d.name, d.w, d.h, d.x, d.y, d.main))
            .collect()
    }

    #[test]
    fn reads_real_looking_xrandr_text() {
        let want = [
            "eDP-1 1920x1200 0,240 true",
            "DP-1 2560x1440 1920,0 false",
            "DP-2 1024x600 4480,0 false",
        ];
        assert_eq!(screens(LAPTOP_AND_TWO), want);

        // Under Wayland the names are the same, and no screen is the main one.
        let wayland = "\
Screen 0: minimum 16 x 16, current 4480 x 1440, maximum 32767 x 32767
DP-1 connected 2560x1440+1920+0 (normal left inverted right x axis y axis) 600mm x 340mm
   2560x1440     59.91*+
eDP-1 connected 1920x1200+0+0 (normal left inverted right x axis y axis) 300mm x 190mm
   1920x1200     59.88*+
";
        let want = ["DP-1 2560x1440 1920,0 false", "eDP-1 1920x1200 0,0 true"];
        assert_eq!(screens(wayland), want);

        let left_of_main = "HDMI-0 connected 1920x1080+-1920+0 (normal) 1mm x 1mm\n\
                            DP-0 connected primary 1920x1080+0+0 (normal) 1mm x 1mm";
        assert_eq!(parse_xrandr(left_of_main)[0].x, -1920);
        assert!(screens("Can't open display :0\n").is_empty());
        assert!(screens("").is_empty());
    }

    #[test]
    fn picks_the_smallest_spare_screen_or_the_chosen_one() {
        let all = parse_xrandr(LAPTOP_AND_TWO);
        let name = |chosen: Option<&str>| match spare(&all, chosen) {
            Spare::Here(d) => d.name.clone(),
            Spare::Away => "away".to_string(),
            Spare::None => "none".to_string(),
        };
        assert_eq!(name(None), "DP-2");
        assert_eq!(name(Some("2")), "DP-1");
        assert_eq!(
            name(Some("dp-1")),
            "DP-1",
            "the whole name wins over a part of eDP-1"
        );
        assert_eq!(
            name(Some("edp")),
            "eDP-1",
            "a chosen main screen counts too"
        );
        assert_eq!(name(Some("4")), "away");
        assert_eq!(name(Some("0")), "away");
        assert_eq!(name(Some("Sony")), "away");
        assert_eq!(spare(&all[..1], None), Spare::None);

        let mirrored =
            parse_xrandr("A connected primary 1920x1080+0+0 x\nB connected 1280x720+0+0 x");
        assert_eq!(spare(&mirrored, None), Spare::None);

        assert_eq!(remember(&all, "3").as_deref(), Some("DP-2"));
        assert_eq!(remember(&all, "9"), None);
        let twins = parse_xrandr(
            "A connected primary 9x9+0+0 x\nB connected 9x9+9+0 x\nB connected 9x9+18+0 x",
        );
        assert_eq!(remember(&twins, "3").as_deref(), Some("3"));
    }

    #[test]
    fn reads_screen_names_on_a_mac() {
        let text = r#"{"SPDisplaysDataType":[{"_name":"gpu","spdisplays_ndrvs":[
            {"_name":"Color LCD","_spdisplays_displayID":"4280f40",
             "spdisplays_connection_type":"spdisplays_internal"},
            {"_name":"LG HDR 4K","_spdisplays_displayID":"2"}]},{"_name":"second gpu"}]}"#;
        let want = [
            (0x4280f40, "Built-in screen".to_string()),
            (2, "LG HDR 4K".to_string()),
        ];
        assert_eq!(mac_names(text), want);
        assert!(mac_names("not json").is_empty());
    }

    #[test]
    fn finds_the_browser_that_is_there() {
        let dirs = [PathBuf::from("/a"), PathBuf::from("/b")];
        let found = |os: Os, have: &[&str]| {
            let b = find_browser(os, &dirs, &|p| have.iter().any(|h| p == Path::new(h)));
            (b.name, b.program.clone(), b.can_place())
        };
        let (name, program, _) = found(Os::Linux, &["/b/chromium", "/a/brave", "/a/firefox"]);
        assert_eq!((name, program), ("Brave", "/a/brave".into()));
        assert_eq!(found(Os::Linux, &["/b/google-chrome-stable"]).0, "Chrome");
        assert_eq!(found(Os::Linux, &["/b/firefox"]).0, "Firefox");
        let app = "/b/Vivaldi.app/Contents/MacOS/Vivaldi";
        assert_eq!(found(Os::Mac, &[app]), ("Vivaldi", app.into(), true));
        assert_eq!(
            found(Os::Linux, &[]),
            ("your browser", "xdg-open".into(), false)
        );
        assert_eq!(found(Os::Mac, &[]).1, Path::new("/usr/bin/open"));
    }

    fn chrome() -> Browser {
        Browser {
            name: "Chrome",
            family: Family::Chrome,
            program: "/apps/Google Chrome".into(),
        }
    }

    #[test]
    fn puts_chrome_full_screen_on_the_spare_screen() {
        let all = parse_xrandr(LAPTOP_AND_TWO);
        let url = "http://127.0.0.1:8880/";
        let dir = Path::new("/state/browser/chrome");
        let run = launch(&chrome(), dir, url, Some((1, &all[1])), Os::Mac, false);
        let want = [
            "--app=http://127.0.0.1:8880/",
            "--user-data-dir=/state/browser/chrome",
            "--window-position=1920,0",
            "--window-size=2560,1440",
            "--start-fullscreen",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-session-crashed-bubble",
            "--autoplay-policy=no-user-gesture-required",
        ];
        assert_eq!(run.args, want);
        let wayland = launch(&chrome(), dir, url, Some((1, &all[1])), Os::Linux, true).args;
        assert_eq!(wayland.last().unwrap(), "--ozone-platform=x11");
        let plain_x11 = launch(&chrome(), dir, url, Some((1, &all[1])), Os::Linux, false).args;
        assert!(!plain_x11.iter().any(|a| a.contains("ozone")));
        // No spare screen: a normal window, not full screen.
        let window = launch(&chrome(), dir, url, None, Os::Mac, false).args;
        assert!(!window
            .iter()
            .any(|a| a.contains("fullscreen") || a.contains("--window-")));
        #[cfg(unix)]
        assert!(run
            .line()
            .starts_with("'/apps/Google Chrome' --app=http://127.0.0.1:8880/ "));
    }

    #[test]
    fn uses_firefox_or_the_default_browser_when_there_is_nothing_else() {
        let all = parse_xrandr(LAPTOP_AND_TWO);
        let dir = Path::new("/state/browser/firefox");
        let fox = Browser {
            name: "Firefox",
            family: Family::Firefox,
            program: "/apps/firefox".into(),
        };
        let args = launch(&fox, dir, "http://x/", Some((2, &all[2])), Os::Linux, true).args;
        let want =
            "--new-instance --profile /state/browser/firefox --kiosk --kiosk-monitor 2 http://x/";
        assert_eq!(args.join(" "), want);
        assert!(!launch(&fox, dir, "http://x/", None, Os::Mac, false)
            .args
            .join(" ")
            .contains("kiosk"));

        let other = find_browser(Os::Windows, &[], &|_| false);
        let args = launch(&other, dir, "http://x/", None, Os::Windows, false).args;
        assert_eq!(args, ["url.dll,FileProtocolHandler", "http://x/"]);
    }

    #[test]
    fn takes_the_desktop_settings_from_systemd() {
        let text = "HOME=/home/sam\nDISPLAY=:0\nWAYLAND_DISPLAY=wayland-0\n\
                    XAUTHORITY=$'/run/user/1000/.auth x'\nPATH=/usr/bin\n";
        let session = desktop_settings(text);
        assert_eq!(session.len(), 3);
        assert_eq!(session[2].1, "/run/user/1000/.auth x");
        assert!(wayland(&session));
    }

    #[test]
    fn the_page_needs_no_token_on_the_hubs_own_screen() {
        let mut cfg = Config {
            view_token: Some("see".to_string()),
            ..Config::default()
        };
        assert_eq!(page(&cfg), "http://127.0.0.1:8880/");
        cfg.bind = "0.0.0.0".to_string();
        assert_eq!(page(&cfg), "http://127.0.0.1:8880/");
        cfg.bind = "100.64.0.10".to_string();
        assert_eq!(page(&cfg), "http://100.64.0.10:8880/#t=see");
    }

    #[cfg(unix)]
    #[test]
    fn quotes_words_for_a_terminal() {
        assert_eq!(shell_word("--port=1"), "--port=1");
        assert_eq!(shell_word("a b"), "'a b'");
        assert_eq!(shell_word("it's"), r"'it'\''s'");
        assert_eq!(shell_word(""), "''");
    }
}
