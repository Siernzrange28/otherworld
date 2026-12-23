//! `otherworld setup`: a few questions, and then it runs.
//!
//! First everything is asked and checked, and nothing is changed. Then all of it is changed in one
//! go, and when a step fails, what was there before is put back.

use std::env;
use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::Duration;

use crate::cli::{free_port, yes_or_no, Args};
use crate::config::{new_token, Config, Places, Role, ONLY_HERE, WHOLE_NETWORK};
use crate::display::{self, Display, Spare};
use crate::hooks::{self, HookChange};
use crate::json::JsonVal;
use crate::link::{self, JoinCode, Joined};
use crate::metrics::short_hostname;
use crate::model::FleetState;
use crate::server::VERSION;
use crate::service::{self, command_name, hands_off, Service};

pub const SETUP_HELP: &str = "otherworld setup: a few questions, and then it runs

Enter takes the answer in brackets. Run it again at any time to change an answer.

The answers as options, for scripts and agents
  --yes                 Ask nothing. Take the usual answer to all that is not given here
  --name <text>         What this computer is called
  --main                It shows the world
  --join <code>         It sends its agents to the computer that gave this code (see: link)
  --network on|off      Other computers, a tablet or a phone can connect
  --fullscreen on|off   Open the world on the spare screen at each login
  --display <n|name>    Which screen that is (see: displays)
  --hooks on|off        Exact alerts from Claude Code, through small hooks in its settings

More
  --login on|off        Start at each login (on)
  --titles on|off       Show the titles of chats. Off: the project and a number (on)
  --world <id>          The world to show first
  --port <n>            Port (8880)
  --new-token           New secrets. Other computers and tablets have to join again
  --json                One JSON object with everything it did and the next step

With --yes, the network and the hooks stay as they are. On a new computer that is off.
It ends with 0 when it worked, 1 when it failed (then nothing is changed), and 2 when there is
nobody to answer the questions.";

/// What the options say.
#[derive(Default)]
struct Wishes {
    yes: bool,
    json: bool,
    name: Option<String>,
    main: bool,
    join: Option<String>,
    network: Option<bool>,
    login: Option<bool>,
    fullscreen: Option<bool>,
    display: Option<String>,
    hooks: Option<bool>,
    titles: Option<bool>,
    world: Option<String>,
    port: Option<u16>,
    new_token: bool,
}

impl Wishes {
    fn read(mut args: Args) -> Result<Self, String> {
        let mut w = Wishes::default();
        while let Some(flag) = args.flag()? {
            let f = flag.as_str();
            match f {
                "--yes" | "-y" => w.yes = true,
                "--json" => w.json = true,
                "--name" => w.name = Some(tidy_name(&args.value(f)?).ok_or("--name is empty")?),
                "--main" => w.main = true,
                "--join" => w.join = Some(args.value(f)?),
                "--network" => w.network = Some(args.on_off(f)?),
                "--login" => w.login = Some(args.on_off(f)?),
                "--fullscreen" => w.fullscreen = Some(args.on_off(f)?),
                "--display" => w.display = Some(args.value(f)?),
                "--hooks" => w.hooks = Some(args.on_off(f)?),
                "--titles" => w.titles = Some(args.on_off(f)?),
                "--world" => w.world = Some(world_id(&args.value(f)?)?),
                "--port" => {
                    let port = args.number(f)?;
                    w.port = Some(port).filter(|p| *p > 0);
                    w.port.ok_or("--port is a number from 1 to 65535")?;
                }
                "--new-token" => w.new_token = true,
                other => return Err(args.unknown("setup", other)),
            }
        }
        if w.join.is_some() {
            w.fit_a_helper()?;
        }
        Ok(w)
    }

    /// Some options mean nothing on a computer that only sends. Better to say so than to drop them.
    fn fit_a_helper(&self) -> Result<(), String> {
        let only_main = [
            ("--main", self.main),
            ("--network on", self.network == Some(true)),
            ("--fullscreen on", self.fullscreen == Some(true)),
            ("--display", self.display.is_some()),
            ("--world", self.world.is_some()),
            ("--new-token", self.new_token),
        ];
        match only_main.iter().find(|(_, given)| *given) {
            Some((flag, _)) => Err(format!(
                "{flag} is for the computer that shows the world, and this one only sends its \
                 agents. To show the world here, use --main and not --join."
            )),
            None => Ok(()),
        }
    }
}

/// One line, no odd characters, not longer than fits on the screen.
fn tidy_name(text: &str) -> Option<String> {
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let name: String = words.join(" ").chars().take(40).collect();
    Some(name.trim_end().to_string()).filter(|n| !n.is_empty())
}

fn world_id(text: &str) -> Result<String, String> {
    let ok = text.len() <= 60
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if ok {
        Ok(text.to_string())
    } else {
        Err(format!("--world is a short id such as quest, not {text}"))
    }
}

/// What is true on this computer before anything is asked.
struct Facts {
    name: String,
    screens: Vec<Display>,
    /// Why the screens could not be seen.
    blind: Option<String>,
    /// There is a browser that can open on a screen we name.
    can_place: bool,
    claude: bool,
    hooks: bool,
    at_login: bool,
}

impl Facts {
    fn look(places: &Places) -> Self {
        let (screens, blind) = match display::list() {
            Ok(all) => (all, None),
            Err(why) => (Vec::new(), Some(why)),
        };
        Self {
            name: computer_name(),
            screens,
            blind,
            can_place: display::browser(places).can_place(),
            claude: places.home.join(".claude").is_dir(),
            hooks: hooks::claude_hooks_installed(&places.home),
            at_login: Service::here(places).at_login(),
        }
    }
}

