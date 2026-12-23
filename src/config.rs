//! The saved settings, and where everything of ours lives on this computer.
//!
//! The settings are one flat JSON object, so a person (or their agent) can read and change them by
//! hand. Keys this version does not know stay in the file. The file holds the tokens, so only its
//! owner may read it.

use std::env;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::json::{self, JsonVal};

pub const DEFAULT_PORT: u16 = 8880;
/// A finished chat stays "done" this long before it is "idle".
pub const DEFAULT_DONE_TTL_S: u64 = 1800;
/// Listen to this computer only.
pub const ONLY_HERE: &str = "127.0.0.1";
/// Listen to the network too.
pub const WHOLE_NETWORK: &str = "0.0.0.0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub fn here() -> Self {
        if cfg!(windows) {
            Os::Windows
        } else if cfg!(target_os = "macos") {
            Os::Mac
        } else {
            Os::Linux
        }
    }
}

/// Where our files are. `OTHERWORLD_HOME` moves all of them at once, so a test never touches the real
/// home folder.
#[derive(Clone, Debug)]
pub struct Places {
    pub home: PathBuf,
    /// The settings file.
    pub config: PathBuf,
    /// Where all programs of this person keep settings (`~/.config`).
    pub config_root: PathBuf,
    /// Things we can always make again: the browser profile of the screen, and a log.
    pub state: PathBuf,
    /// The folder the program is installed in.
    pub bin: PathBuf,
}

impl Places {
    pub fn find() -> Result<Self, String> {
        Self::from_env(&|key| env::var_os(key), Os::here())
    }

    fn from_env(get: &dyn Fn(&str) -> Option<OsString>, os: Os) -> Result<Self, String> {
        let dir = |key: &str| get(key).filter(|v| !v.is_empty()).map(PathBuf::from);
        let moved = dir("OTHERWORLD_HOME");
        let home = moved
            .clone()
            .or_else(|| dir("HOME"))
            .or_else(|| dir("USERPROFILE"))
            .ok_or("I cannot find your home folder (HOME is not set).")?;
        // With OTHERWORLD_HOME the folders the system names do not count: they are the real ones.
        let named = |key: &str| if moved.is_some() { None } else { dir(key) };
        let xdg = |key: &str| named(key).filter(|p| p.is_absolute());
        let (config_root, state_root, bin) = match os {
            Os::Windows => {
                let local =
                    named("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
                (
                    named("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming")),
                    local.clone(),
                    local.join("Programs").join("otherworld"),
                )
            }
            Os::Mac => (
                xdg("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
                home.join("Library").join("Application Support"),
                home.join(".local").join("bin"),
            ),
            Os::Linux => (
                xdg("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")),
                xdg("XDG_STATE_HOME").unwrap_or_else(|| home.join(".local").join("state")),
                home.join(".local").join("bin"),
            ),
        };
        Ok(Self {
            config: absolute(
                dir("OTHERWORLD_CONFIG")
                    .unwrap_or_else(|| config_root.join("otherworld").join("config.json")),
            ),
            config_root: absolute(config_root),
            state: absolute(state_root.join("otherworld")),
            bin: absolute(dir("OTHERWORLD_PREFIX").unwrap_or(bin)),
            home: absolute(home),
        })
    }

    /// The folder for the person's own worlds, next to the settings.
    pub fn worlds(&self) -> PathBuf {
        self.config.with_file_name("worlds")
    }

    /// The folder where other tools leave their agents.
    pub fn feeds(&self) -> PathBuf {
        self.config.with_file_name("feeds")
    }
}

fn absolute(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        return path;
    }
    env::current_dir()
        .map(|dir| dir.join(&path))
        .unwrap_or(path)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Shows the world.
    Main,
    /// Sends its agents to the computer that does.
    Helper,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Main => "main",
            Role::Helper => "helper",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub role: Role,
    pub name: String,
    pub id: String,
    pub port: u16,
    pub bind: String,
    pub token: Option<String>,
    pub view_token: Option<String>,
    pub public_read: bool,
    pub hub_url: Option<String>,
    pub show_text: bool,
    pub show_titles: bool,
    pub open_on_start: bool,
    pub display: Option<String>,
    pub world: String,
    pub chime: bool,
    pub done_ttl_s: u64,
    /// The file as it was read, so its order and the keys we do not know are kept.
    pub read: Vec<(String, JsonVal)>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            role: Role::Main,
            name: String::new(),
            id: String::new(),
            port: DEFAULT_PORT,
            bind: ONLY_HERE.to_string(),
            token: None,
            view_token: None,
            public_read: false,
            hub_url: None,
            show_text: false,
            show_titles: true,
            open_on_start: false,
            display: None,
            world: "quest".to_string(),
            chime: false,
            done_ttl_s: DEFAULT_DONE_TTL_S,
            read: Vec::new(),
        }
    }
}

