//! A `discovery` command run inside Ground Control instead of a terminal
//! (5.142). `discovery --window COMMAND` works as COMMAND always does, but:
//!
//!   - what it asks goes out as one line, `@ask {…}`, that Ground Control
//!     shows with buttons, a list or a password field; the answer comes back
//!     as one line of JSON on stdin (`null`: closed without an answer);
//!   - lines that only name another command to type are left out (`hint!`);
//!   - its input closing (Stop pressed, or the window gone) stops it exactly
//!     as closing a terminal window does.
//!
//! An update or upgrade tells how far it is with the lines of progress.rs
//! (@step, @progress, @done). Every other command names its steps here:
//! `@at 2 3\twords` (step 2 of 3; `@at 0 0`: nobody knows how many), then
//! `@progress PCT\twords` for how far that one step is, and `@result` before
//! what the person is to read at the end. What is printed besides goes under
//! "Details" in Ground Control. In a terminal none of these lines appear.
//! Only prompts change: what a command does is the same either way.

use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

/// The first word after `discovery` that turns this on.
pub const FLAG: &str = "--window";
/// The exit code of a command that was closed at one of its questions.
pub const CANCELLED: i32 = 125;
/// What a question's line starts with.
pub const ASK: &str = "@ask ";

/// What the line that names a step starts with.
pub const AT: &str = "@at ";
/// The line after which everything printed is the outcome.
pub const RESULT: &str = "@result";

/// A step was named, so how far it is may be told.
static IN_STEP: AtomicBool = AtomicBool::new(false);
static ON: AtomicBool = AtomicBool::new(false);
static ANSWERS: Mutex<Option<Receiver<String>>> = Mutex::new(None);

pub fn on() -> bool {
    ON.load(Ordering::SeqCst)
}

/// Turn it on for this run: answers are read from here on.
pub fn enter() {
    let (tx, rx) = channel();
    *ANSWERS.lock().unwrap() = Some(rx);
    ON.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                return;
            }
        }
        // Ground Control starts this in a group of its own, so the signal
        // reaches this program and what it started, and nothing else.
        // SAFETY: plain calls with no memory involved.
        unsafe {
            if libc::getpgrp() == libc::getpid() {
                libc::kill(0, libc::SIGHUP);
            } else {
                libc::raise(libc::SIGHUP);
            }
        }
    });
}

/// Go on as the administrator: this program is replaced by the same command
/// behind the desktop's password prompt. Replaced, not started beside it, so
/// one program at a time reads the answers.
pub fn become_admin(args: &[String]) -> crate::util::Result<u8> {
    use std::os::unix::process::CommandExt;
    let _ = std::io::stdout().flush();
    let exe = std::env::current_exe()?;
    let e = std::process::Command::new("pkexec").arg(exe).arg(FLAG).args(args).exec();
    Err(format!("the password could not be asked for ({e})").into())
}

/// A line for people at a terminal only: one that names a command to type.
#[macro_export]
macro_rules! hint {
    ($($t:tt)*) => {
        if !$crate::window::on() { println!($($t)*); }
    };
}

/// Written, not printed: a window that was closed meanwhile must not end the
/// program halfway.
fn tell(line: &str) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

/// Step `n` of `of` begins: "putting the startup menu entry back".
pub fn step(n: usize, of: usize, words: &str) {
    if on() {
        IN_STEP.store(true, Ordering::SeqCst);
        tell(&format!("{AT}{n} {of}\t{words}"));
    }
}

/// Work whose steps can't be counted.
pub fn doing(words: &str) {
    step(0, 0, words);
}

pub fn in_step() -> bool {
    on() && IN_STEP.load(Ordering::SeqCst)
}

/// How far the step is (0 to 1).
pub fn within(frac: f64) {
    if in_step() {
        tell(&format!("@progress {:.1}\t", frac.clamp(0.0, 1.0) * 100.0));
    }
}

/// What the person is to do or know during the step.
pub fn detail(words: &str) {
    if in_step() {
        tell(&format!("@progress \t{words}"));
    }
}

