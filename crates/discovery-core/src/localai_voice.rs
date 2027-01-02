//! Local AI's voice (build 5.86): hearing what is said, and saying answers
//! out loud, all on this computer with the Voice add-on (localai_addons).
//!
//! - Hearing: the microphone is read as plain 16 kHz sound (parec, from
//!   PipeWire's PulseAudio side); a small listener tells speech from quiet
//!   by its loudness against the room's own hum, so it knows when someone
//!   starts and when they have stopped. Each stretch of speech goes to
//!   Parakeet (sherpa-onnx-offline) and comes back as text.
//! - Speaking: answers are cut into sentences as they arrive, each is made
//!   into sound by Kokoro (sherpa-onnx-offline-tts) and played with pw-play,
//!   the next one being made while the last one plays.
//! - Talking over it (5.93): in voice mode the microphone and the voice go
//!   through PipeWire's echo cancelling (WebRTC, `module-echo-cancel`,
//!   loaded only while voice mode is on), so its own voice is taken out of
//!   what the microphone hears. While it speaks, and for a moment after,
//!   only clearly louder, longer speech counts, measured against how loud
//!   its own voice comes back; that pauses the voice, and a reply that turns
//!   out to be its own words (or nothing) lets it carry on.

use crate::localai_addons as addons;
use crate::localai_engine as engine;
use crate::localai_turns::{Turn, Turns, FRAME};
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const RATE: u32 = 16_000;
/// No sound at all for this long, not even quiet: the microphone was
/// unplugged or switched off.
const GONE: Duration = Duration::from_secs(3);

/// Kokoro's English voices, in the order of its speaker numbers.
pub const VOICES: [(&str, &str); 11] = [
    ("af", "Mixed (American)"),
    ("af_bella", "Bella (American)"),
    ("af_nicole", "Nicole (American, soft)"),
    ("af_sarah", "Sarah (American)"),
    ("af_sky", "Sky (American)"),
    ("am_adam", "Adam (American)"),
    ("am_michael", "Michael (American)"),
    ("bf_emma", "Emma (British)"),
    ("bf_isabella", "Isabella (British)"),
    ("bm_george", "George (British)"),
    ("bm_lewis", "Lewis (British)"),
];
pub const DEFAULT_VOICE: &str = "af_bella";

pub fn voice_id(key: &str) -> usize {
    VOICES.iter().position(|(k, _)| *k == key).unwrap_or(1)
}

pub fn ready(home: &Path) -> bool {
    addons::ready(home, "voice")
}

fn work_dir() -> PathBuf {
    let d = crate::util::runtime_dir().join("discovery-local-ai-voice");
    let _ = fs::create_dir_all(&d);
    d
}

/// Where the voice engine's own words go when something fails, for a report.
pub fn log_path(home: &Path) -> PathBuf {
    home.join(".local/state/discovery/local-ai-voice.log")
}

fn env_home() -> PathBuf {
    PathBuf::from(std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into()))
}

/// One line in the voice log.
fn log_line(home: &Path, line: &str) {
    let p = log_path(home);
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let entry = format!("== {} {line}\n", crate::util::fmt_time(crate::util::now_unix(), "%Y-%m-%d %H:%M:%S", true));
    let _ = fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| std::io::Write::write_all(&mut f, entry.as_bytes()));
}

/// Keep what a failed run of the engine said (the last lines), and give
/// back its last line for the notice.
pub(crate) fn note_failure(home: &Path, what: &str, status: &std::process::ExitStatus, stderr: &[u8]) -> String {
    let err = String::from_utf8_lossy(stderr);
    let tail: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = &tail[tail.len().saturating_sub(30)..];
    let p = log_path(home);
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    // Small: start over past 200 KB.
    if fs::metadata(&p).map(|m| m.len() > 200_000).unwrap_or(false) {
        let _ = fs::remove_file(&p);
    }
    let entry = format!("== {} {what} ({status})\n{}\n", crate::util::fmt_time(crate::util::now_unix(), "%Y-%m-%d %H:%M:%S", true), tail.join("\n"));
    let _ = fs::OpenOptions::new().create(true).append(true).open(&p).and_then(|mut f| std::io::Write::write_all(&mut f, entry.as_bytes()));
    tail.last().map(|l| l.trim().chars().take(160).collect()).unwrap_or_else(|| status.to_string())
}

pub(crate) fn threads() -> String {
    std::thread::available_parallelism().map(|n| n.get().clamp(2, 8)).unwrap_or(4).to_string()
}

// ---------------------------------------------------------------- hearing

/// Speech heard, as text ("" when nothing was understood).
pub fn hear(home: &Path, wav: &Path) -> std::result::Result<String, String> {
    // One at a time: said one after the other, they come back in that order.
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let parts = in_pieces(wav);
    let tidy = |files: &[PathBuf]| files.iter().filter(|p| *p != wav).for_each(|p| drop(fs::remove_file(p)));
    let o = run_ear(home, &parts);
    let mut out = o.as_ref().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    // What it passed over in the middle is given to it once more.
    if let (Ok(o), Some(holes)) = (&o, crate::localai_sound::missed(&parts, &out).filter(|h| !h.is_empty())) {
        let files: Vec<PathBuf> = holes.iter().enumerate().map(|(n, _)| wav.with_extension(format!("again-{n}.wav"))).collect();
        if o.status.success() && holes.iter().zip(&files).all(|(h, f)| write_wav(f, &h.sound).is_ok()) {
            if let Some(more) = run_ear(home, &files).ok().filter(|o| o.status.success()) {
                out = crate::localai_sound::filled_in(&out, &holes, &String::from_utf8_lossy(&more.stdout));
            }
        }
        tidy(&files);
    }
    tidy(&parts);
    let o = o.map_err(|e| format!("The voice add-on couldn't start ({e}). Remove it in Settings \u{203a} Voice and get it again."))?;
    if !o.status.success() {
        let why = note_failure(home, "hearing", &o.status, &o.stderr);
        return Err(format!("The voice add-on couldn't make out the words ({why}). Details are in ~/.local/state/discovery/local-ai-voice.log."));
    }
    let t = heard_text(&out);
    if t.is_empty() {
        note_failure(home, "hearing: no words", &o.status, &[o.stdout.as_slice(), b"\n", o.stderr.as_slice()].concat());
    }
    Ok(t)
}

