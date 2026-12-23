//! Setup from the outside: the real program, in a home folder of its own. No test touches the real
//! home folder, a real browser, or the login items of the computer it runs on.
#![cfg(unix)]

mod common;

use std::fs;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread;
use std::time::Duration;

use common::{get, text_of, wait_for, write_program, Computer, Running, PROGRAM};

const TWO_SCREENS: &str = "\
Screen 0: minimum 320 x 200, current 2944 x 1080, maximum 16384 x 16384
eDP-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 309mm x 174mm
   1920x1080     60.02*+
HDMI-1 connected 1024x600+1920+0 (normal left inverted right x axis y axis) 154mm x 86mm
   1024x600      59.82*+";

#[test]
fn writes_everything_and_starts_nothing_when_told_so() {
    let pc = Computer::new()
        .with("OTHERWORLD_NO_SERVICE", "1")
        .with("OTHERWORLD_SERVICE", "launchd");
    fs::create_dir(pc.home.join(".claude")).unwrap();
    let said = pc.setup("--name Den").ok(&[
        "\"ok\":true",
        "\"running\":false",
        "\"role\":\"main\"",
        "\"name\":\"Den\"",
        "\"id\":\"den\"",
        "\"network\":false",
        "\"hooks\":false",
        "\"starts_at_login\":true",
    ]);

    let plist = pc
        .home
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", pc.label));
    let text = fs::read_to_string(&plist).unwrap();
    // It runs from where it is installed, and never from the folder it was built in.
    assert!(
        text.contains(&format!("<string>{}</string>", pc.installed().display())),
        "{text}"
    );
    assert!(pc.installed().is_file());
    let undo = format!("'{}' uninstall", pc.installed().display());
    assert_eq!(text_of(&said.out, "undo"), undo);
    let mode = |p| fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(pc.config()), 0o600);
    assert_eq!(mode(pc.config().parent().unwrap().to_path_buf()), 0o700);
    assert!(!pc.home.join(".claude/settings.json").exists());
    assert!(pc.processes().is_empty());
    pc.status()
        .ends(3, &["\"set_up\":true", "\"running\":false", "\"next\":\""]);

    pc.run("uninstall --yes").ok(&[
        "does not start at login any more",
        "settings are still here",
    ]);
    assert_eq!(
        pc.names(),
        [".config/otherworld/config.json", ".local/bin/otherworld"]
    );
    pc.left_the_real_home_alone();
}

#[test]
fn runs_in_the_background_until_it_is_undone() {
    let pc = Computer::new();
    let claude = pc.home.join(".claude/settings.json");
    fs::create_dir(claude.parent().unwrap()).unwrap();
    fs::write(&claude, "{\"model\":\"opus\"}").unwrap();

    let said = pc
        .setup("--name Den --hooks on")
        .ok(&["\"running\":true", "\"hooks\":true"]);
    let address = text_of(&said.out, "address");
    pc.status().ok(&[
        "\"running\":true",
        &format!("\"address\":\"{address}\""),
        "\"computers\":[{\"id\":\"den\",\"name\":\"Den\",\"status\":\"ok\"}]",
        "\"starts_at_login\":true",
        "\"hooks\":true",
        "\"spare_screen\":null",
        "\"problem\":null",
    ]);
    assert!(fs::read_to_string(&claude)
        .unwrap()
        .contains(".local/bin/otherworld"));

    pc.run("start").ok(&["It is running already"]);
    pc.run("stop")
        .ok(&["Stopped. It starts again at the next login"]);
    pc.status().ends(3, &["\"running\":false"]);
    assert!(pc.processes().is_empty());
    pc.run("start").ok(&["Started.", &address]);
    pc.run("restart").ok(&["Started."]);

    // Again, with one other answer. The rest stays.
    pc.run("setup --yes --json --name Office").ok(&[
        "\"name\":\"Office\"",
        "\"id\":\"den\"",
        &format!("\"address\":\"{address}\""),
        "\"hooks\":true",
    ]);
    pc.run("status")
        .ok(&["is running", "Office, shows the world", "starts by itself"]);

    pc.run("uninstall --remove-settings")
        .ok(&["Stopped", "login", "hooks", "settings", "delete"]);
    assert!(pc.processes().is_empty());
    let settings = fs::read_to_string(&claude).unwrap();
    assert!(
        settings.contains("opus") && !settings.contains("otherworld"),
        "{settings}"
    );
    let left = pc.names();
    let known = |n: &String| n == ".local/bin/otherworld" || n.starts_with(".claude/");
    assert!(left.iter().all(known), "{left:?}");
    pc.run("uninstall").ok(&["There was nothing to undo."]);
    pc.left_the_real_home_alone();
}

