//! `install.sh` from beginning to end, against a download folder on this computer.
#![cfg(unix)]

mod common;

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{said, write_program, Computer, Said, PROGRAM};

fn target() -> &'static str {
    match (cfg!(target_os = "macos"), cfg!(target_arch = "x86_64")) {
        (true, _) => "macos-universal",
        (false, true) => "linux-x86_64",
        (false, false) => "linux-arm64",
    }
}

fn archive() -> String {
    format!("otherworld-{}.tar.gz", target())
}

/// A version from before, that is not set up.
const OLDER: &str =
    "#!/bin/sh\n[ \"$1\" = --version ] && echo otherworld 0.0.1 && exit 0\nexit 3\n";

/// A download folder with one release: the program in an archive, and its SHA-256.
fn release(pc: &Computer, name: &str, program: Option<&str>) -> PathBuf {
    let dir = pc.beside(name);
    let folder = format!("otherworld-{}", target());
    let inside = pc
        .beside(&format!("{name}-files/{folder}"))
        .join("otherworld");
    match program {
        Some(script) => write_program(&inside, script),
        None => drop(fs::copy(PROGRAM, &inside).unwrap()),
    }
    let mut tar = Command::new("tar");
    tar.arg("-czf")
        .arg(dir.join(archive()))
        .arg("-C")
        .arg(pc.beside(&format!("{name}-files")));
    said(tar.arg(&folder)).ok(&[]);
    let sum = "sha256sum \"$0\" 2>/dev/null || shasum -a 256 \"$0\"";
    let sums = said(
        Command::new("sh")
            .args(["-c", sum, &archive()])
            .current_dir(&dir),
    )
    .ok(&[]);
    fs::write(dir.join("SHA256SUMS"), sums.out).unwrap();
    dir
}

fn install(pc: &Computer, from: &Path, line: &str) -> Said {
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("install.sh");
    let mut cmd = pc.command(Path::new("sh"));
    cmd.env("OTHERWORLD_BASE_URL", format!("file://{}", from.display()));
    said(cmd.arg(script).args(line.split_whitespace()))
}

/// Which file it is. A copy with the same content is another one.
fn installed_file(pc: &Computer) -> u64 {
    fs::metadata(pc.installed()).unwrap().ino()
}

#[test]
fn installs_and_updates_a_running_copy() {
    let pc = Computer::new();
    let good = release(&pc, "good", None);
    let flags = format!("--yes --name Den --port {}", pc.port);
    install(&pc, &good, &flags).ok(&["Installed otherworld", "is running", "PATH"]);
    pc.status().ok(&["\"name\":\"Den\"", "\"running\":true"]);
    let (files, running) = (pc.files(), pc.processes());

    // Again, without options: the same settings, and a new process.
    let said = install(&pc, &good, "");
    said.ok(&[
        "Installed otherworld",
        " again in ",
        "It is running again with your settings.",
    ]);
    assert!(
        pc.files() == files,
        "nothing is left over: {:?}",
        pc.names()
    );
    pc.status().ok(&["\"name\":\"Den\"", "\"running\":true"]);
    assert_ne!(pc.processes(), running);

    // With options, and nobody to answer the other questions: the new version runs, with the old settings.
    let old = installed_file(&pc);
    install(&pc, &good, "--name Two").ends(2, &["Nothing was changed", "setup --yes"]);
    assert!(pc.files() == files && installed_file(&pc) != old);
    pc.status().ok(&["\"name\":\"Den\"", "\"running\":true"]);

    // One that the person stopped stays stopped.
    pc.run("stop").ok(&[]);
    install(&pc, &good, "").ok(&["Your settings are still there. Start it with"]);
    pc.status().ends(3, &["\"running\":false"]);
    pc.left_the_real_home_alone();
}