/// The name people gave this computer, or else its network name.
fn computer_name() -> String {
    let given = if cfg!(target_os = "macos") {
        let out = Command::new("/usr/sbin/scutil")
            .args(["--get", "ComputerName"])
            .output();
        out.ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        None
    };
    given
        .and_then(|n| tidy_name(&n))
        .unwrap_or_else(short_hostname)
}

#[derive(Debug, PartialEq)]
struct Answers {
    name: String,
    role: Role,
    /// A helper that joins now. `None` with `Role::Helper`: it stays with the hub it has.
    joined: Option<Joined>,
    network: bool,
    fullscreen: bool,
    display: Option<String>,
    hooks: bool,
    login: bool,
}

/// The conversation. Tests put a text in place of the person.
struct Talk<'a> {
    input: &'a mut dyn BufRead,
    out: &'a mut dyn Write,
    /// Ask nothing: the usual answers count.
    auto: bool,
    asked: u8,
}

const STOPPED: &str = "stopped. Nothing was changed.";

impl Talk<'_> {
    fn say(&mut self, text: &str) {
        let _ = write!(self.out, "{text}");
        let _ = self.out.flush();
    }

    fn line(&mut self) -> Result<String, String> {
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(n) if n > 0 => Ok(line.trim().to_string()),
            _ => {
                self.say("\n");
                Err(STOPPED.to_string())
            }
        }
    }

    fn text(&mut self, question: &str, usual: &str) -> Result<String, String> {
        if self.auto {
            return Ok(usual.to_string());
        }
        self.asked += 1;
        self.say(&format!("\n{}. {question} [{usual}] ", self.asked));
        Ok(Some(self.line()?)
            .filter(|l| !l.is_empty())
            .unwrap_or_else(|| usual.to_string()))
    }

    fn yes_no(&mut self, question: &str, usual: bool) -> Result<bool, String> {
        if self.auto {
            return Ok(usual);
        }
        self.asked += 1;
        let choice = if usual { "Y/n" } else { "y/N" };
        self.say(&format!("\n{}. {question} [{choice}] ", self.asked));
        loop {
            let line = self.line()?;
            if line.is_empty() {
                return Ok(usual);
            }
            match yes_or_no(&line) {
                Some(answer) => return Ok(answer),
                None => self.say(&format!("   Please answer yes or no. [{choice}] ")),
            }
        }
    }
}

type JoinFn<'a> = &'a dyn Fn(&str) -> Result<Joined, String>;

/// Ask what the options do not say. Nothing is changed here.
fn ask(
    talk: &mut Talk,
    facts: &Facts,
    saved: Option<&Config>,
    wishes: &Wishes,
    join: JoinFn,
) -> Result<Answers, String> {
    let usual_name = saved.map(|c| c.name.clone()).filter(|n| !n.is_empty());
    let usual_name = usual_name.unwrap_or_else(|| facts.name.clone());
    let name = match &wishes.name {
        Some(name) => name.clone(),
        None => {
            let answer = talk.text("What should this computer be called?", &usual_name)?;
            tidy_name(&answer).unwrap_or(usual_name)
        }
    };
    let (role, joined) = ask_role(talk, saved, wishes, join)?;
    // A program that is set up already keeps what it has. A new one starts at login.
    let login = wishes.login.unwrap_or(saved.is_none() || facts.at_login);
    if role == Role::Helper {
        wishes.fit_a_helper()?;
        return Ok(Answers {
            name,
            role,
            joined,
            network: false,
            fullscreen: false,
            display: None,
            hooks: ask_hooks(talk, facts, saved, wishes)?,
            login,
        });
    }

    let network = match wishes.network {
        Some(on) => on,
        None => talk.yes_no(
            "Do you have agents on other computers, or want it on a tablet or phone too?\n   \
             Yes: on your own network, with a secret code. No: only this computer.",
            saved.is_some_and(Config::network),
        )?,
    };

    let chosen = match &wishes.display {
        // Without a desktop (over SSH) nobody can say which screens there are.
        Some(wanted) if facts.screens.is_empty() => Some(wanted.clone()),
        Some(wanted) => Some(display::remember(&facts.screens, wanted).ok_or_else(|| {
            let names: Vec<&str> = facts.screens.iter().map(|d| d.name.as_str()).collect();
            format!(
                "there is no screen \"{wanted}\". I see: {}",
                names.join(", ")
            )
        })?),
        None => saved.and_then(|c| c.display.clone()),
    };
    let before = saved.is_some_and(|c| c.open_on_start);
    let fullscreen = match (
        wishes.fullscreen,
        display::spare(&facts.screens, chosen.as_deref()),
    ) {
        (Some(on), _) => on,
        (None, Spare::Here(d)) if facts.can_place => talk.yes_no(
            &format!(
                "Open it full screen on the spare screen each time you log in?\n   \
                 The spare screen is {}, {}.",
                d.name,
                d.size()
            ),
            before || saved.is_none(),
        )?,
        _ => before,
    };
    Ok(Answers {
        name,
        role,
        joined: None,
        network,
        fullscreen,
        display: chosen,
        hooks: ask_hooks(talk, facts, saved, wishes)?,
        login,
    })
}