#[test]
fn asks_nobody_when_nobody_is_there() {
    let pc = Computer::new();
    pc.run("setup")
        .ends(2, &["Nothing was changed", "setup --yes --join <code>"]);
    pc.run("setup --name Den --json")
        .ends(2, &["\"ok\":false", "setup --yes"]);
    pc.run("status").ends(3, &["not running", "not set up yet"]);
    pc.run("start").ends(1, &["not set up yet"]);
    assert!(pc.names().is_empty());
    pc.left_the_real_home_alone();
}

/// A computer that shows the world to others too, and what `link` says there.
fn hub_and_line() -> (Computer, String) {
    let hub = Computer::new();
    hub.setup("--name Studio --network on")
        .ok(&["\"network\":true"]);
    let said = hub
        .run("link")
        .ok(&["like a password", "On a tablet or phone", "/#t="]);
    let line = said
        .out
        .lines()
        .find(|l| l.contains("--join ck1."))
        .unwrap()
        .trim();
    (hub, line.strip_prefix("otherworld ").unwrap().to_string())
}

#[test]
fn a_second_computer_joins() {
    let (hub, line) = hub_and_line();
    let laptop = Computer::new();
    laptop
        .run("setup --yes --join ck1.bm90IGl0")
        .ends(1, &["not complete"]);
    laptop
        .run("setup --yes --join hello")
        .ends(1, &["not a join code"]);
    assert!(laptop.names().is_empty(), "a wrong code changes nothing");

    laptop
        .run(&format!("{line} --yes --json --name Laptop"))
        .ok(&[
            "\"role\":\"helper\"",
            "\"sends_to\":\"http://127.0.0.1:",
            "\"notes\":[]",
        ]);
    hub.status()
        .ok(&["\"id\":\"laptop\",\"name\":\"Laptop\",\"status\":\"ok\""]);
    laptop.status().ok(&[
        "\"role\":\"helper\"",
        "\"answers\":true,\"sees_this_computer\":true",
    ]);
    laptop.run("link").ends(1, &["run this there"]);
    laptop.run("open").ends(1, &["Open it there"]);
    hub.run("stop").ok(&[]);
    laptop
        .status()
        .ok(&["\"running\":true", "nothing listens on that port"]);
    hub.left_the_real_home_alone();
    laptop.left_the_real_home_alone();
}

#[test]
fn new_secrets_lock_the_old_ones_out() {
    let (hub, line) = hub_and_line();
    let laptop = Computer::new();
    laptop
        .run(&format!("{line} --yes"))
        .ok(&["sends its agents to Studio"]);
    hub.run("setup --yes --new-token")
        .ok(&["have to join again"]);
    laptop
        .status()
        .ok(&["does not accept this code", "join again"]);
    let old = laptop.run(&format!("{line} --yes"));
    old.ends(
        1,
        &[
            "I could not join",
            "does not accept this code",
            "fresh code",
        ],
    );
    laptop.status().ok(&["\"running\":true"]);
}

#[test]
fn the_network_goes_on_and_off_with_the_same_secrets() {
    let hub = Computer::new();
    hub.setup("").ok(&["\"network\":false"]);
    hub.run("link")
        .ends(1, &["only listens to itself", "setup --yes --network on"]);
    hub.run("setup --yes --network on").ok(&[]);
    let secrets = fs::read_to_string(hub.config()).unwrap();
    let said = hub
        .run("link --json")
        .ok(&["\"ok\":true", "\"running\":true"]);
    hub.run("setup --yes --network off")
        .ok(&["cannot reach it now"]);
    hub.run("setup --yes --network on").ok(&[]);
    assert_eq!(
        fs::read_to_string(hub.config()).unwrap(),
        secrets,
        "nobody has to join again"
    );

    // The line is for the other computer. Used here by mistake, it changes nothing.
    let own = format!("setup --yes --join {}", text_of(&said.out, "code"));
    hub.run(&own).ends(1, &["comes from this very computer"]);
    hub.status().ok(&["\"role\":\"main\"", "\"running\":true"]);
}

