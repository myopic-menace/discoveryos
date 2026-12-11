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
//! - Talking over it: while it speaks, louder and longer speech than usual
//!   counts (so its own voice from the speakers doesn't), and stops it.

use crate::localai_addons as addons;
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const RATE: u32 = 16_000;
/// One listening step: 20 ms of sound.
const FRAME: usize = 320;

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

/// Keep what a failed run of the engine said (the last lines), and give
/// back its last line for the notice.
fn note_failure(home: &Path, what: &str, status: &std::process::ExitStatus, stderr: &[u8]) -> String {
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

fn threads() -> String {
    std::thread::available_parallelism().map(|n| n.get().clamp(2, 8)).unwrap_or(4).to_string()
}

// ---------------------------------------------------------------- hearing

/// Speech heard, as text ("" when nothing was understood).
pub fn hear(home: &Path, wav: &Path) -> std::result::Result<String, String> {
    let f = addons::voice_files(home);
    let p = &f.parakeet;
    let o = Command::new(&f.stt)
        .arg(format!("--tokens={}", p.join("tokens.txt").display()))
        .arg(format!("--encoder={}", p.join("encoder.int8.onnx").display()))
        .arg(format!("--decoder={}", p.join("decoder.int8.onnx").display()))
        .arg(format!("--joiner={}", p.join("joiner.int8.onnx").display()))
        .arg("--model-type=nemo_transducer")
        .arg(format!("--num-threads={}", threads()))
        .arg(wav)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("The voice add-on couldn't start ({e}). Remove it in Settings \u{203a} Voice and get it again."))?;
    if !o.status.success() {
        let why = note_failure(home, "hearing", &o.status, &o.stderr);
        return Err(format!("The voice add-on couldn't make out the words ({why}). Details are in ~/.local/state/discovery/local-ai-voice.log."));
    }
    let t = heard_text(&String::from_utf8_lossy(&o.stdout));
    if t.is_empty() {
        note_failure(home, "hearing: no words", &o.status, &[o.stdout.as_slice(), b"\n", o.stderr.as_slice()].concat());
    }
    Ok(t)
}

/// sherpa-onnx prints one JSON line per file, with the words under "text".
pub fn heard_text(out: &str) -> String {
    out.lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l.trim()).ok())
        .filter_map(|v| v["text"].as_str().map(|s| s.trim().to_string()))
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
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
    /// The microphone couldn't be opened, in plain words.
    Failed(String),
}

/// Tells speech from quiet, 20 ms at a time.
#[derive(Debug, Clone)]
pub struct Turns {
    /// The room's own hum, as a loudness (RMS of 16-bit samples).
    floor: f32,
    talking: bool,
    loud_frames: u32,
    quiet_frames: u32,
    /// Frames of this turn that sounded like speech.
    voiced: u32,
    /// What has been said so far, with a little from before it started.
    said: Vec<i16>,
    before: std::collections::VecDeque<i16>,
    /// Quiet this long ends a turn.
    pub end_after_ms: u32,
}

impl Default for Turns {
    fn default() -> Turns {
        Turns { floor: 300.0, talking: false, loud_frames: 0, quiet_frames: 0, voiced: 0, said: Vec::new(), before: std::collections::VecDeque::new(), end_after_ms: 700 }
    }
}

pub fn rms(frame: &[i16]) -> f32 {
    if frame.is_empty() {
        return 0.0;
    }
    (frame.iter().map(|s| (*s as f32) * (*s as f32)).sum::<f32>() / frame.len() as f32).sqrt()
}

impl Turns {
    /// Take one frame. `over_speech`: it is speaking now, so only clearly
    /// louder, longer speech counts. Gives Started once, then the turn when it ends.
    pub fn take(&mut self, frame: &[i16], over_speech: bool) -> Option<Heard> {
        let level = rms(frame);
        let (factor, min_ms) = if over_speech { (6.0, 260) } else { (3.0, 120) };
        let loud = level > (self.floor * factor).max(if over_speech { 2500.0 } else { 150.0 });
        if !self.talking {
            // The hum follows the room slowly upward and quickly downward.
            self.floor = if level < self.floor { self.floor * 0.9 + level * 0.1 } else { self.floor * 0.995 + level * 0.005 };
            self.floor = self.floor.clamp(30.0, 4000.0);
            self.before.extend(frame.iter().copied());
            while self.before.len() > (RATE as usize * 3 / 10) {
                self.before.pop_front();
            }
            self.loud_frames = if loud { self.loud_frames + 1 } else { 0 };
            if self.loud_frames * 20 >= min_ms {
                self.talking = true;
                self.quiet_frames = 0;
                self.voiced = self.loud_frames;
                self.said = self.before.drain(..).collect();
                return Some(Heard::Started);
            }
            return None;
        }
        self.said.extend_from_slice(frame);
        let still = level > self.floor * 2.0 && level > 120.0;
        self.quiet_frames = if still { 0 } else { self.quiet_frames + 1 };
        if still {
            self.voiced += 1;
        }
        let long = self.said.len() > RATE as usize * 30;
        if self.quiet_frames * 20 >= self.end_after_ms || long {
            self.talking = false;
            self.loud_frames = 0;
            let samples = std::mem::take(&mut self.said);
            // Too short to be words (a cough, a click).
            if self.voiced * 20 < 300 {
                return None;
            }
            let p = work_dir().join(format!("heard-{}.wav", crate::util::now_unix_ms()));
            return Some(match write_wav(&p, &samples) {
                Ok(()) => Heard::Done(p),
                Err(e) => Heard::Failed(e.to_string()),
            });
        }
        None
    }

