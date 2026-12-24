//! The microphone check (5.108): which microphone the computer listens to,
//! whether it is muted or turned down, and a short listen that shows how
//! loud it hears you. Ground Control › Settings › Microphone and
//! `discovery mic` both use it.
//!
//! Everything goes through PipeWire's sound server with `pactl` and
//! `parec`, as the person (no password): the same path every app records
//! through, so what this hears is what apps hear.

use crate::util;
use serde_json::Value;
use std::io::Read;
use std::process::{Child, Command, Stdio};

/// Local AI's echo-cancelling microphone (localai_voice.rs): only there
/// while it listens, so it is never the one to pick.
const LOCAL_AI_MIC: &str = "discovery_ai_mic";

/// One microphone (a PipeWire source that is not a speaker's monitor).
#[derive(Debug, Clone, PartialEq)]
pub struct Mic {
    pub name: String,
    pub description: String,
    pub muted: bool,
    /// The loudest channel, in percent (100 = as the hardware gives it).
    pub volume: u32,
    /// The chosen input on it says nothing is plugged in (a headset jack).
    pub unplugged: bool,
}

/// What the sound server says about microphones right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    /// The source apps record from when they don't pick one.
    pub default: String,
    /// The real microphones, in the sound server's order.
    pub mics: Vec<Mic>,
}

/// What looks wrong before listening, most important first.
#[derive(Debug, Clone, PartialEq)]
pub enum Problem {
    /// No microphone at all: none plugged in, or the sound server is not running.
    NoMic,
    /// Apps record what the speakers play, not a microphone.
    DefaultIsMonitor,
    /// Apps record from Local AI's echo-cancelling microphone, which goes away.
    DefaultIsLocalAi,
    Muted,
    /// Turned down below 20%.
    Quiet(u32),
    /// The microphone input on the chosen device has nothing plugged in.
    Unplugged,
}

impl Problem {
    pub fn say(&self) -> String {
        match self {
            Problem::NoMic => "No microphone was found. Is one plugged in? A webcam or headset microphone shows here once it is.".into(),
            Problem::DefaultIsMonitor => "Apps are set to record what the speakers play, not a microphone. Pick a microphone below.".into(),
            Problem::DefaultIsLocalAi => "Apps are set to record from Local AI's echo-cancelling microphone, which is only there while Local AI listens. Pick your microphone below.".into(),
            Problem::Muted => "The microphone is muted.".into(),
            Problem::Quiet(v) => format!("The microphone is turned down to {v}%, so most speech is too quiet to hear."),
            Problem::Unplugged => "The chosen microphone input says nothing is plugged into it. Plug the microphone in, or pick another below.".into(),
        }
    }

    /// The same away from the microphone page, where there is no list below.
    pub fn what(&self) -> String {
        let said = self.say();
        said.split_inclusive(". ").filter(|s| !s.contains("below")).collect::<String>().trim_end().to_string()
    }

    /// Whether `fix` can put it right without asking anything.
    pub fn fixable(&self) -> bool {
        !matches!(self, Problem::NoMic | Problem::Unplugged)
    }
}

impl State {
    pub fn current(&self) -> Option<&Mic> {
        self.mics.iter().find(|m| m.name == self.default)
    }

    /// The first thing that would keep apps from hearing anyone.
    pub fn problem(&self) -> Option<Problem> {
        if self.mics.is_empty() {
            return Some(Problem::NoMic);
        }
        if self.default == LOCAL_AI_MIC {
            return Some(Problem::DefaultIsLocalAi);
        }
        let Some(m) = self.current() else {
            // The default is a speaker's monitor (or a source that is gone).
            return Some(Problem::DefaultIsMonitor);
        };
        if m.muted {
            Some(Problem::Muted)
        } else if m.volume < 20 {
            Some(Problem::Quiet(m.volume))
        } else if m.unplugged {
            Some(Problem::Unplugged)
        } else {
            None
        }
    }
}

fn pactl(args: &[&str]) -> Option<String> {
    if !util::have("pactl") {
        return None;
    }
    util::run(&[&["pactl"][..], args].concat()).ok().filter(|o| o.code == 0).map(|o| o.out)
}

