//! Dictation (the Handy extra): `discovery dictate` starts and stops
//! listening, for Super + H and for a mouse button.
//!
//! Handy takes one order from outside: "toggle". Hold to talk used to send
//! it on the press and again on the release, which only works while both
//! sides agree on what Handy is doing. They stop agreeing as soon as one
//! start doesn't happen (the microphone didn't open, Handy was still
//! starting, a press was missed): the release then starts a recording
//! instead of ending one, the microphone stays on with nobody holding the
//! button, and nothing is ever typed (5.112).
//!
//! So a press and a release now say what they mean (`dictate start`,
//! `dictate stop`), and Discovery looks before it toggles: Handy opens its
//! microphone stream when it starts listening and closes it when it stops,
//! and the sound server shows that stream. A press toggles only when Handy
//! isn't listening, a release only when it is. A release that comes while a
//! start is still under way waits for the recording to begin and ends it
//! then.
//!
//! And nothing is taken on trust (5.135): every order leaves a small guard
//! behind (`dictate guard TURN`, a unit of its own, so it outlives Solaar)
//! that sees it through. It ends a recording whose release never came
//! (Solaar was started over, or nobody holds a button for five minutes) and
//! checks that a stop really closed the microphone: if not it asks again,
//! then cancels, then starts Handy over.
//!
//! The guard also stays until the words are on the screen (5.141). Handy's
//! log says how each dictation ended (handylog.rs); when the words were
//! lost on the way, they are worked out again from the recording Handy keeps
//! and put on the clipboard, and Handy is started over if it is the cause.
//! Above all after an update of Handy: one that was running keeps listening
//! and refuses to write anything out until it is started again.

use crate::handylog::{self, End, Mark, Outcome, Reader, Refusal};
use crate::util::{self, Lock, Result};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// The Dictation extra's launcher (setup.rs writes it).
pub const HANDY: &str = "/usr/local/bin/handy";

/// What was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Super + H, or a button set to "press to start and stop".
    Tap,
    /// A hold-to-talk button went down.
    Press,
    /// It came back up.
    Release,
}

impl Event {
    fn word(self) -> &'static str {
        match self {
            Event::Tap => "toggle",
            Event::Press => "start",
            Event::Release => "stop",
        }
    }
}

/// Whether Handy has its microphone stream open and running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mic {
    On,
    Off,
    /// It can't be told: the sound server didn't answer, or Handy is set to
    /// keep the microphone open between recordings.
    Unknown,
}

/// What Handy is doing, as far as can be seen from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    /// Not running.
    Gone,
    Up(Mic),
}

impl Seen {
    fn words(self) -> &'static str {
        match self {
            Seen::Gone => "Handy not running",
            Seen::Up(Mic::On) => "listening",
            Seen::Up(Mic::Off) => "not listening",
            Seen::Up(Mic::Unknown) => "can't see whether it listens",
        }
    }
}

/// What to do about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Nothing,
    /// Send Handy its toggle.
    Toggle,
    /// Take back a start that Handy holds until it has written out the words
    /// before (the button came up first). It is the toggle once more.
    Forget,
    /// Start Handy, already listening.
    Launch,
    /// A start that was asked for never began: say so.
    GaveUp,
    /// It was listening and its microphone went away (unplugged, or the sound
    /// server was started over). Handy still counts it as a recording and has
    /// kept what it heard until then: end it, so that much is typed, and say so.
    Lost,
}

/// Handy gives its microphone ten seconds to open; a start asked for can
/// still begin for this long.
const OPENING_MS: u64 = 12_000;
/// The same for a Handy that had to be started first.
const STARTING_MS: u64 = 20_000;
/// After a stop Handy writes the words out, and holds a start that comes
/// meanwhile until it has finished.
const BUSY_MS: u64 = 20_000;
/// The microphone stream is still seen for a moment after a stop.
const CLOSING_MS: u64 = 600;

/// What is remembered between a press and its release, in the account's
/// run folder (gone at sign-out). Times are milliseconds since the computer
/// started.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// Counts the orders, so one still waiting for Handy knows when a newer
    /// one has taken over.
    pub turn: u64,
    /// When Handy was asked to start listening, while it hasn't been seen
    /// listening since.
    pub asked: Option<u64>,
    /// That ask had to start Handy itself.
    pub cold: bool,
    /// When Handy was last told to stop listening.
    pub stopped: Option<u64>,
    /// Believed to be listening, for when it can't be seen.
    pub on: bool,
    /// When the notice about a start that led nowhere was last shown.
    pub warned: Option<u64>,
    /// What the last order wants of the microphone, and when it came.
    pub want: Want,
    pub since: u64,
    /// The Solaar that will report the release of a held button (0: another
    /// way in, such as keyd).
    pub solaar: u32,
    /// When the button behind the newest order moved (the clock ticks at
    /// which its process began).
    pub born: u64,
    /// When the newest recording was asked for.
    pub began: Option<u64>,
    /// A start was given up on that Handy may still be holding: should its
    /// microphone open after all, nobody is waiting for it.
    pub owed: Option<u64>,
    /// Where Handy's log ended just before the newest start and stop.
    pub start_mark: Mark,
    pub stop_mark: Mark,
    /// What the log says right now, looked up for each step and not kept: is
    /// Handy still writing out the words before, and did it turn the start down?
    pub busy: Option<bool>,
    pub refused: Option<Refusal>,
}

/// What the microphone should be doing after the last order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Want {
    #[default]
    Off,
    /// Listening for as long as the button is down.
    Held,
    /// Listening until the next press.
    Tapped,
}

impl State {
    /// Until when the start that was asked for may still begin.
    fn pending_until(&self) -> Option<u64> {
        let asked = self.asked?;
        let own = asked + if self.cold { STARTING_MS } else { OPENING_MS };
        // Asked while Handy may still have been writing out the words before.
        let busy = self.stopped.filter(|s| *s <= asked && self.busy != Some(false)).map(|s| s + BUSY_MS).unwrap_or(0);
        Some(own.max(busy))
    }

    fn pending(&self, now: u64) -> bool {
        self.asked.is_some() && self.refused.is_none() && (self.busy == Some(true) || self.pending_until().is_some_and(|t| now < t))
    }

    /// While Handy is seen writing, a start hasn't had its chance yet: its
    /// time begins when that is done.
    fn hold_the_clock(&mut self, now: u64) {
        if self.busy == Some(true) && self.asked.is_some() {
            self.asked = Some(now);
        }
    }

    /// Give up on the start that was asked for.
    fn give_up(&mut self, seen: Seen, now: u64) -> Do {
        self.asked = None;
        self.on = false;
        // Turned down is over and done with; otherwise Handy may hold it yet.
        self.owed = (self.refused.is_none() && seen != Seen::Gone).then_some(now);
        Do::GaveUp
    }

    pub fn parse(text: &str, now: u64) -> State {
        let mut s = State::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            let n = v.trim().parse::<u64>().ok();
            match k.trim() {
                "turn" => s.turn = n.unwrap_or(0),
                "asked" => s.asked = n,
                "cold" => s.cold = n == Some(1),
                "stopped" => s.stopped = n,
                "on" => s.on = n == Some(1),
                "warned" => s.warned = n,
                "want" => {
                    s.want = match v.trim() {
                        "held" => Want::Held,
                        "tapped" => Want::Tapped,
                        _ => Want::Off,
                    }
                }
                "since" => s.since = n.unwrap_or(0),
                "born" => s.born = n.unwrap_or(0),
                "solaar" => s.solaar = n.unwrap_or(0) as u32,
                "began" => s.began = n,
                "owed" => s.owed = n,
                "start_mark" => s.start_mark = Mark::parse(v).unwrap_or_default(),
                "stop_mark" => s.stop_mark = Mark::parse(v).unwrap_or_default(),
                _ => {}
            }
        }
        // Times from before the computer was last started mean nothing now.
        if [s.asked, s.stopped, s.warned, s.began, s.owed, Some(s.since)].iter().flatten().any(|t| *t > now) {
            return State { turn: s.turn, ..State::default() };
        }
        s
    }

    pub fn render(&self) -> String {
        let want = match self.want {
            Want::Off => "off",
            Want::Held => "held",
            Want::Tapped => "tapped",
        };
        let mut out = format!("turn={}\ncold={}\non={}\nwant={want}\nsince={}\nsolaar={}\nborn={}\n", self.turn, self.cold as u8, self.on as u8, self.since, self.solaar, self.born);
        out.push_str(&format!("start_mark={}\nstop_mark={}\n", self.start_mark.render(), self.stop_mark.render()));
        for (k, v) in [("asked", self.asked), ("stopped", self.stopped), ("warned", self.warned), ("began", self.began), ("owed", self.owed)] {
            if let Some(v) = v {
                out.push_str(&format!("{k}={v}\n"));
            }
        }
        out
    }
}

/// A recording that was just told to stop still shows its stream for a
/// moment (longer when Handy is set to record a little past the release).
pub fn settled(seen: Seen, s: &State, now: u64, tail_ms: u64) -> Seen {
    let closing = s.stopped.is_some_and(|t| now.saturating_sub(t) < CLOSING_MS + tail_ms);
    if seen == Seen::Up(Mic::On) && closing {
        Seen::Up(Mic::Off)
    } else {
        seen
    }
}

/// Ask Handy to start listening, unless a start is already on its way.
fn ask(s: &mut State, seen: Seen, now: u64) -> Do {
    s.owed = None;
    match seen {
        Seen::Gone if s.cold && s.pending(now) => Do::Nothing,
        Seen::Gone => {
            s.asked = Some(now);
            s.cold = true;
            s.on = true;
            Do::Launch
        }
        Seen::Up(Mic::On) => {
            s.asked = None;
            s.on = true;
            Do::Nothing
        }
        // Toggling again now would take the first one back.
        Seen::Up(Mic::Off) if s.pending(now) => Do::Nothing,
        Seen::Up(Mic::Off) => {
            s.asked = Some(now);
            s.cold = false;
            s.on = true;
            Do::Toggle
        }
        Seen::Up(Mic::Unknown) => {
            s.asked = None;
            if s.on {
                Do::Nothing
            } else {
                s.on = true;
                Do::Toggle
            }
        }
    }
}

/// The button is up: stop listening now, or leave the start that was asked
/// for pending so `tick` ends it as soon as it has begun.
fn settle(s: &mut State, seen: Seen, now: u64) -> Do {
    match seen {
        Seen::Up(Mic::On) => {
            s.asked = None;
            s.on = false;
            s.stopped = Some(now);
            Do::Toggle
        }
        Seen::Up(Mic::Unknown) => {
            s.asked = None;
            if s.on {
                s.on = false;
                s.stopped = Some(now);
                Do::Toggle
            } else {
                Do::Nothing
            }
        }
        Seen::Up(Mic::Off) | Seen::Gone => {
            // Handy went away after it was asked: nothing will begin.
            let lost = seen == Seen::Gone && !s.cold;
            if s.pending(now) && !lost {
                // Known to be held: a second toggle takes it back at once.
                // Waiting for it instead left the microphone on when the
                // writing took longer than the wait (5.141).
                if s.busy == Some(true) && seen == Seen::Up(Mic::Off) {
                    s.asked = None;
                    s.on = false;
                    s.owed = Some(now);
                    return Do::Forget;
                }
                return Do::Nothing;
            }
            if s.asked.is_some() {
                return s.give_up(seen, now);
            }
            let was_on = std::mem::replace(&mut s.on, false);
            if was_on && s.want != Want::Off && seen == Seen::Up(Mic::Off) {
                s.stopped = Some(now);
                Do::Lost
            } else {
                Do::Nothing
            }
        }
    }
}

