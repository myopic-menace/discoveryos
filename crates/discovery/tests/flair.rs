//! The terminal's colour and motion (build 5.75) stay out of anything that
//! is not a terminal: a pipe, a log or a script gets plain words only.

use std::process::{Command, Stdio};

fn run(args: &[&str], env: &[(&str, &str)]) -> (String, String, Option<i32>) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_discovery"));
    c.args(args).stdin(Stdio::null()).env_remove("NO_COLOR").env("TERM", "xterm-256color").env("COLORTERM", "truecolor");
    for (k, v) in env {
        c.env(k, v);
    }
    let out = c.output().unwrap();
    (String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned(), out.status.code())
}

#[test]
fn nothing_but_words_reaches_a_pipe() {
    for args in [&["moon"][..], &["sky"][..], &["orbit"][..], &["liftoff"][..], &["warp"][..], &["hello"][..], &["42"][..], &["animations"][..], &["animations", "preview"][..], &["version"][..]] {
        let started = std::time::Instant::now();
        let (out, err, code) = run(args, &[]);
        assert_eq!(code, Some(0), "discovery {args:?}: {err}");
        assert!(!out.contains('\x1b') && !err.contains('\x1b'), "discovery {args:?} sent escape codes into a pipe: {out:?} {err:?}");
        assert!(!out.contains('\r'), "discovery {args:?} redrew a line in a pipe");
        assert!(!out.trim().is_empty(), "discovery {args:?} said nothing");
        // No waiting for an animation nobody sees.
        assert!(started.elapsed().as_millis() < 1500, "discovery {args:?} took {:?} with no terminal", started.elapsed());
    }
}

#[test]
fn the_moon_is_one_plain_line() {
    let (out, _, _) = run(&["moon"], &[]);
    assert_eq!(out.lines().count(), 1, "{out}");
    assert!(out.contains("% lit"), "{out}");
    assert!(out.contains("moon") || out.contains("quarter") || out.contains("crescent") || out.contains("gibbous"), "{out}");
}

#[test]
fn the_preview_names_its_steps_in_a_log() {
    let (out, _, _) = run(&["animations", "preview"], &[]);
    for step in ["Checking for updates", "Downloading and installing updates", "Building the startup image", "nothing on this computer was changed"] {
        assert!(out.contains(step), "{out}");
    }
}

#[test]
fn a_wrong_word_is_still_an_error() {
    let (_, err, code) = run(&["animations", "sideways"], &[]);
    assert_eq!(code, Some(1));
    assert!(err.contains("discovery animations on, off or preview"), "{err}");
    // The surprises do not swallow real mistakes.
    let (_, err, code) = run(&["skyy"], &[]);
    assert_eq!(code, Some(2));
    assert!(err.contains("Did you mean: discovery sky"), "{err}");
    let (_, err, code) = run(&["open", "sesame"], &[]);
    assert_eq!(code, Some(2), "{err}");
}

#[test]
fn the_fireworks_stay_out_of_a_log() {
    // upgrade.sh runs this at the end of an upgrade; with no terminal it
    // prints nothing at all and takes no time.
    let started = std::time::Instant::now();
    let (out, err, code) = run(&["celebrate"], &[]);
    assert_eq!((out.as_str(), err.as_str(), code), ("", "", Some(0)));
    assert!(started.elapsed().as_millis() < 1000);
}