/// The engine, once over these files: the helper that is kept ready, or
/// else a run of its own.
fn run_ear(home: &Path, files: &[PathBuf]) -> std::io::Result<std::process::Output> {
    if let Some(said) = engine::hear(home, files) {
        return Ok(std::process::Output { status: Default::default(), stdout: said.into_bytes(), stderr: Vec::new() });
    }
    let f = addons::voice_files(home);
    let p = &f.parakeet;
    Command::new(&f.stt)
        .arg(format!("--tokens={}", p.join("tokens.txt").display()))
        .arg(format!("--encoder={}", p.join("encoder.int8.onnx").display()))
        .arg(format!("--decoder={}", p.join("decoder.int8.onnx").display()))
        .arg(format!("--joiner={}", p.join("joiner.int8.onnx").display()))
        .arg("--model-type=nemo_transducer")
        .arg(format!("--num-threads={}", threads()))
        .args(files)
        .stdin(Stdio::null())
        .output()
}

/// Did they stop for thought in the middle of a sentence? The engine writes
/// a full stop where a sentence sounds finished, and none where it doesn't.
pub fn unfinished(t: &str) -> bool {
    let t = t.trim_end();
    t.split_whitespace().count() > 2 && !t.ends_with(['.', '!', '?', '\u{3002}', '\u{2026}']) || t.ends_with(',')
}

/// Spoken words as they go between what stands before and after them.
pub fn fitted(before: Option<char>, words: &str, after: Option<char>) -> String {
    let apart = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    let lead = if apart(before) && !before.is_some_and(|c| "([{\u{201c}\"/".contains(c)) { " " } else { "" };
    let trail = if apart(after) && !after.is_some_and(|c| ")]},.;:!?\u{201d}\"".contains(c)) { " " } else { "" };
    format!("{lead}{}{trail}", words.trim())
}

/// Something long that was said, cut at its pauses: the engine is made for
/// half a minute at a time, and drops words from much more than that.
fn in_pieces(wav: &Path) -> Vec<PathBuf> {
    let whole = vec![wav.to_path_buf()];
    let Some(sound) = fs::read(wav).ok().filter(|b| b.len() > 44 + RATE as usize * 2 * 30) else { return whole };
    let sound: Vec<i16> = sound[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    let mut out = Vec::new();
    for (n, (a, b)) in crate::localai_sound::pieces(&sound).into_iter().enumerate() {
        let p = wav.with_extension(format!("{n}.wav"));
        if write_wav(&p, &sound[a..b]).is_err() {
            return whole;
        }
        out.push(p);
    }
    if out.is_empty() { whole } else { out }
}

/// The engine leaves out a space here and there: "on$42.60", "week'cause".
pub(crate) fn spaced(t: &str) -> String {
    let mut out = String::with_capacity(t.len() + 4);
    for (i, c) in t.char_indices() {
        let glued = c == '$' || c == '\'' && t[i..].to_lowercase().starts_with("'cause");
        if glued && out.ends_with(char::is_alphanumeric) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// sherpa-onnx prints one JSON line per file, with the words under "text".
pub fn heard_text(out: &str) -> String {
    out.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
        .filter_map(|v| v["text"].as_str().map(|s| spaced(s.trim())))
        .fold(String::new(), |mut all, next| {
            // A piece that was cut in the middle of a sentence gets a full
            // stop all the same ("my sister. who lives").
            if next.starts_with(char::is_lowercase) && all.ends_with('.') && !all.ends_with("..") {
                all.pop();
                all.push(',');
            }
            if !all.is_empty() && !next.is_empty() {
                all.push(' ');
            }
            all + &next
        })
}

/// 16-bit mono sound as a WAV file.
pub fn write_wav(path: &Path, samples: &[i16]) -> std::io::Result<()> {
    let data = samples.len() as u32 * 2;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + data).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    fs::write(path, b)
}

/// What the listener notices.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    /// How loud it is now, 0 to 1, for the microphone's ring.
    Level(f32),
    /// Someone started talking (while it was speaking: they talked over it).
    Started,
    /// They stopped: the speech, as a WAV file.
    Done(PathBuf),
    /// It was told that this is enough, and nobody had said anything.
    Ended,
    /// What started was too short to be words (a cough, a knock, its own voice).
    Nothing,
    /// The microphone couldn't be opened, in plain words.
    Failed(String),
}

pub fn rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    (frame.iter().map(|s| (*s as f32) * (*s as f32)).sum::<f32>() / frame.len() as f32).sqrt()
}

pub use crate::localai_turns::ac_rms;

const EC_SOURCE: &str = "discovery_ai_mic";
const EC_SINK: &str = "discovery_ai_voice";
/// The echo-cancelling module's number while voice mode is on (0: none).
static EC_MODULE: AtomicU32 = AtomicU32::new(0);

/// PipeWire's echo cancelling, for as long as this lives: the microphone is
/// read from its source and the voice is played into its sink, so the voice
/// it says is taken back out of what the microphone hears.
pub struct EchoCancel(u32);