#[test]
fn options_win_over_the_settings() {
    let pc = Computer::new().with("OTHERWORLD_NO_SERVICE", "1");
    pc.setup("--name Den --world space").ok(&[]);
    let (saved, other) = (pc.port, pc.port + 1);
    let mut by_hand = pc.command(Path::new(PROGRAM));
    by_hand.args(["serve", "--name", "Other", "--port", &other.to_string()]);
    let hub = Running(by_hand.stderr(Stdio::null()).spawn().unwrap());
    wait_for("the hub answers", || get(other, "/api/state").is_some());
    let state = get(other, "/api/state").unwrap();
    assert!(
        state.contains("\"label\":\"Other\"") && state.contains("\"id\":\"den\""),
        "{state}"
    );
    assert!(get(saved, "/api/state").is_none());
    drop(hub);

    let hub = Running(
        pc.command(Path::new(PROGRAM))
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for("alone it takes the saved settings", || {
        get(saved, "/api/state").is_some()
    });
    assert!(get(saved, "/api/state")
        .unwrap()
        .contains("\"label\":\"Den\""));
    drop(hub);
}

#[test]
fn takes_the_next_port_when_one_is_taken() {
    let pc = Computer::new();
    let _taken = TcpListener::bind(("127.0.0.1", pc.port)).unwrap();
    pc.run(&format!("serve --port {}", pc.port))
        .ends(1, &["is taken by another program", "--port <n>"]);
    let said = pc
        .setup("")
        .ok(&[&format!("Port {} is taken by another program", pc.port)]);
    assert!(!text_of(&said.out, "address").contains(&format!(":{}/", pc.port)));
    pc.status().ok(&["\"running\":true"]);
}

/// Somebody typed `otherworld` in a terminal, and it is still there.
#[test]
fn knows_a_hub_that_was_started_by_hand() {
    let pc = Computer::new();
    pc.setup("--name Den").ok(&[]);
    pc.run("stop").ok(&[]);
    let mut by_hand = pc.command(Path::new(PROGRAM));
    let by_hand = Running(by_hand.stderr(Stdio::null()).spawn().unwrap());
    wait_for("the hub answers", || get(pc.port, "/api/state").is_some());
    pc.status().ok(&["\"running\":true"]);
    let settings = fs::read_to_string(pc.config()).unwrap();
    for command in ["start", "stop", "restart", "uninstall --yes"] {
        pc.run(command).ends(1, &["in a terminal"]);
    }
    assert!(get(pc.port, "/api/state").is_some());
    let again = pc.run("serve");
    again.ends(1, &["it is running already, at http://127.0.0.1:"]);
    assert_eq!(fs::read_to_string(pc.config()).unwrap(), settings);

    // Setup does not wait for it, and says where the new one is.
    let said = pc
        .setup("")
        .ok(&["is taken by an Otherworld that was started by hand"]);
    assert!(!text_of(&said.out, "address").contains(&format!(":{}/", pc.port)));
    drop(by_hand);
    pc.status().ok(&["\"running\":true", "\"problem\":null"]);
}

#[test]
fn says_what_is_wrong_as_json_too() {
    let pc = Computer::new();
    let said = pc.run("setup --yes --json --nmae Den");
    let said = said.ends(1, &["{\"ok\":false,\"error\":\"I do not know --nmae."]);
    assert_eq!((said.out.lines().count(), said.err.as_str()), (1, ""));
    fs::create_dir_all(pc.config().parent().unwrap()).unwrap();
    fs::write(pc.config(), "{ \"port\": \"8880\" }").unwrap();
    pc.run("setup --yes")
        .ends(1, &["error: the settings file", "must be a whole number"]);
    pc.status()
        .ends(1, &["{\"ok\":false,", "\\\"port\\\" must be"]);
    assert_eq!(pc.names(), [".config/otherworld/config.json"]);
}

#[test]
fn a_failure_puts_everything_back() {
    let pc = Computer::new();
    pc.setup("--name One").ok(&[]);
    let claude = pc.home.join(".claude/settings.json");
    fs::create_dir(claude.parent().unwrap()).unwrap();
    fs::write(&claude, "{ this is not JSON").unwrap();
    let before = pc.files();
    let said = pc.run("setup --yes --name Two --network on --hooks on");
    said.ends(
        1,
        &[
            "hooks",
            "Nothing was changed: everything is as it was before.",
        ],
    );
    assert!(pc.files() == before);
    pc.status()
        .ok(&["\"name\":\"One\"", "\"running\":true", "\"network\":false"]);

    // The first time there is nothing to go back to, so nothing stays.
    let new = Computer::new();
    fs::create_dir(new.home.join(".claude")).unwrap();
    fs::write(new.home.join(".claude/settings.json"), "{ this is not JSON").unwrap();
    new.setup("--hooks on")
        .ends(1, &["\"ok\":false", "Nothing was changed"]);
    assert_eq!(new.names(), [".claude/settings.json"]);
    assert!(new.processes().is_empty());
}

#[test]
fn opens_the_world_once_on_the_spare_screen() {
    let pc = Computer::new().with("OTHERWORLD_DISPLAYS", TWO_SCREENS);
    pc.run("displays").ok(&[
        "1  eDP-1",
        "your main screen",
        "2  HDMI-1",
        "the world goes here",
    ]);
    let said = pc.setup("").ok(&[
        "\"opens_on_spare_screen\":true",
        "opens on HDMI-1 (1024 x 600)",
    ]);
    wait_for("the browser starts", || pc.opened().len() == 1);
    let line = &pc.opened()[0];
    assert!(line.starts_with(&format!(
        "--app={} --user-data-dir=",
        text_of(&said.out, "address")
    )));
    assert!(line.contains(" --window-position=1920,0 --window-size=1024,600 --start-fullscreen "));
    pc.status().ok(&[
        "\"world_is_open\":true",
        "\"spare_screen\":{\"name\":\"HDMI-1\"",
    ]);

    // The window stays while the hub starts again, and there is never a second one.
    pc.run("restart").ok(&[]);
    thread::sleep(Duration::from_millis(1500));
    assert_eq!(pc.opened().len(), 1);

    pc.run("stop").ok(&[]);
    assert!(
        pc.processes().is_empty(),
        "the window closes with it: {:?}",
        pc.processes()
    );
    pc.run("open").ends(1, &["not running"]);
    pc.run("start").ok(&[]);
    wait_for("the browser starts again", || pc.opened().len() == 2);

    let dry = pc
        .run("open --dry-run --display 1")
        .ok(&["--window-position=0,0"]);
    assert_eq!(dry.out.lines().count(), 1);
    assert_eq!(pc.opened().len(), 2, "a dry run opens nothing");
    pc.run("open")
        .ok(&["The world is on HDMI-1 (1024 x 600), in Chrome."]);
    wait_for("the window moves", || pc.opened().len() == 3);
    pc.run("open --display 7").ends(1, &["no such screen"]);
}

/// Does what the real `systemctl --user` does for one service, and writes down each call.
const SYSTEMCTL: &str = r#"#!/bin/sh
dir=$(dirname "$0")
echo "$*" >>"$dir/calls"
shift # --user
case "$1" in
  is-active) kill -0 "$(cat "$dir/pid" 2>/dev/null)" 2>/dev/null ;;
  is-enabled) test -f "$dir/enabled" ;;
  enable) touch "$dir/enabled" ;;
  disable) rm -f "$dir/enabled" ;;
  stop | restart)
    test -f "$dir/pid" && kill "$(cat "$dir/pid")" 2>/dev/null
    rm -f "$dir/pid"
    if [ "$1" = restart ]; then
      # What somebody else does at this moment, once. With "exit 1" the start fails.
      test -f "$dir/meanwhile" && mv "$dir/meanwhile" "$dir/now" && . "$dir/now"
      "$OTHERWORLD_HOME/.local/bin/otherworld" run >/dev/null 2>&1 </dev/null &
      echo $! >"$dir/pid"
    fi
    ;;