/// Read the sound server's microphones now. None: no sound server.
pub fn state() -> Option<State> {
    if std::env::var_os("DISCOVERY_TEST_MIC").is_some() {
        return None;
    }
    let list = pactl(&["-f", "json", "list", "sources"])?;
    let default = pactl(&["get-default-source"]).map(|s| s.trim().to_string()).unwrap_or_default();
    Some(State { default, mics: parse_sources(&list) })
}

/// The microphones in `pactl -f json list sources`: speaker monitors and
/// Local AI's own echo-cancelling source left out.
pub fn parse_sources(json: &str) -> Vec<Mic> {
    let Ok(Value::Array(all)) = serde_json::from_str::<Value>(json) else { return Vec::new() };
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    all.iter()
        .filter(|v| {
            let monitor_of = s(v, "monitor_of_sink");
            let class = v.get("properties").and_then(|p| p.get("device.class")).and_then(Value::as_str).unwrap_or("");
            (monitor_of.is_empty() || monitor_of == "n/a") && class != "monitor" && !s(v, "name").ends_with(".monitor") && s(v, "name") != LOCAL_AI_MIC
        })
        .map(|v| {
            let volume = v
                .get("volume")
                .and_then(Value::as_object)
                .map(|ch| ch.values().filter_map(|c| c.get("value_percent").and_then(Value::as_str)).filter_map(|p| p.trim().trim_end_matches('%').parse::<u32>().ok()).max().unwrap_or(100))
                .unwrap_or(100);
            let active = s(v, "active_port");
            let unplugged = v
                .get("ports")
                .and_then(Value::as_array)
                .and_then(|ports| ports.iter().find(|p| p.get("name").and_then(Value::as_str) == Some(active.as_str())))
                .and_then(|p| p.get("availability").and_then(Value::as_str))
                .is_some_and(|a| a == "not available");
            let name = s(v, "name");
            let description = Some(s(v, "description")).filter(|d| !d.is_empty()).unwrap_or_else(|| name.clone());
            Mic { name, description, muted: v.get("mute").and_then(Value::as_bool).unwrap_or(false), volume, unplugged }
        })
        .collect()
}

/// Put the problem right: unmute, turn up to 100%, or make `pick` (or the
/// first microphone) the one apps record from.
pub fn fix(st: &State, p: &Problem) -> crate::util::Result<()> {
    let ok = |o: Option<String>| o.map(|_| ()).ok_or_else(|| crate::util::Error::from("the sound server didn't take the change"));
    match p {
        Problem::Muted => ok(pactl(&["set-source-mute", &st.default, "0"])),
        Problem::Quiet(_) => ok(pactl(&["set-source-volume", &st.default, "100%"])),
        Problem::DefaultIsMonitor | Problem::DefaultIsLocalAi => match st.mics.first() {
            Some(m) => use_mic(&m.name),
            None => Err(crate::util::Error::from("there is no microphone to pick")),
        },
        Problem::NoMic | Problem::Unplugged => Ok(()),
    }
}

/// Make this the microphone apps record from, unmuted.
pub fn use_mic(name: &str) -> crate::util::Result<()> {
    pactl(&["set-default-source", name]).ok_or_else(|| crate::util::Error::from("the sound server didn't take the change"))?;
    let _ = pactl(&["set-source-mute", name, "0"]);
    Ok(())
}

/// How loud a stretch of sound is, 0 to 1: -60 dBFS and below is 0, full
/// scale is 1. Without the steady offset some microphones carry.
pub fn level(frame: &[i16]) -> f32 {
    let r = crate::localai_voice::ac_rms(frame);
    if r < 1.0 {
        return 0.0;
    }
    let db = 20.0 * (r / 32768.0).log10();
    ((db + 60.0) / 60.0).clamp(0.0, 1.0)
}

/// What a test listen found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Heard {
    /// Nothing came at all: the recording didn't start.
    Nothing,
    /// Sound came, but every sample was zero: muted somewhere below the
    /// sound server (a mute key, a switch on the microphone, a privacy
    /// switch), or a device that is not really a microphone.
    Silence,
    /// Only the faintest sound: turned far down, or the wrong microphone.
    Faint,
    /// Some sound, never as loud as speech close by.
    Quiet,
    Fine,
}