/// What is printed from here on is the outcome.
pub fn result() {
    if on() {
        tell(RESULT);
    }
}

/// "[12/345] Verifying …", as flatpak counts: how far that is.
pub fn counted(line: &str) -> Option<f64> {
    let (n, of) = line.trim().strip_prefix('[')?.split_once(']')?.0.split_once('/')?;
    let (n, of): (f64, f64) = (n.trim().parse().ok()?, of.trim().parse().ok()?);
    (of > 0.0 && n <= of).then_some(n / of)
}

/// What Ground Control is to show.
#[derive(Debug, Clone, PartialEq)]
pub enum Ask {
    /// Two buttons.
    Confirm { text: String, yes: String, no: String },
    /// One of a list.
    Pick { text: String, options: Vec<String> },
    /// Any of a list. `on`: what is ticked at first (empty: all of it).
    /// `room`: the ticked ones have to fit somewhere, which is shown.
    PickMany { text: String, options: Vec<String>, yes: String, on: Vec<bool>, room: Option<Room> },
    /// A password or PIN: never shown, and never kept.
    Secret { text: String },
}

/// Bytes each choice takes by itself, what some of them share (bytes, which
/// ones), and how many there are to fill.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Room {
    pub free: u64,
    pub own: Vec<u64>,
    pub shared: Vec<(u64, Vec<usize>)>,
}

impl Room {
    pub fn takes(&self, on: &[bool]) -> u64 {
        let on = |i: &usize| on.get(*i).copied().unwrap_or(false);
        self.own.iter().enumerate().filter(|(i, _)| on(i)).map(|(_, b)| b).sum::<u64>() + self.shared.iter().filter(|(_, who)| who.iter().any(on)).map(|(b, _)| b).sum::<u64>()
    }

    fn parse(v: &Value) -> Option<Room> {
        let shared = v["shared"].as_array()?.iter().map(|x| Some((x[0].as_u64()?, x[1].as_array()?.iter().filter_map(|n| n.as_u64().map(|n| n as usize)).collect()))).collect::<Option<_>>()?;
        Some(Room { free: v["free"].as_u64()?, own: v["own"].as_array()?.iter().map(Value::as_u64).collect::<Option<_>>()?, shared })
    }
}

impl Ask {
    pub fn text(&self) -> &str {
        match self {
            Ask::Confirm { text, .. } | Ask::Pick { text, .. } | Ask::PickMany { text, .. } | Ask::Secret { text } => text,
        }
    }

    pub fn line(&self) -> String {
        let v = match self {
            Ask::Confirm { text, yes, no } => json!({"kind": "confirm", "text": text, "yes": yes, "no": no}),
            Ask::Pick { text, options } => json!({"kind": "pick", "text": text, "options": options}),
            Ask::PickMany { text, options, yes, on, room } => {
                let room = room.as_ref().map(|r| json!({"free": r.free, "own": r.own, "shared": r.shared}));
                json!({"kind": "many", "text": text, "options": options, "yes": yes, "on": on, "room": room})
            }
            Ask::Secret { text } => json!({"kind": "secret", "text": text}),
        };
        format!("{ASK}{v}")
    }

    pub fn parse(line: &str) -> Option<Ask> {
        let v: Value = serde_json::from_str(line.strip_prefix(ASK)?).ok()?;
        let s = |k: &str| v[k].as_str().map(str::to_string);
        let options = || -> Option<Vec<String>> { v["options"].as_array()?.iter().map(|o| o.as_str().map(str::to_string)).collect() };
        let text = s("text")?;
        Some(match v["kind"].as_str()? {
            "confirm" => Ask::Confirm { text, yes: s("yes")?, no: s("no")? },
            "pick" => Ask::Pick { text, options: options()? },
            "many" => Ask::PickMany {
                text,
                options: options()?,
                yes: s("yes")?,
                on: v["on"].as_array().map(|a| a.iter().map(|b| b.as_bool().unwrap_or(false)).collect()).unwrap_or_default(),
                room: Room::parse(&v["room"]),
            },
            "secret" => Ask::Secret { text },
            _ => return None,
        })
    }
}