/// Show the world here, or send to the computer that does.
fn ask_role(
    talk: &mut Talk,
    saved: Option<&Config>,
    wishes: &Wishes,
    join: JoinFn,
) -> Result<(Role, Option<Joined>), String> {
    if let Some(code) = &wishes.join {
        return Ok((Role::Helper, Some(join(code)?)));
    }
    if wishes.main {
        return Ok((Role::Main, None));
    }
    let was_helper = saved.is_some_and(|c| c.role == Role::Helper);
    loop {
        let shows = talk.yes_no(
            "Is this the computer with the spare screen?\n   \
             Yes: it shows the world. No: it sends its agents to the one that does.",
            !was_helper,
        )?;
        if shows {
            return Ok((Role::Main, None));
        }
        if talk.auto {
            return Ok((Role::Helper, None));
        }
        talk.say("   On that computer, run \"otherworld link\" and copy the code it shows.\n");
        let hub = saved.filter(|_| was_helper).and_then(|c| c.hub_url.clone());
        let enter = match &hub {
            Some(url) => format!("Enter: keep {url}"),
            None => "Enter: go back".to_string(),
        };
        loop {
            talk.say(&format!("   Paste the code here ({enter}): "));
            let code = talk.line()?;
            if code.is_empty() {
                break;
            }
            match join(&code) {
                Ok(joined) => {
                    talk.say(&format!("   Found {}.\n", joined.hub));
                    return Ok((Role::Helper, Some(joined)));
                }
                Err(why) => talk.say(&format!("   {}\n", why.replace('\n', "\n   "))),
            }
        }
        if hub.is_some() {
            return Ok((Role::Helper, None));
        }
        talk.asked -= 1; // the same question again
    }
}

/// The last question, for both kinds of computer.
fn ask_hooks(
    talk: &mut Talk,
    facts: &Facts,
    saved: Option<&Config>,
    wishes: &Wishes,
) -> Result<bool, String> {
    if !facts.claude {
        return Ok(false);
    }
    if let Some(on) = wishes.hooks {
        return Ok(on);
    }
    // With nobody to read the question, Claude's settings are left alone.
    let usual = facts.hooks || (saved.is_none() && !talk.auto);
    talk.yes_no(
        "Get an exact alert when Claude Code waits for you?\n   \
         It adds small hooks to your Claude settings and keeps a backup.",
        usual,
    )
}

/// Everything setup did.
struct Done {
    cfg: Config,
    did: Vec<String>,
    notes: Vec<String>,
    running: bool,
    at_login: bool,
    hooks: bool,
    hub: Option<String>,
    program: PathBuf,
}

/// Change it all, or nothing.
fn apply(
    places: &Places,
    saved: Option<Config>,
    answers: Answers,
    wishes: &Wishes,
    facts: &Facts,
) -> Result<Done, String> {
    let service = Service::here(places);
    let mut touched = service::files_to_install(places);
    touched.push(places.config.clone());
    let before = service.remember(&touched);
    change(places, saved, answers, wishes, facts).map_err(|why| match service.put_back(&before) {
        Ok(()) => format!("{why}\nNothing was changed: everything is as it was before."),
        Err(e) => format!("{why}\nI could not put everything back as it was: {e}"),
    })
}

fn change(
    places: &Places,
    saved: Option<Config>,
    answers: Answers,
    wishes: &Wishes,
    facts: &Facts,
) -> Result<Done, String> {
    let (mut did, mut notes) = (Vec::new(), Vec::new());
    let was_open = saved
        .as_ref()
        .is_some_and(|c| c.role == Role::Main && c.network());
    let (mut cfg, mut fresh_secrets) = new_settings(saved, &answers, wishes)?;

    if !hands_off() {
        // Our own hub gives its port free before we look for one.
        Service::here(places).stop()?;
    }
    // When nothing may be stopped, our own hub can still be there, and that is fine.
    let is_ours = hands_off() && service::answers(&cfg).is_some();
    if cfg.role == Role::Main && !is_ours {
        let port = free_port(&cfg.bind, cfg.port)
            .ok_or_else(|| format!("no port from {} on is free", cfg.port))?;
        if port != cfg.port {
            let wait = Duration::from_secs(2);
            let twin = link::state_of(&cfg.own_url(), cfg.token.as_deref(), wait).is_ok();
            let who = if twin {
                "an Otherworld that was started by hand"
            } else {
                "another program"
            };
            notes.push(format!(
                "Port {} is taken by {who}, so it uses {port}.",
                cfg.port
            ));
            cfg.port = port;
            // The address is part of the code the other computers have.
            fresh_secrets |= cfg.network();
        }
    }

    if let Some(path) = service::install_program(places)? {
        did.push(format!("Copied the program to {}", path.display()));
    }
    let service = Service::here(places);
    cfg.save(places)?;
    did.push(format!("Saved the settings in {}", places.config.display()));

    service.write(answers.login)?;
    if hands_off() {
        notes.push("OTHERWORLD_NO_SERVICE is set, so nothing was started.".to_string());
    } else {
        service.start()?;
        service.wait_until_up(&cfg)?;
        did.push("Started it".to_string());
    }
    if answers.login {
        did.push("It starts at each login".to_string());
    } else {
        notes.push(format!(
            "It does not start at login. To start it: {} start",
            command_name(places)
        ));
    }
    // The last step that can fail. Claude Code writes this file too, so there is no way back that puts an old copy over it.
    let hooks = change_hooks(places, &service.program, &answers, facts, &mut did)?;
    if wishes.hooks == Some(true) && !facts.claude {
        notes.push("Claude Code is not on this computer, so there are no hooks to add.".into());
    }

    match cfg.role {
        // On a computer without a desktop there is nothing to see, and that is fine.
        Role::Main
            if facts
                .blind
                .as_ref()
                .is_some_and(|why| why.contains("xrandr")) =>
        {
            notes.extend(facts.blind.clone());
        }
        Role::Main => notes.extend(screen_notes(&cfg, facts)),
        Role::Helper if !hands_off() => notes.extend(wait_until_seen(&cfg)),
        Role::Helper => {}
    }
    if facts.screens.is_empty() && service.stops_at_logout() {
        notes.push("It stops when you log out here. To keep it on: loginctl enable-linger".into());
    }
    if was_open && !cfg.network() {
        notes.push("Other computers and tablets that were connected cannot reach it now.".into());
    } else if fresh_secrets {
        notes.push("Other computers and tablets that were connected have to join again.".into());
    }
    Ok(Done {
        running: !hands_off(),
        at_login: answers.login,
        hooks,
        hub: answers.joined.map(|j| j.hub),
        program: service.program.clone(),
        cfg,
        did,
        notes,
    })
}