/// Sort a test listen by its loudest moment (`level`), and whether any
/// sample at all was other than zero.
pub fn verdict(frames: usize, peak: f32, any_nonzero: bool) -> Heard {
    if frames == 0 {
        Heard::Nothing
    } else if !any_nonzero {
        Heard::Silence
    } else if peak < 0.2 {
        Heard::Faint
    } else if peak < 0.45 {
        Heard::Quiet
    } else {
        Heard::Fine
    }
}

impl Heard {
    pub fn say(self) -> &'static str {
        match self {
            Heard::Nothing => "The microphone couldn't be opened, so nothing came from it. Is the sound server running? Signing out and in again restarts it.",
            Heard::Silence => "Only silence came from the microphone, not even background hiss. It is switched off below the sound settings: a microphone mute key (often with a light), a switch on the headset or webcam, or a privacy switch. Or pick another microphone.",
            Heard::Faint => "It heard only the faintest sound. Speak up close, turn the microphone up, or pick another microphone: this one may be one you aren't using.",
            Heard::Quiet => "It heard you, but quietly. Turning the microphone up helps voice typing and calls.",
            Heard::Fine => "It heard you clearly. The microphone works.",
        }
    }
}

/// Start recording from the microphone apps use (or `device`) as 16 kHz
/// mono 16-bit sound.
pub fn open(device: Option<&str>) -> std::io::Result<Child> {
    if let Ok(cmd) = std::env::var("DISCOVERY_TEST_MIC") {
        return Command::new("sh").arg("-c").arg(cmd).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    }
    let mut c = Command::new("parec");
    c.args(["--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=50", "--client-name=Ground Control", "--stream-name=Microphone test"]);
    if let Some(d) = device {
        c.arg(format!("--device={d}"));
    }
    c.stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
}

/// Listen for `secs` seconds to the microphone apps use, calling `on`
/// with the level of every twentieth of a second. Gives what it found.
pub fn listen(secs: u32, on: &mut dyn FnMut(f32)) -> Heard {
    listen_to(None, secs, on).0
}

/// `listen`, to one microphone (`device`: its name; None: the one apps
/// use). Gives what it found and the loudest moment, 0 to 1.
pub fn listen_to(device: Option<&str>, secs: u32, on: &mut dyn FnMut(f32)) -> (Heard, f32) {
    match open(device) {
        Ok(child) => listen_child(child, secs, on),
        Err(_) => (Heard::Nothing, 0.0),
    }
}

fn listen_child(mut child: Child, secs: u32, on: &mut dyn FnMut(f32)) -> (Heard, f32) {
    let Some(out) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return (Heard::Nothing, 0.0);
    };
    // Ended from beside, not by the reader: a microphone that sends nothing
    // at all (a headset that has gone away) would keep it waiting for ever,
    // and the test in Ground Control with it.
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        sc.spawn(|| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(secs as u64 + 3);
            while !done.load(std::sync::atomic::Ordering::Relaxed) && std::time::Instant::now() < until {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        let h = listen_peak(out, secs, on);
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        h
    })
}

/// Listen to every microphone at once (5.109), so one test says which of
/// them hear you: a webcam's microphone can be the one apps use and send
/// next to nothing while the built-in one hears fine. `on` gets each
/// moment's level with the microphone's place in `mics`.
pub fn listen_all(mics: &[Mic], secs: u32, on: &(dyn Fn(usize, f32) + Sync)) -> Vec<(Heard, f32)> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = mics.iter().enumerate().map(|(i, m)| sc.spawn(move || listen_to(Some(&m.name), secs, &mut |l| on(i, l)))).collect();
        jobs.into_iter().map(|j| j.join().unwrap_or((Heard::Nothing, 0.0))).collect()
    })
}

/// Listen to these microphones for as long as `going` says so (at most
/// `secs`), without showing anything: what each one heard.
pub fn listen_while(mics: &[Mic], secs: u32, going: &(dyn Fn() -> bool + Sync)) -> Vec<(Heard, f32)> {
    listen_each(mics, secs, going, &|_| {})
}