esac
"#;

/// A computer with that `systemctl`, and the folder it is in.
fn with_systemd() -> (Computer, PathBuf) {
    let pc = Computer::new().with("OTHERWORLD_SERVICE", "systemd");
    let dir = pc.beside("systemd");
    write_program(&dir.join("systemctl"), SYSTEMCTL);
    let path = format!("{}:{}", dir.display(), std::env::var("PATH").unwrap());
    (pc.with("PATH", &path), dir)
}

/// Claude Code saves its settings while setup waits for the service. Whatever becomes of setup, that stays.
#[test]
fn what_claude_saves_in_the_meantime_is_never_lost() {
    let (pc, dir) = with_systemd();
    let claude = pc.home.join(".claude/settings.json");
    fs::create_dir(claude.parent().unwrap()).unwrap();
    fs::write(&claude, "{\"model\":\"opus\"}").unwrap();
    pc.setup("--name One --hooks on").ok(&["\"hooks\":true"]);

    let new = "{\"model\":\"opus\",\"theme\":\"dark\"}";
    let save = format!("printf %s '{new}' >\"$OTHERWORLD_HOME/.claude/settings.json\"\n");
    for hooks in ["", "--hooks on", "--hooks off"] {
        fs::write(dir.join("meanwhile"), format!("{save}exit 1\n")).unwrap();
        pc.run(&format!("setup --yes --name Two {hooks}"))
            .ends(1, &["restart", "everything is as it was before"]);
        assert_eq!(fs::read_to_string(&claude).unwrap(), new, "{hooks}");
        pc.status().ok(&["\"name\":\"One\"", "\"running\":true"]);
    }
    // When it starts, our hooks go into what Claude Code has just saved.
    fs::write(dir.join("meanwhile"), save).unwrap();
    pc.run("setup --yes --hooks on").ok(&["is running"]);
    let text = fs::read_to_string(&claude).unwrap();
    assert!(
        text.contains("dark") && text.contains("otherworld"),
        "{text}"
    );
}