/// The old settings with the new answers in them. Also tells whether connected computers lose
/// their way in.
fn new_settings(
    saved: Option<Config>,
    answers: &Answers,
    wishes: &Wishes,
) -> Result<(Config, bool), String> {
    let mut cfg = saved.unwrap_or_default();
    if cfg.role != answers.role {
        // The secrets of a helper belong to the other computer.
        cfg.token = None;
        cfg.view_token = None;
        cfg.hub_url = None;
    }
    cfg.role = answers.role;
    cfg.name = answers.name.clone();
    cfg.port = wishes.port.unwrap_or(cfg.port);
    cfg.open_on_start = answers.fullscreen;
    cfg.display = answers.display.clone();
    cfg.world = wishes.world.clone().unwrap_or(cfg.world);
    cfg.show_titles = wishes.titles.unwrap_or(cfg.show_titles);
    let mut lost = false;
    if cfg.role == Role::Main {
        if answers.network != cfg.network() {
            cfg.bind = if answers.network {
                WHOLE_NETWORK
            } else {
                ONLY_HERE
            }
            .to_string();
        }
        lost = wishes.new_token && cfg.token.is_some() && cfg.network();
        if wishes.new_token || (cfg.network() && cfg.token.is_none()) {
            cfg.token = Some(new_token()?);
        }
        if wishes.new_token || (cfg.network() && cfg.view_token.is_none()) {
            cfg.view_token = Some(new_token()?);
        }
    } else if let Some(joined) = &answers.joined {
        cfg.hub_url = Some(joined.url.clone());
        cfg.token = Some(joined.token.clone());
        cfg.view_token = None;
        cfg.bind = ONLY_HERE.to_string();
    }
    if cfg.id.is_empty() {
        let others = answers
            .joined
            .as_ref()
            .map(|j| j.computers.as_slice())
            .unwrap_or(&[]);
        cfg.id = own_id(&cfg.name, others);
    }
    Ok((cfg, lost))
}

/// The id stays when the name changes. Two computers with the same name must not share one, but a
/// computer that went away and comes back may have its old one.
fn own_id(name: &str, others: &[link::Seen]) -> String {
    let id = FleetState::normalize_id(name);
    let taken = |id: &str| others.iter().any(|o| o.id == id && o.status != "offline");
    if !taken(&id) {
        return id;
    }
    (2..)
        .map(|n| format!("{id}-{n}"))
        .find(|id| !taken(id))
        .unwrap_or(id)
}

fn change_hooks(
    places: &Places,
    program: &Path,
    answers: &Answers,
    facts: &Facts,
    did: &mut Vec<String>,
) -> Result<bool, String> {
    if answers.hooks {
        let change = hooks::install_claude_hooks(&places.home, program)
            .map_err(|e| format!("I could not add the hooks to the Claude settings: {e}"))?;
        if let HookChange::Changed { backup } = &change {
            did.push(format!(
                "Added the Claude hooks. The old settings are in {}",
                backup.display()
            ));
        }
        return Ok(!matches!(change, HookChange::NoClaude));
    }
    if facts.hooks {
        let change = hooks::remove_claude_hooks(&places.home)
            .map_err(|e| format!("I could not take the hooks out of the Claude settings: {e}"))?;
        if let HookChange::Changed { backup } = change {
            did.push(format!(
                "Took out the Claude hooks. A copy from before: {}",
                backup.display()
            ));
        }
    }
    Ok(false)
}

fn screen_notes(cfg: &Config, facts: &Facts) -> Option<String> {
    let spare = display::spare(&facts.screens, cfg.display.as_deref());
    match (cfg.open_on_start, spare) {
        (true, Spare::Here(d)) if facts.can_place => {
            Some(format!("The world opens on {} ({}).", d.name, d.size()))
        }
        (_, Spare::Here(d)) if !facts.can_place => Some(format!(
            "No browser here can open on {} by itself (Chrome, Edge, Brave, Chromium, Vivaldi and \
             Firefox can). Open {}/ there and press F.",
            d.name,
            cfg.own_url()
        )),
        (true, _) => Some(
            "No spare screen is connected now. When one is, the world opens there at login.".into(),
        ),
        _ => None,
    }
}

/// A helper is only done when its agents arrive.
fn wait_until_seen(cfg: &Config) -> Option<String> {
    let url = cfg.hub_url.clone().unwrap_or_default();
    let mut why = String::new();
    for _ in 0..12 {
        match link::state_of(&url, cfg.token.as_deref(), Duration::from_secs(3)) {
            Ok(state) => {
                let seen = link::computers(&state);
                if seen
                    .iter()
                    .any(|c| c.id == service::shown_id(cfg) && c.status == "ok")
                {
                    return None;
                }
                why = service::not_seen(&url);
            }
            Err(e) => why = format!("The computer with the screen ({url}): {e}."),
        }
        thread::sleep(Duration::from_secs(1));
    }
    Some(why)
}

