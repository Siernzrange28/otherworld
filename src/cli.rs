//! The command line: which command, its options, and the help.

use std::env;
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use std::time::Duration;

use crate::agent::{run_agent, AgentConfig};
use crate::config::{is_only_here, Config, Places, Role, ONLY_HERE};
use crate::display;
use crate::hooks;
use crate::json::JsonVal;
use crate::link;
use crate::model::FleetConfig;
use crate::prove::run_prove;
use crate::server::{run_serve, ServeConfig, SourceMode, VERSION};
use crate::service::{self, Service};
use crate::setup;
use crate::sources::demo::DemoProfile;

const CAPROCK_URL: &str = "http://127.0.0.1:22776";

fn help() -> String {
    format!(
        "Otherworld {VERSION}
All your AI coding agents, on all your computers, as a living world on a spare screen.

Usage: otherworld <command> [options]

Start here
  setup        Answer a few questions. From then on it runs, also after a restart
  link         Add another computer, a tablet or a phone
  open         Put the world full screen on the spare screen

Every day
  status       Is it running, where, and what does it see
  start        Run in the background (also: stop, restart)
  displays     The screens of this computer
  uninstall    Stop it and undo what setup did

By hand
  serve        Run it in this terminal, with your own options
  agent        Send this computer's agents to the computer with the screen
  prove        Test the whole thing here, with made-up agents
  --demo       Look at it with made-up agents (also: --demo-calm, --demo-stale)

Without a command it runs in this terminal with your saved settings.
The options of a command: otherworld setup --help"
    )
}

const SERVE_HELP: &str = "otherworld serve: run it in this terminal

It starts from your saved settings. What you give here counts for this run only.

  --port <n>              Port (8880)
  --bind <address>        127.0.0.1 is this computer only, 0.0.0.0 is the network too
  --name <text>           What this computer is called
  --id <text>             Its id, when two computers have the same name
  --world <id>            The world to show first
  --chime                 A soft sound when an agent waits for you
  --show-text             Show text from prompts and replies

Who may look and send
  --token <secret>        For your other computers: send, look and open (or $OTHERWORLD_TOKEN)
  --view-token <secret>   For a tablet or phone: look, nothing else
  --public-read           Anybody who can reach the port may look. A website cannot

What it reads
  --source <where>        auto, local, caprock, mesh or demo (auto)
  --caprock-url <url>     A Caprock on this computer (http://127.0.0.1:22776)
  --feed <file>           One more JSON file with agents
  --done-ttl <seconds>    A finished chat stays \"done\" this long (1800)
  --needs-ttl <seconds>   A question nobody answers goes away after this (14400)
  --stale-after <seconds>    A silent computer is marked stale (30)
  --offline-after <seconds>  A silent computer is marked offline (180)

For people who change the page
  --web-dir <folder>      Serve the page from this folder
  --worlds-dir <folder>   Your own worlds
  --demo, --demo-calm, --demo-stale   Made-up agents";

const AGENT_HELP: &str =
    "otherworld agent: send this computer's agents to the computer with the screen

After \"setup --join\" it needs no options.

  --hub <url>             The other computer, such as http://100.64.0.10:8880
  --token <secret>        Its token (or $OTHERWORLD_TOKEN)
  --name <text>           What this computer is called
  --id <text>             Its id, when two computers have the same name
  --interval <seconds>    How often to send (3)
  --show-text             Send text from prompts and replies too
  --caprock-url <url>     Also read a Caprock on this computer
  --feed <file>           Also read a JSON file with agents
  --done-ttl <seconds>    A finished chat stays \"done\" this long (1800)
  --needs-ttl <seconds>   A question nobody answers goes away after this (14400)
  --once                  Send once and stop";

/// The words after the command. Takes `--name value` and `--name=value`.
pub struct Args {
    rest: std::vec::IntoIter<String>,
    /// The value of a `--name=value`, until somebody asks for it.
    glued: Option<String>,
    last: String,
}

impl Args {
    pub fn new(words: Vec<String>) -> Self {
        Self {
            rest: words.into_iter(),
            glued: None,
            last: String::new(),
        }
    }

    pub fn none() -> Self {
        Self::new(Vec::new())
    }

    pub fn flag(&mut self) -> Result<Option<String>, String> {
        if self.glued.is_some() {
            return Err(format!("{} takes no value", self.last));
        }
        let Some(word) = self.rest.next() else {
            return Ok(None);
        };
        self.last = match word.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                self.glued = Some(value.to_string());
                flag.to_string()
            }
            _ => word,
        };
        Ok(Some(self.last.clone()))
    }

    pub fn value(&mut self, flag: &str) -> Result<String, String> {
        let value = self.glued.take().or_else(|| {
            let next = self
                .rest
                .as_slice()
                .first()
                .filter(|v| !v.starts_with("--"))
                .cloned();
            next.inspect(|_| drop(self.rest.next()))
        });
        value
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("{flag} needs a value"))
    }

    pub fn number<T: FromStr>(&mut self, flag: &str) -> Result<T, String> {
        let value = self.value(flag)?;
        value
            .parse()
            .map_err(|_| format!("{flag} needs a number, not {value}"))
    }

    pub fn on_off(&mut self, flag: &str) -> Result<bool, String> {
        let value = self.value(flag)?;
        yes_or_no(&value).ok_or_else(|| format!("{flag} is on or off, not {value}"))
    }

    pub fn unknown(&self, command: &str, word: &str) -> String {
        format!("I do not know {word}. The options are in: otherworld {command} --help")
    }
}