fn listen_each(mics: &[Mic], secs: u32, going: &(dyn Fn() -> bool + Sync), on: &(dyn Fn(f32) + Sync)) -> Vec<(Heard, f32)> {
    std::thread::scope(|sc| {
        let jobs: Vec<_> = mics
            .iter()
            .map(|m| {
                sc.spawn(move || {
                    let Ok(mut child) = open(Some(&m.name)) else { return (Heard::Nothing, 0.0) };
                    let Some(out) = child.stdout.take() else { return (Heard::Nothing, 0.0) };
                    // Ended from here, not by the reader: a microphone that
                    // sends nothing would keep it waiting, and stay open.
                    std::thread::scope(|sc| {
                        let ear = sc.spawn(move || listen_going(out, secs, &mut |l| on(l), going));
                        let until = std::time::Instant::now() + std::time::Duration::from_secs(secs as u64 + 1);
                        while !ear.is_finished() && going() && std::time::Instant::now() < until {
                            std::thread::sleep(std::time::Duration::from_millis(50));
                        }
                        let _ = child.kill();
                        let _ = child.wait();
                        ear.join().unwrap_or((Heard::Nothing, 0.0))
                    })
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap_or((Heard::Nothing, 0.0))).collect()
    })
}

/// Listen to one microphone until it has clearly heard something, `going`
/// says no, or `secs` have passed.
pub fn listen_until_heard(mic: &Mic, secs: u32, going: &(dyn Fn() -> bool + Sync)) -> (Heard, f32) {
    let enough = std::sync::atomic::AtomicBool::new(false);
    let more = || going() && !enough.load(std::sync::atomic::Ordering::Relaxed);
    listen_each(std::slice::from_ref(mic), secs, &more, &|l| {
        if l >= 0.2 {
            enough.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    })
    .pop()
    .unwrap_or((Heard::Nothing, 0.0))
}

/// What to say after dictation listened and the microphone apps use heard
/// next to nothing (5.135). None: it heard someone, or it can't be told.
pub fn unheard(st: &State, results: &[(Heard, f32)]) -> Option<String> {
    let now = st.mics.iter().position(|m| m.name == st.default)?;
    if !matches!(results.get(now)?.0, Heard::Nothing | Heard::Silence | Heard::Faint) {
        return None;
    }
    let mine = &st.mics[now].description;
    Some(match better(st, results) {
        Some(i) => format!("{mine} heard next to nothing, but {} hears you well. Switch to it in Ground Control, Settings, Microphone.", st.mics[i].description),
        None => format!("{mine} heard next to nothing. Ground Control, Settings, Microphone tests every microphone and shows which one hears you."),
    })
}

/// After testing every microphone: the place in `mics` of one that hears
/// you clearly while the one apps use doesn't (the loudest, if several).
pub fn better(st: &State, results: &[(Heard, f32)]) -> Option<usize> {
    let now = st.mics.iter().position(|m| m.name == st.default);
    if now.and_then(|i| results.get(i)).is_some_and(|r| r.0 == Heard::Fine) {
        return None;
    }
    results
        .iter()
        .enumerate()
        .filter(|(i, r)| Some(*i) != now && r.0 == Heard::Fine && i < &st.mics.len())
        .max_by(|a, b| a.1 .1.total_cmp(&b.1 .1))
        .map(|(i, _)| i)
}

/// `listen`, reading 16 kHz mono 16-bit sound from `out`.
pub fn listen_from(out: impl Read, secs: u32, on: &mut dyn FnMut(f32)) -> Heard {
    listen_peak(out, secs, on).0
}

fn listen_peak(out: impl Read, secs: u32, on: &mut dyn FnMut(f32)) -> (Heard, f32) {
    listen_going(out, secs, on, &|| true)
}

fn listen_going(mut out: impl Read, secs: u32, on: &mut dyn FnMut(f32), going: &dyn Fn() -> bool) -> (Heard, f32) {
    // A twentieth of a second at 16 kHz.
    const N: usize = 800;
    // The first moment of a freshly opened microphone is often a click.
    const SKIP: usize = 2;
    let mut buf = vec![0u8; N * 2];
    let (mut frames, mut peak, mut any) = (0usize, 0f32, false);
    for i in 0..(secs as usize * 20 + SKIP) {
        if !going() || out.read_exact(&mut buf).is_err() {
            break;
        }
        let s: Vec<i16> = buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
        if i < SKIP {
            continue;
        }
        frames += 1;
        any |= s.iter().any(|x| *x != 0);
        let l = level(&s);
        peak = peak.max(l);
        on(l);
    }
    (verdict(frames, peak, any), peak)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_microphone_that_hears_nothing_is_named_with_one_that_does() {
        let m = |n: &str, d: &str| Mic { name: n.into(), description: d.into(), muted: false, volume: 100, unplugged: false };
        let st = State { default: "cam".into(), mics: vec![m("cam", "Webcam"), m("in", "Built-in microphone")] };
        let t = unheard(&st, &[(Heard::Silence, 0.0), (Heard::Fine, 0.7)]).unwrap();
        assert!(t.contains("Webcam heard next to nothing, but Built-in microphone hears you"), "{t}");
        assert!(unheard(&st, &[(Heard::Faint, 0.1), (Heard::Faint, 0.1)]).unwrap().contains("tests every microphone"));
        assert_eq!(unheard(&st, &[(Heard::Quiet, 0.3), (Heard::Fine, 0.7)]), None, "quiet is still heard");
        assert_eq!(unheard(&State { default: "gone".into(), ..st }, &[]), None);
    }

    #[test]
    fn a_microphone_that_sends_nothing_does_not_hold_the_test_up() {
        // `sleep` keeps its output open and never writes, like a headset
        // that has gone out of reach.
        let child = Command::new("sleep").arg("60").stdout(Stdio::piped()).spawn().unwrap();
        let began = std::time::Instant::now();
        assert_eq!(listen_child(child, 0, &mut |_| {}), (Heard::Nothing, 0.0));
        assert!(began.elapsed() < std::time::Duration::from_secs(20));
    }

    const SOURCES: &str = r#"[
 {"index":56,"state":"SUSPENDED","name":"alsa_output.pci-0000_0c_00.4.analog-stereo.monitor","description":"Monitor of Built-in Audio Analog Stereo","mute":false,
  "volume":{"front-left":{"value":65536,"value_percent":"100%","db":"0.00 dB"}},"monitor_of_sink":"alsa_output.pci-0000_0c_00.4.analog-stereo",
  "properties":{"device.class":"monitor"},"ports":[],"active_port":null},
 {"index":57,"state":"RUNNING","name":"alsa_input.usb-Blue_Yeti-00.analog-stereo","description":"Yeti Stereo Microphone Analog Stereo","mute":true,
  "volume":{"front-left":{"value":26214,"value_percent":"40%","db":"-23.88 dB"},"front-right":{"value":27000,"value_percent":"41%","db":"-23.1 dB"}},"monitor_of_sink":"n/a",
  "properties":{"device.class":"sound"},"ports":[{"name":"analog-input-mic","description":"Microphone","availability":"availability unknown"}],"active_port":"analog-input-mic"},
 {"index":58,"state":"SUSPENDED","name":"alsa_input.pci-0000_0c_00.6.analog-stereo","description":"Built-in Audio Analog Stereo","mute":false,
  "volume":{"front-left":{"value":65536,"value_percent":"100%","db":"0.00 dB"}},"monitor_of_sink":"n/a",
  "properties":{"device.class":"sound"},"ports":[{"name":"analog-input-headset-mic","description":"Headset Microphone","availability":"not available"}],"active_port":"analog-input-headset-mic"},
 {"index":90,"state":"RUNNING","name":"discovery_ai_mic","description":"Echo-Cancel Source","mute":false,"volume":{},"monitor_of_sink":"n/a","properties":{},"ports":[],"active_port":null}
]"#;

    #[test]
    fn microphones_are_read_without_monitors_or_local_ai() {
        let mics = parse_sources(SOURCES);
        assert_eq!(mics.len(), 2, "{mics:?}");
        assert_eq!(mics[0], Mic { name: "alsa_input.usb-Blue_Yeti-00.analog-stereo".into(), description: "Yeti Stereo Microphone Analog Stereo".into(), muted: true, volume: 41, unplugged: false });
        assert!(mics[1].unplugged && !mics[1].muted && mics[1].volume == 100);
        assert!(parse_sources("not json").is_empty());
    }

    #[test]
    fn the_first_problem_is_found() {
        let mics = parse_sources(SOURCES);
        let st = |d: &str| State { default: d.into(), mics: mics.clone() };
        assert_eq!(st("alsa_input.usb-Blue_Yeti-00.analog-stereo").problem(), Some(Problem::Muted));
        assert_eq!(st("alsa_output.pci-0000_0c_00.4.analog-stereo.monitor").problem(), Some(Problem::DefaultIsMonitor));
        // In Local AI there is no list below to pick from.
        assert_eq!(Problem::DefaultIsMonitor.what(), "Apps are set to record what the speakers play, not a microphone.");
        assert_eq!(Problem::Muted.what(), "The microphone is muted.");
        for p in [Problem::NoMic, Problem::DefaultIsLocalAi, Problem::Quiet(5), Problem::Unplugged] {
            assert!(!p.what().is_empty() && !p.what().contains("below"), "{p:?}");
        }
        assert_eq!(st("discovery_ai_mic").problem(), Some(Problem::DefaultIsLocalAi));
        assert_eq!(st("alsa_input.pci-0000_0c_00.6.analog-stereo").problem(), Some(Problem::Unplugged));
        assert_eq!(State::default().problem(), Some(Problem::NoMic));
        let mut quiet = st("alsa_input.usb-Blue_Yeti-00.analog-stereo");
        quiet.mics[0].muted = false;
        assert_eq!(quiet.problem(), None, "41% is turned up enough");
        quiet.mics[0].volume = 10;
        assert_eq!(quiet.problem(), Some(Problem::Quiet(10)));
        assert!(Problem::Muted.fixable() && !Problem::NoMic.fixable());
    }

    #[test]
    fn levels_and_verdicts() {
        assert_eq!(level(&[0; 800]), 0.0);
        assert_eq!(level(&[1500; 800]), 0.0, "a steady offset is not sound");
        let speech: Vec<i16> = (0..800).map(|i| if i % 2 == 0 { 8000 } else { -8000 }).collect();
        assert!(level(&speech) > 0.75);
        let hiss: Vec<i16> = (0..800).map(|i| if i % 2 == 0 { 20 } else { -20 }).collect();
        assert!(level(&hiss) < 0.2);
        assert_eq!(verdict(0, 0.0, false), Heard::Nothing);
        assert_eq!(verdict(100, 0.0, false), Heard::Silence);
        assert_eq!(verdict(100, 0.1, true), Heard::Faint);
        assert_eq!(verdict(100, 0.3, true), Heard::Quiet);
        assert_eq!(verdict(100, 0.7, true), Heard::Fine);
    }

    #[test]
    fn a_better_microphone_is_pointed_out() {
        let mics = parse_sources(SOURCES);
        // The Yeti is in use and barely hears; the built-in one hears fine.
        let st = State { default: mics[0].name.clone(), mics: mics.clone() };
        assert_eq!(better(&st, &[(Heard::Faint, 0.1), (Heard::Fine, 0.6)]), Some(1));
        assert_eq!(better(&st, &[(Heard::Fine, 0.5), (Heard::Fine, 0.9)]), None, "the one in use is fine");
        assert_eq!(better(&st, &[(Heard::Silence, 0.0), (Heard::Quiet, 0.3)]), None, "nothing clearly better");
        // Apps record a speaker monitor: any microphone that hears is better.
        let st = State { default: "x.monitor".into(), mics };
        assert_eq!(better(&st, &[(Heard::Fine, 0.5), (Heard::Fine, 0.8)]), Some(1));
    }

    #[test]
    fn a_test_listen_reads_the_microphone() {
        let sound = |v: i16, n: usize| -> Vec<u8> { (0..n).flat_map(|i| (if i % 2 == 0 { v } else { -v }).to_le_bytes()).collect() };
        let mut n = 0;
        let h = listen_from(std::io::Cursor::new(sound(9000, 16_000 + 1600)), 1, &mut |_| n += 1);
        assert_eq!((n, h), (20, Heard::Fine));
        assert_eq!(listen_from(std::io::Cursor::new(vec![0u8; 40_000]), 1, &mut |_| {}), Heard::Silence);
        assert_eq!(listen_from(std::io::Cursor::new(sound(15, 20_000)), 1, &mut |_| {}), Heard::Faint);
        // The recording ended before the first moment came.
        assert_eq!(listen_from(std::io::Cursor::new(Vec::new()), 1, &mut |_| {}), Heard::Nothing);
    }
}
