//! Checks on the `discovery` program as it is run from a terminal.

use std::os::fd::{FromRawFd, OwnedFd};
use std::process::{Command, Stdio};

/// A pipe nobody reads from: what `discovery … | head` leaves behind once
/// `head` has what it wanted.
fn pipe_with_no_reader() -> OwnedFd {
    let mut fds = [0i32; 2];
    // SAFETY: plain pipe2(2) into a two-element array; both ends are owned from here on.
    // Close-on-exec: a program started by another test at this very moment
    // must not inherit the reading end, or the pipe has a reader after all
    // (seen once as exit status 0 instead of 141).
    unsafe {
        assert_eq!(libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC), 0);
        libc::close(fds[0]);
        OwnedFd::from_raw_fd(fds[1])
    }
}

#[test]
fn output_cut_short_stops_quietly() {
    for args in [&["changelog"][..], &["help"][..], &["about", "--all"][..]] {
        let out = Command::new(env!("CARGO_BIN_EXE_discovery")).args(args).stdin(Stdio::null()).stdout(Stdio::from(pipe_with_no_reader())).stderr(Stdio::piped()).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!err.contains("panicked"), "discovery {args:?} crashed when its output was cut short: {err}");
        assert_eq!(err, "", "nothing is said about it");
        assert_eq!(out.status.code(), Some(141), "the status a shell expects for a command whose reader went away");
    }
    // The same when it is the error message that nobody reads.
    let out = Command::new(env!("CARGO_BIN_EXE_discovery")).arg("xyzzy").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::from(pipe_with_no_reader())).output().unwrap();
    assert_eq!(out.status.code(), Some(141));
}

#[test]
fn output_onto_a_full_drive_is_a_plain_failure() {
    // /dev/full answers every write with "No space left on device".
    let Ok(full) = std::fs::File::options().write(true).open("/dev/full") else { return };
    let out = Command::new(env!("CARGO_BIN_EXE_discovery")).arg("help").stdin(Stdio::null()).stdout(full).stderr(Stdio::piped()).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(1), "{err}");
    assert!(err.contains("could not be written: No space left on device"), "{err}");
    assert!(!err.contains("panicked"), "{err}");
}