/// `yes`, `no`, and the other ways people say it.
pub fn yes_or_no(word: &str) -> Option<bool> {
    match word.trim().to_lowercase().as_str() {
        "y" | "yes" | "on" | "true" | "1" | "ok" | "sure" => Some(true),
        "n" | "no" | "off" | "false" | "0" | "nope" => Some(false),
        _ => None,
    }
}

/// What both programs do.
pub fn run() -> ExitCode {
    let mut words: Vec<String> = env::args_os()
        .skip(1)
        .map(|w| w.to_string_lossy().into_owned())
        .collect();
    // The chat and hook readers look at HOME, so a test home counts for them too.
    if let Some(home) = env::var_os("OTHERWORLD_HOME").filter(|h| !h.is_empty()) {
        env::set_var("HOME", home);
    }
    let named = words.first().is_some_and(|w| !w.starts_with('-'));
    let command = if named {
        words.remove(0)
    } else {
        String::new()
    };
    if command == "hook" {
        // Claude Code runs this while the person works. It must never stand in the way.
        if let Err(e) = hooks::run_hook() {
            eprintln!("otherworld hook: {e}");
        }
        return ExitCode::SUCCESS;
    }
    let as_json = words.iter().any(|w| w == "--json");
    match dispatch(&command, words) {
        Ok(code) => ExitCode::from(code),
        Err(e) if as_json => {
            let say = vec![("ok", JsonVal::b(false)), ("error", JsonVal::s(e))];
            println!("{}", JsonVal::obj(say).to_json());
            ExitCode::from(1)
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn dispatch(command: &str, words: Vec<String>) -> Result<u8, String> {
    if command == "help" {
        println!(
            "{}",
            words.first().map_or_else(|| Ok(help()), |c| help_for(c))?
        );
        return Ok(0);
    }
    if words.iter().any(|w| matches!(w.as_str(), "-h" | "--help")) {
        println!("{}", help_for(command)?);
        return Ok(0);
    }
    if words
        .first()
        .is_some_and(|w| matches!(w.as_str(), "-v" | "-V" | "--version"))
    {
        println!("otherworld {VERSION}");
        return Ok(0);
    }
    let args = Args::new(words);
    match command {
        "setup" => setup::run_setup(args),
        "link" => link::run_link(args),
        "open" => display::run_open(args),
        "displays" => display::run_displays(args),
        "status" => service::run_status(args),
        "start" => service::run_start(args),
        "stop" => service::run_stop(args),
        "restart" => service::run_restart(args),
        "uninstall" => service::run_uninstall(args),
        "prove" => run_prove().map(|()| 0),
        "serve" => serve(args, Config::load(&Places::find()?)?),
        "agent" => agent(args, Config::load(&Places::find()?)?),
        "run" => {
            let places = Places::find()?;
            service::keep_log_small(&places);
            run_as_saved(args, &places)
        }
        "" => run_as_saved(args, &Places::find()?),
        other => Err(format!(
            "I do not know the command {other}. See: otherworld --help"
        )),
    }
}

fn help_for(command: &str) -> Result<String, String> {
    Ok(match command {
        "" => help(),
        "setup" => setup::SETUP_HELP.to_string(),
        "link" => link::LINK_HELP.to_string(),
        "open" => display::OPEN_HELP.to_string(),
        "displays" => display::DISPLAYS_HELP.to_string(),
        "status" => service::STATUS_HELP.to_string(),
        "start" | "stop" | "restart" => service::START_HELP.to_string(),
        "uninstall" => service::UNINSTALL_HELP.to_string(),
        "serve" | "run" => SERVE_HELP.to_string(),
        "agent" => AGENT_HELP.to_string(),
        "prove" => "otherworld prove: test the whole thing here, with made-up agents".to_string(),
        other => {
            return Err(format!(
                "I do not know the command {other}. See: otherworld --help"
            ))
        }
    })
}

/// What setup chose for this computer: show the world, or send its agents.
fn run_as_saved(args: Args, places: &Places) -> Result<u8, String> {
    let saved = Config::load(places)?;
    let is_helper = saved.as_ref().is_some_and(|c| c.role == Role::Helper);
    if is_helper && args.rest.as_slice().is_empty() {
        return agent(args, saved);
    }
    serve(args, saved)
}

fn secret(args: &mut Args, flag: &str) -> Result<Option<String>, String> {
    args.value(flag).map(|v| Some(v.trim().to_string()))
}

fn token_from_env() -> Option<String> {
    env::var("OTHERWORLD_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty())
}

fn serve(mut args: Args, saved: Option<Config>) -> Result<u8, String> {
    let places = Places::find()?;
    let me = service::command_name(&places);
    let first_time = saved.is_none();
    let saved = saved.unwrap_or_default();
    let mut cfg = ServeConfig {
        bind: saved.bind.clone(),
        port: saved.port,
        source: SourceMode::Auto,
        caprock_url: env::var("CAPROCK_URL").unwrap_or_else(|_| CAPROCK_URL.to_string()),
        host_id: saved.id.clone(),
        host_label: saved.name.clone(),
        token: token_from_env().or_else(|| saved.token.clone()),
        view_token: saved.view_token.clone(),
        public_read: saved.public_read,
        show_text: saved.show_text,
        show_titles: saved.show_titles,
        ui_world: saved.world.clone(),
        ui_chime: saved.chime,
        web_dir: None,
        worlds_dir: Some(places.worlds()),
        feeds_dir: Some(places.feeds()),
        feed_path: None,
        home_override: env::var_os("OTHERWORLD_HOME").map(|_| places.home.clone()),
        done_ttl_s: saved.done_ttl_s,
        fleet_cfg: FleetConfig::default(),
    };
    let (mut port, mut bind) = (None, None);
    while let Some(flag) = args.flag()? {
        let f = flag.as_str();
        match f {
            "--port" => port = Some(args.number(f)?),
            "--bind" => bind = Some(args.value(f)?),
            "--name" => cfg.host_label = args.value(f)?,
            "--id" => cfg.host_id = args.value(f)?,
            "--world" => cfg.ui_world = args.value(f)?,
            "--chime" => cfg.ui_chime = true,
            "--show-text" => cfg.show_text = true,
            "--token" => cfg.token = secret(&mut args, f)?,
            "--view-token" => cfg.view_token = secret(&mut args, f)?,
            "--public-read" => cfg.public_read = true,
            "--source" => cfg.source = source(&args.value(f)?)?,
            "--demo" => cfg.source = SourceMode::Demo(DemoProfile::Active),
            "--demo-calm" => cfg.source = SourceMode::Demo(DemoProfile::Calm),
            "--demo-stale" => cfg.source = SourceMode::Demo(DemoProfile::Stale),
            "--caprock-url" => cfg.caprock_url = args.value(f)?,
            "--feed" => cfg.feed_path = Some(PathBuf::from(args.value(f)?)),
            "--done-ttl" => cfg.done_ttl_s = args.number(f)?,
            "--needs-ttl" => cfg.fleet_cfg.needs_ttl_s = args.number(f)?,
            "--stale-after" => cfg.fleet_cfg.stale_after_s = args.number(f)?,
            "--offline-after" => cfg.fleet_cfg.offline_after_s = args.number(f)?,
            "--web-dir" => cfg.web_dir = Some(PathBuf::from(args.value(f)?)),
            "--worlds-dir" => cfg.worlds_dir = Some(PathBuf::from(args.value(f)?)),
            other => return Err(args.unknown("serve", other)),
        }
    }
    let demo = matches!(cfg.source, SourceMode::Demo(_));
    if demo {
        // Made-up agents are for this computer, next to a hub that may be running already.
        cfg.bind = ONLY_HERE.to_string();
        if port.is_none() {
            cfg.port = free_port(ONLY_HERE, cfg.port).unwrap_or(cfg.port);
        }
    }
    cfg.port = port.unwrap_or(cfg.port);
    cfg.bind = bind.unwrap_or(cfg.bind);
    if first_time && !demo {
        eprintln!(
            "No settings yet, so this runs with safe defaults, for this computer only. \
             A few easy questions set it up: {me} setup"
        );
    }
    // The settings of this run, for the window and for looking at ourselves.
    let mut shown = saved;
    (shown.bind, shown.port) = (cfg.bind.clone(), cfg.port);
    (shown.token, shown.view_token) = (cfg.token.clone(), cfg.view_token.clone());
    let on_ready = if demo {
        None
    } else {
        display::when_ready(&shown, &places)
    };
    run_serve(cfg, on_ready).map(|()| 0).map_err(|e| {
        let at = match e.strip_prefix("bind ") {
            None => return e,
            Some(own) if own.starts_with(&format!("{ONLY_HERE}:")) => ONLY_HERE,
            Some(_) => shown.bind.as_str(),
        };
        // It has let go of its port by now, so a port that is still taken is the reason.
        let again = TcpListener::bind((at, shown.port));
        if !again.is_err_and(|e| e.kind() == ErrorKind::AddrInUse) {
            return e;
        }
        if service::answers(&shown).is_none() {
            return format!(
                "port {} is taken by another program. To use another one now: --port <n>. \
                 For good: {me} setup --port <n>",
                shown.port
            );
        }
        let mut said = format!("it is running already, at {}/.", shown.own_url());
        if Service::here(&places).running() {
            said.push_str(&format!(" To stop it: {me} stop"));
        }
        said
    })
}

fn source(word: &str) -> Result<SourceMode, String> {
    Ok(match word {
        "auto" => SourceMode::Auto,
        "local" => SourceMode::Local,
        "caprock" => SourceMode::Caprock,
        "mesh" => SourceMode::Mesh,
        "demo" => SourceMode::Demo(DemoProfile::Active),
        _ => {
            return Err(format!(
                "--source is auto, local, caprock, mesh or demo, not {word}"
            ))
        }
    })
}

fn agent(mut args: Args, saved: Option<Config>) -> Result<u8, String> {
    let places = Places::find()?;
    let me = service::command_name(&places);
    let saved = saved.unwrap_or_default();
    let joined = saved.role == Role::Helper;
    let mut cfg = AgentConfig {
        hub_url: saved.hub_url.clone().filter(|_| joined).unwrap_or_default(),
        token: token_from_env()
            .or(saved.token.filter(|_| joined))
            .unwrap_or_default(),
        host_id: saved.id,
        host_label: saved.name,
        interval_s: 3,
        // A computer that joined reads what a hub would read by itself.
        caprock_url: joined
            .then(|| env::var("CAPROCK_URL").unwrap_or_else(|_| CAPROCK_URL.to_string())),
        feeds_dir: Some(places.feeds()),
        feed_path: None,
        needs_ttl_s: FleetConfig::default().needs_ttl_s,
        once: false,
        show_text: saved.show_text,
        show_titles: saved.show_titles,
        done_ttl_s: saved.done_ttl_s,
    };
    while let Some(flag) = args.flag()? {
        let f = flag.as_str();
        match f {
            "--hub" => cfg.hub_url = args.value(f)?,
            "--token" => cfg.token = secret(&mut args, f)?.unwrap_or_default(),
            "--name" => cfg.host_label = args.value(f)?,
            "--id" => cfg.host_id = args.value(f)?,
            "--interval" => cfg.interval_s = args.number(f)?,
            "--show-text" => cfg.show_text = true,
            "--caprock-url" => cfg.caprock_url = Some(args.value(f)?),
            "--feed" => cfg.feed_path = Some(PathBuf::from(args.value(f)?)),
            "--done-ttl" => cfg.done_ttl_s = args.number(f)?,
            "--needs-ttl" => cfg.needs_ttl_s = args.number(f)?,
            "--once" => cfg.once = true,
            other => return Err(args.unknown("agent", other)),
        }
    }
    if cfg.hub_url.trim().is_empty() || cfg.token.trim().is_empty() {
        return Err(format!(
            "agent needs --hub and --token. Easier: run \"otherworld link\" on the computer \
             with the screen, and then here: {me} setup --join <code>"
        ));
    }
    run_agent(cfg).map(|()| 0)
}

/// The first port from `start` on that nobody uses.
pub fn free_port(bind: &str, start: u16) -> Option<u16> {
    (0..100)
        .filter_map(|n| start.checked_add(n))
        .find(|port| is_free(bind, *port))
}

/// macOS lets two programs share a port when one listens to this computer only and the other to
/// everything. So both have to be free, and nobody may answer.
fn is_free(bind: &str, port: u16) -> bool {
    let here = SocketAddr::from(([127, 0, 0, 1], port));
    if TcpStream::connect_timeout(&here, Duration::from_millis(300)).is_ok() {
        return false;
    }
    let can = |host: &str| TcpListener::bind((host, port)).is_ok();
    can(ONLY_HERE) && (is_only_here(bind) || can(bind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Args {
        Args::new(line.split_whitespace().map(String::from).collect())
    }

    #[test]
    fn takes_values_in_both_ways() {
        let mut a = args("--name Studio --port=9000 --yes --hooks off --login=on");
        assert_eq!(a.flag().unwrap().as_deref(), Some("--name"));
        assert_eq!(a.value("--name").unwrap(), "Studio");
        assert_eq!(a.flag().unwrap().as_deref(), Some("--port"));
        assert_eq!(a.number::<u16>("--port").unwrap(), 9000);
        assert_eq!(a.flag().unwrap().as_deref(), Some("--yes"));
        assert_eq!(a.flag().unwrap().as_deref(), Some("--hooks"));
        assert!(!a.on_off("--hooks").unwrap());
        assert_eq!(a.flag().unwrap().as_deref(), Some("--login"));
        assert!(a.on_off("--login").unwrap());
        assert_eq!(a.flag().unwrap(), None);
    }

    #[test]
    fn says_what_is_wrong_with_an_option() {
        let mut a = args("--name --yes=1 --yes");
        a.flag().unwrap();
        assert_eq!(a.value("--name").unwrap_err(), "--name needs a value");
        assert_eq!(
            a.flag().unwrap().as_deref(),
            Some("--yes"),
            "the next option is not eaten"
        );
        assert_eq!(a.flag().unwrap_err(), "--yes takes no value");
        assert!(args("x9")
            .number::<u16>("--port")
            .unwrap_err()
            .contains("needs a number"));
        assert!(args("99999").number::<u16>("--port").is_err());
        assert!(args("maybe")
            .on_off("--hooks")
            .unwrap_err()
            .contains("on or off"));
        assert!(dispatch("dance", Vec::new())
            .unwrap_err()
            .contains("--help"));
        assert!(dispatch("status", vec!["--colour".to_string()])
            .unwrap_err()
            .contains("--colour"));
    }

    #[test]
    fn every_command_has_help() {
        let all = help();
        for command in [
            "setup",
            "link",
            "open",
            "status",
            "start",
            "stop",
            "restart",
            "displays",
            "uninstall",
            "serve",
            "agent",
            "prove",
        ] {
            assert!(all.contains(command), "{command}");
            assert!(
                help_for(command).unwrap().starts_with("otherworld "),
                "{command}"
            );
        }
        assert!(all.lines().all(|l| l.len() <= 100));
    }

    #[test]
    fn finds_the_next_free_port() {
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = taken.local_addr().unwrap().port();
        assert!(!is_free(ONLY_HERE, port));
        assert!(
            !is_free("0.0.0.0", port),
            "one that listens to this computer only counts too"
        );
        assert!(free_port(ONLY_HERE, port).is_some_and(|p| p > port));
        assert_eq!(
            free_port(ONLY_HERE, u16::MAX).filter(|p| *p != u16::MAX),
            None
        );
    }
}