impl Config {
    /// The saved settings, or `None` when there are none yet.
    pub fn load(places: &Places) -> Result<Option<Self>, String> {
        let path = &places.config;
        let text = match fs::read_to_string(path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("I cannot read {}: {e}", path.display())),
        };
        match Self::parse(&text) {
            Ok(cfg) => Ok(Some(cfg)),
            Err(e) => Err(format!(
                "the settings file {} has a problem: {e}. \
                 Correct it, or remove it and run setup again.",
                path.display()
            )),
        }
    }

    pub fn save(&self, places: &Places) -> Result<(), String> {
        let path = &places.config;
        if let Some(dir) = path.parent() {
            make_private_dir(dir)?;
        }
        write_whole(path, self.to_text().as_bytes(), 0o600)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let JsonVal::Obj(read) = json::parse(text.trim_start_matches('\u{feff}'))? else {
            return Err("it must be one JSON object".to_string());
        };
        let v = JsonVal::Obj(read.clone());
        let mut c = Config {
            read,
            ..Config::default()
        };
        c.role = match text_at(&v, "role")?.as_deref() {
            None | Some("main") => Role::Main,
            Some("helper") => Role::Helper,
            Some(_) => return Err("\"role\" must be \"main\" or \"helper\"".to_string()),
        };
        c.name = text_at(&v, "name")?.unwrap_or_default();
        c.id = text_at(&v, "id")?.unwrap_or_default();
        if let Some(n) = number_at(&v, "port")? {
            c.port = u16::try_from(n)
                .ok()
                .filter(|p| *p > 0)
                .ok_or("\"port\" must be a number from 1 to 65535")?;
        }
        c.bind = text_at(&v, "bind")?.unwrap_or(c.bind);
        c.token = text_at(&v, "token")?;
        c.view_token = text_at(&v, "view_token")?;
        c.public_read = yes_no_at(&v, "public_read", c.public_read)?;
        c.hub_url = text_at(&v, "hub_url")?;
        c.show_text = yes_no_at(&v, "show_text", c.show_text)?;
        c.show_titles = yes_no_at(&v, "show_titles", c.show_titles)?;
        c.open_on_start = yes_no_at(&v, "open_on_start", c.open_on_start)?;
        c.display = match v.get("display") {
            Some(JsonVal::Num(n)) => Some(n.to_string()),
            _ => text_at(&v, "display")?,
        };
        c.world = text_at(&v, "world")?.unwrap_or(c.world);
        c.chime = yes_no_at(&v, "chime", c.chime)?;
        c.done_ttl_s = number_at(&v, "done_ttl_s")?.unwrap_or(c.done_ttl_s);
        Ok(c)
    }

    fn known(&self) -> Vec<(&'static str, Option<JsonVal>)> {
        let maybe = |v: &Option<String>| v.as_deref().map(JsonVal::s);
        vec![
            ("role", Some(JsonVal::s(self.role.as_str()))),
            ("name", Some(JsonVal::s(&self.name))),
            ("id", Some(JsonVal::s(&self.id))),
            ("port", Some(JsonVal::u(self.port.into()))),
            ("bind", Some(JsonVal::s(&self.bind))),
            ("token", maybe(&self.token)),
            ("view_token", maybe(&self.view_token)),
            ("public_read", Some(JsonVal::b(self.public_read))),
            ("hub_url", maybe(&self.hub_url)),
            ("show_text", Some(JsonVal::b(self.show_text))),
            ("show_titles", Some(JsonVal::b(self.show_titles))),
            ("open_on_start", Some(JsonVal::b(self.open_on_start))),
            ("display", maybe(&self.display)),
            ("world", Some(JsonVal::s(&self.world))),
            ("chime", Some(JsonVal::b(self.chime))),
            ("done_ttl_s", Some(JsonVal::u(self.done_ttl_s))),
        ]
    }

    /// One key on each line, so the file is easy to read and to change.
    fn to_text(&self) -> String {
        let mut known = self.known();
        let mut out: Vec<(String, JsonVal)> = Vec::new();
        for (key, old) in &self.read {
            match known.iter().position(|(k, _)| k == key) {
                Some(i) => {
                    let (_, value) = known.remove(i);
                    out.extend(value.map(|v| (key.clone(), v)));
                }
                None if self.known().iter().any(|(k, _)| k == key) => {} // the same key twice
                None => out.push((key.clone(), old.clone())),
            }
        }
        out.extend(
            known
                .into_iter()
                .filter_map(|(k, v)| Some((k.to_string(), v?))),
        );
        let lines: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("  {}: {}", JsonVal::s(k).to_json(), v.to_json()))
            .collect();
        format!("{{\n{}\n}}\n", lines.join(",\n"))
    }

    /// Other computers can reach this one.
    pub fn network(&self) -> bool {
        !is_only_here(&self.bind)
    }

    /// The host part of an address that reaches this hub from this computer.
    fn own_host(&self) -> String {
        match self.bind.trim().trim_matches(['[', ']']) {
            "127.0.0.1" | "localhost" | WHOLE_NETWORK | "::" => ONLY_HERE.to_string(),
            v6 if v6.contains(':') => format!("[{v6}]"),
            one => one.to_string(),
        }
    }

    /// This computer looks at its own hub without a token.
    pub fn needs_no_token(&self) -> bool {
        is_only_here(&self.own_host())
    }

    /// The hub of this computer, as this computer reaches it.
    pub fn own_url(&self) -> String {
        format!("http://{}:{}", self.own_host(), self.port)
    }
}