fn nobody_here(me: &str, as_json: bool) -> u8 {
    let example = format!("{me} setup --yes --name \"Studio\"");
    if as_json {
        let say = JsonVal::obj(vec![
            ("ok", JsonVal::b(false)),
            (
                "error",
                JsonVal::s("There is nobody to answer the questions. Nothing was changed."),
            ),
            ("next", JsonVal::s(example)),
            ("options", JsonVal::s(format!("{me} setup --help"))),
        ]);
        println!("{}", say.to_json());
    } else {
        println!(
            "setup asks a few questions, and there is no terminal here to answer them. Nothing was \
             changed.\n\nGive the answers as options, and --yes for the rest:\n\n  \
             {example}\n      This computer shows the world\n  \
             {me} setup --yes --network on\n      The same, and other computers, a tablet or a \
             phone can connect\n  \
             {me} setup --yes --join <code>\n      It sends its agents to the computer that gave \
             the code\n\nAll options: {me} setup --help"
        );
    }
    2
}

/// `otherworld setup`
pub fn run_setup(args: Args) -> Result<u8, String> {
    let wishes = Wishes::read(args)?;
    let places = Places::find()?;
    let me = command_name(&places);
    if env::var_os("SUDO_USER").is_some() && service::user_id() == "0" {
        return Err("run setup as yourself, without sudo. It is for your own account.".to_string());
    }
    let auto = wishes.yes;
    if !auto && !io::stdin().is_terminal() {
        return Ok(nobody_here(&me, wishes.json));
    }
    let result = Config::load(&places).and_then(|saved| {
        let facts = Facts::look(&places);
        // With --json only the object goes to the output. The questions go next to it.
        let mut out: Box<dyn Write> = if wishes.json {
            Box::new(io::stderr())
        } else {
            Box::new(io::stdout())
        };
        let mut input = io::stdin().lock();
        let mut talk = Talk {
            input: &mut input,
            out: &mut out,
            auto,
            asked: 0,
        };
        if !auto {
            talk.say(&format!(
                "Otherworld {VERSION}. A few short questions. \
                 Enter takes the answer in brackets.\n"
            ));
        }
        let own = saved
            .as_ref()
            .filter(|c| c.role == Role::Main)
            .and_then(|c| c.token.clone());
        let join = |pasted: &str| {
            let code = JoinCode::decode(pasted)?;
            if own.as_ref() == Some(&code.token) {
                let why = "This code comes from this very computer. Use it on the other one.";
                return Err(why.into());
            }
            link::join(&code)
        };
        let answers = ask(&mut talk, &facts, saved.as_ref(), &wishes, &join)?;
        if !auto {
            talk.say("\nOne moment.\n");
        }
        apply(&places, saved, answers, &wishes, &facts)
    });
    // Look again: setup may just have put the program in its place.
    let me = command_name(&places);
    match result {
        Ok(done) if wishes.json => {
            println!("{}", done_json(&done, &places, &me).to_json());
            Ok(0)
        }
        Ok(done) => {
            print!("{}", done_text(&done, &me));
            Ok(0)
        }
        Err(e) => Err(e),
    }
}

/// The one thing to do now.
fn next_step(done: &Done, me: &str) -> String {
    match (done.cfg.role, done.running) {
        (_, false) => format!("{me} start"),
        (Role::Helper, _) => format!("{me} status"),
        (Role::Main, _) if done.cfg.network() => format!("{me} link"),
        (Role::Main, _) => format!("{me} open"),
    }
}

fn done_json(done: &Done, places: &Places, me: &str) -> JsonVal {
    let cfg = &done.cfg;
    let list = |all: &[String]| JsonVal::Arr(all.iter().map(JsonVal::s).collect());
    let maybe = |v: &Option<String>| v.as_deref().map_or(JsonVal::Null, JsonVal::s);
    let is_main = cfg.role == Role::Main;
    JsonVal::obj(vec![
        ("ok", JsonVal::b(true)),
        ("running", JsonVal::b(done.running)),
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
        (
            "port",
            if is_main {
                JsonVal::u(cfg.port.into())
            } else {
                JsonVal::Null
            },
        ),
        ("network", JsonVal::b(cfg.network())),
        ("sends_to", maybe(&cfg.hub_url)),
        ("starts_at_login", JsonVal::b(done.at_login)),
        ("opens_on_spare_screen", JsonVal::b(cfg.open_on_start)),
        ("display", maybe(&cfg.display)),
        ("hooks", JsonVal::b(done.hooks)),
        ("world", JsonVal::s(&cfg.world)),
        ("program", JsonVal::s(done.program.to_string_lossy())),
        ("settings_file", JsonVal::s(places.config.to_string_lossy())),
        ("did", list(&done.did)),
        ("notes", list(&done.notes)),
        ("next", JsonVal::s(next_step(done, me))),
        ("add_a_computer", JsonVal::s(format!("{me} link"))),
        ("undo", JsonVal::s(format!("{me} uninstall"))),
    ])
}