#[test]
fn talks_to_systemd() {
    let (pc, dir) = with_systemd();
    let calls = || {
        let text = fs::read_to_string(dir.join("calls")).unwrap_or_default();
        let _ = fs::remove_file(dir.join("calls"));
        // Questions change nothing. On Linux the program also asks where the desktop is.
        let asks = ["is-active", "is-enabled", "show-environment"];
        text.lines()
            .filter(|l| !asks.iter().any(|a| l.contains(a)))
            .map(|l| l.replace(&pc.label, "x"))
            .collect::<Vec<_>>()
    };

    pc.setup("")
        .ok(&["\"running\":true", "\"starts_at_login\":true"]);
    assert_eq!(
        calls(),
        [
            "--user daemon-reload",
            "--user enable x.service",
            "--user restart x.service"
        ]
    );
    let unit = pc
        .home
        .join(".config/systemd/user")
        .join(format!("{}.service", pc.label));
    let text = fs::read_to_string(&unit).unwrap();
    assert!(
        text.contains(&format!("ExecStart=\"{}\" run\n", pc.installed().display())),
        "{text}"
    );
    pc.status().ok(&[
        "\"service\":\"systemd\"",
        "\"running\":true",
        "\"starts_at_login\":true",
    ]);

    calls();
    pc.run("setup --yes --login off")
        .ok(&["does not start at login"]);
    assert_eq!(
        calls(),
        [
            "--user stop x.service",
            "--user daemon-reload",
            "--user disable x.service",
            "--user restart x.service",
        ]
    );
    pc.status()
        .ok(&["\"running\":true", "\"starts_at_login\":false"]);
    pc.run("uninstall --remove-settings").ok(&["Stopped"]);
    let want = [
        "--user stop x.service",
        "--user disable x.service",
        "--user daemon-reload",
    ];
    assert_eq!(calls(), want);
    assert!(!unit.exists());
    assert!(pc.processes().is_empty());
}

/// The real launchd, with a name and a port of its own. It is not part of the normal tests,
/// because it adds something to the login session of whoever runs them, for a few seconds:
/// `cargo test --test setup -- --ignored`
#[cfg(target_os = "macos")]
#[test]
#[ignore = "starts a real LaunchAgent for a few seconds"]
fn the_real_launchd_starts_it_and_forgets_it() {
    let pc = Computer::new().with("OTHERWORLD_SERVICE", "launchd");
    let known = || {
        let id = common::said(std::process::Command::new("id").arg("-u")).out;
        let target = format!("gui/{}/{}", id.trim(), pc.label);
        common::said(std::process::Command::new("launchctl").args(["print", &target])).code == 0
    };
    assert!(!known());
    pc.setup("--name Den")
        .ok(&["\"running\":true", "\"starts_at_login\":true"]);
    assert!(known());
    pc.status().ok(&[
        "\"service\":\"launchd\"",
        "\"running\":true",
        "\"starts_at_login\":true",
    ]);
    pc.run("restart").ok(&["Started."]);
    pc.run("setup --yes --login off")
        .ok(&["does not start at login"]);
    assert!(
        known()
            && !pc
                .home
                .join("Library/LaunchAgents")
                .join(format!("{}.plist", pc.label))
                .exists()
    );
    pc.run("stop").ok(&["Stopped."]);
    assert!(!known());
    pc.run("start").ok(&["Started."]);
    pc.run("uninstall --remove-settings").ok(&["Stopped"]);
    assert!(!known());
    assert_eq!(pc.names(), [".local/bin/otherworld"]);
    assert!(pc.processes().is_empty());
}