pub fn is_only_here(bind: &str) -> bool {
    matches!(bind.trim(), "127.0.0.1" | "::1" | "[::1]" | "localhost")
}

fn text_at(v: &JsonVal, key: &str) -> Result<Option<String>, String> {
    match v.get(key) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(JsonVal::Str(s)) => Ok(Some(s.trim().to_string()).filter(|s| !s.is_empty())),
        Some(_) => Err(format!("\"{key}\" must be text in quotes")),
    }
}

fn yes_no_at(v: &JsonVal, key: &str, usual: bool) -> Result<bool, String> {
    match v.get(key) {
        None | Some(JsonVal::Null) => Ok(usual),
        Some(JsonVal::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("\"{key}\" must be true or false")),
    }
}

fn number_at(v: &JsonVal, key: &str) -> Result<Option<u64>, String> {
    match v.get(key) {
        None | Some(JsonVal::Null) => Ok(None),
        Some(JsonVal::Num(n)) if *n >= 0.0 && n.fract() == 0.0 => Ok(Some(*n as u64)),
        Some(_) => Err(format!("\"{key}\" must be a whole number")),
    }
}

/// Our own folder is for its owner only. A folder that was there already keeps its rights unless
/// it carries our name, because `OTHERWORLD_CONFIG` can point into any folder.
fn make_private_dir(dir: &Path) -> Result<(), String> {
    if dir.as_os_str().is_empty() {
        return Ok(());
    }
    let new = !dir.exists();
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
        .create(dir)
        .map_err(|e| format!("I cannot make the folder {}: {e}", dir.display()))?;
    #[cfg(unix)]
    if new || dir.file_name().is_some_and(|n| n == "otherworld") {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("I cannot protect the folder {}: {e}", dir.display()))?;
    }
    #[cfg(not(unix))]
    let _ = new; // Windows: the person's own profile folder is private already.
    Ok(())
}

/// Write a file in one step: it is the old one or the new one, never half of it.
pub fn write_whole(path: &Path, bytes: &[u8], mode: u32) -> Result<(), String> {
    // A link (people who keep their settings in a git folder use them) stays a link.
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = real
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = real.with_file_name(format!(".{name}.{}.new", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    #[cfg(not(unix))]
    let _ = mode;
    let done = options
        .open(&tmp)
        .and_then(|mut f| f.write_all(bytes).and_then(|()| f.sync_all()))
        .and_then(|()| fs::rename(&tmp, &real));
    done.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("I cannot write {}: {e}", path.display())
    })
}

/// 32 random bytes in hex, from the system's own secure source.
pub fn new_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    secure_random(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(not(windows))]
fn secure_random(buf: &mut [u8]) -> Result<(), String> {
    use std::io::Read;
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(buf))
        .map_err(|e| format!("I cannot get random numbers from the system: {e}"))
}