fn done_text(done: &Done, me: &str) -> String {
    let cfg = &done.cfg;
    let mut out = String::from("\n");
    let login = if done.at_login {
        ", and it starts by itself at each login"
    } else {
        ""
    };
    let mut rows: Vec<(&str, String)> = Vec::new();
    if cfg.role == Role::Helper {
        let hub = done
            .hub
            .as_deref()
            .unwrap_or("the computer with the screen");
        let state = if done.running {
            "It is running"
        } else {
            "It is set up"
        };
        out.push_str(&format!(
            "{state}: this computer sends its agents to {hub}{login}.\n"
        ));
        rows.push((
            "Add another computer",
            format!("run \"otherworld link\" on {hub}"),
        ));
    } else {
        let state = if done.running {
            "Otherworld is running"
        } else {
            "It is set up"
        };
        out.push_str(&format!("{state}{login}.\n"));
        rows.push(("Look at it", format!("{}/", cfg.own_url())));
        rows.push(("Full screen", format!("{me} open")));
        rows.push(("Add a computer, tablet or phone", format!("{me} link")));
    }
    for note in &done.notes {
        out.push_str(&format!("{note}\n"));
    }
    rows.push(("See how it is", format!("{me} status")));
    rows.push(("Take it out again", format!("{me} uninstall")));
    out.push('\n');
    let wide = rows.iter().map(|(what, _)| what.len()).max().unwrap_or(0);
    for (what, how) in rows {
        out.push_str(&format!("  {what:<wide$}   {how}\n"));
    }
    out
}