#[test]
fn naming_one_folder_never_leaves_the_rest_of_the_home_out_of_the_backup() {
    let home = std::env::temp_dir().join(format!("discovery-backup-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("Videos")).unwrap();
    let folders = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_discovery")).args(["backup", "folders"]).args(args).env("HOME", &home).env_remove("SUDO_USER").env("PATH", "").current_dir(&home).output().unwrap();
    let saved = || -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(home.join(".config/discovery/backup.json")).unwrap()).unwrap() };
    assert!(folders(&["everything"]).status.success());
    // It is in there already: adding or taking out one kept only a few folders.
    assert!(folders(&["add", "Videos"]).status.success());
    assert_eq!(saved()["everything"], true);
    let out = folders(&["remove", "Videos"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("discovery backup skip Videos"), "{out:?}");
    assert_eq!(saved()["everything"], true);
    // The way back to a few folders is said, and works.
    assert!(folders(&["default"]).status.success() && folders(&["add", "Videos"]).status.success());
    assert_eq!(saved()["everything"], false);
    assert_eq!(saved()["folders"], serde_json::json!(["Documents", "Pictures", "Music", "Videos"]));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn ai_folders_are_one_folder_however_they_are_typed() {
    // `discovery ai` changes your own settings and refuses to run as administrator.
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let home = std::env::temp_dir().join(format!("discovery-ai-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(home.join("Documents/Notes")).unwrap();
    std::fs::create_dir_all(home.join("Projects")).unwrap();
    let ai = |args: &[&str]| Command::new(env!("CARGO_BIN_EXE_discovery")).arg("ai").args(args).env("HOME", &home).env("PATH", "").current_dir(home.join("Projects")).output().unwrap();
    let saved = || -> serde_json::Value { serde_json::from_str(&std::fs::read_to_string(home.join(".config/discovery/ai.json")).unwrap()).unwrap() };
    let full = home.join("Documents").display().to_string();

    // Shared by its full path (what `~/Documents` becomes), taken back by its name.
    assert!(ai(&["share", &full]).status.success());
    assert!(ai(&["share", "Projects"]).status.success());
    assert!(ai(&["unshare", "Documents"]).status.success());
    assert_eq!(saved()["folders"], serde_json::json!(["Projects"]));

    // Shared again under another spelling: one entry, and its choice is kept.
    assert!(ai(&["share", "Documents"]).status.success());
    assert!(ai(&["edit", "on", &full]).status.success());
    assert!(ai(&["share", "./Documents"]).status.success());
    assert_eq!(saved()["folders"], serde_json::json!(["Projects", "Documents"]));
    assert_eq!(saved()["editable"], serde_json::json!(["Documents"]));

    // "Only read" for a folder inside one it may change would change nothing: said, not done.
    let out = ai(&["edit", "off", "Documents/Notes"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("is inside Documents"), "{out:?}");
    assert!(ai(&["edit", "off", "./Documents/"]).status.success());
    assert_eq!(saved()["editable"], serde_json::json!([]));

    // Never, under any spelling, also ends the sharing.
    assert!(ai(&["never", &full]).status.success());
    assert_eq!(saved()["folders"], serde_json::json!(["Projects"]));
    assert_eq!(saved()["never"], serde_json::json!([full]));

    // "." in a terminal is not the folder it is open in: it would be the whole home folder.
    for all in [".", "./", home.to_str().unwrap()] {
        let out = ai(&["share", all]);
        assert_eq!(out.status.code(), Some(1), "{all}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("not all of it"), "{out:?}");
    }
    assert_eq!(saved()["folders"], serde_json::json!(["Projects"]));
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn a_mistyped_command_is_answered_with_the_nearest_one() {
    let out = Command::new(env!("CARGO_BIN_EXE_discovery")).arg("updte").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(2));
    assert!(err.contains("Did you mean: discovery update"), "{err}");
    let out = Command::new(env!("CARGO_BIN_EXE_discovery")).arg("xyzzy").output().unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("Try: discovery help"));
}

#[test]
fn startup_report_uses_the_desktops_downloads_directory() {
    let home = std::env::temp_dir().join(format!("discovery-report-xdg-{}", std::process::id()));
    let check = |config: &std::path::Path, expected: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_discovery"))
            .args(["failed-update", "--report"])
            .env("HOME", &home).env("XDG_CONFIG_HOME", config)
            .env("PATH", "").output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let output = String::from_utf8(out.stdout).unwrap();
        let saved = std::path::Path::new(output.trim());
        assert_eq!(saved.parent().unwrap(), home.join(expected).join("discovery-reports"));
        assert!(saved.is_file());
    };
    check(std::path::Path::new(""), "Downloads");
    for (config, folder) in [(home.join(".config"), "Hentet"), (home.join("desktop settings"), "My Downloads")] {
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("user-dirs.dirs"), format!("XDG_DOWNLOAD_DIR=\"$HOME/{folder}\"\n")).unwrap();
        check(&config, folder);
    }
    std::fs::remove_dir_all(home).unwrap();
}

#[test]
fn deck_steam_and_sign_in_share_the_config_directory() {
    let temp = std::env::temp_dir().join(format!("discovery-deck-steam-{}", std::process::id()));
    let config = temp.join("custom config");
    for (xdg, expected) in [(config.as_os_str(), config.clone()), (std::ffi::OsStr::new(""), temp.join(".config"))] {
        let cli = |args: &[&str]| {
            Command::new(env!("CARGO_BIN_EXE_discovery")).args(args).env("HOME", &temp).env("XDG_CONFIG_HOME", xdg).output().unwrap()
        };
        for setting in ["off", "on"] {
            assert!(cli(&["deck-steam", setting]).status.success());
            assert_eq!(std::fs::read_to_string(expected.join("discovery/deck-steam")).unwrap().trim(), setting);
            assert!(String::from_utf8_lossy(&cli(&["deck-steam"]).stdout).contains(&format!("sign-in: {setting}")));
        }
    }
    std::fs::remove_dir_all(temp).unwrap();
}

#[test]
fn asking_what_a_command_does_never_does_it() {
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_discovery")).args(args).stdin(Stdio::null()).output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
    };
    for cmd in ["windows", "reset", "secureboot", "secure-boot", "cleanup", "pin", "unpin", "back", "rollback", "undo", "recovery", "upgrade", "update", "backup"] {
        for ask in ["--help", "-h"] {
            let (code, said) = run(&[cmd, ask]);
            assert!(code == Some(0) && said.contains("  discovery "), "discovery {cmd} {ask}: {code:?} {said}");
        }
    }
    for args in [&["firmware", "update", "--help"][..], &["backup", "now", "--help"], &["space", "free", "-h"], &["android", "reset", "--help"], &["update", "--cancel", "--help"]] {
        let (code, said) = run(args);
        assert!(code == Some(0) && said.contains("  discovery "), "discovery {args:?}: {code:?} {said}");
    }
    for cmd in ["windows", "reset", "secureboot", "cleanup"] {
        let (code, said) = run(&[cmd, "--now"]);
        assert!(code == Some(1) && said.contains("nothing was done"), "discovery {cmd} --now: {code:?} {said}");
    }
}