/// Every order is a process of its own, and quick ones can overtake each
/// other on the way here: a press handled after its own release would leave
/// the microphone on with nobody holding the button. One that comes late like
/// that no longer counts. A tap always does: each one turns it around.
pub fn too_late(s: &State, ev: Event, born: u64) -> bool {
    ev != Event::Tap && born != 0 && born < s.born
}

/// What one order does, given what Handy is seen doing.
pub fn decide(s: &mut State, ev: Event, seen: Seen, now: u64) -> Do {
    s.turn += 1;
    s.since = now;
    let what = match ev {
        Event::Press => ask(s, seen, now),
        Event::Release => settle(s, seen, now),
        Event::Tap => match seen {
            Seen::Gone => ask(s, seen, now),
            Seen::Up(Mic::On) => settle(s, seen, now),
            Seen::Up(Mic::Off) if s.busy == Some(true) && s.pending(now) => settle(s, seen, now),
            // Always a toggle, also on top of a start that hasn't begun yet:
            // that is what a second tap means.
            Seen::Up(Mic::Off) => {
                s.owed = None;
                s.asked = Some(now);
                s.cold = false;
                s.on = true;
                Do::Toggle
            }
            Seen::Up(Mic::Unknown) => {
                s.asked = None;
                s.on = !s.on;
                if !s.on {
                    s.stopped = Some(now);
                }
                Do::Toggle
            }
        },
    };
    s.want = match ev {
        Event::Press => Want::Held,
        Event::Release => Want::Off,
        // `on` says which way this one went.
        Event::Tap if s.on => Want::Tapped,
        Event::Tap => Want::Off,
    };
    what
}

/// Nobody holds a button this long: its release was missed.
const HELD_MS: u64 = 5 * 60_000;
/// Dictation started with a press and forgotten.
const TAPPED_MS: u64 = 30 * 60_000;
/// How long a stop may take to close the microphone before it is asked again,
/// and between one attempt and the next.
const LETTING_GO_MS: u64 = 4_000;
/// How long a start that was given up on is still watched for.
const OWED_MS: u64 = 3 * 60_000;

/// What the guard does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Wait,
    /// All is as the last order wants it: nothing left to guard.
    Done,
    /// The release never came: end the recording (the words are typed).
    Missed,
    /// Listening for far too long: end it.
    TooLong,
    /// The stop never reached Handy: send it again.
    Again,
    /// Handy had the stop and kept the microphone: cancel the recording.
    Cancel,
    /// That didn't help either: end Handy, which closes it for certain.
    Restart,
    /// Handy went away while it was listening.
    Crashed,
    /// Only its microphone did.
    Lost,
}

/// What the guard keeps in mind from one look to the next.
#[derive(Debug, Clone, Default)]
pub struct Watch {
    /// The microphone was seen open.
    seen_on: bool,
    /// Attempts at closing it, and when the last one was.
    tries: u32,
    tried: u64,
    /// It was told to cancel, or is past listening to orders.
    cancelled: bool,
    /// Looks in a row at a microphone that closed by itself: one can be the
    /// stream moving to another microphone.
    gone: u32,
}

/// One look by the guard. `solaar_there`: the Solaar that saw the press still
/// runs.
pub fn guard(s: &State, w: &mut Watch, seen: Seen, now: u64, tail_ms: u64, solaar_there: bool) -> Act {
    let on = seen == Seen::Up(Mic::On);
    let blind = seen == Seen::Up(Mic::Unknown);
    let was_on = w.seen_on;
    w.seen_on |= on;
    let age = now.saturating_sub(s.since);
    let owed = s.owed.is_some_and(|t| now.saturating_sub(t) < OWED_MS) && seen != Seen::Gone;
    if s.want == Want::Off {
        if blind {
            // Nothing to go by; don't wait for ever.
            return if age > 60_000 { Act::Done } else { Act::Wait };
        }
        if !on {
            return if owed || s.pending(now) { Act::Wait } else { Act::Done };
        }
        // A start nobody waits for any more began after all: nothing in it is
        // meant to be typed.
        if owed && !w.cancelled {
            w.cancelled = true;
            w.tried = now;
            return Act::Cancel;
        }
        // Counted from the last thing done about it.
        let from = s.since.max(s.stopped.unwrap_or(0)).max(w.tried);
        if now.saturating_sub(from) < LETTING_GO_MS + tail_ms {
            return Act::Wait;
        }
        w.tries += 1;
        w.tried = now;
        let sent = s.asked.is_none() && s.stopped.is_some_and(|t| t >= s.since);
        if w.tries == 1 && !sent {
            return Act::Again;
        }
        return if std::mem::replace(&mut w.cancelled, true) { Act::Restart } else { Act::Cancel };
    }
    if on || blind {
        w.gone = 0;
        let limit = if s.want == Want::Held { HELD_MS } else { TAPPED_MS };
        return match () {
            _ if s.want == Want::Held && !solaar_there => Act::Missed,
            _ if age > limit => Act::TooLong,
            _ => Act::Wait,
        };
    }
    if was_on && seen == Seen::Gone {
        return Act::Crashed;
    }
    if was_on {
        w.gone += 1;
        return if w.gone > 1 { Act::Lost } else { Act::Wait };
    }
    if owed || s.pending(now) || age < LETTING_GO_MS {
        Act::Wait
    } else {
        Act::Done
    }
}

/// A later look for an order that left a start pending (`turn` is the
/// state's count just after that order). A press waits to see the recording
/// begin, so a start that never does is noticed; a release waits to end it.
pub fn tick(s: &mut State, turn: u64, ev: Event, seen: Seen, now: u64) -> Do {
    if s.turn != turn || s.asked.is_none() {
        return Do::Nothing;
    }
    if ev == Event::Release {
        return settle(s, seen, now);
    }
    match seen {
        Seen::Up(Mic::On) | Seen::Up(Mic::Unknown) => {
            s.asked = None;
            Do::Nothing
        }
        Seen::Gone if !s.cold => s.give_up(seen, now),
        _ if s.pending(now) => Do::Nothing,
        _ => s.give_up(seen, now),
    }
}

// ---------------------------------------------------------------- looking at Handy

/// The Handy that takes orders, from `busctl --user list`: the process that
/// holds its single-instance name on the session bus (com.pais.handy.SingleInstance,
/// sometimes with a version after it; org.com_pais_handy.SingleInstance
/// before Handy 0.7.9).
pub fn handy_on_bus(list: &str) -> Option<u32> {
    list.lines().find_map(|l| {
        let mut w = l.split_whitespace();
        let name = w.next()?;
        let ours = name.starts_with("com.pais.handy.SingleInstance") || (name.starts_with("org.com_pais_handy") && name.contains(".SingleInstance"));
        // A name nobody holds right now (it could be started) has "-" here.
        // Only a number that names one process: to the kernel 0 means this
        // whole group and -1 everything the account runs, and this number is
        // sent signals (see `end`).
        w.next().filter(|_| ours)?.parse::<u32>().ok().filter(|p| (2..=i32::MAX as u32).contains(p))
    })
}

fn handy_pid() -> Option<u32> {
    let o = util::run(&["timeout", "3", "busctl", "--user", "list", "--no-legend", "--acquired"]).ok()?;
    handy_on_bus(&o.out)
}

/// In `pactl -f json list source-outputs`: does the Handy with this process
/// number have a microphone stream that is running? None when the list
/// can't be read.
///
/// Handy records through the sound server's PulseAudio side (its stream is
/// named cpal-pulseaudio-PID, and newer ones carry the process number) or
/// through ALSA ("PipeWire ALSA [handy]"). A stream that was never connected
/// to a microphone (paused, no source) is one Handy is still trying to open.
pub fn stream_running(json: &str, pid: u32) -> Option<bool> {
    let v: Value = serde_json::from_str(json).ok()?;
    let pid_s = pid.to_string();
    let tail = format!("-{pid}");
    Some(v.as_array()?.iter().any(|o| {
        let p = &o["properties"];
        let text = |k: &str| p[k].as_str().unwrap_or("");
        let names = [text("application.name"), text("node.name"), text("media.name")];
        let ours = text("application.process.id") == pid_s
            || text("application.process.binary") == "handy"
            || names.iter().any(|n| n.ends_with(&tail) || n.to_lowercase().contains("handy"));
        let paused = o["corked"].as_bool() == Some(true);
        let unconnected = o["source"].as_u64() == Some(u32::MAX as u64);
        ours && !paused && !unconnected
    }))
}

/// What Handy's own settings say that matters here.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HandySettings {
    /// The microphone stays open between recordings, so its stream says nothing.
    pub always_open: bool,
    /// Milliseconds Handy keeps recording after a stop.
    pub tail_ms: u64,
    /// Handy was told which microphone to use, so the one other apps use
    /// says nothing about it.
    pub own_mic: bool,
}

pub fn parse_settings(json: &str) -> HandySettings {
    let Ok(v) = serde_json::from_str::<Value>(json) else { return HandySettings::default() };
    let s = if v["settings"].is_object() { &v["settings"] } else { &v };
    HandySettings {
        always_open: s["always_on_microphone"].as_bool() == Some(true) || s["lazy_stream_close"].as_bool() == Some(true),
        tail_ms: s["extra_recording_buffer_ms"].as_u64().unwrap_or(0).min(5000),
        own_mic: s["selected_microphone"].as_str().is_some_and(|m| !m.is_empty() && !m.eq_ignore_ascii_case("default")),
    }
}

/// Where Handy keeps its settings, its log and its recordings.
fn data_dir(home: &Path) -> PathBuf {
    std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(|| home.join(".local/share")).join("com.pais.handy")
}

fn handy_settings(home: &Path) -> HandySettings {
    util::read_opt(&data_dir(home).join("settings_store.json")).map(|t| parse_settings(&t)).unwrap_or_default()
}

fn mic(pid: u32, set: &HandySettings) -> Mic {
    if set.always_open || !util::have("pactl") {
        return Mic::Unknown;
    }
    let list = util::run(&["timeout", "3", "pactl", "-f", "json", "list", "source-outputs"]).ok().filter(|o| o.code == 0).map(|o| o.out);
    match list.as_deref().and_then(|l| stream_running(l, pid)) {
        Some(true) => Mic::On,
        Some(false) => Mic::Off,
        None => Mic::Unknown,
    }
}

fn look(set: &HandySettings) -> (Seen, Option<u32>) {
    match handy_pid() {
        Some(pid) => (Seen::Up(mic(pid, set)), Some(pid)),
        None => (Seen::Gone, None),
    }
}

// ---------------------------------------------------------------- telling Handy

