//! Checks on the `discovery` program as it is run from a terminal.

use std::os::fd::{FromRawFd, OwnedFd};
use std::process::{Command, Stdio};

/// A pipe nobody reads from: what `discovery … | head` leaves behind once
/// `head` has what it wanted.
fn pipe_with_no_reader() -> OwnedFd {
    let mut fds = [0i32; 2];
    // SAFETY: plain pipe(2) into a two-element array; both ends are owned from here on.
    unsafe {
        assert_eq!(libc::pipe(fds.as_mut_ptr()), 0);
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