#[cfg(windows)]
fn secure_random(buf: &mut [u8]) -> Result<(), String> {
    use std::ffi::c_void;
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(alg: *mut c_void, buf: *mut u8, len: u32, flags: u32) -> i32;
    }
    const USE_SYSTEM_PREFERRED_RNG: u32 = 2;
    // SAFETY: the pointer and the length are those of `buf`, and the call only fills it.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(format!(
            "I cannot get random numbers from the system: {status:#x}"
        ))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A folder for one test. It goes away when the test ends.
    pub struct Tmp(pub PathBuf);

    impl Tmp {
        pub fn new() -> Self {
            static N: AtomicU32 = AtomicU32::new(0);
            let n = N.fetch_add(1, Ordering::Relaxed);
            let dir = env::temp_dir().join(format!("otherworld-unit-{}-{n}", std::process::id()));
            fs::create_dir_all(&dir).unwrap();
            Tmp(fs::canonicalize(dir).unwrap())
        }

        pub fn places(&self) -> Places {
            let home = self.0.clone().into_os_string();
            let get = move |k: &str| (k == "OTHERWORLD_HOME").then(|| home.clone());
            Places::from_env(&get, Os::here()).unwrap()
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[cfg(unix)]
    fn places_with(vars: &[(&str, &str)], os: Os) -> Places {
        let get = |k: &str| {
            vars.iter()
                .find(|(n, _)| *n == k)
                .map(|(_, v)| OsString::from(v))
        };
        Places::from_env(&get, os).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn finds_the_settings_file_on_each_system() {
        let p = places_with(&[("HOME", "/home/sam")], Os::Linux);
        assert_eq!(
            p.config,
            Path::new("/home/sam/.config/otherworld/config.json")
        );
        assert_eq!(p.state, Path::new("/home/sam/.local/state/otherworld"));
        assert_eq!(p.bin, Path::new("/home/sam/.local/bin"));
        assert_eq!(p.worlds(), Path::new("/home/sam/.config/otherworld/worlds"));

        let p = places_with(
            &[("HOME", "/home/sam"), ("XDG_CONFIG_HOME", "/data/cfg")],
            Os::Mac,
        );
        assert_eq!(p.config, Path::new("/data/cfg/otherworld/config.json"));
        assert_eq!(
            p.state,
            Path::new("/home/sam/Library/Application Support/otherworld")
        );
        // The rule for XDG folders: a relative one is ignored.
        let p = places_with(
            &[("HOME", "/home/sam"), ("XDG_CONFIG_HOME", "cfg")],
            Os::Linux,
        );
        assert_eq!(
            p.config,
            Path::new("/home/sam/.config/otherworld/config.json")
        );

        let p = places_with(
            &[("USERPROFILE", "/u/sam"), ("APPDATA", "/u/sam/R")],
            Os::Windows,
        );
        assert_eq!(p.config, Path::new("/u/sam/R/otherworld/config.json"));
        assert_eq!(p.feeds(), Path::new("/u/sam/R/otherworld/feeds"));
        assert_eq!(p.bin, Path::new("/u/sam/AppData/Local/Programs/otherworld"));

        let everything = [
            ("HOME", "/home/sam"),
            ("XDG_CONFIG_HOME", "/data/cfg"),
            ("OTHERWORLD_HOME", "/tmp/try"),
            ("OTHERWORLD_PREFIX", "/opt/x"),
        ];
        let p = places_with(&everything, Os::Linux);
        assert_eq!(
            p.config,
            Path::new("/tmp/try/.config/otherworld/config.json")
        );
        assert_eq!(p.bin, Path::new("/opt/x"));
        let p = places_with(
            &[("HOME", "/home/sam"), ("OTHERWORLD_CONFIG", "/x/a.json")],
            Os::Linux,
        );
        assert_eq!(p.config, Path::new("/x/a.json"));
    }

    #[test]
    fn unknown_keys_and_the_order_survive_a_rewrite() {
        let text = r#"{ "note": "mine", "port": 9001, "later": {"a": [1, 2]}, "name": "Studio" }"#;
        let mut cfg = Config::parse(text).unwrap();
        assert_eq!((cfg.port, cfg.name.as_str()), (9001, "Studio"));
        cfg.port = 9002;
        cfg.token = Some("abc".to_string());
        let out = cfg.to_text();
        let keys: Vec<&str> = out
            .lines()
            .filter_map(|l| l.trim().split('"').nth(1))
            .collect();
        assert_eq!(keys[..4], ["note", "port", "later", "name"]);
        assert!(out.contains("\"port\": 9002"), "{out}");
        assert!(out.contains("\"later\": {\"a\":[1,2]}"), "{out}");
        let again = Config::parse(&out).unwrap();
        assert_eq!(again.token.as_deref(), Some("abc"));
        assert_eq!(again.to_text(), out);
        // A value that is taken away leaves the file.
        let mut less = again;
        less.token = None;
        assert!(!less.to_text().contains("token\": \"abc"));
    }

    #[test]
    fn says_what_is_wrong_in_a_hand_written_file() {
        let bad = |text: &str| Config::parse(text).unwrap_err();
        assert!(bad(r#"{"port": 99999}"#).contains("\"port\" must be a number from 1 to 65535"));
        assert!(bad(r#"{"port": "8880"}"#).contains("\"port\""));
        assert!(bad(r#"{"role": "boss"}"#).contains("\"main\" or \"helper\""));
        assert!(bad(r#"{"chime": "yes"}"#).contains("true or false"));
        assert!(bad("[1]").contains("one JSON object"));
        assert!(bad("{").contains("expected"));
        assert_eq!(
            Config::parse(r#"{"display": 2}"#)
                .unwrap()
                .display
                .as_deref(),
            Some("2")
        );
        assert_eq!(Config::parse("{}").unwrap().done_ttl_s, 1800);
        for (text, titles) in [
            ("{}", true),
            (r#"{"show_titles": null}"#, true),
            (r#"{"show_titles": false}"#, false),
        ] {
            let cfg = Config::parse(text).unwrap();
            assert_eq!((cfg.show_titles, cfg.show_text), (titles, false), "{text}");
            let again = Config::parse(&cfg.to_text()).unwrap();
            assert_eq!(again.show_titles, titles);
        }
    }

    #[test]
    fn saves_in_private_and_loads_again() {
        let tmp = Tmp::new();
        let places = tmp.places();
        assert!(Config::load(&places).unwrap().is_none());
        let cfg = Config {
            name: "Büro \"A\"".to_string(),
            token: Some(new_token().unwrap()),
            ..Config::default()
        };
        cfg.save(&places).unwrap();
        let back = Config::load(&places).unwrap().unwrap();
        assert_eq!(
            (back.name, back.token),
            (cfg.name.clone(), cfg.token.clone())
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&places.config), 0o600);
            assert_eq!(mode(places.config.parent().unwrap()), 0o700);
            // A folder with too many rights is corrected on the next save, the file too.
            let open = |p: &Path, m| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
            open(places.config.parent().unwrap(), 0o755);
            open(&places.config, 0o644);
            cfg.save(&places).unwrap();
            assert_eq!(mode(&places.config), 0o600);
            assert_eq!(mode(places.config.parent().unwrap()), 0o700);
        }
        let left = fs::read_dir(places.config.parent().unwrap())
            .unwrap()
            .count();
        assert_eq!(left, 1, "no temporary file stays behind");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_settings_file_stays_a_link_and_other_folders_keep_their_rights() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = Tmp::new();
        let mut places = tmp.places();
        let shared = tmp.0.join("dotfiles");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(shared.join("real.json"), "{}").unwrap();
        places.config = shared.join("link.json");
        std::os::unix::fs::symlink(shared.join("real.json"), &places.config).unwrap();
        Config {
            name: "A".into(),
            ..Config::default()
        }
        .save(&places)
        .unwrap();
        assert!(fs::symlink_metadata(&places.config)
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(fs::read_to_string(shared.join("real.json"))
            .unwrap()
            .contains("\"A\""));
        assert_eq!(
            fs::metadata(&shared).unwrap().permissions().mode() & 0o777,
            0o755
        );
    }

    #[test]
    fn tokens_are_long_and_never_the_same() {
        let (a, b) = (new_token().unwrap(), new_token().unwrap());
        assert_eq!(a.len(), 64);
        assert!(a.bytes().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn knows_its_own_address() {
        let mut c = Config {
            port: 9000,
            ..Config::default()
        };
        assert_eq!(
            (c.own_url().as_str(), c.network()),
            ("http://127.0.0.1:9000", false)
        );
        c.bind = WHOLE_NETWORK.to_string();
        assert_eq!(
            (c.own_url().as_str(), c.network()),
            ("http://127.0.0.1:9000", true)
        );
        assert!(c.needs_no_token());
        c.bind = "100.64.0.10".to_string();
        assert_eq!(
            (c.own_url().as_str(), c.network()),
            ("http://100.64.0.10:9000", true)
        );
        assert!(!c.needs_no_token());
        c.bind = "::1".to_string();
        assert_eq!(
            (c.own_url().as_str(), c.network()),
            ("http://[::1]:9000", false)
        );
    }
}