/// Asked by `uninstall`. Without a terminal the settings stay.
pub fn ask_to_remove_settings(file: &Path) -> bool {
    if !io::stdin().is_terminal() {
        return false;
    }
    let (mut input, mut out) = (io::stdin().lock(), io::stdout());
    let mut talk = Talk {
        input: &mut input,
        out: &mut out,
        auto: false,
        asked: 0,
    };
    talk.say(&format!(
        "Remove your settings too? They are in {}. [y/N] ",
        file.display()
    ));
    talk.line()
        .ok()
        .and_then(|line| yes_or_no(&line))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        let screen = |name: &str, x, w, h, main| Display {
            name: name.into(),
            x,
            y: 0,
            w,
            h,
            main,
        };
        Facts {
            name: "studio".to_string(),
            screens: vec![
                screen("Built-in screen", 0, 1440, 900, true),
                screen("LG HDR 4K", 1440, 2560, 1440, false),
            ],
            blind: None,
            can_place: true,
            claude: true,
            hooks: false,
            at_login: false,
        }
    }

    fn wishes(line: &str) -> Wishes {
        Wishes::read(Args::new(
            line.split_whitespace().map(String::from).collect(),
        ))
        .unwrap()
    }

    fn joined() -> Joined {
        Joined {
            url: "http://100.64.0.10:8880".to_string(),
            token: "theirs".to_string(),
            hub: "Studio Mac".to_string(),
            computers: Vec::new(),
        }
    }

    /// Play a person who types `typed`. Gives the answers and what was on the screen.
    fn play(
        facts: &Facts,
        saved: Option<&Config>,
        flags: &str,
        typed: &str,
    ) -> (Result<Answers, String>, String) {
        let wishes = wishes(flags);
        let (mut input, mut out) = (typed.as_bytes(), Vec::new());
        let mut talk = Talk {
            input: &mut input,
            out: &mut out,
            auto: wishes.yes,
            asked: 0,
        };
        let join = |code: &str| match code {
            "ck1.good" => Ok(joined()),
            _ => Err("That is not a join code.".to_string()),
        };
        let answers = ask(&mut talk, facts, saved, &wishes, &join);
        (answers, String::from_utf8(out).unwrap())
    }

    #[test]
    fn enter_five_times_is_enough() {
        let (answers, screen) = play(&facts(), None, "", "\n\n\n\n\n");
        let want = Answers {
            name: "studio".to_string(),
            role: Role::Main,
            joined: None,
            network: false,
            fullscreen: true,
            display: None,
            hooks: true,
            login: true,
        };
        assert_eq!(answers.unwrap(), want);
        assert!(
            screen.contains("1. What should this computer be called? [studio]"),
            "{screen}"
        );
        assert!(
            screen.contains("2. Is this the computer with the spare screen?"),
            "{screen}"
        );
        assert!(
            screen.contains("The spare screen is LG HDR 4K, 2560 x 1440. [Y/n]"),
            "{screen}"
        );
        assert!(
            screen.contains("5. Get an exact alert when Claude Code waits"),
            "{screen}"
        );
        assert!(
            !screen.contains("6."),
            "never more than five questions: {screen}"
        );
        assert!(
            screen.lines().all(|l| l.chars().count() <= 80),
            "fits a small window: {screen}"
        );
    }

    #[test]
    fn asks_only_what_matters_here() {
        let mut plain = facts();
        plain.screens.truncate(1);
        plain.claude = false;
        let (answers, screen) = play(&plain, None, "", " Büro \nyes\nY\n");
        let answers = answers.unwrap();
        assert_eq!((answers.name.as_str(), answers.network), ("Büro", true));
        assert_eq!((answers.fullscreen, answers.hooks), (false, false));
        assert!(!screen.contains("4."), "{screen}");
        // With Safari alone nothing can open on the spare screen by itself.
        let mut safari = facts();
        safari.can_place = false;
        assert!(!play(&safari, None, "", "\n\n\n\n")
            .1
            .contains("full screen"));
    }

    #[test]
    fn options_answer_questions() {
        let flags = "--name Desk --main --network on --fullscreen off --hooks off --login off";
        let (answers, screen) = play(&facts(), None, flags, "");
        let answers = answers.unwrap();
        assert_eq!(screen, "");
        assert_eq!((answers.name.as_str(), answers.role), ("Desk", Role::Main));
        assert!(answers.network && !answers.fullscreen && !answers.hooks && !answers.login);
        let (answers, screen) = play(&facts(), None, "--main --network off", "Den\nno\nno\n");
        assert_eq!(answers.unwrap().name, "Den");
        assert!(screen.contains("2. Open it full screen") && screen.contains("3. Get an exact"));
    }

    #[test]
    fn yes_leaves_the_network_and_claude_alone() {
        let (answers, screen) = play(&facts(), None, "--yes", "");
        let answers = answers.unwrap();
        assert_eq!(screen, "");
        assert!(!answers.network && !answers.hooks);
        assert!(answers.fullscreen && answers.login);
        assert!(
            play(&facts(), None, "--yes --hooks on --network on", "")
                .0
                .unwrap()
                .hooks
        );
        // On a computer that is set up, --yes keeps what is there.
        let saved = Config {
            bind: WHOLE_NETWORK.into(),
            name: "Old".into(),
            ..Config::default()
        };
        let mut now = facts();
        now.hooks = true;
        let answers = play(&now, Some(&saved), "--yes", "").0.unwrap();
        assert_eq!(answers.name, "Old");
        assert!(answers.network && answers.hooks);
        assert!(!answers.fullscreen && !answers.login);
    }

    #[test]
    fn the_second_time_shows_the_answers_of_the_first() {
        let saved = Config {
            name: "Den".to_string(),
            bind: WHOLE_NETWORK.to_string(),
            display: Some("LG HDR 4K".to_string()),
            ..Config::default()
        };
        let (answers, screen) = play(&facts(), Some(&saved), "", "\n\n\n\n\n");
        let answers = answers.unwrap();
        assert!(screen.contains("called? [Den]"), "{screen}");
        assert!(screen.contains("only this computer. [Y/n]"), "{screen}");
        assert!(screen.contains("2560 x 1440. [y/N]"), "{screen}");
        assert!(screen.contains("keeps a backup. [y/N]"), "{screen}");
        assert_eq!(answers.display.as_deref(), Some("LG HDR 4K"));
        assert!(answers.network && !answers.fullscreen && !answers.hooks);
    }

    #[test]
    fn a_helper_joins_with_a_code() {
        // A wrong code, then the right one.
        let (answers, screen) = play(&facts(), None, "", "Laptop\nn\nck1.bad\nck1.good\nn\n");
        let answers = answers.unwrap();
        assert_eq!(
            (answers.role, answers.joined),
            (Role::Helper, Some(joined()))
        );
        assert!(!answers.hooks && !answers.fullscreen && !answers.network);
        assert!(
            screen.contains("run \"otherworld link\" and copy the code"),
            "{screen}"
        );
        assert!(screen.contains("   That is not a join code.\n"), "{screen}");
        assert!(
            screen.contains("Found Studio Mac.\n\n3. Get an exact alert"),
            "{screen}"
        );

        // No code at hand: Enter goes back to the question.
        let (answers, screen) = play(&facts(), None, "", "Laptop\nno\n\nyes\n\n\n\n");
        assert_eq!(answers.unwrap().role, Role::Main);
        assert_eq!(
            screen.matches("2. Is this the computer").count(),
            2,
            "{screen}"
        );

        assert_eq!(
            play(&facts(), None, "--yes --join ck1.good", "")
                .0
                .unwrap()
                .role,
            Role::Helper
        );
        assert!(play(&facts(), None, "--yes --join ck1.bad", "").0.is_err());

        // It is a helper already: Enter keeps that.
        let saved = Config {
            role: Role::Helper,
            name: "Laptop".to_string(),
            hub_url: Some("http://100.64.0.10:8880".to_string()),
            ..Config::default()
        };
        let (answers, screen) = play(&facts(), Some(&saved), "", "\n\n\n\n");
        let answers = answers.unwrap();
        assert_eq!((answers.role, answers.joined), (Role::Helper, None));
        assert!(
            screen.contains("Enter: keep http://100.64.0.10:8880"),
            "{screen}"
        );
        assert_eq!(
            play(&facts(), Some(&saved), "--yes", "").0.unwrap().role,
            Role::Helper
        );
        // What only the other computer can do is not dropped in silence.
        let why = play(&facts(), Some(&saved), "--yes --network on", "")
            .0
            .unwrap_err();
        assert!(
            why.contains("--network on is for") && why.contains("use --main"),
            "{why}"
        );
        let main = play(&facts(), Some(&saved), "--yes --network on --main", "")
            .0
            .unwrap();
        assert_eq!((main.role, main.network), (Role::Main, true));
    }

    #[test]
    fn an_unclear_answer_is_asked_again_and_an_end_stops() {
        let (answers, screen) = play(&facts(), None, "", "\nperhaps\nyes\n\n\n\n");
        assert_eq!(answers.unwrap().role, Role::Main);
        assert_eq!(screen.matches("Please answer yes or no.").count(), 1);
        assert_eq!(play(&facts(), None, "", "Den\n").0.unwrap_err(), STOPPED);
    }

    #[test]
    fn a_screen_is_chosen_by_number_or_name() {
        let chosen = |flags: &str| play(&facts(), None, flags, "").0.map(|a| a.display);
        assert_eq!(
            chosen("--yes --display 2").unwrap().as_deref(),
            Some("LG HDR 4K")
        );
        assert_eq!(
            chosen("--yes --display lg").unwrap().as_deref(),
            Some("LG HDR 4K")
        );
        let why = chosen("--yes --display Sony").unwrap_err();
        assert!(why.contains("I see: Built-in screen, LG HDR 4K"), "{why}");
    }

    #[test]
    fn options_that_do_not_fit_are_refused() {
        let read = |line: &str| {
            Wishes::read(Args::new(
                line.split_whitespace().map(String::from).collect(),
            ))
            .err()
        };
        assert!(read("--join x --network on")
            .unwrap()
            .contains("--network on is for the computer"));
        assert!(read("--join x --main").unwrap().contains("--main"));
        assert_eq!(
            read("--join x --network off --fullscreen=off --login on --titles off"),
            None
        );
        assert!(read("--world ../x").unwrap().contains("short id"));
        assert!(read("--port 0").unwrap().contains("1 to 65535"));
        assert!(read("--nmae x").unwrap().contains("--nmae"));
    }

    fn answers(role: Role, network: bool, joined: Option<Joined>) -> Answers {
        Answers {
            name: "Den Mac".to_string(),
            role,
            joined,
            network,
            fullscreen: false,
            display: None,
            hooks: false,
            login: true,
        }
    }

    #[test]
    fn titles_stay_off_until_a_person_wants_them_back() {
        let mut saved = None;
        for (flags, on) in [
            ("", true),
            ("--titles off", false),
            ("", false),
            ("--titles on", true),
        ] {
            let role = answers(Role::Main, false, None);
            let (cfg, _) = new_settings(saved, &role, &wishes(flags)).unwrap();
            assert_eq!(cfg.show_titles, on, "{flags}");
            saved = Some(cfg);
        }
    }

    #[test]
    fn secrets_stay_until_a_person_asks_for_new_ones() {
        let make = |saved: Option<Config>, a: &Answers, flags: &str| {
            new_settings(saved, a, &wishes(flags)).unwrap()
        };
        let (alone, _) = make(None, &answers(Role::Main, false, None), "");
        assert_eq!(
            (alone.bind.as_str(), &alone.token, alone.id.as_str()),
            (ONLY_HERE, &None, "den-mac")
        );

        let (first, lost) = make(Some(alone), &answers(Role::Main, true, None), "");
        assert_eq!((first.bind.as_str(), lost), (WHOLE_NETWORK, false));
        let token = first.token.clone().unwrap();
        assert_eq!(token.len(), 64);
        assert_ne!(first.view_token.as_ref(), Some(&token));

        // Again, off, and on again: the same secrets.
        let (again, _) = make(Some(first.clone()), &answers(Role::Main, true, None), "");
        assert_eq!(
            (&again.token, &again.view_token),
            (&first.token, &first.view_token)
        );
        let (off, _) = make(Some(again), &answers(Role::Main, false, None), "");
        assert_eq!((off.bind.as_str(), &off.token), (ONLY_HERE, &first.token));
        let (new, lost) = make(
            Some(first.clone()),
            &answers(Role::Main, true, None),
            "--new-token",
        );
        assert!(lost && new.token != first.token && new.view_token != first.view_token);

        // An address somebody wrote by hand stays.
        let by_hand = Config {
            bind: "100.64.0.10".to_string(),
            ..first.clone()
        };
        let (kept, _) = make(Some(by_hand), &answers(Role::Main, true, None), "");
        assert_eq!(kept.bind, "100.64.0.10");

        // A helper has the secret of the other computer, and loses it when it shows the world.
        let (helper, _) = make(
            Some(first),
            &answers(Role::Helper, false, Some(joined())),
            "",
        );
        assert_eq!(helper.token.as_deref(), Some("theirs"));
        assert_eq!(
            (helper.view_token.as_ref(), helper.network()),
            (None, false)
        );
        let (main, _) = make(Some(helper), &answers(Role::Main, true, None), "");
        assert_eq!(main.hub_url, None);
        assert_ne!(main.token.as_deref(), Some("theirs"));
    }

    #[test]
    fn two_computers_with_one_name_get_two_ids() {
        let seen = |id: &str, status: &str| link::Seen {
            id: id.to_string(),
            name: "x".to_string(),
            status: status.to_string(),
        };
        assert_eq!(own_id("MacBook Pro", &[]), "macbook-pro");
        let others = [seen("macbook-pro", "ok"), seen("macbook-pro-2", "stale")];
        assert_eq!(own_id("MacBook Pro", &others), "macbook-pro-3");
        assert_eq!(
            own_id("MacBook Pro", &[seen("macbook-pro", "offline")]),
            "macbook-pro"
        );
    }

    #[test]
    fn a_name_is_one_tidy_line() {
        assert_eq!(tidy_name("  Den \t Mac\u{7}\n").as_deref(), Some("Den Mac"));
        assert_eq!(tidy_name(" \n"), None);
        assert_eq!(tidy_name(&"ü".repeat(60)).unwrap().chars().count(), 40);
    }

    #[test]
    fn the_end_says_what_runs_where_and_how_to_undo_it() {
        let mut done = Done {
            cfg: Config {
                name: "Den".into(),
                ..Config::default()
            },
            did: Vec::new(),
            notes: vec!["Port 8880 is taken by another program, so it uses 8881.".to_string()],
            running: true,
            at_login: true,
            hooks: false,
            hub: None,
            program: "/bin/otherworld".into(),
        };
        let text = done_text(&done, "otherworld");
        for part in [
            "is running, and it starts by itself at each login.",
            "http://127.0.0.1:8880/",
            "it uses 8881",
            "otherworld link",
            "Take it out again",
            "otherworld uninstall",
        ] {
            assert!(text.contains(part), "{part} is not in: {text}");
        }
        done.cfg.role = Role::Helper;
        done.hub = Some("Studio Mac".to_string());
        assert!(done_text(&done, "c").contains("sends its agents to Studio Mac"));
        let tmp = crate::config::tests::Tmp::new();
        let json = done_json(&done, &tmp.places(), "c");
        assert_eq!(
            json.get("undo").and_then(JsonVal::as_str),
            Some("c uninstall")
        );
        assert!(!json.to_json().contains("token"));
    }
}