    pub fn talking(&self) -> bool {
        self.talking
    }
}

/// The microphone as 16 kHz mono 16-bit sound, from PipeWire.
fn open_mic() -> std::io::Result<Child> {
    if let Ok(cmd) = std::env::var("DISCOVERY_TEST_MIC") {
        return Command::new("sh").arg("-c").arg(cmd).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    }
    Command::new("parec")
        .args(["--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=20", "--client-name=Local AI", "--stream-name=Listening"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
}

/// Listen until `stop`; `speaking` says whether an answer is being said
/// right now. `one_turn`: stop after the first stretch of speech (the
/// microphone button) instead of listening on (voice mode).
pub fn listen(stop: &AtomicBool, speaking: &AtomicBool, one_turn: bool, end_after_ms: u32, on: &mut dyn FnMut(Heard)) {
    let mut child = match open_mic() {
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
    let mut turns = Turns { end_after_ms, ..Default::default() };
    let mut buf = vec![0u8; FRAME * 2];
    let mut n = 0u32;
    let mut filled = 0usize;
    let started = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if one_turn && !turns.talking() && started.elapsed() > Duration::from_secs(15) {
            on(Heard::Failed("I didn't hear anything. Is the right microphone picked in Settings › Sound, and turned up?".into()));
            break;
        }
        match out.read(&mut buf[filled..]) {
            Ok(n) if n > 0 => {
                filled += n;
                if filled < buf.len() {
                    continue;
                }
                filled = 0;
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            _ => {
                if started.elapsed() < Duration::from_secs(2) {
                    on(Heard::Failed("The microphone couldn't be opened. Is one plugged in, and allowed in Settings \u{203a} Sound?".into()));
                }
                break;
            }
        }
        let frame: Vec<i16> = buf.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        n += 1;
        if n % 3 == 0 {
            on(Heard::Level((rms(&frame) / 6000.0).min(1.0)));
        }
        if let Some(h) = turns.take(&frame, speaking.load(Ordering::Relaxed)) {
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

/// Answer text as it should sound: no Markdown marks, no code, links as
/// their words.
pub fn speakable(md: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    let mut said_code = false;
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
        if in_code || t.starts_with('|') || t.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) && !t.is_empty() {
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
            match (after.find("]("), after.find(')')) {
                (Some(j), Some(k)) if k > j => {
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
        let s: String = s.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '#')).collect();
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

/// Cut text into whole sentences to say, keeping what isn't finished yet.
/// Returns (sentences ready, the unfinished rest).
pub fn sentences(text: &str) -> (Vec<String>, String) {
    let mut done = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, c) in chars.iter().enumerate() {
        cur.push(*c);
        let end = matches!(c, '.' | '!' | '?') && chars.get(i + 1).map(|n| n.is_whitespace()).unwrap_or(false);
        // Not after a lone capital or a number ("Dr. ", "e.g. ", "3. ").
        let before = cur.trim_end_matches(['.', '!', '?']).rsplit(' ').next().unwrap_or("");
        let abbrev = before.len() <= 2 && before.chars().next().map(|c| c.is_uppercase() || c.is_ascii_digit()).unwrap_or(false) || ["e.g", "i.e", "etc", "Mr", "Mrs", "Dr", "St", "vs"].contains(&before);
        if end && !abbrev && cur.trim().len() > 1 {
            done.push(cur.trim().to_string());
            cur.clear();
        }
    }
    // Long pieces without a full stop are said at a comma, so speech starts soon.
    if done.is_empty() && cur.len() > 220 {
        if let Some(i) = cur[..200].rfind(", ") {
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
    let out = work_dir().join(format!("say-{}.wav", crate::util::now_unix_ms()));
    let o = Command::new(&f.tts)
        .arg(format!("--kokoro-model={}", k.join("model.int8.onnx").display()))
        .arg(format!("--kokoro-voices={}", k.join("voices.bin").display()))
        .arg(format!("--kokoro-tokens={}", k.join("tokens.txt").display()))
        .arg(format!("--kokoro-data-dir={}", k.join("espeak-ng-data").display()))
        .arg(format!("--num-threads={}", threads()))
        .arg(format!("--sid={}", voice_id(voice)))
        .arg(format!("--speed={:.2}", speed.clamp(0.6, 1.6)))
        .arg(format!("--output-filename={}", out.display()))
        .arg(text)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("The voice add-on couldn't start ({e}). Remove it in Settings \u{203a} Voice and get it again."))?;
    if !o.status.success() || !out.exists() {
        let why = note_failure(home, "speaking", &o.status, &o.stderr);
        return Err(format!("The voice add-on couldn't speak ({why}). Details are in ~/.local/state/discovery/local-ai-voice.log."));
    }
    Ok(out)
}

/// Play a sound file; stops early when `stop` is set. Removes the file after.
pub fn play(wav: &Path, stop: &AtomicBool) -> std::result::Result<(), String> {
    let player = if crate::util::have("pw-play") { "pw-play" } else { "paplay" };
    let mut r = Ok(());
    match Command::new(player).arg(wav).stdout(Stdio::null()).stderr(Stdio::piped()).spawn() {
        Ok(mut c) => loop {
            if stop.load(Ordering::Relaxed) {
                let _ = c.kill();
                let _ = c.wait();
                break;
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
                    break;
                }
                Err(_) => break,
                Ok(None) => std::thread::sleep(Duration::from_millis(30)),
            }
        },
        Err(e) => r = Err(format!("The sound couldn't be played ({player}: {e}).")),
    }
    let _ = fs::remove_file(wav);
    r
}

#[cfg(test)]
mod tests {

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

    fn feed(t: &mut Turns, s: &[i16], over: bool) -> Vec<Heard> {
        s.chunks(FRAME).filter_map(|f| t.take(f, over)).collect()
    }

    #[test]
    fn a_quiet_microphone_is_still_heard() {
        // A desk or webcam microphone: a still room near 40, speech near 400.
        let mut t = Turns::default();
        let mut got = feed(&mut t, &tone(40, 1500), false);
        got.extend(feed(&mut t, &tone(400, 900), false));
        got.extend(feed(&mut t, &tone(40, 1000), false));
        assert_eq!(got.first(), Some(&Heard::Started));
        assert!(matches!(got.last(), Some(Heard::Done(_))), "{got:?}");
    }

    #[test]
    fn a_turn_starts_with_speech_and_ends_with_quiet() {
        let mut t = Turns::default();
        assert!(feed(&mut t, &tone(100, 1000), false).is_empty(), "the room's hum is not speech");
        let h = feed(&mut t, &tone(5000, 1200), false);
        assert_eq!(h, vec![Heard::Started]);
        let h = feed(&mut t, &tone(100, 900), false);
        assert!(matches!(h.as_slice(), [Heard::Done(_)]), "{h:?}");
        if let [Heard::Done(p)] = h.as_slice() {
            let len = fs::metadata(p).unwrap().len();
            assert!(len > 44 + RATE as u64 * 2, "the speech was kept, with a little from before");
            let _ = fs::remove_file(p);
        }
    }

    #[test]
    fn a_cough_is_not_a_question() {
        let mut t = Turns::default();
        feed(&mut t, &tone(100, 500), false);
        let h = feed(&mut t, &tone(5000, 160), false);
        let h2 = feed(&mut t, &tone(100, 900), false);
        assert_eq!(h, vec![Heard::Started]);
        assert!(h2.is_empty(), "{h2:?}");
    }

    #[test]
    fn its_own_voice_does_not_interrupt_it_but_talking_over_it_does() {
        let mut t = Turns::default();
        feed(&mut t, &tone(100, 500), true);
        // Its own voice coming back from the speakers: moderate, steady.
        assert!(feed(&mut t, &tone(1500, 800), true).is_empty());
        let mut t = Turns::default();
        feed(&mut t, &tone(100, 500), true);
        assert_eq!(feed(&mut t, &tone(9000, 400), true), vec![Heard::Started]);
    }

    #[test]
    fn answers_are_said_without_their_marks() {
        let md = "## Planting\nStart **tomatoes** in [late March](https://x.org).\n\n- Keep them warm\n- Light\n\n```python\nprint(1)\n```\n| a | b |\n|---|---|";
        assert_eq!(speakable(md), "Planting. Start tomatoes in late March. Keep them warm. Light. I've put the code in the chat.");
    }

    #[test]
    fn sentences_come_out_as_they_finish() {
        let (s, rest) = sentences("Hello there. Dr. Smith says e.g. 3. things! And then");
        assert_eq!(s, vec!["Hello there.".to_string(), "Dr. Smith says e.g. 3. things!".to_string()]);
        assert_eq!(rest.trim(), "And then");
    }

    #[test]
    fn heard_words_are_read_from_sherpa() {
        assert_eq!(heard_text("{\"lang\": \"\", \"text\": \" What's the weather like?\", \"tokens\": []}\n"), "What's the weather like?");
        assert_eq!(heard_text("garbage\n"), "");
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
        listen(&AtomicBool::new(false), &AtomicBool::new(false), true, 700, &mut |h| {
            if !matches!(h, Heard::Level(_)) {
                got.push(h)
            }
        });
        std::env::remove_var("DISCOVERY_TEST_MIC");
        assert!(matches!(got.as_slice(), [Heard::Started, Heard::Done(_)]), "{got:?}");
    }
}