#[test]
fn goes_back_when_the_new_version_does_not_start() {
    let pc = Computer::new();
    let good = release(&pc, "good", None);
    install(&pc, &good, &format!("--yes --name Den --port {}", pc.port)).ok(&[]);
    let files = pc.files();

    let new = "#!/bin/sh\n[ \"$1\" = --version ] && echo otherworld 9.9.9 && exit 0\n\
               echo it broke >&2\nexit 1\n";
    let bad = release(&pc, "bad", Some(new));
    install(&pc, &bad, "").ends(
        1,
        &[
            "(otherworld 9.9.9) does not start here",
            "it broke",
            "is back, and it is running",
        ],
    );
    assert!(pc.files() == files, "all is as it was: {:?}", pc.names());
    pc.status().ok(&["\"running\":true"]);

    // One that does not even run is never put in place.
    let worse = release(&pc, "worse", Some("#!/bin/sh\nexit 1\n"));
    install(&pc, &worse, "").ends(1, &["does not run on this computer. Nothing was changed."]);
    assert!(pc.files() == files);
    pc.status().ok(&["\"running\":true"]);

    // One that starts, but then the setup that was asked for fails: Claude's settings are broken.
    let claude = pc.home.join(".claude/settings.json");
    fs::create_dir(claude.parent().unwrap()).unwrap();
    fs::write(claude, "{ this is not JSON").unwrap();
    let (files, old) = (pc.files(), installed_file(&pc));
    let said = install(&pc, &good, "--yes --json --name Two --hooks on");
    let last = said.out.lines().last().unwrap();
    assert!(
        last.starts_with("{\"ok\":false,"),
        "the last line is for agents: {last}"
    );
    said.ends(1, &["Claude settings", "is back, and it is running"]);
    assert!(pc.files() == files, "all is as it was: {:?}", pc.names());
    assert_eq!(installed_file(&pc), old, "the version from before is back");
    pc.status().ok(&["\"name\":\"Den\"", "\"running\":true"]);

    // The same for one that was stopped. It stays stopped.
    pc.run("stop").ok(&[]);
    install(&pc, &good, "--yes --nmae Two")
        .ends(1, &["--nmae", "The version from before is back."]);
    assert_eq!(installed_file(&pc), old);
    pc.status()
        .ends(3, &["\"name\":\"Den\"", "\"running\":false"]);
}

#[test]
fn stops_when_the_download_cannot_be_trusted() {
    let pc = Computer::new();
    let dir = release(&pc, "release", None);
    let sums = fs::read_to_string(dir.join("SHA256SUMS")).unwrap();

    fs::write(
        dir.join("SHA256SUMS"),
        format!("{} *{}\n", "0".repeat(64), archive()),
    )
    .unwrap();
    install(&pc, &dir, "--yes").ends(1, &["its SHA-256 is wrong", "Nothing was changed"]);
    // A line for another file, whose name only looks like ours, does not count.
    fs::write(
        dir.join("SHA256SUMS"),
        sums.replace(&archive(), &format!("x{}", archive())),
    )
    .unwrap();
    install(&pc, &dir, "--yes").ends(1, &["says nothing about", "Nothing was changed"]);
    fs::remove_file(dir.join("SHA256SUMS")).unwrap();
    install(&pc, &dir, "--yes").ends(
        1,
        &["could not download", "SHA256SUMS", "Nothing was changed"],
    );
    fs::remove_file(dir.join(archive())).unwrap();
    install(&pc, &dir, "--yes").ends(1, &["could not download", "Nothing was changed"]);
    assert!(pc.names().is_empty(), "{:?}", pc.names());

    // A copy without an account in its addresses asks nobody.
    let no_address = pc
        .command(Path::new("sh"))
        .arg("install.sh")
        .env(
            "OTHERWORLD_BASE_URL",
            "https://example.com/OWNER/otherworld",
        )
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&no_address.stderr).contains("--from-source"));
}

#[test]
fn leaves_the_questions_to_a_person() {
    let pc = Computer::new();
    let dir = release(&pc, "release", None);
    install(&pc, &dir, "--no-setup").ok(&["Installed", "Set it up with"]);
    install(&pc, &dir, "").ends(2, &["there is no terminal here", "setup --yes"]);
    assert_eq!(pc.names(), [".local/bin/otherworld"]);

    // An update from another version says so.
    write_program(&pc.installed(), OLDER);
    let version = env!("CARGO_PKG_VERSION");
    let want = format!("Updated otherworld 0.0.1 to {version} in ");
    install(&pc, &dir, "--no-setup").ok(&[&want]);
    install(&pc, &dir, "--help").ok(&["--from-source", "OTHERWORLD_PREFIX"]);
}