fn handy_command(order: &str) -> Command {
    let mut c = Command::new(HANDY);
    // Should Handy have just gone away, this one becomes Handy itself:
    // hidden, with no tray icon (5.74), and listening.
    c.args(["--start-hidden", "--no-tray", order]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// In /proc/PID/status: does the process handle this signal itself? One it
/// doesn't handle would end it.
pub fn catches(status: &str, signal: i32) -> bool {
    status
        .lines()
        .find_map(|l| l.strip_prefix("SigCgt:"))
        .and_then(|m| u64::from_str_radix(m.trim(), 16).ok())
        .is_some_and(|m| signal >= 1 && signal <= 64 && m & (1u64 << (signal - 1)) != 0)
}

/// Handy's other way in: it toggles on SIGUSR2, once it has set that up.
fn signal(pid: u32) -> bool {
    let ready = util::read_opt(Path::new(&format!("/proc/{pid}/status"))).is_some_and(|s| catches(&s, libc::SIGUSR2));
    // SAFETY: a signal to a process of this account that handles it.
    ready && unsafe { libc::kill(pid as i32, libc::SIGUSR2) } == 0
}

/// Send the toggle: true when Handy has it. The order goes through a second
/// `handy`, which hands it over and ends. One that can't (it needs the
/// desktop for its own window toolkit before it gets that far) ends with an
/// error, and the signal is sent instead. One that hangs is ended after four
/// seconds, so a release never queues up behind it.
fn toggle(pid: Option<u32>) -> (bool, String) {
    order_handy(TOGGLE, pid)
}

const TOGGLE: &str = "--toggle-transcription";
const CANCEL: &str = "--cancel";

fn order_handy(what: &str, pid: Option<u32>) -> (bool, String) {
    let mut child = match handy_command(what).spawn() {
        Ok(c) => c,
        Err(e) => return (false, format!("handy could not be started: {e}")),
    };
    for _ in 0..80 {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => return (true, "sent".into()),
            Ok(Some(st)) => {
                return match pid {
                    Some(p) if what == TOGGLE && signal(p) => (true, format!("handy ended with {st}, sent as a signal instead")),
                    _ => (false, format!("handy ended with {st}")),
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return (false, format!("handy could not be waited for: {e}")),
        }
    }
    // Still there: it found no Handy to hand the order to and became Handy
    // itself (then it stays), or it hangs.
    if handy_pid() == Some(child.id()) {
        return (true, "no Handy was running after all: started".into());
    }
    let _ = child.kill();
    let _ = child.wait();
    (false, "handy did not answer in four seconds".into())
}

/// Start Handy hidden and already listening; it carries on by itself.
fn launch(listening: bool) -> (bool, String) {
    match crate::handy::welcome_person(Path::new(crate::handy::DIR), &home()) {
        Ok(true) => note(&home(), "Dictation was set up for this person"),
        Ok(false) => {}
        Err(e) => note(&home(), &format!("Dictation could not be set up for this person: {e}")),
    }
    if let Err(e) = crate::handy::tune(&home(), false) {
        note(&home(), &format!("Handy's settings could not be brought up to date: {e}"));
    }
    let mut c = Command::new("setsid");
    // Run by the update's own unit, outside the desktop.
    if std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_none() {
        c.envs(crate::mouse::session_env().unwrap_or_default());
    }
    let st = c.arg("-f").arg(HANDY).args(["--start-hidden", "--no-tray"]).args(listening.then_some(TOGGLE)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    match st {
        Ok(s) if s.success() => (true, "starting Handy".into()),
        Ok(s) => (false, format!("Handy could not be started ({s})")),
        Err(e) => (false, format!("Handy could not be started: {e}")),
    }
}

// ---------------------------------------------------------------- the command

/// The clock tick at which this process began, from its /proc/self/stat (the
/// name in it may hold spaces and brackets). 0: can't be told.
pub fn began_at(stat: &str) -> u64 {
    stat.rsplit_once(')').and_then(|(_, t)| t.split_whitespace().nth(19)).and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn now_ms() -> u64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: fills in the struct it is given.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty()).unwrap_or_else(|| "/tmp".into()))
}

pub fn log_path(home: &Path) -> PathBuf {
    home.join(".local/state/discovery/dictate.log")
}

/// One line in the dictation log (`discovery bug` sends its end along).
fn note(home: &Path, line: &str) {
    let p = log_path(home);
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Small: start over past 100 KB.
    if std::fs::metadata(&p).map(|m| m.len() > 100_000).unwrap_or(false) {
        let _ = std::fs::remove_file(&p);
    }
    let entry = format!("{} {line}\n", util::fmt_time(util::now_unix(), "%Y-%m-%d %H:%M:%S", true));
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| std::io::Write::write_all(&mut f, entry.as_bytes()));
}

fn tell(tty: bool, msg: &str) {
    if tty {
        println!("{msg}");
    } else {
        let _ = Command::new("notify-send").args(["-a", "DiscoveryOS", "Dictation", msg]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

const NOT_SET_UP: &str = "Dictation isn't set up. Add it in Ground Control: Change your apps, Use cases, AI assistants, Dictation.";
const NO_START: &str = "Dictation didn't start listening. Open Handy from your apps to see why: it may have no speech model, or it couldn't open the microphone (Ground Control, Settings, Microphone has a test).";

const NO_MODEL: &str = "Dictation has no speech model to turn your words into text, so it didn't listen. Open Handy from your apps and pick one.";
const NO_MIC: &str = "Dictation couldn't open the microphone. Ground Control, Settings, Microphone shows which ones work.";
const STILL_WRITING: &str = "Dictation was still writing out what you said before, so it didn't hear that. Say it again.";

const LOST: &str = "The microphone went away while you were speaking. What it heard until then is typed; say the rest again.";

struct Files {
    home: PathBuf,
    lock: PathBuf,
    state: PathBuf,
    /// Handy's own log.
    log: PathBuf,
}

impl Files {
    fn new() -> Files {
        let (home, dir) = (home(), util::runtime_dir());
        Files { lock: dir.join("discovery-dictate.lock"), state: dir.join("discovery-dictate.state"), log: data_dir(&home).join("logs/handy.log"), home }
    }

    fn state(&self) -> State {
        State::parse(&util::read_opt(&self.state).unwrap_or_default(), now_ms())
    }
}

/// What Handy's log says about the start that is waited for.
fn look_in_log(f: &Files, s: &mut State, now: u64) {
    if s.asked.is_none() {
        return;
    }
    s.refused = handylog::refused(&f.log, s.start_mark);
    // Only what was stopped before it can be in its way.
    if s.stopped.is_some_and(|t| s.began.is_none_or(|b| t <= b)) {
        s.busy = handylog::busy(&f.log, s.stop_mark);
    }
    s.hold_the_clock(now);
}

/// One look and one step, with the lock held: orders arrive in pairs a
/// moment apart (a press and its release), each from its own process.
fn step(f: &Files, set: &HandySettings, tty: bool, order: Option<Event>, waiting: Option<(u64, Event)>) -> (State, Do, bool) {
    let _lock = Lock::take_wait(&f.lock, 6).ok();
    let now = now_ms();
    let before = State::parse(&util::read_opt(&f.state).unwrap_or_default(), now);
    let mut s = before.clone();
    if let Some(ev) = order {
        let born = began_at(&util::read_opt(Path::new("/proc/self/stat")).unwrap_or_default());
        if too_late(&s, ev, born) {
            note(&f.home, &format!("{}: overtaken by a newer order, nothing to do", ev.word()));
            // Someone else's turn: nothing to wait for.
            return (State { turn: 0, asked: None, want: Want::Off, on: false, ..s }, Do::Nothing, true);
        }
        s.born = s.born.max(born);
    }
    let (raw, pid) = look(set);
    let seen = settled(raw, &s, now, set.tail_ms);
    look_in_log(f, &mut s, now);
    let mark = Mark::now(&f.log);
    let what = match (order, waiting) {
        (Some(ev), _) => decide(&mut s, ev, seen, now),
        (None, Some((turn, ev))) => tick(&mut s, turn, ev, seen, now),
        (None, None) => Do::Nothing,
    };
    if order == Some(Event::Press) {
        // The one that ran this: a rule's command is Solaar's own child.
        let all = crate::mouse::solaar_pids();
        let parent = std::os::unix::process::parent_id();
        s.solaar = all.iter().find(|p| **p == parent).copied().unwrap_or(0);
    }
    match what {
        Do::Toggle | Do::Launch if s.on => (s.began, s.start_mark) = (Some(now), mark),
        Do::Toggle | Do::Lost => s.stop_mark = mark,
        _ => {}
    }
    let (ok, how) = match what {
        Do::Toggle | Do::Forget | Do::Lost => toggle(pid),
        Do::Launch => launch(true),
        Do::Nothing | Do::GaveUp => (true, String::new()),
    };
    if !ok {
        // Handy never got it: as if it hadn't been asked.
        s = State { turn: s.turn, warned: s.warned, want: s.want, since: s.since, born: s.born, ..before.clone() };
    }
    // Not kept from one look to the next.
    let refused = s.refused.take();
    s.busy = None;
    let mut warn = false;
    if what == Do::GaveUp && s.warned.is_none_or(|t| now.saturating_sub(t) > 60_000) {
        s.warned = Some(now);
        warn = true;
    }
    if s != before {
        let _ = util::write_atomic(&f.state, s.render().as_bytes(), 0o600);
    }
    let name = order.or(waiting.map(|w| w.1)).map(Event::word).unwrap_or("");
    let later = if order.is_none() { ", later" } else { "" };
    match what {
        Do::Toggle => note(&f.home, &format!("{name}{later}: {}, toggled ({how})", seen.words())),
        Do::Launch => note(&f.home, &format!("{name}: {} ({how})", seen.words())),
        Do::GaveUp => note(&f.home, &format!("{name}{later}: {}, the start that was asked for never began{}", seen.words(), match refused {
            Some(Refusal::NoModel) => " (Handy has no speech model)",
            Some(Refusal::NoMicrophone) => " (Handy could not open the microphone)",
            None => "",
        })),
        Do::Forget => note(&f.home, &format!("{name}{later}: Handy is still writing out the words before, start taken back ({how})")),
        Do::Lost => note(&f.home, &format!("{name}: the microphone went away while listening, ended ({how})")),
        Do::Nothing if order.is_some() => note(&f.home, &format!("{name}: {}, nothing to do{}", seen.words(), if s.asked.is_some() { " yet" } else { "" })),
        Do::Nothing => {}
    }
    drop(_lock);
    if warn {
        tell(tty, match refused {
            Some(Refusal::NoModel) => NO_MODEL,
            Some(Refusal::NoMicrophone) => NO_MIC,
            None => NO_START,
        });
    }
    // Not for a touch of the button.
    if what == Do::Forget && s.began.is_some_and(|t| now.saturating_sub(t) > 700) {
        tell(tty, STILL_WRITING);
    }
    if what == Do::Lost {
        lost(f);
        tell(tty, LOST);
    }
    (s, what, ok)
}

/// The person has been told that the microphone went away: no second notice
/// when little or nothing comes of that recording.
fn lost(f: &Files) {
    let _ = util::write_atomic(&f.state.with_extension("lost"), now_ms().to_string().as_bytes(), 0o600);
}

/// How seldom the notice about an unheard microphone comes back.
const UNHEARD_AGAIN_MS: u64 = 10 * 60_000;

/// While Handy listens, listen along: words that never reach the microphone
/// (it is muted, or apps use a webcam's that hears nothing) otherwise just
/// vanish, with nothing on the screen to say why (5.135).
fn listen_along(f: &Files, turn: u64, tty: bool) {
    let Some(st) = crate::mic::state() else { return };
    let said = f.state.with_extension("unheard");
    let recently = util::read_opt(&said).and_then(|t| t.trim().parse::<u64>().ok()).is_some_and(|t| t <= now_ms() && now_ms() - t < UNHEARD_AGAIN_MS);
    if recently {
        return;
    }
    let say = |msg: &str| {
        let _ = util::write_atomic(&said, now_ms().to_string().as_bytes(), 0o600);
        note(&f.home, msg);
        tell(tty, msg);
    };
    if let Some(p) = st.problem() {
        say(&format!("{} Ground Control, Settings, Microphone can fix it.", p.what()));
        return;
    }
    let Some(mine) = st.current().cloned() else { return };
    let began = now_ms();
    let state = &f.state;
    let going = move || State::parse(&util::read_opt(state).unwrap_or_default(), now_ms()).turn == turn;
    // The one microphone first, and only for as long as it takes to hear
    // someone: opening them all lit up every webcam at each dictation (5.141).
    let first = crate::mic::listen_until_heard(&mine, 3, &going);
    if !matches!(first.0, crate::mic::Heard::Nothing | crate::mic::Heard::Silence | crate::mic::Heard::Faint) {
        return;
    }
    // It hears nothing: does another one? A Bluetooth headset is only
    // listened to when it is the one in use: opening its microphone turns its
    // music into phone-call sound.
    let mut mics = vec![mine];
    mics.extend(st.mics.iter().filter(|m| m.name != st.default && !(m.name.starts_with("bluez") || m.muted || m.unplugged)).take(3).cloned());
    let mut heard = if going() { crate::mic::listen_while(&mics, 17, &going) } else { Vec::new() };
    // A quick tap says nothing about the microphone.
    if now_ms() - began < 2500 {
        return;
    }
    if heard.is_empty() {
        heard.push(first);
    }
    if let Some(msg) = crate::mic::unheard(&crate::mic::State { default: st.default, mics }, &heard) {
        say(&msg);
    }
}

/// `discovery dictate` (toggle), `dictate start` and `dictate stop`.
pub fn run(ev: Event, tty: bool) -> Result<u8> {
    if !Path::new(HANDY).exists() {
        tell(tty, NOT_SET_UP);
        return Ok(1);
    }
    let f = Files::new();
    let set = handy_settings(&f.home);
    let (mut s, did, ok) = step(&f, &set, tty, Some(ev), None);
    let turn = s.turn;
    // Seen through by a guard, unless there is nothing to see through.
    if s.want != Want::Off || s.asked.is_some() || did != Do::Nothing {
        post_guard(turn);
    }
    let began = ok && s.on && matches!(did, Do::Toggle | Do::Launch);
    // A start is on its way: see it begin (a press), or end it once it has
    // (a release), until a newer order takes over.
    while s.turn == turn && s.asked.is_some() {
        std::thread::sleep(Duration::from_millis(150));
        s = step(&f, &set, tty, None, Some((turn, ev))).0;
    }
    if began && s.turn == turn && s.on && !set.own_mic {
        listen_along(&f, turn, tty);
    }
    Ok(if ok { 0 } else { 1 })
}

/// Leave the guard for this order behind. As a unit of its own it outlives
/// Solaar (which ran this, and may be started over at any moment) and is
/// started again should it fail.
fn post_guard(turn: u64) {
    let me = std::env::current_exe().ok().filter(|p| p.exists()).unwrap_or_else(|| "/usr/bin/discovery".into());
    let turn = turn.to_string();
    let mut c = Command::new("systemd-run");
    c.args(["--user", "--collect", "--quiet", "--slice=app.slice", "-p", "Restart=on-failure", "-p", "RestartSec=1", "-p", "KillMode=process"]);
    // Handy may have to be started from there: it needs the desktop.
    for k in ["WAYLAND_DISPLAY", "DISPLAY", "XAUTHORITY", "XDG_CURRENT_DESKTOP", "XDG_SESSION_TYPE", "XDG_DATA_HOME", "DBUS_SESSION_BUS_ADDRESS"] {
        if let Some(v) = std::env::var_os(k).filter(|v| !v.is_empty()) {
            let mut a = std::ffi::OsString::from(format!("--setenv={k}="));
            a.push(v);
            c.arg(a);
        }
    }
    c.arg("--").arg(&me).args(["dictate", "guard", &turn]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if !c.status().map(|s| s.success()).unwrap_or(false) {
        let _ = Command::new("setsid").arg("-f").arg(&me).args(["dictate", "guard", &turn]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

const RESTARTED: &str = "Handy didn't let go of the microphone, so it was started over. The microphone is off; say that last part again.";
const CRASHED: &str = "Handy stopped while it was listening. It was started again; say that last part again.";

/// `discovery dictate guard TURN`: see one order through (5.135).
pub fn guard_run(turn: u64) -> Result<u8> {
    let f = Files::new();
    let set = handy_settings(&f.home);
    let mut w = Watch::default();
    let mut readied = false;
    // The stop this guard sees through to the words.
    let mut take: Option<Take> = None;
    loop {
        let lock = Lock::take_wait(&f.lock, 6).ok();
        let now = now_ms();
        let mut s = f.state();
        // A newer order has its own guard; the words before it are still ours.
        if s.turn != turn {
            drop(lock);
            return see_typed(&f, take);
        }
        look_in_log(&f, &mut s, now);
        let (seen, pid) = look(&set);
        let solaar_there = s.solaar == 0 || Path::new(&format!("/proc/{}", s.solaar)).exists();
        let act = guard(&s, &mut w, seen, now, set.tail_ms, solaar_there);
        let mut said = None;
        if take.is_none() && s.want == Want::Off {
            take = s.stopped.filter(|t| *t >= s.since).map(|t| Take::new(&s, t));
        }
        let mark = Mark::now(&f.log);
        match act {
            Act::Wait => {}
            Act::Done => {
                drop(lock);
                return see_typed(&f, take);
            }
            Act::Missed | Act::TooLong | Act::Again => {
                let (ok, how) = toggle(pid);
                // No use cancelling with a Handy that answers nothing.
                w.cancelled |= !ok;
                let why = match act {
                    Act::Missed => "Solaar went away while the button was down, so its release can't come",
                    Act::TooLong => "listening for far too long",
                    _ => "still listening after the stop",
                };
                note(&f.home, &format!("guard: {why}, {} ({how})", if ok { "stopped" } else { "not stopped yet" }));
                if act == Act::TooLong {
                    said = Some("Dictation had been listening for a long time, so it was stopped.");
                }
                s.want = Want::Off;
                s.on = false;
                s.asked = None;
                s.since = now;
                s.stopped = ok.then(now_ms);
                s.stop_mark = mark;
                let _ = util::write_atomic(&f.state, s.render().as_bytes(), 0o600);
            }
            Act::Cancel => {
                let (_, how) = order_handy(CANCEL, pid);
                note(&f.home, &format!("guard: still listening after the stop, cancelled ({how})"));
                // Thrown away on purpose: no words to wait for.
                take = None;
                (s.stopped, s.owed) = (None, None);
                let _ = util::write_atomic(&f.state, s.render().as_bytes(), 0o600);
            }
            Act::Restart => {
                note(&f.home, "guard: Handy won't let go of the microphone, starting it over");
                if let Some(p) = pid {
                    end(p);
                }
                launch(false);
                said = Some(RESTARTED);
            }
            Act::Lost => {
                let (ok, how) = toggle(pid);
                note(&f.home, &format!("guard: the microphone went away while listening, ended ({how})"));
                (s.want, s.on, s.asked, s.since) = (Want::Off, false, None, now);
                (s.stopped, s.stop_mark) = (ok.then_some(now), mark);
                let _ = util::write_atomic(&f.state, s.render().as_bytes(), 0o600);
                lost(&f);
                said = Some(LOST);
            }
            Act::Crashed => {
                note(&f.home, "guard: Handy went away while listening, starting it again");
                launch(false);
                said = Some(CRASHED);
            }
        }
        drop(lock);
        if let Some(m) = said {
            tell(false, m);
        }
        if matches!(act, Act::Restart | Act::Crashed) {
            return Ok(0);
        }
        // The words are typed by ydotoold: up by the time they are ready.
        if !readied && s.want != Want::Off {
            readied = true;
            let _ = util::run(&["timeout", "3", "systemctl", "--user", "start", "discovery-ydotoold.service"]);
            if let Some(m) = cannot_type() {
                note(&f.home, &format!("guard: {m}"));
                tell(false, m);
            }
        }
        std::thread::sleep(Duration::from_millis(match s.want {
            Want::Off if s.owed.is_some() => 1500,
            Want::Off => 400,
            _ => 1000,
        }));
    }
}

/// A recording that was stopped, and is on its way to becoming words.
#[derive(Debug, Clone)]
struct Take {
    stopped: u64,
    /// How long it ran, in milliseconds.
    long: u64,
    mark: Mark,
    /// Its file is no older than this (seconds since 1970).
    since: i64,
}

impl Take {
    fn new(s: &State, stopped: u64) -> Take {
        let long = s.began.map(|b| stopped.saturating_sub(b)).unwrap_or(0);
        Take { stopped, long, mark: s.stop_mark, since: util::now_unix() - (now_ms().saturating_sub(stopped) / 1000) as i64 - 1 }
    }

    /// Longer than this and Handy isn't going to finish it: a big model on a
    /// slow computer takes about as long as the speaking did.
    fn patience_ms(&self) -> u64 {
        60_000 + 4 * self.long
    }
}

const COPIED: &str = "Your words couldn't be typed, so they were copied instead. Put them where you want them with Ctrl + V.";
const NO_WORDS: &str = "Dictation couldn't turn that into words. It was started over; say that last part again.";
const HEARD_NONE: &str = "Dictation heard no words in that. If you did speak, Ground Control, Settings, Microphone tests what each microphone hears.";
const HEARD_SILENCE: &str = "The microphone sent only silence, so nothing was typed. Ground Control, Settings, Microphone shows which one hears you.";

/// Wait for the words of a stopped recording to be typed, and put it right
/// when they aren't.
fn see_typed(f: &Files, take: Option<Take>) -> Result<u8> {
    if let Some(t) = &take {
        let mut log = Reader::new(&f.log, t.mark);
        let mut o = Outcome { only_ydotool: std::env::var_os("WAYLAND_DISPLAY").is_some(), hook: data_dir(&f.home).join("hooks/transcription").exists(), ..Outcome::default() };
        let (mut heard_of, mut looks) = (false, 0u32);
        let end = loop {
            let said = log.read();
            heard_of |= !said.is_empty();
            let now = now_ms();
            if let Some(e) = said.into_iter().find_map(|s| o.hear(s, now)).or_else(|| o.quiet(now)) {
                break Some(e);
            }
            let waited = now.saturating_sub(t.stopped);
            // A log that says nothing at all: it can't be told.
            if !heard_of && waited > 30_000 {
                break Some(End::Typed);
            }
            looks += 1;
            if waited > t.patience_ms() || (looks % 5 == 0 && handy_pid().is_none()) {
                break None;
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        finish(f, t, end);
    }
    freshen(f);
    Ok(0)
}

/// How a dictation ended (None: Handy stuck in it, or gone), and what is done
/// about it.
fn finish(f: &Files, t: &Take, end: Option<End>) {
    let secs = t.long as f64 / 1000.0;
    // The listening along may just have said what is wrong with the microphone.
    let told = f.state.with_extension("unheard");
    let recently = |ms: u64| [&told, &f.state.with_extension("lost")].into_iter().filter_map(|p| util::read_opt(p)?.trim().parse::<u64>().ok()).any(|at| at <= now_ms() && now_ms() - at < ms);
    match &end {
        Some(End::Typed) => note(&f.home, &format!("typed {:.1} s of speech, {:.1} s after the stop", secs, (now_ms().saturating_sub(t.stopped)) as f64 / 1000.0)),
        Some(End::Cancelled) => note(&f.home, "cancelled in Handy"),
        Some(e @ (End::Silent | End::Empty)) => {
            // Listening along may be about to say something more exact.
            std::thread::sleep(Duration::from_millis(1000));
            note(&f.home, &format!("{} in {secs:.1} s", if *e == End::Silent { "only silence" } else { "no words" }));
            if t.long >= 3000 && !recently(60_000 + t.long) {
                let _ = util::write_atomic(&told, now_ms().to_string().as_bytes(), 0o600);
                tell(false, if *e == End::Silent { HEARD_SILENCE } else { HEARD_NONE });
            }
        }
        Some(End::NotTyped) => {
            note(&f.home, "the words could not be typed");
            // Its helper may only have fallen over.
            let _ = util::run(&["timeout", "5", "systemctl", "--user", "restart", "discovery-ydotoold.service"]);
            tell(false, if rescue(f, t).is_some() { COPIED } else { NO_WORDS });
        }
        Some(End::Failed(_)) | None => {
            let why = match &end {
                Some(End::Failed(w)) => w.clone(),
                _ if handy_pid().is_some() => "Handy got stuck".into(),
                _ => "Handy went away".into(),
            };
            note(&f.home, &format!("not turned into words: {why}"));
            // First so that the next press works, then the words of this one.
            start_over(f, end.is_none(), false);
            let saved = rescue(f, t);
            if saved == Some(On::Processor) {
                note(&f.home, "it worked without the graphics card, so Handy leaves that alone from now on");
                start_over(f, false, true);
            }
            tell(false, if saved.is_some() { COPIED } else { NO_WORDS });
        }
    }
}

/// What a recording was turned into words with the second time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    AsSet,
    /// Not the graphics card, which had failed at it.
    Processor,
}

/// Turn the recording Handy kept into words after all, and put them on the
/// clipboard. Not typed: by now something else may be in front.
fn rescue(f: &Files, t: &Take) -> Option<On> {
    let wav = newest_recording(&data_dir(&f.home).join("recordings"), t.since)?;
    let wait = (t.patience_ms() / 1000).to_string();
    let again = |device: &[&str]| -> Option<String> {
        let o = util::run(&[&["timeout", &wait, HANDY, "--transcribe-file", util::path_str(&wav), "--json"][..], device].concat()).ok()?;
        words_in(&o.out).filter(|_| o.code == 0)
    };
    let found = again(&[]).map(|w| (w, On::AsSet)).or_else(|| {
        let list = util::run(&["timeout", "20", HANDY, "--list-devices"]).ok()?.out;
        let cpu = processor_in(&list)?;
        again(&["--device-index", &cpu]).map(|w| (w, On::Processor))
    });
    let Some((words, on)) = found else {
        note(&f.home, "the recording could not be turned into words either");
        return None;
    };
    let copied = copy(&words);
    note(&f.home, if copied { "worked out again from the recording and copied" } else { "worked out again from the recording, but it could not be copied" });
    copied.then_some(on)
}

/// Handy keeps each recording as handy-TIME.wav.
fn newest_recording(dir: &Path, since: i64) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".wav"))
        .filter_map(|e| Some((e.metadata().ok()?.mtime(), e.path())))
        // The first one after the stop: a later one belongs to a later press.
        .filter(|(t, _)| *t >= since)
        .min()
        .map(|(_, p)| p)
}

/// The words in the answer of `handy --transcribe-file FILE --json`.
fn words_in(out: &str) -> Option<String> {
    out.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok()?["text"].as_str().map(|t| t.trim().to_string())).filter(|t| !t.is_empty())
}

/// The processor's number in `handy --list-devices`, when there is also a
/// graphics card that may be to blame.
fn processor_in(list: &str) -> Option<String> {
    let rows: Vec<&str> = list.lines().map(str::trim).filter(|l| l.starts_with("index=")).collect();
    let cpu = rows.iter().find(|l| l.split_whitespace().any(|w| w == "kind=cpu"))?;
    (rows.len() > 1).then(|| cpu.split_whitespace().next().unwrap_or("").trim_start_matches("index=").to_string())
}

fn copy(words: &str) -> bool {
    let Ok(mut c) = Command::new("wl-copy").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
    let sent = c.stdin.take().is_some_and(|mut i| std::io::Write::write_all(&mut i, words.as_bytes()).is_ok());
    c.wait().is_ok_and(|s| s.success()) && sent
}

/// Nothing is being said or written out, so Handy can be started over.
fn idle(f: &Files, seen: Seen) -> bool {
    let mut s = f.state();
    look_in_log(f, &mut s, now_ms());
    let writing = s.stopped.is_some_and(|t| now_ms().saturating_sub(t) < 60_000) && handylog::busy(&f.log, s.stop_mark) == Some(true);
    s.want == Want::Off && s.asked.is_none() && !writing && seen != Seen::Up(Mic::On)
}

/// Start Handy over. Unless it is stuck, not while it is listening again.
fn start_over(f: &Files, stuck: bool, processor: bool) {
    let _lock = Lock::take_wait(&f.lock, 6).ok();
    let (seen, pid) = look(&handy_settings(&f.home));
    if !stuck && !idle(f, seen) {
        return;
    }
    if let Some(p) = pid {
        end(p);
    }
    if processor {
        if let Err(e) = crate::handy::tune(&f.home, true) {
            note(&f.home, &format!("Handy's settings could not be changed: {e}"));
        }
    }
    let (_, how) = launch(false);
    note(&f.home, &format!("Handy started over ({how})"));
}

/// Is this Handy an older one than the one now in place? Its files were
/// taken away under it, and it writes nothing out until it is started again.
fn outdated(pid: u32) -> bool {
    use std::os::unix::fs::MetadataExt;
    let id = |p: String| std::fs::metadata(p).map(|m| (m.dev(), m.ino())).ok();
    matches!((id(format!("/proc/{pid}/exe")), id(format!("{}/app/usr/bin/handy", crate::handy::DIR))), (Some(a), Some(b)) if a != b)
}

/// Start a Handy over that is outdated, or still runs with the old paste
/// time, if nobody is using it. True when there is nothing (more) to do.
fn freshen(f: &Files) -> bool {
    let Some(pid) = handy_pid() else { return true };
    let old = outdated(pid);
    let new_here = crate::handy::waits_for_model(Path::new(crate::handy::DIR), &f.home);
    if !old && !new_here && !crate::handy::pastes_too_fast(&f.home) {
        return true;
    }
    let set = handy_settings(&f.home);
    let _lock = Lock::take_wait(&f.lock, 6).ok();
    if !idle(f, look(&set).0) {
        return false;
    }
    end(pid);
    let (ok, how) = launch(false);
    note(&f.home, &format!("{}, so Handy was started over ({how})", if old { "it was updated" } else if new_here { "this person is new to it" } else { "its settings are brought up to date" }));
    ok
}

/// `discovery dictate refresh`: run at sign-in, and when an update put a
/// newer Handy in place (discovery-dictation.service and .path).
pub fn refresh() -> Result<u8> {
    if !Path::new(HANDY).exists() {
        return Ok(0);
    }
    let f = Files::new();
    // At sign-in Handy may still be on its way up.
    for _ in 0..60 {
        if handy_pid().is_some() || !(crate::handy::pastes_too_fast(&f.home) || crate::handy::waits_for_model(Path::new(crate::handy::DIR), &f.home)) {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    // It didn't come up: ready for when it does.
    if handy_pid().is_none() {
        let _ = crate::handy::welcome_person(Path::new(crate::handy::DIR), &f.home);
    }
    // In the middle of a dictation it waits for its end.
    for _ in 0..360 {
        if freshen(&f) {
            return Ok(0);
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    Ok(1)
}

/// Why the words would be heard and never typed: Handy pastes them with
/// ydotool, whose helper needs the kernel's uinput device.
fn cannot_type() -> Option<&'static str> {
    // Only where a session manager answers at all (3: known, not running).
    let running = || util::run(&["timeout", "3", "systemctl", "--user", "is-active", "discovery-ydotoold.service"]).map(|o| o.code).ok();
    if running()? != 3 {
        return None;
    }
    // Set up while you were signed in: it can start now (5.149).
    let _ = util::run(&["timeout", "3", "systemctl", "--user", "start", "discovery-ydotoold.service"]);
    if running()? != 3 {
        return None;
    }
    let c = std::ffi::CString::new("/dev/uinput").ok()?;
    // SAFETY: a question about a fixed path.
    let allowed = unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0;
    Some(if allowed {
        "Your words can't be typed right now: the helper that types them (ydotoold) isn't running. Sign out and in again to start it."
    } else {
        "Your words can't be typed right now: this account may not press keys yet (/dev/uinput). Restart the computer; if that doesn't help, run: sudo discovery dictate setup"
    })
}

/// End Handy: asked first, made to after a second and a half.
fn end(pid: u32) {
    let there = || Path::new(&format!("/proc/{pid}")).exists();
    // SAFETY: signals to the process that holds Handy's name on this
    // account's session bus.
    unsafe { libc::kill(pid as i32, libc::SIGTERM) };
    for _ in 0..30 {
        if !there() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    unsafe { libc::kill(pid as i32, libc::SIGKILL) };
    for _ in 0..40 {
        if !there() {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `discovery dictate status`: what dictation is doing, and what it did
/// last, for finding out why it doesn't behave.
pub fn status() -> String {
    let f = Files::new();
    let home = f.home.clone();
    if !Path::new(HANDY).exists() {
        return format!("{NOT_SET_UP}\n");
    }
    let mut out = String::new();
    let version = util::read_opt(Path::new("/var/lib/discovery-handy/app/Handy.desktop")).and_then(|t| t.lines().find_map(|l| l.strip_prefix("X-AppImage-Version=").map(|v| v.trim().to_string())));
    out.push_str(&format!("Dictation (Handy{}): set up\n", version.map(|v| format!(" {v}")).unwrap_or_default()));
    let set = handy_settings(&home);
    if let Some(m) = crate::handy::missing(&home) {
        out.push_str(&format!("{m}\n"));
    }
    match look(&set) {
        (Seen::Gone, _) => out.push_str("Handy isn't running. The next start of dictation starts it, which takes a few seconds.\n"),
        (Seen::Up(m), pid) => {
            out.push_str(&format!("Handy is running (process {}).\n", pid.unwrap_or(0)));
            if pid.is_some_and(outdated) {
                out.push_str("It was updated since it started and types nothing until it is started over: discovery dictate refresh\n");
            }
            out.push_str(match m {
                Mic::On => "It is listening now.\n",
                Mic::Off => "It isn't listening now.\n",
                Mic::Unknown if set.always_open => "Handy is set to keep the microphone open all the time, so its light stays on and whether it is listening can't be seen. To let the microphone rest, turn off Always-On Microphone in Handy's settings.\n",
                Mic::Unknown => "Whether it is listening can't be seen: the sound server didn't answer.\n",
            });
        }
    }
    if let Some(m) = cannot_type() {
        out.push_str(&format!("{m}\n"));
    }
    let rules = util::read_opt(&home.join(crate::mouse::RULES)).unwrap_or_default();
    if crate::mouse::old_hold_rules(&rules) {
        out.push_str("The mouse's hold to talk still uses the old rules: sign out and in, or run 'discovery mouse apply'.\n");
    }
    let log = util::read_opt(&log_path(&home)).unwrap_or_default();
    let lines: Vec<&str> = log.lines().collect();
    if !lines.is_empty() {
        out.push_str("\nLately:\n");
        for l in &lines[lines.len().saturating_sub(12)..] {
            out.push_str(&format!("  {l}\n"));
        }
    }
    let log = util::read_opt(&f.log).unwrap_or_default();
    let bad: Vec<&str> = log.lines().filter(|l| l.contains("[handy_app_lib") && (l.contains("[ERROR]") || l.contains("[WARN]"))).collect();
    if !bad.is_empty() {
        out.push_str("\nWhat Handy itself complained about:\n");
        for l in &bad[bad.len().saturating_sub(6)..] {
            out.push_str(&format!("  {}\n", l.chars().take(300).collect::<String>()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP_ON: Seen = Seen::Up(Mic::On);
    const UP_OFF: Seen = Seen::Up(Mic::Off);
    const BLIND: Seen = Seen::Up(Mic::Unknown);

    /// A stand-in for Handy's own rules (its transcription coordinator, 0.10):
    /// a toggle starts a recording, ends one, or, while the words before are
    /// still being written out, is held until that is done (a second one
    /// takes the first back). A start can fail, or take a while.
    #[derive(Default)]
    struct Handy {
        running: bool,
        recording: bool,
        /// Writing out until this time.
        busy_until: Option<u64>,
        /// A toggle held while busy.
        held: bool,
        /// Starting up: its launch toggle is acted on at this time.
        launching_until: Option<u64>,
        /// The microphone opens this long after a start is taken up.
        open_ms: u64,
        opening_until: Option<u64>,
        /// Starts fail (no model, no microphone).
        broken: bool,
        /// Toggles that came while the microphone was opening.
        queued: u32,
        /// What ended up recorded: (from, to).
        takes: Vec<(u64, u64)>,
        since: u64,
        /// Writing out takes this much longer than usual.
        slow_ms: u64,
        /// Its log can be read.
        logs: bool,
    }

    /// Handy writes for this long after a stop.
    const WRITES_MS: u64 = 1500;

    impl Handy {
        fn up() -> Handy {
            Handy { running: true, ..Handy::default() }
        }

        fn begin(&mut self, now: u64) {
            if self.broken {
                return;
            }
            if self.open_ms > 0 {
                self.opening_until = Some(now + self.open_ms);
            } else {
                self.recording = true;
                self.since = now;
            }
        }

        fn toggle(&mut self, now: u64) {
            self.pass(now);
            if self.opening_until.is_some() {
                self.queued += 1;
            } else if self.busy_until.is_some() {
                self.held = !self.held;
            } else if self.recording {
                self.recording = false;
                self.takes.push((self.since, now));
                self.busy_until = Some(now + WRITES_MS + self.slow_ms);
            } else {
                self.begin(now);
            }
        }

        /// Let time pass up to `now`.
        fn pass(&mut self, now: u64) {
            if self.launching_until.is_some_and(|t| now >= t) {
                let t = self.launching_until.take().unwrap();
                self.running = true;
                self.begin(t);
            }
            if self.opening_until.is_some_and(|t| now >= t) {
                let t = self.opening_until.take().unwrap();
                self.recording = true;
                self.since = t;
                for _ in 0..std::mem::take(&mut self.queued) {
                    self.toggle(t);
                }
            }
            if self.busy_until.is_some_and(|t| now >= t) {
                let t = self.busy_until.take().unwrap();
                if std::mem::take(&mut self.held) {
                    self.begin(t);
                }
            }
        }

        fn seen(&mut self, now: u64) -> Seen {
            self.pass(now);
            if !self.running {
                Seen::Gone
            } else if self.recording {
                UP_ON
            } else {
                UP_OFF
            }
        }
    }

    /// Runs orders against the stand-in the way `run` does: each order is
    /// one step, then looks again every 150 ms while a start is pending.
    /// Orders are (time, what).
    fn play(h: &mut Handy, orders: &[(u64, Event)], until: u64) -> (State, Vec<Do>) {
        let mut s = State::default();
        let mut did = Vec::new();
        // The orders still looking: (turn, what, next look).
        let mut waiting: Vec<(u64, Event, u64)> = Vec::new();
        let mut next = orders.iter().peekable();
        let mut now = 0;
        while now <= until {
            let act = |h: &mut Handy, d: Do, now: u64| match d {
                Do::Toggle | Do::Forget | Do::Lost => h.toggle(now),
                Do::Launch => h.launching_until = Some(now + 2500),
                _ => {}
            };
            while next.peek().is_some_and(|(t, _)| *t <= now) {
                let (_, ev) = *next.next().unwrap();
                let seen = settled(h.seen(now), &s, now, 0);
                s.busy = h.logs.then_some(h.busy_until.is_some());
                s.hold_the_clock(now);
                let d = decide(&mut s, ev, seen, now);
                act(h, d, now);
                did.push(d);
                if s.asked.is_some() {
                    waiting.push((s.turn, ev, now + 150));
                }
            }
            let mut i = 0;
            while i < waiting.len() {
                let (turn, ev, at) = waiting[i];
                if at > now {
                    i += 1;
                    continue;
                }
                let seen = settled(h.seen(now), &s, now, 0);
                s.busy = h.logs.then_some(h.busy_until.is_some());
                s.hold_the_clock(now);
                let d = tick(&mut s, turn, ev, seen, now);
                act(h, d, now);
                if d != Do::Nothing {
                    did.push(d);
                }
                if s.turn == turn && s.asked.is_some() {
                    waiting[i].2 = now + 150;
                    i += 1;
                } else {
                    waiting.remove(i);
                }
            }
            now += 10;
        }
        h.pass(until);
        (s, did)
    }

    use Event::{Press, Release, Tap};

    #[test]
    fn a_press_and_its_release_record_what_was_said() {
        let mut h = Handy::up();
        let (_, did) = play(&mut h, &[(1000, Press), (3000, Release)], 6000);
        assert_eq!(did, vec![Do::Toggle, Do::Toggle]);
        assert_eq!(h.takes, vec![(1000, 3000)]);
        assert!(!h.recording);
    }

    #[test]
    fn the_old_way_left_the_microphone_on_after_a_start_that_failed() {
        // Why this was rewritten: toggles on both edges, and a first start
        // that doesn't happen.
        let mut h = Handy::up();
        h.broken = true;
        h.toggle(1000);
        h.broken = false;
        h.toggle(3000);
        assert!(h.recording, "the release started a recording that nothing ends");
    }

    #[test]
    fn a_start_that_fails_does_not_turn_the_release_into_a_start() {
        let mut h = Handy::up();
        h.broken = true;
        let (s, did) = play(&mut h, &[(1000, Press)], 2000);
        assert_eq!(did, vec![Do::Toggle]);
        h.broken = false;
        // The microphone is back by the time the button comes up.
        let mut s2 = s.clone();
        let d = decide(&mut s2, Release, h.seen(3000), 3000);
        assert_eq!(d, Do::Nothing, "not listening: the release must not toggle");
        assert!(!h.recording);
        // And the whole thing in one go: the press sees the start never
        // begin and says so once.
        let mut h = Handy::up();
        h.broken = true;
        let (s, did) = play(&mut h, &[(1000, Press), (3000, Release)], 30_000);
        assert_eq!(did, vec![Do::Toggle, Do::Nothing, Do::GaveUp]);
        assert!(!h.recording && h.takes.is_empty() && s.asked.is_none());
    }

    #[test]
    fn a_microphone_slow_to_open_is_still_ended_by_the_release() {
        // Handy takes 4 s to open the microphone; the button is long up by
        // then. Before, the release's toggle queued up behind the start.
        let mut h = Handy::up();
        h.open_ms = 4000;
        let (s, did) = play(&mut h, &[(1000, Press), (1800, Release)], 12_000);
        assert_eq!(did, vec![Do::Toggle, Do::Nothing, Do::Toggle]);
        assert!(!h.recording, "ended as soon as it began");
        assert_eq!(h.takes.len(), 1);
        assert!(h.takes[0].1 - h.takes[0].0 <= 200, "{:?}", h.takes);
        assert!(s.asked.is_none());
    }

    #[test]
    fn a_quick_tap_of_the_button_ends_too() {
        let mut h = Handy::up();
        h.open_ms = 60;
        let (_, did) = play(&mut h, &[(1000, Press), (1020, Release)], 5000);
        assert_eq!(did, vec![Do::Toggle, Do::Nothing, Do::Toggle]);
        assert!(!h.recording);
    }

    #[test]
    fn a_missed_release_is_put_right_by_the_next_press_and_release() {
        let mut h = Handy::up();
        let (_, did) = play(&mut h, &[(1000, Press), (9000, Press), (11_000, Release)], 15_000);
        // The second press finds Handy listening and leaves it; its release ends it.
        assert_eq!(did, vec![Do::Toggle, Do::Nothing, Do::Toggle]);
        assert!(!h.recording);
        assert_eq!(h.takes, vec![(1000, 11_000)]);
    }

    #[test]
    fn a_missed_press_leaves_the_release_with_nothing_to_do() {
        let mut h = Handy::up();
        let (_, did) = play(&mut h, &[(1000, Release), (2000, Press), (4000, Release)], 8000);
        assert_eq!(did, vec![Do::Nothing, Do::Toggle, Do::Toggle]);
        assert_eq!(h.takes, vec![(2000, 4000)]);
    }

    #[test]
    fn pressing_again_while_the_words_before_are_written_out() {
        // Handy is busy until 4500. The second press is held by Handy and
        // begins then; its release at 6000 ends it.
        let mut h = Handy::up();
        let (_, did) = play(&mut h, &[(1000, Press), (3000, Release), (3400, Press), (6000, Release)], 10_000);
        assert_eq!(did, vec![Do::Toggle, Do::Toggle, Do::Toggle, Do::Toggle]);
        assert_eq!(h.takes, vec![(1000, 3000), (4500, 6000)]);
        assert!(!h.recording);
        // Released before Handy is done: the recording begins at 4500 with
        // nobody holding the button, and is ended right away.
        let mut h = Handy::up();
        let (_, did) = play(&mut h, &[(1000, Press), (3000, Release), (3400, Press), (3900, Release)], 10_000);
        assert_eq!(did, vec![Do::Toggle, Do::Toggle, Do::Toggle, Do::Nothing, Do::Toggle]);
        assert!(!h.recording);
        assert_eq!(h.takes.len(), 2);
        assert!(h.takes[1].1 - h.takes[1].0 <= 200, "{:?}", h.takes);
        // Three presses in that time: still one held start, never taken back
        // by the next press, and ended by the last release.
        let mut h = Handy::up();
        let orders = [(1000, Press), (3000, Release), (3300, Press), (3500, Release), (3700, Press), (3900, Release), (4100, Press), (5200, Release)];
        play(&mut h, &orders, 10_000);
        assert!(!h.recording);
        assert_eq!(h.takes, vec![(1000, 3000), (4500, 5200)]);
    }

    #[test]
    fn words_that_take_long_to_write_out_never_leave_the_microphone_on() {
        // Forty seconds of writing: longer than any start is waited for.
        let slow = |logs| Handy { slow_ms: 40_000, logs, ..Handy::up() };
        let orders = [(1000, Press), (3000, Release), (4000, Press), (6000, Release)];
        let mut h = slow(true);
        let (s, did) = play(&mut h, &orders, 60_000);
        assert_eq!(did, vec![Do::Toggle, Do::Toggle, Do::Toggle, Do::Forget]);
        assert!(!h.recording && !h.held && h.takes.len() == 1 && s.asked.is_none());
        // Still held when it has finished: it listens then.
        let mut h = slow(true);
        let (s, did) = play(&mut h, &[(1000, Press), (3000, Release), (4000, Press), (50_000, Release)], 100_000);
        assert_eq!(did, vec![Do::Toggle; 4]);
        assert_eq!((h.takes.len(), h.takes[1]), (2, (44_500, 50_000)));
        assert!(!s.on);
        // Without a log to go by, the start is given up on, comes after all,
        // and is what the guard is still there for.
        let mut h = slow(false);
        let (mut s, did) = play(&mut h, &orders, 60_000);
        assert_eq!(did.last(), Some(&Do::GaveUp));
        assert!(h.recording && s.owed.is_some());
        let acts = watch(&mut s, 30_000, 60_000, |t, a| if t < 44_500 || a.contains(&Act::Cancel) { UP_OFF } else { UP_ON }, |_| true);
        assert_eq!(acts.iter().map(|a| a.1).collect::<Vec<_>>(), [Act::Cancel, Act::Done]);
        // Super + H twice while it writes: the second takes back the first.
        let mut h = slow(true);
        let (s, did) = play(&mut h, &[(1000, Tap), (3000, Tap), (4000, Tap), (6000, Tap)], 60_000);
        assert_eq!(did.last(), Some(&Do::Forget));
        assert!(!h.recording && s.want == Want::Off);
    }

    #[test]
    fn a_start_that_handy_turns_down_is_told_at_once() {
        let mut s = pressed(1000);
        s.refused = Some(Refusal::NoModel);
        assert_eq!(tick(&mut s, 1, Press, UP_OFF, 1150), Do::GaveUp);
        assert!(s.owed.is_none() && !s.on);
        s.refused = None;
        assert_eq!(decide(&mut s, Release, UP_OFF, 3000), Do::Nothing);
    }

    #[test]
    fn the_right_recording_is_worked_out_again() {
        let d = std::env::temp_dir().join(format!("dictate-wav-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for (n, t) in [("handy-100.wav", 100), ("handy-200.wav", 200), ("handy-300.wav", 300), ("notes.txt", 200)] {
            let f = std::fs::File::create(d.join(n)).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(t)).unwrap();
        }
        assert_eq!(newest_recording(&d, 199), Some(d.join("handy-200.wav")));
        assert_eq!(newest_recording(&d, 301), None);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(words_in("some chatter\n{\"text\":\" Hello there. \",\"rtf\":3.2}\n").as_deref(), Some("Hello there."));
        assert_eq!(words_in("{\"text\":\"\"}"), None);
        let list = "transcribe-cpp compute devices:\n  index=0 kind=gpu name=Radeon vram=16GB\n  index=1 kind=cpu name=Ryzen kind vram=96GB\n";
        assert_eq!(processor_in(list).as_deref(), Some("1"));
        assert_eq!(processor_in("  index=0 kind=cpu name=Ryzen vram=9MB\n"), None, "nothing else to blame");
    }

    #[test]
    fn a_press_right_after_a_release_is_not_fooled_by_the_closing_stream() {
        // The stream of the recording just ended is still seen at 3100.
        let mut s = State::default();
        assert_eq!(decide(&mut s, Press, UP_OFF, 1000), Do::Toggle);
        assert_eq!(decide(&mut s, Release, UP_ON, 3000), Do::Toggle);
        let seen = settled(UP_ON, &s, 3100, 0);
        assert_eq!(seen, UP_OFF);
        assert_eq!(decide(&mut s, Press, seen, 3100), Do::Toggle);
        // Later, a stream that is there is a recording.
        assert_eq!(settled(UP_ON, &State { stopped: Some(3000), ..State::default() }, 3700, 0), UP_ON);
        // Handy set to record half a second past the release: longer.
        assert_eq!(settled(UP_ON, &State { stopped: Some(3000), ..State::default() }, 3900, 500), UP_OFF);
    }

    #[test]
    fn handy_is_started_when_it_is_not_running_and_ended_by_the_release() {
        let mut h = Handy::default();
        let (s, did) = play(&mut h, &[(1000, Press), (1500, Release)], 10_000);
        // Started at 1000, listening from 3500: ended right then.
        assert_eq!(did, vec![Do::Launch, Do::Nothing, Do::Toggle]);
        assert!(h.running && !h.recording && s.asked.is_none());
        // Held until it is up: recorded from then to the release.
        let mut h = Handy::default();
        let (_, did) = play(&mut h, &[(1000, Press), (6000, Release)], 10_000);
        assert_eq!(did, vec![Do::Launch, Do::Toggle]);
        assert_eq!(h.takes, vec![(3500, 6000)]);
        // Pressed again while it starts: not started twice.
        let mut h = Handy::default();
        let (_, did) = play(&mut h, &[(1000, Press), (1300, Release), (1600, Press), (5000, Release)], 10_000);
        assert_eq!(did, vec![Do::Launch, Do::Nothing, Do::Nothing, Do::Toggle]);
        assert_eq!(h.takes, vec![(3500, 5000)]);
    }

    #[test]
    fn super_h_still_toggles() {
        let mut h = Handy::up();
        let (_, did) = play(&mut h, &[(1000, Tap), (4000, Tap)], 8000);
        assert_eq!(did, vec![Do::Toggle, Do::Toggle]);
        assert_eq!(h.takes, vec![(1000, 4000)]);
        // Started with the key, ended with the button's release (and the
        // other way round): whatever Handy is doing decides.
        let mut h = Handy::up();
        play(&mut h, &[(1000, Tap), (2000, Press), (4000, Release)], 8000);
        assert_eq!(h.takes, vec![(1000, 4000)]);
        // A tap is a toggle even on top of a start Handy is holding.
        let mut s = State { asked: Some(900), stopped: Some(800), ..State::default() };
        assert_eq!(decide(&mut s, Tap, UP_OFF, 1000), Do::Toggle);
    }

    #[test]
    fn with_the_microphone_always_open_presses_are_counted() {
        let mut s = State::default();
        assert_eq!(decide(&mut s, Press, BLIND, 1000), Do::Toggle);
        assert_eq!(decide(&mut s, Press, BLIND, 1500), Do::Nothing, "a press twice: still one start");
        assert_eq!(decide(&mut s, Release, BLIND, 3000), Do::Toggle);
        assert_eq!(decide(&mut s, Release, BLIND, 3100), Do::Nothing, "a release twice: still one stop");
        assert!(s.asked.is_none(), "nothing to wait for when it can't be seen");
    }

    #[test]
    fn a_newer_order_takes_over_from_one_still_waiting() {
        let mut s = State::default();
        assert_eq!(decide(&mut s, Press, UP_OFF, 1000), Do::Toggle);
        let press = s.turn;
        assert_eq!(decide(&mut s, Release, UP_OFF, 1100), Do::Nothing);
        let release = s.turn;
        assert!(s.asked.is_some());
        // The press no longer looks; the release ends the recording once it is seen.
        assert_eq!(tick(&mut s, press, Press, UP_ON, 1300), Do::Nothing);
        assert!(s.asked.is_some());
        assert_eq!(tick(&mut s, release, Release, UP_ON, 1300), Do::Toggle);
        assert!(s.asked.is_none() && s.stopped == Some(1300));
        // Nothing left for anyone.
        assert_eq!(tick(&mut s, release, Release, UP_OFF, 1500), Do::Nothing);
    }

    #[test]
    fn the_state_survives_being_written_and_forgets_another_start_of_the_computer() {
        let s = State { turn: 7, asked: Some(5000), cold: true, stopped: Some(4000), on: true, warned: None, want: Want::Held, since: 3000, solaar: 9, born: 77, began: Some(3500), owed: Some(3600), start_mark: Mark { file: 5, at: 60 }, stop_mark: Mark { file: 4, at: 70 }, ..State::default() };
        assert_eq!(State::parse(&s.render(), 6000), s);
        assert_eq!(State::parse(&s.render(), 100), State { turn: 7, ..State::default() }, "times ahead of now are from before");
        assert_eq!(State::parse("", 100), State::default());
        assert_eq!(State::parse("nonsense\nturn=x\n", 100), State::default());
    }

    #[test]
    fn handy_is_found_on_the_session_bus() {
        assert_eq!(handy_on_bus("org.freedesktop.Notifications 1234 cosmic-notifi alex :1.20 user@1000.service - -\ncom.pais.handy.SingleInstance 5678 handy alex :1.44 app-handy.scope - -\n"), Some(5678));
        assert_eq!(handy_on_bus("com.pais.handy.SingleInstance_v0_8 5678 handy alex :1.44 - - -"), Some(5678));
        assert_eq!(handy_on_bus("org.com_pais_handy.SingleInstance 42 handy alex :1.44 - - -"), Some(42));
        assert_eq!(handy_on_bus("org.freedesktop.Notifications 1234 cosmic-notifi alex :1.20 - - -\n"), None);
        assert_eq!(handy_on_bus("com.pais.handy.SingleInstance - - - (activatable) - - -"), None);
        assert_eq!(handy_on_bus(""), None);
        // Never a number that would send a signal to more than one process.
        for odd in ["0", "1", "4294967295", "2147483648", "-1", "5678x"] {
            assert_eq!(handy_on_bus(&format!("com.pais.handy.SingleInstance {odd} handy alex :1.44 - - -")), None, "{odd}");
        }
        assert_eq!(handy_on_bus("com.pais.handy.SingleInstance 2147483647 handy alex :1.44 - - -"), Some(2147483647));
    }

    // As `pactl -f json list source-outputs` gives them (PipeWire 1.0, Handy
    // 0.10.3), shortened.
    const PULSE: &str = r#"[{"index":122,"driver":"PipeWire","client":"121","source":39,"corked":false,"mute":false,"properties":{"client.api":"pipewire-pulse","application.name":"cpal-pulseaudio-4258","application.process.id":"4258","node.name":"cpal-pulseaudio-4258","media.class":"Stream/Input/Audio"}}]"#;
    const ALSA_STUCK: &str = r#"[{"index":51,"driver":"PipeWire","client":"50","source":4294967295,"corked":true,"properties":{"application.name":"PipeWire ALSA [handy]","node.name":"alsa_capture.handy","media.name":"ALSA Capture"}}]"#;
    const OTHERS: &str = r#"[{"index":45,"client":"43","source":39,"corked":false,"properties":{"application.name":"parec","application.process.id":"2590","application.process.binary":"pacat","node.name":"parec"}}]"#;

    #[test]
    fn handys_microphone_stream_is_told_from_the_others() {
        assert_eq!(stream_running(PULSE, 4258), Some(true));
        // An older Handy names its stream after its process and says no more.
        assert_eq!(stream_running(&PULSE.replace(r#""application.process.id":"4258","#, ""), 4258), Some(true));
        assert_eq!(stream_running(&PULSE.replace("4258", "4259"), 4258), Some(false), "another program's stream");
        assert_eq!(stream_running(&PULSE.replace(r#""corked":false"#, r#""corked":true"#), 4258), Some(false), "paused");
        assert_eq!(stream_running(ALSA_STUCK, 4258), Some(false), "never connected to a microphone: still opening");
        assert_eq!(stream_running(&ALSA_STUCK.replace("4294967295", "39").replace("true", "false"), 4258), Some(true), "through ALSA");
        assert_eq!(stream_running(OTHERS, 4258), Some(false));
        assert_eq!(stream_running("[]", 4258), Some(false));
        assert_eq!(stream_running("Connection failure: Connection refused", 4258), None);
    }

    #[test]
    fn handys_settings_say_when_the_stream_means_nothing() {
        assert_eq!(parse_settings(r#"{"settings":{"always_on_microphone":false,"lazy_stream_close":false,"extra_recording_buffer_ms":0}}"#), HandySettings::default());
        assert!(parse_settings(r#"{"settings":{"always_on_microphone":true}}"#).always_open);
        assert!(parse_settings(r#"{"settings":{"lazy_stream_close":true}}"#).always_open);
        assert_eq!(parse_settings(r#"{"settings":{"extra_recording_buffer_ms":400}}"#).tail_ms, 400);
        assert_eq!(parse_settings("not json"), HandySettings::default());
    }

    #[test]
    fn a_signal_is_only_sent_to_a_process_that_handles_it() {
        // Handy 0.10.3 once it is up: SIGUSR2 (12) is among the handled ones.
        let up = "Name:\thandy\nSigBlk:\t0000000000000000\nSigIgn:\t0000000000001000\nSigCgt:\t0000000100000e40\n";
        assert!(catches(up, libc::SIGUSR2));
        assert!(!catches(up, libc::SIGTERM));
        assert!(!catches("Name:\thandy\nSigCgt:\t0000000000000000\n", libc::SIGUSR2));
        assert!(!catches("", libc::SIGUSR2));
    }

    /// The guard over a stand-in Handy, looked at every 200 ms.
    fn watch(s: &mut State, from: u64, to: u64, mut seen: impl FnMut(u64, &[Act]) -> Seen, solaar: impl Fn(u64) -> bool) -> Vec<(u64, Act)> {
        let mut w = Watch::default();
        let mut acts: Vec<(u64, Act)> = Vec::new();
        for now in (from..to).step_by(200) {
            let so_far: Vec<Act> = acts.iter().map(|a| a.1).collect();
            let act = guard(s, &mut w, seen(now, &so_far), now, 0, solaar(now));
            if act == Act::Wait {
                continue;
            }
            acts.push((now, act));
            match act {
                Act::Missed | Act::TooLong | Act::Again => {
                    (s.want, s.on, s.asked, s.since, s.stopped) = (Want::Off, false, None, now, Some(now));
                }
                Act::Cancel => s.owed = None,
                _ => break,
            }
        }
        acts
    }

    fn pressed(now: u64) -> State {
        let mut s = State::default();
        assert_eq!(decide(&mut s, Event::Press, UP_OFF, now), Do::Toggle);
        assert_eq!(s.want, Want::Held);
        s
    }

    #[test]
    fn a_release_that_never_comes_still_ends_the_recording() {
        // Solaar is started over while the button is down.
        let mut s = pressed(1000);
        let acts = watch(&mut s, 1000, 60_000, |_, a| if a.contains(&Act::Missed) { UP_OFF } else { UP_ON }, |t| t < 5000);
        assert_eq!(acts, [(5000, Act::Missed), (5200, Act::Done)]);
        // It is still there, and nothing more is heard of the button.
        let mut s = pressed(1000);
        let acts = watch(&mut s, 1000, 600_000, |_, a| if a.contains(&Act::TooLong) { UP_OFF } else { UP_ON }, |_| true);
        assert_eq!(acts.iter().map(|a| a.1).collect::<Vec<_>>(), [Act::TooLong, Act::Done]);
        assert!(acts[0].0 <= 1000 + HELD_MS + 400);
    }

    #[test]
    fn a_handy_that_keeps_the_microphone_is_started_over() {
        let mut s = pressed(1000);
        assert_eq!(decide(&mut s, Event::Release, UP_ON, 4000), Do::Toggle);
        assert_eq!(s.want, Want::Off);
        let acts = watch(&mut s, 4000, 60_000, |_, _| UP_ON, |_| true);
        assert_eq!(acts.iter().map(|a| a.1).collect::<Vec<_>>(), [Act::Cancel, Act::Restart]);
        assert!(acts[1].0 < 4000 + 10_000);
        // The stop never got there (the state keeps no `stopped`): asked again first.
        let mut s = State { stopped: None, want: Want::Off, since: 4000, ..pressed(1000) };
        s.asked = None;
        let acts = watch(&mut s, 4000, 60_000, |_, _| UP_ON, |_| true);
        assert_eq!(acts.iter().map(|a| a.1).collect::<Vec<_>>(), [Act::Again, Act::Cancel, Act::Restart]);
    }

    #[test]
    fn the_guard_leaves_a_good_recording_alone() {
        // Held for a minute, let go, closed at once.
        let mut s = pressed(1000);
        assert!(watch(&mut s, 1000, 61_000, |_, _| UP_ON, |_| true).is_empty());
        decide(&mut s, Event::Release, UP_ON, 61_000);
        assert_eq!(watch(&mut s, 61_000, 90_000, |t, _| if t < 61_400 { UP_ON } else { UP_OFF }, |_| true), [(61_400, Act::Done)]);
        // Super + H may go on far longer than a held button.
        let mut s = State::default();
        decide(&mut s, Event::Tap, UP_OFF, 1000);
        assert_eq!(s.want, Want::Tapped);
        assert!(watch(&mut s, 1000, 20 * 60_000, |_, _| UP_ON, |_| false).is_empty());
        decide(&mut s, Event::Tap, UP_ON, 21 * 60_000);
        assert_eq!(s.want, Want::Off);
        // A start that never begins is left to the press that asked for it.
        let mut s = pressed(1000);
        let acts = watch(&mut s, 1000, 60_000, |_, _| UP_OFF, |_| true);
        assert_eq!(acts.last().map(|a| a.1), Some(Act::Done));
        assert_eq!(acts.len(), 1);
    }

    #[test]
    fn a_late_start_after_the_release_is_ended_even_without_the_release_waiting() {
        let mut s = pressed(1000);
        assert_eq!(decide(&mut s, Event::Release, UP_OFF, 1200), Do::Nothing);
        assert!(s.asked.is_some());
        let acts = watch(&mut s, 1200, 60_000, |t, a| if t < 3000 || a.contains(&Act::Again) { UP_OFF } else { UP_ON }, |_| true);
        assert_eq!(acts.iter().map(|a| a.1).collect::<Vec<_>>(), [Act::Again, Act::Done]);
        assert!(acts[0].0 < 8000);
    }

    #[test]
    fn a_handy_that_falls_over_is_noticed() {
        let mut s = pressed(1000);
        assert_eq!(watch(&mut s, 1000, 60_000, |t, _| if t < 4000 { UP_ON } else { Seen::Gone }, |_| true), [(4000, Act::Crashed)]);
        // Ended by hand after the button came up: nothing lost.
        decide(&mut s, Event::Release, Seen::Gone, 4100);
        assert_eq!(watch(&mut s, 4100, 9000, |_, _| Seen::Gone, |_| true), [(4100, Act::Done)]);
    }

    #[test]
    fn what_the_guard_needs_is_remembered() {
        let mut s = pressed(5000);
        s.solaar = 4321;
        assert_eq!(State::parse(&s.render(), 6000), s);
        // Written before 5.135.
        assert_eq!(State::parse("turn=3\ncold=0\non=1\n", 6000).want, Want::Off);
    }

    #[test]
    fn an_order_that_was_overtaken_no_longer_counts() {
        let s = State { born: 500, ..State::default() };
        assert!(too_late(&s, Event::Press, 490));
        assert!(too_late(&s, Event::Release, 499));
        assert!(!too_late(&s, Event::Release, 500));
        assert!(!too_late(&s, Event::Press, 501));
        assert!(!too_late(&s, Event::Tap, 490));
        assert!(!too_late(&s, Event::Press, 0));
        let stat = "4242 (a (b) c) S 1 4242 4242 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 987654 1000 50";
        assert_eq!(began_at(stat), 987654);
        assert_eq!(began_at(""), 0);
    }

    #[test]
    fn a_microphone_that_goes_away_leaves_nothing_behind() {
        // Seen listening, then the webcam is pulled out: the guard says so.
        let mut s = pressed(1000);
        assert_eq!(tick(&mut s, 1, Event::Press, UP_ON, 1200), Do::Nothing);
        let acts = watch(&mut s.clone(), 1200, 60_000, |t, _| if t < 4000 { UP_ON } else { UP_OFF }, |_| true);
        assert_eq!(acts, [(4200, Act::Lost)]);
        // Moving to another microphone takes a moment, and is fine.
        assert!(watch(&mut s.clone(), 1200, 60_000, |t, _| if t == 4000 { UP_OFF } else { UP_ON }, |_| true).is_empty());
        // Let go before the guard looked again.
        assert_eq!(decide(&mut s, Event::Release, UP_OFF, 4100), Do::Lost);
        assert_eq!(decide(&mut s, Event::Release, UP_OFF, 4200), Do::Nothing);
        assert_eq!(decide(&mut s, Event::Press, UP_OFF, 6000), Do::Toggle);
    }
}