/// Loading and tidying take turns, so tidying never removes one being loaded.
static EC_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn unload_module(id: u32) {
    let _ = Command::new("pactl").args(["unload-module", &id.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// Take away echo cancelling left behind by a window that went without
/// tidying up (it was stopped from outside, or it crashed): otherwise its
/// extra microphone and speaker stay in the sound settings until sign-out.
/// The one in use right now is left alone.
pub fn tidy_echo_cancel() {
    if std::env::var_os("DISCOVERY_TEST_MIC").is_some() || !crate::util::have("pactl") {
        return;
    }
    let _turn = EC_TURN.lock().unwrap_or_else(|e| e.into_inner());
    let mine = EC_MODULE.load(Ordering::Relaxed);
    if let Ok(o) = Command::new("pactl").args(["list", "short", "modules"]).output() {
        for id in old_modules(&String::from_utf8_lossy(&o.stdout)).into_iter().filter(|id| *id != mine) {
            unload_module(id);
        }
    }
}

/// The window is closing: take echo cancelling away now, because the
/// listener that would do it may not get the time.
pub fn unload_echo_cancel() {
    let id = EC_MODULE.swap(0, Ordering::Relaxed);
    if id != 0 {
        unload_module(id);
    }
}

impl EchoCancel {
    pub fn start() -> Option<EchoCancel> {
        if std::env::var_os("DISCOVERY_TEST_MIC").is_some() || !crate::util::have("pactl") {
            return None;
        }
        let _turn = EC_TURN.lock().unwrap_or_else(|e| e.into_inner());
        // One left behind by a window that closed without tidying up.
        if let Ok(o) = Command::new("pactl").args(["list", "short", "modules"]).output() {
            for id in old_modules(&String::from_utf8_lossy(&o.stdout)) {
                unload_module(id);
            }
        }
        let props = "priority.session=0 priority.driver=0";
        for method in ["aec_method=webrtc", ""] {
            let mut c = Command::new("pactl");
            c.args(["load-module", "module-echo-cancel"]);
            if !method.is_empty() {
                c.arg(method);
            }
            c.arg(format!("source_name={EC_SOURCE}"))
                .arg(format!("sink_name={EC_SINK}"))
                .arg(format!("source_properties=\"{props}\""))
                .arg(format!("sink_properties=\"{props}\""));
            let Ok(o) = c.stderr(Stdio::piped()).output() else { return None };
            if let Some(id) = String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok().filter(|_| o.status.success()) {
                EC_MODULE.store(id, Ordering::Relaxed);
                // Let PipeWire link the new source to the microphone.
                std::thread::sleep(Duration::from_millis(250));
                return Some(EchoCancel(id));
            }
            log_line(&env_home(), &format!("echo cancelling not available ({}): {}", if method.is_empty() { "default" } else { method }, String::from_utf8_lossy(&o.stderr).trim()));
        }
        None
    }
}

impl Drop for EchoCancel {
    fn drop(&mut self) {
        // Not when the closing window has already taken it away.
        if EC_MODULE.compare_exchange(self.0, 0, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            unload_module(self.0);
        }
    }
}

/// Echo-cancel modules of ours in `pactl list short modules`.
fn old_modules(list: &str) -> Vec<u32> {
    list.lines()
        .filter(|l| l.contains("module-echo-cancel") && l.contains(EC_SOURCE))
        .filter_map(|l| l.split_whitespace().next()?.parse().ok())
        .collect()
}

/// Whether what was heard is its own answer coming back from the speakers:
/// most of its words are in what it has just been saying.
pub fn is_echo(heard: &str, said: &str) -> bool {
    let words = |t: &str| t.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(|w| w.to_lowercase()).collect::<Vec<_>>();
    let h = words(heard);
    if h.len() < 2 {
        return false;
    }
    // What is written, and what the voice made of it ("65 mph").
    let s: std::collections::HashSet<String> = words(said).into_iter().chain(words(&aloud(said))).collect();
    let hits = h.iter().filter(|w| s.contains(*w)).count();
    hits * 10 >= h.len() * 7
}

/// Words that aren't for the model (5.181): each got an answer of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aside {
    /// "Mm-hmm": they are listening.
    Along,
    /// "Stop", "never mind", "okay, thanks": enough of this answer.
    Stop,
    /// "Goodbye": the talk is over.
    End,
}

/// What is said to somebody who is talking, and isn't a question.
pub fn aside(said: &str) -> Option<Aside> {
    let w: String = said.to_lowercase().replace('\u{2019}', "'").chars().map(|c| if c.is_alphanumeric() || c == '\'' { c } else { ' ' }).collect();
    let all: Vec<&str> = w.split_whitespace().collect();
    if all.is_empty() || all.len() > 7 {
        return None;
    }
    const ALONG: [&str; 27] = ["mm", "mhm", "mmhmm", "hmm", "hm", "uh", "huh", "um", "ah", "aha", "oh", "yeah", "yep", "yes", "yup", "okay", "ok", "right", "sure", "wow", "cool", "nice", "great", "interesting", "really", "alright", "true"];
    if all.iter().all(|x| ALONG.contains(x)) {
        return Some(Aside::Along);
    }
    let w = all.iter().filter(|x| !ALONG.contains(x) && !matches!(**x, "please" | "now" | "just" | "no" | "hey" | "local" | "ai" | "for")).copied().collect::<Vec<_>>().join(" ");
    match w.as_str() {
        "i see" | "got it" | "i know" | "sir" | "makes sense" | "that makes sense" => Some(Aside::Along),
        // Alone, a quick "stop" or "wait" is heard as these now and then.
        "stopper" | "stop her" | "to stop" | "the stop" | "you stop" | "you stop it" | "waiter" => Some(Aside::Stop),
        "stop" | "stop stop" | "stop stop stop" | "stop it" | "stop that" | "stop there" | "stop talking" | "stop speaking" | "you can stop" | "be quiet" | "quiet" | "silence" | "shut up" | "enough" | "that's enough" | "that is enough" | "never mind" | "nevermind" | "never mind that" | "cancel" | "cancel that" | "forget it" | "wait" | "wait wait" | "hold on" | "hang on" | "pause" | "thanks" | "thank you" | "thanks stop" | "thank you stop" | "stop thanks" | "stop thank you" | "got it thanks" | "got it thank you" | "that's enough thanks" | "that's enough thank you" => Some(Aside::Stop),
        "bye" | "bye bye" | "goodbye" | "good bye" | "thanks bye" | "thank you bye" | "thanks goodbye" | "thank you goodbye" | "that's all" | "that is all" | "that'll be all" | "that's all thanks" | "that's all thank you" | "thanks that's all" | "thank you that's all" | "stop listening" | "end the conversation" | "good night" | "goodnight" | "we're done" | "i'm done" => Some(Aside::End),
        _ => None,
    }
}

/// The microphone as 16 kHz mono 16-bit sound, from PipeWire.
fn open_mic(echo_cancelled: bool) -> std::io::Result<Child> {
    if let Ok(cmd) = std::env::var("DISCOVERY_TEST_MIC") {
        return Command::new("sh").arg("-c").arg(cmd).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    }
    let mut c = Command::new("parec");
    c.args(["--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=20", "--client-name=Local AI", "--stream-name=Listening"]);
    if echo_cancelled {
        c.arg(format!("--device={EC_SOURCE}"));
    }
    c.stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

/// What was said, as a file for the engine.
fn heard(t: Turn) -> Heard {
    match t {
        Turn::Started => Heard::Started,
        Turn::Nothing => Heard::Nothing,
        Turn::Done(said) => {
            let p = work_dir().join(format!("{}.wav", crate::localai::new_id("heard-")));
            match write_wav(&p, &said) {
                Ok(()) => Heard::Done(p),
                Err(e) => Heard::Failed(format!("What you said couldn't be kept ({e}).")),
            }
        }
    }
}

/// Listen until `stop`; `enough` ends it too, but what was said so far
/// counts (the microphone button pressed again when they have finished). `speaking` says whether an answer is being said
/// right now. `one_turn`: stop after the first stretch of speech (the
/// microphone button) instead of listening on (voice mode).
pub fn listen(stop: &AtomicBool, enough: &AtomicBool, speaking: &AtomicBool, one_turn: bool, end_after_ms: u32, on: &mut dyn FnMut(Heard)) {
    // Both ways of talking hear through PipeWire's echo cancelling (5.103):
    // voice mode so its own voice is taken out of the microphone, and the
    // microphone button because that path also takes out the steady hum
    // and offset some microphones carry, which kept the raw microphone from
    // ever sounding like speech while voice mode heard the same voice fine.
    // Without echo cancelling, both read the microphone as it is.
    let ec = EchoCancel::start();
    let mut child = match open_mic(ec.is_some()) {
        Ok(c) => c,
        Err(e) => return on(Heard::Failed(format!("The microphone couldn't be opened ({e})."))),
    };
    let Some(mut out) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    let fd = out.as_raw_fd();
    // A stalled PipeWire source must not keep the microphone open after Stop.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
        let _ = child.kill();
        let _ = child.wait();
        return on(Heard::Failed("The microphone couldn't be prepared. Try opening it again.".into()));
    }
    let mut turns = Turns::new(end_after_ms, ec.is_some());
    let mut buf = vec![0u8; FRAME * 2];
    let (mut n, mut shown) = (0u32, 0f32);
    let mut filled = 0usize;
    let started = Instant::now();
    let mut last = Instant::now();
    // A muted microphone: told after seconds, and in a talk at all. There it
    // listened to nothing for good, and nobody knew why (5.181). Not once it
    // has heard something: then it was muted on purpose, for a moment.
    let (mut silent, mut look) = (true, Duration::from_secs(3));
    let (tell, told) = std::sync::mpsc::channel::<crate::mic::Problem>();
    while !stop.load(Ordering::Relaxed) {
        if silent && started.elapsed() > look {
            look += Duration::from_secs(10);
            let tell = tell.clone();
            std::thread::spawn(move || {
                let _ = crate::mic::state().and_then(|st| st.problem()).map(|p| tell.send(p));
            });
        }
        if let Some(p) = told.try_recv().ok().filter(|p| !matches!(p, crate::mic::Problem::Quiet(_))).filter(|_| silent && !stop.load(Ordering::Relaxed)) {
            on(Heard::Failed(match p {
                crate::mic::Problem::NoMic => "No microphone was found. Is one plugged in?".into(),
                p => format!("{} Ground Control \u{203a} Settings \u{203a} Microphone can put it right.", p.what()),
            }));
            break;
        }
        if enough.load(Ordering::Relaxed) {
            on(turns.end().map(heard).filter(|h| *h != Heard::Nothing).unwrap_or(Heard::Ended));
            break;
        }
        if one_turn && !turns.talking() && started.elapsed() > Duration::from_secs(15) && !stop.load(Ordering::Relaxed) {
            // Say what is wrong when the sound settings show it (5.108).
            let why = crate::mic::state().and_then(|st| st.problem()).map(|p| p.say());
            on(Heard::Failed(match why {
                Some(w) => format!("I didn't hear anything. {w} Ground Control › Settings › Microphone can test it and put it right."),
                None => "I didn't hear anything. Ground Control › Settings › Microphone tests the microphone and shows how loud it hears you.".into(),
            }));
            break;
        }
        match out.read(&mut buf[filled..]) {
            Ok(n) if n > 0 => {
                filled += n;
                last = Instant::now();
                if filled < buf.len() {
                    continue;
                }
                filled = 0;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            // It went away in the middle of a sentence: what was said until
            // then counts. Waiting for the rest would be waiting for good.
            Err(e) if e.kind() == ErrorKind::WouldBlock && last.elapsed() > GONE && turns.talking() => {
                let said = turns.end().map(heard);
                let done = matches!(said, Some(Heard::Done(_)));
                said.into_iter().for_each(&mut *on);
                if one_turn && done {
                    break;
                }
                continue;
            }
            // In a talk nobody looks at the screen to see that nothing is heard.
            Err(e) if e.kind() == ErrorKind::WouldBlock && last.elapsed() > GONE * 4 && !one_turn && !stop.load(Ordering::Relaxed) => {
                on(Heard::Failed("The microphone stopped sending sound. Is it still plugged in and switched on?".into()));
                break;
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            _ => {
                // Stopped on purpose: a newer listener may own the screen now.
                if !stop.load(Ordering::Relaxed) {
                    on(Heard::Failed(if started.elapsed() < Duration::from_secs(2) {
                        "The microphone couldn't be opened. Is one plugged in? Ground Control \u{203a} Settings \u{203a} Microphone shows which one apps hear.".into()
                    } else {
                        "The microphone stopped sending sound. Try it again.".into()
                    }));
                }
                break;
            }
        }
        let frame: Vec<i16> = buf.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        n += 1;
        silent &= rms(&frame) < 30.0;
        // Each one draws the window again: only when it can be seen. A silent
        // room drew it seventeen times a second, which took almost half a
        // processor core from the model (5.180).
        if n % 4 == 0 {
            let level = (rms(&frame) / 6000.0).min(1.0);
            if (level - shown).abs() > 0.03 || (level < 0.03 && shown > 0.0) {
                shown = if level < 0.03 { 0.0 } else { level };
                on(Heard::Level(shown));
            }
        }
        if let Some(h) = turns.take(&frame, speaking.load(Ordering::Relaxed)).map(heard) {
            let done = matches!(h, Heard::Done(_));
            on(h);
            if done && one_turn {
                break;
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

// ---------------------------------------------------------------- speaking

/// Answer text as the voice should say it: `speakable`, and signs and short
/// forms in words.
pub fn aloud(md: &str) -> String {
    crate::localai_aloud::said(&speakable(md))
}

/// Answer text without its looks: no Markdown marks, no code, links as
/// their words.
pub fn speakable(md: &str) -> String {
    let md = &crate::localai_math::spoken(md);
    let mut out = String::new();
    let mut in_code = false;
    let mut said_code = false;
    let mut in_table = false;
    for line in md.lines() {
        let t = line.trim();
        if t.starts_with("```") {
            in_code = !in_code;
            if in_code && !said_code {
                out.push_str("I've put the code in the chat. ");
                said_code = true;
            }
            continue;
        }
        // A table read aloud is a jumble, and passing it over in silence
        // leaves an answer that is one without a word.
        let table = !in_code && t.starts_with('|');
        if table && !in_table {
            out.push_str("There's a table in the chat. ");
        }
        in_table = table;
        if in_code || table || t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) && !t.is_empty() {
            continue;
        }
        let t = t.trim_start_matches(['#', '>', ' ']);
        let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")).unwrap_or(t);
        // [words](link) -> words
        let mut s = String::new();
        let mut rest = t;
        while let Some(i) = rest.find('[') {
            s.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            // The link's own end, not a bracket inside its words.
            let words = after.find("](");
            match (words, words.and_then(|j| after[j..].find(')').map(|k| j + k))) {
                (Some(j), Some(k)) => {
                    s.push_str(&after[..j]);
                    rest = &after[k + 1..];
                }
                _ => {
                    s.push('[');
                    rest = after;
                }
            }
        }
        s.push_str(rest);
        let s = s.split_whitespace().map(site_only).filter(|w| !w.chars().all(picture_sign)).collect::<Vec<_>>().join(" ");
        // The line in "taxes_2026.pdf" is part of the name.
        let c: Vec<char> = s.chars().collect();
        // "42.60 * 0.15" and "4 x 6": the star was left out, and both numbers
        // were said one after the other (5.181).
        let times = |i: usize| {
            let side = |j: Option<usize>, back: bool| {
                let mut j = j;
                while let Some(k) = j.filter(|k| c.get(*k) == Some(&' ')) {
                    j = if back { k.checked_sub(1) } else { Some(k + 1) };
                }
                j.and_then(|k| c.get(k)).is_some_and(|x| x.is_ascii_digit() || matches!(x, '(' | ')' | '$'))
            };
            matches!(c[i], '*' | 'x') && side(i.checked_sub(1), true) && side(Some(i + 1), false) && (c[i] == '*' || c[i - 1] == ' ')
        };
        // "#1" is number 1, and C# is no C.
        let sharp = |i: usize| c[i] == '#' && matches!(i.checked_sub(1).map(|j| c[j]), Some('C' | 'F')) && !i.checked_sub(2).is_some_and(|j| c[j].is_alphanumeric());
        let nth = |i: usize| c[i] == '#' && c.get(i + 1).is_some_and(char::is_ascii_digit) && !i.checked_sub(1).is_some_and(|j| c[j].is_alphanumeric());
        let c: Vec<char> = (0..c.len()).flat_map(|i| if sharp(i) { " sharp".chars().collect() } else if nth(i) { "number ".chars().collect() } else if times(i) { if c[i] == 'x' && !c.contains(&'=') { "by" } else { " times " }.chars().collect() } else { vec![c[i]] }).collect();
        let inside = |i: usize| i > 0 && c[i - 1].is_alphanumeric() && c.get(i + 1).is_some_and(|x| x.is_alphanumeric());
        let s: String = c.iter().enumerate().filter(|(i, c)| !matches!(c, '*' | '`' | '#') && (**c != '_' || inside(*i)) && !picture_sign(**c)).map(|(_, c)| *c).collect();
        let s = signs_as_words(s.trim());
        let s = s.trim();
        if s.is_empty() {
            continue;
        }
        out.push_str(s);
        if !s.ends_with(['.', '!', '?', ':', ';']) {
            out.push('.');
        }
        out.push(' ');
    }
    out.trim().to_string()
}

/// A web address as people say it, "example.com", not letter by letter to
/// its end.
fn site_only(word: &str) -> String {
    let Some(i) = word.find("https://").or_else(|| word.find("http://")) else { return word.to_string() };
    let rest = word[i..].split_once("://").map_or("", |x| x.1);
    let site = rest.split(|c: char| c == '/' || c == '?' || c == '#' || c.is_whitespace() || ")>,;!\"'".contains(c)).next().unwrap_or("");
    let end: String = word.trim_end().chars().rev().take_while(|c| ").,;:!?>\"'".contains(*c)).collect::<Vec<_>>().into_iter().rev().filter(|c| *c != '>').collect();
    format!("{}{}{}", word[..i].trim_end_matches('<'), site.trim_start_matches("www.").trim_end_matches(['.', ':']), end)
}

/// Signs as one says them: "10 to 20" for "10\u{2013}20", "about 5" for "~5", and
/// neither the numbers of sources nor tags.
fn signs_as_words(s: &str) -> String {
    let c: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let digit = |j: Option<&char>| j.is_some_and(char::is_ascii_digit);
        let before = i.checked_sub(1).and_then(|j| c.get(j));
        match c[i] {
            '[' if digit(c.get(i + 1)) => {
                let n = c[i + 1..].iter().take_while(|x| x.is_ascii_digit() || matches!(x, ',' | ' ')).count();
                if c.get(i + 1 + n) == Some(&']') {
                    i += n + 2;
                    // "words [1]." and not "words ."
                    if out.ends_with(' ') && c.get(i).is_none_or(|x| x.is_ascii_punctuation() || *x == ' ') {
                        out.pop();
                    }
                    continue;
                }
                out.push('[');
            }
            '<' => match c[i..].iter().take(8).position(|x| *x == '>') {
                Some(n) if c.get(i + 1).is_some_and(|x| x.is_ascii_alphabetic() || *x == '/') => {
                    out.push(' ');
                    i += n + 1;
                    continue;
                }
                _ => out.push('<'),
            },
            '\u{2013}' if digit(before) && digit(c.get(i + 1)) => out.push_str(" to "),
            '~' if digit(c.get(i + 1)) => out.push_str("about "),
            '\u{2192}' => out.push_str("to"),
            x => out.push(x),
        }
        i += 1;
    }
    out
}

/// Emoji and the like: the voice would say their long names.
fn picture_sign(c: char) -> bool {
    matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}' | '\u{fe0f}' | '\u{200d}' | '\u{20e3}')
}

/// Cut text into whole sentences to say, keeping what isn't finished yet.
/// Returns (sentences ready, the unfinished rest).
pub fn sentences(text: &str) -> (Vec<String>, String) {
    let mut done = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    // Code and tables stay whole, so that none of their insides are read out
    // as if they were words (a comment's full stop cut a program in two).
    let (mut in_code, mut in_table, mut skip) = (false, false, 0);
    for (i, c) in chars.iter().enumerate() {
        if i == 0 || chars[i - 1] == '\n' {
            let line: String = chars[i..].iter().take_while(|c| **c != '\n').collect();
            let whole = chars.len() > i + line.chars().count();
            let (fence, row) = (line.trim_start().starts_with("```"), !in_code && line.trim_start().starts_with('|'));
            if (fence && !in_code || row && !in_table || in_table && !row) && !cur.trim().is_empty() {
                done.push(cur.trim().to_string());
                cur.clear();
            }
            in_table = row;
            if fence && in_code {
                // Its last line: known to be one once the next has begun.
                if whole {
                    done.push(std::mem::take(&mut cur).trim().to_string() + "\n```");
                    in_code = false;
                    skip = line.chars().count();
                }
            } else if fence {
                in_code = true;
            }
        }
        if skip > 0 {
            skip -= 1;
            continue;
        }
        cur.push(*c);
        if in_code || in_table {
            continue;
        }
        // A heading or a line of a list is said once the next line begins.
        if *c == '\n' && cur.trim().len() > 1 && chars.get(i + 1).is_some_and(|n| matches!(n, '\n' | '-' | '*' | '+' | '#' | '>') || n.is_ascii_digit()) {
            done.push(cur.trim().to_string());
            cur.clear();
            continue;
        }
        let end = matches!(c, '.' | '!' | '?') && chars.get(i + 1).map(|n| n.is_whitespace()).unwrap_or(false);
        // Not after a lone capital or a number ("Dr. ", "e.g. ", "3. ").
        let before = cur.trim_end_matches(['.', '!', '?']).rsplit(' ').next().unwrap_or("");
        let abbrev = before.len() <= 2 && before.chars().next().map(|c| c.is_uppercase() || c.is_ascii_digit()).unwrap_or(false) || ["e.g", "i.e", "etc", "Mr", "Mrs", "Dr", "St", "Ave", "approx", "vs"].contains(&before);
        if end && !abbrev && cur.trim().len() > 1 {
            done.push(cur.trim().to_string());
            cur.clear();
        }
    }
    // Long pieces without a full stop are said at a comma, so speech starts soon.
    if done.is_empty() && cur.len() > 220 && !in_code && !in_table {
        if let Some(i) = cur[..cur.floor_char_boundary(200)].rfind(", ") {
            let rest = cur[i + 2..].to_string();
            done.push(cur[..=i].trim().to_string());
            cur = rest;
        }
    }
    (done, cur)
}

/// Make one sentence into sound. `speed` 0.7 to 1.5.
pub fn say_to_file(home: &Path, text: &str, voice: &str, speed: f32) -> std::result::Result<PathBuf, String> {
    let f = addons::voice_files(home);
    let k = &f.kokoro;
    let out = work_dir().join(format!("{}.wav", crate::localai::new_id("say-")));
    if engine::say(home, text, voice_id(voice), speed.clamp(0.6, 1.6), &out) {
        return Ok(out);
    }
    let o = Command::new(&f.tts)
        .arg(format!("--kokoro-model={}", k.join("model.int8.onnx").display()))
        .arg(format!("--kokoro-voices={}", k.join("voices.bin").display()))
        .arg(format!("--kokoro-tokens={}", k.join("tokens.txt").display()))
        .arg(format!("--kokoro-data-dir={}", k.join("espeak-ng-data").display()))
        .arg(format!("--num-threads={}", threads()))
        .arg(format!("--sid={}", voice_id(voice)))
        .arg(format!("--speed={:.2}", speed.clamp(0.6, 1.6)))
        .arg(format!("--output-filename={}", out.display()))
        // A space first: words that begin with "--" would be taken for an option.
        .arg(format!(" {text}"))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("The voice add-on couldn't start ({e}). Remove it in Settings \u{203a} Voice and get it again."))?;
    if !o.status.success() || !out.exists() {
        let why = note_failure(home, "speaking", &o.status, &o.stderr);
        return Err(format!("The voice add-on couldn't speak ({why}). Details are in ~/.local/state/discovery/local-ai-voice.log."));
    }
    Ok(out)
}

/// Play a sound file; stops early when `stop` is set, and holds still while
/// `paused` is set. Removes the file after. In voice mode it plays into the
/// echo-cancelling sink, so the microphone doesn't hear it.
pub fn play(wav: &Path, stop: &AtomicBool, paused: &AtomicBool) -> std::result::Result<(), String> {
    let pw = crate::util::have("pw-play");
    let player = if pw { "pw-play" } else { "paplay" };
    let start = || {
        let mut cmd = Command::new(player);
        if EC_MODULE.load(Ordering::Relaxed) != 0 {
            cmd.arg(if pw { format!("--target={EC_SINK}") } else { format!("--device={EC_SINK}") });
        }
        cmd.arg(wav).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()
    };
    let mut r = Ok(());
    // Held still, the player is ended, and the rest is played by a new one. A
    // player that was only stopped (SIGSTOP) held up PipeWire, and with it the
    // microphone: most words said over an answer were lost (5.180).
    'parts: loop {
        while paused.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(30));
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let mut c = match start() {
            Ok(c) => c,
            Err(e) => {
                r = Err(format!("The sound couldn't be played ({player}: {e})."));
                break;
            }
        };
        let began = Instant::now();
        loop {
            let (over, hold) = (stop.load(Ordering::Relaxed), paused.load(Ordering::Relaxed));
            if over || hold {
                let _ = c.kill();
                let _ = c.wait();
                if over || !skip(wav, began.elapsed().saturating_sub(Duration::from_millis(300))) {
                    break 'parts;
                }
                continue 'parts;
            }
            match c.try_wait() {
                Ok(Some(st)) => {
                    if !st.success() {
                        let mut e = Vec::new();
                        if let Some(mut x) = c.stderr.take() {
                            let _ = x.read_to_end(&mut e);
                        }
                        let why = note_failure(&env_home(), player, &st, &e);
                        r = Err(format!("The sound couldn't be played ({why})."));
                    }
                    break 'parts;
                }
                Err(_) => break 'parts,
                Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            }
        }
    }
    let _ = fs::remove_file(wav);
    r
}

/// Cut this much off the start of a WAV file. False when nothing is left.
fn skip(wav: &Path, time: Duration) -> bool {
    let Ok(b) = fs::read(wav) else { return false };
    let Some(at) = b.windows(4).position(|w| w == b"data").map(|i| i + 8).filter(|at| *at >= 44 && *at < b.len()) else { return false };
    let a_second = u32::from_le_bytes([b[28], b[29], b[30], b[31]]) as f64;
    let sample = u16::from_le_bytes([b[32], b[33]]).max(1) as usize;
    let cut = (time.as_secs_f64() * a_second) as usize / sample * sample;
    if at + cut >= b.len() {
        return false;
    }
    let rest = &b[at + cut..];
    let mut out = b[..at].to_vec();
    out[at - 4..at].copy_from_slice(&(rest.len() as u32).to_le_bytes());
    let all = (at - 8 + rest.len()) as u32;
    out[4..8].copy_from_slice(&all.to_le_bytes());
    out.extend_from_slice(rest);
    fs::write(wav, out).is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_left_out_space_is_put_in() {
        for (heard, is) in [("a 15% tip on$42.60?", "a 15% tip on $42.60?"), ("this week'cause", "this week 'cause"), ("It's $5, isn't it?", "It's $5, isn't it?"), ("because", "because")] {
            assert_eq!(super::spaced(heard), is);
        }
    }

    #[test]
    fn words_to_a_talker_are_no_questions() {
        use super::{aside, Aside::*};
        for (said, is) in [("Stopper.", Aside::Stop), ("Yes, sir.", Aside::Along), ("Mm-hmm.", Along), ("Yeah, okay.", Along), ("Oh, I see.", Along), ("Stop.", Stop), ("Okay, stop.", Stop), ("Stop, stop!", Stop), ("No, never mind.", Stop), ("Okay, thank you.", Stop), ("That\u{2019}s enough for now.", Stop), ("Goodbye.", End), ("Okay, that's all, thanks.", End)] {
            assert_eq!(aside(said), Some(is), "{said}");
        }
        for said in ["", "No.", "Stop the timer.", "What about Athens?", "Stop. What about Athens?", "Cancel the meeting.", "Wait ten minutes.", "Really good bread?", "Thank you for the recipe, now for four people."] {
            assert_eq!(aside(said), None, "{said}");
        }
    }

    #[test]
    fn a_held_voice_goes_on_where_it_was() {
        let f = std::env::temp_dir().join(format!("skip-{}.wav", std::process::id()));
        let samples: Vec<i16> = (0..16000).map(|i| i as i16).collect();
        super::write_wav(&f, &samples).unwrap();
        assert!(super::skip(&f, std::time::Duration::from_millis(250)));
        let b = std::fs::read(&f).unwrap();
        assert_eq!(b.len(), 44 + 24000);
        assert_eq!(u32::from_le_bytes([b[40], b[41], b[42], b[43]]), 24000);
        assert_eq!(i16::from_le_bytes([b[44], b[45]]), 4000);
        assert!(super::skip(&f, std::time::Duration::ZERO));
        assert!(!super::skip(&f, std::time::Duration::from_secs(1)));
        let _ = std::fs::remove_file(&f);
    }

    #[test]
    fn audit_speech_split_preserves_unicode_tail() {
        let tail = format!("{}é{}", "a".repeat(192), "界".repeat(10));
        let (ready, rest) = sentences(&format!("Hello, {tail}"));
        assert_eq!(ready, ["Hello,"]);
        assert_eq!(rest, tail);
        let long = "界".repeat(80);
        assert_eq!(sentences(&long), (vec![], long));
    }

    #[test]
    fn a_failing_voice_engine_says_why_and_keeps_its_words() {
        let home = std::env::temp_dir().join(format!("voice-fail-{}", std::process::id()));
        let f = addons::voice_files(&home);
        fs::create_dir_all(f.tts.parent().unwrap()).unwrap();
        fs::write(&f.tts, "#!/bin/sh\necho 'loading model' >&2\necho 'Errors in config!' >&2\nexit 1\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&f.tts, fs::Permissions::from_mode(0o755)).unwrap();
        let e = say_to_file(&home, "Hello.", "af_bella", 1.0).unwrap_err();
        assert!(e.contains("Errors in config!"), "{e}");
        let log = fs::read_to_string(log_path(&home)).unwrap();
        assert!(log.contains("speaking") && log.contains("loading model"));
        // Missing altogether: a plain way out.
        let e = hear(&home, Path::new("/nonexistent.wav")).unwrap_err();
        assert!(e.contains("get it again"), "{e}");
        let _ = fs::remove_dir_all(&home);
    }
    use super::*;

    fn tone(level: i16, ms: usize) -> Vec<i16> {
        (0..RATE as usize * ms / 1000).map(|i| if i % 2 == 0 { level } else { -level }).collect()
    }

    #[test]
    fn its_own_words_heard_back_are_known() {
        let said = "Tomatoes like warm soil. Start them indoors in late March, then move them out.";
        assert!(is_echo("the road is sixty five miles an hour", "The road is 65 mph."));
        assert!(is_echo("start them indoors in late march", said));
        assert!(!is_echo("stop", said));
        assert!(!is_echo("what about peppers instead of those", said));
    }

    #[test]
    fn our_left_over_echo_module_is_found() {
        let list = "22\tmodule-echo-cancel\tsource_name=discovery_ai_mic sink_name=discovery_ai_voice\n23\tmodule-null-sink\tsink_name=x\n";
        assert_eq!(old_modules(list), vec![22]);
    }

    #[test]
    fn answers_are_said_without_their_marks() {
        let md = "## Planting\nStart **tomatoes** in [late March](https://x.org).\n\n- Keep them warm\n- Light\n\n```python\nprint(1)\n```\n| a | b |\n|---|---|";
        assert_eq!(speakable("That is $340 \\times 3 = 1{,}020$, or $x^2$."), "That is 340 times 3 = 1,020, or x squared.");
        for (written, said) in [("42.60 * 0.15 = 6.39", "42.60  times  0.15 = 6.39."), ("A 4 x 6 card", "A 4 by 6 card."), ("3 x 4 = 12", "3 times 4 = 12."), ("2*3", "2 times 3."), ("It's been #1 in C#", "It's been number 1 in C sharp."), ("# A heading", "A heading."), ("It's **12** now", "It's 12 now."), ("**2** x", "2 x.")] {
            assert_eq!(speakable(written).replace("  ", " "), said.replace("  ", " "), "{written}");
        }
        assert_eq!(speakable("It is \\$5 for 2 \u{d7} 3."), "It is $5 for 2 times 3.");
        assert_eq!(speakable("Two:\n| a | b |\n|---|---|\n| 1 | 2 |\nDone."), "Two: There's a table in the chat. Done.");
        assert_eq!(speakable("See https://www.example.com/a/b?c=1, or (http://plums.org/x). \u{1f600} Nice \u{2705}"), "See example.com, or (plums.org). Nice.");
        assert_eq!(speakable("It takes 10\u{2013}20 minutes [1, 2]. Use ~5 cups [3] of it<br>and go from A \u{2192} B [as shown]."), "It takes 10 to 20 minutes. Use about 5 cups of it and go from A to B [as shown].");
        assert_eq!(speakable(md), "Planting. Start tomatoes in late March. Keep them warm. Light. I've put the code in the chat. There's a table in the chat.");
    }

    #[test]
    fn code_and_tables_are_never_read_out_as_they_come_in() {
        let md = "Here it is:\n\n```python\n# Say hello. Then stop.\nprint(1)\n```\n\nPrices:\n\n| Fruit | Note |\n|---|---|\n| Plum | Ripe. Sweet. |\n\n- Warm\n- Light\nThat is all. Bye";
        // A letter at a time, the way an answer comes in.
        let (mut said, mut upto) = (Vec::new(), 0);
        for (i, c) in md.char_indices() {
            let (done, tail) = sentences(&md[upto..i + c.len_utf8()]);
            said.extend(done.iter().map(|d| speakable(d)));
            upto = i + c.len_utf8() - tail.len();
        }
        said.push(speakable(&md[upto..]));
        said.retain(|s| !s.is_empty());
        assert_eq!(said, ["Here it is:", "I've put the code in the chat.", "Prices:", "There's a table in the chat.", "Warm.", "Light. That is all.", "Bye."]);
    }

    #[test]
    fn sentences_come_out_as_they_finish() {
        let (s, rest) = sentences("Hello there. Dr. Smith says e.g. 3. things! And then");
        assert_eq!(s, vec!["Hello there.".to_string(), "Dr. Smith says e.g. 3. things!".to_string()]);
        assert_eq!(rest.trim(), "And then");
    }

    #[test]
    fn a_sentence_without_an_end_is_not_finished() {
        for t in ["Yeah, I would change the", "And just the other comment about", "First of all,", "Um, so"] {
            assert_eq!(unfinished(t), t != "Um, so", "{t}");
        }
        for t in ["What's the weather tomorrow?", "Stop", "Yes please", "It is 3.5.", ""] {
            assert!(!unfinished(t), "{t}");
        }
        assert_eq!(fitted(Some('a'), " b c ", Some('d')), " b c ");
        assert_eq!(fitted(None, "b", None), "b");
        assert_eq!(fitted(Some('\n'), "b", Some('.')), "b");
        assert_eq!(fitted(Some('('), "b", Some(')')), "b");
    }

    #[test]
    fn heard_words_are_read_from_sherpa() {
        assert_eq!(heard_text("{\"lang\": \"\", \"text\": \" What's the weather like?\", \"tokens\": []}\n"), "What's the weather like?");
        assert_eq!(heard_text("garbage\n"), "");
    }

    #[test]
    fn a_sentence_cut_in_two_is_one_again() {
        let out = "{\"text\": \" Hello. We visit my sister.\"}\nnoise\n{\"text\": \"\"}\n{\"text\": \"who lives near. \"}\n{\"text\": \"Bye.\"}";
        assert_eq!(heard_text(out), "Hello. We visit my sister, who lives near. Bye.");
    }

    #[test]
    fn listening_reads_the_microphone() {
        // A stand-in microphone: half a second of hum, a second of speech, then quiet.
        let dir = std::env::temp_dir().join(format!("discovery-mic-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut s = tone(100, 500);
        s.extend(tone(6000, 1000));
        s.extend(tone(100, 1500));
        let raw: Vec<u8> = s.iter().flat_map(|x| x.to_le_bytes()).collect();
        fs::write(dir.join("mic.raw"), raw).unwrap();
        std::env::set_var("DISCOVERY_TEST_MIC", format!("cat {}", dir.join("mic.raw").display()));
        let mut got = Vec::new();
        listen(&AtomicBool::new(false), &AtomicBool::new(false), &AtomicBool::new(false), true, 700, &mut |h| {
            if !matches!(h, Heard::Level(_)) {
                got.push(h)
            }
        });
        std::env::remove_var("DISCOVERY_TEST_MIC");
        assert!(matches!(got.as_slice(), [Heard::Started, Heard::Done(_)]), "{got:?}");
    }

    /// The real add-on from the internet (0.8 GB), saying something and
    /// hearing it back: cargo test -p discovery-core the_real_voice -- --ignored
    #[test]
    #[ignore = "downloads 0.8 GB"]
    fn the_real_voice_hears_what_it_says() {
        let home = std::env::temp_dir().join("discovery-real-voice");
        let mut last = 0;
        addons::install(&home, &addons::voice(), &AtomicBool::new(false), &mut |n, of| {
            if n * 10 / of != last {
                last = n * 10 / of;
                eprintln!("{} of {of}", n);
            }
        })
        .unwrap();
        assert!(addons::ready(&home, "voice"));
        let wav = say_to_file(&home, "The dentist is open tomorrow at nine.", "", 1.0).unwrap();
        let t = hear(&home, &wav).unwrap().to_lowercase();
        assert!(t.contains("dentist") && t.contains("tomorrow"), "{t}");
        let _ = std::fs::remove_dir_all(&home);
    }
}