/// Ask, and wait for the answer. None: closed without one.
fn ask(a: &Ask) -> Option<Value> {
    {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", a.line());
        let _ = out.flush();
    }
    let answers = ANSWERS.lock().unwrap();
    let line = answers.as_ref()?.recv().ok()?;
    serde_json::from_str::<Value>(&line).ok().filter(|v| !v.is_null())
}

pub fn confirm(text: &str, yes: &str, no: &str) -> bool {
    ask(&Ask::Confirm { text: text.trim().into(), yes: yes.into(), no: no.into() }).and_then(|v| v.as_bool()).unwrap_or(false)
}

pub fn pick(text: &str, options: &[String]) -> Option<usize> {
    let n = ask(&Ask::Pick { text: text.trim().into(), options: options.to_vec() })?.as_u64()? as usize;
    (n < options.len()).then_some(n)
}

pub fn pick_many(text: &str, options: &[String], yes: &str) -> Option<Vec<usize>> {
    pick_some(text, options, yes, &[], None)
}

/// The same with some ticked at first, and what they take where they go.
pub fn pick_some(text: &str, options: &[String], yes: &str, on: &[bool], room: Option<Room>) -> Option<Vec<usize>> {
    let v = ask(&Ask::PickMany { text: text.trim().into(), options: options.to_vec(), yes: yes.into(), on: on.to_vec(), room })?;
    let mut n: Vec<usize> = v.as_array()?.iter().filter_map(|x| x.as_u64()).map(|x| x as usize).filter(|n| *n < options.len()).collect();
    n.sort_unstable();
    n.dedup();
    Some(n)
}

pub fn secret(text: &str) -> Option<String> {
    ask(&Ask::Secret { text: text.trim().trim_end_matches(':').into() })?.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions_read_back_as_they_were_asked() {
        for a in [
            Ask::Confirm { text: "Clear these now?".into(), yes: "Clear them".into(), no: "Leave them".into() },
            Ask::Pick { text: "Which copy?\nNewest first".into(), options: vec!["Mon 3 Dec, 10:00".into(), "\"odd\" name".into()] },
            Ask::PickMany { text: "Settings".into(), options: vec!["/etc/fstab".into()], yes: "Put back".into(), on: vec![], room: None },
            Ask::PickMany { text: "Apps".into(), options: vec!["A".into(), "B".into()], yes: "Copy".into(), on: vec![true, false], room: Some(Room { free: 9, own: vec![1, 2], shared: vec![(4, vec![0, 1])] }) },
            Ask::Secret { text: "Password for Café drive".into() },
        ] {
            let l = a.line();
            assert_eq!(l.lines().count(), 1, "one question, one line: {l}");
            assert_eq!(Ask::parse(&l), Some(a));
        }
        assert_eq!(Ask::parse("@ask {\"kind\":\"new\",\"text\":\"x\"}"), None);
        assert_eq!(Ask::parse("Which copy?"), None);
        // From a program that knows nothing of ticks or room.
        assert_eq!(Ask::parse("@ask {\"kind\":\"many\",\"text\":\"x\",\"options\":[],\"yes\":\"y\"}"), Some(Ask::PickMany { text: "x".into(), options: vec![], yes: "y".into(), on: vec![], room: None }));
    }

    #[test]
    fn a_count_in_a_programs_words() {
        assert_eq!(counted("[1/4] Verifying runtime/org.x"), Some(0.25));
        assert_eq!(counted("[0/0] x"), None);
        assert_eq!(counted("[base] x"), None);
        assert_eq!(counted("Working on the system installation"), None);
    }

    #[test]
    fn what_is_shared_counts_once() {
        let r = Room { free: 100, own: vec![1, 2, 4], shared: vec![(10, vec![0, 1]), (20, vec![2])] };
        assert_eq!(r.takes(&[true, true, false]), 13);
        assert_eq!(r.takes(&[false, false, true]), 24);
        assert_eq!(r.takes(&[]), 0);
    }
}
