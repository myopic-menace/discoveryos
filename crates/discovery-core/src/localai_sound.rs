//! Recordings (build 5.150): a meeting, a call, a lecture or a film becomes
//! words, and the words become notes. All of the hearing happens on this
//! computer, with the voice add-on that is already there.
//!
//! - Recording: the microphone ("You") and what the computer plays
//!   ("Others") are written down side by side as two plain sound files, so
//!   a crash or a flat battery loses nothing, and so who said what is known
//!   from where it was heard. Finished, they are kept as one small file.
//! - Writing it down: any sound or video file given to a chat is cut at its
//!   pauses, heard piece by piece by Parakeet, and kept beside the file as
//!   lines with their times. From then on the chat reads those lines
//!   like any other document.
//! - Notes: a recording sent without a question gets notes with what was
//!   said, decided and promised. One too long for the model is read in parts.

use crate::localai::{self, Attachment, Chat, Event, Model, Request, ToolNote};
use crate::localai_addons as addons;
use crate::localai_subtitles::Said;
use crate::localai_voice::{self as voice, RATE};
use crate::util;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

type Res<T> = std::result::Result<T, String>;

const SOUND_EXT: [&str; 25] = [
    "mp3", "m4a", "m4b", "aac", "ogg", "oga", "opus", "flac", "wav", "wma", "amr", "aiff", "aif", "mka", "caf", "mp4", "m4v", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "3gp", "wmv",
];

/// A file with talking in it: sound, or a video.
pub fn is_sound(p: &Path) -> bool {
    p.extension().map(|e| SOUND_EXT.contains(&e.to_string_lossy().to_lowercase().as_str())).unwrap_or(false)
}

/// Seconds as 4:07 or 1:04:07.
pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn beside(p: &Path, end: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(end);
    PathBuf::from(s)
}

/// Where the words of a sound file are kept: beside it.
pub fn words_file(p: &Path) -> PathBuf {
    beside(p, ".words.txt")
}

/// The words of a sound file, once they are written down.
pub fn words_of(p: &Path) -> Option<String> {
    fs::read_to_string(words_file(p)).ok().filter(|t| !t.trim().is_empty())
}

/// The two sides of a recording, until its words are written down.
fn sides_of(p: &Path) -> [PathBuf; 2] {
    [beside(p, ".you.raw"), beside(p, ".others.raw")]
}

/// What is kept beside a sound file goes when the file does.
pub fn forget(p: &Path) {
    let [a, b] = sides_of(p);
    for f in [words_file(p), a, b, heard_file(p), parts_file(p)] {
        let _ = fs::remove_file(f);
    }
}

/// How far the hearing of it got, until all of it is heard: an hour takes
/// minutes, and the computer may go off in the middle.
fn heard_file(p: &Path) -> PathBuf {
    beside(p, ".heard.json")
}

/// The notes on its parts, until the notes on the whole are written.
fn parts_file(p: &Path) -> PathBuf {
    beside(p, ".parts.json")
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Heard {
    /// The length of all its pieces together: the same sound, cut the same way.
    whole: usize,
    /// The pieces that are done.
    pieces: usize,
    /// What was given to `got`: what the engine printed, from when, which side.
    said: Vec<(serde_json::Value, f32, usize)>,
}

fn kept<T: Default + serde::de::DeserializeOwned>(f: &Path) -> T {
    fs::read(f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// On a full drive only the way back is lost.
fn write(f: &Path, what: &impl serde::Serialize) {
    let _ = util::write_atomic(f, &serde_json::to_vec(what).unwrap_or_default(), 0o600);
}

// ---------------------------------------------------------------- recording

/// The longest recording: after this it finishes by itself.
pub const LONGEST: u64 = 4 * 3600;
/// Room that has to stay free on the drive while recording.
const ROOM: u64 = 2 << 30;

/// Where recordings are written while they go on: each in a folder of its
/// own, so that one that couldn't be kept yet is never written over.
fn recording_dirs(home: &Path) -> Vec<PathBuf> {
    let ours = |e: &fs::DirEntry| e.file_name().to_string_lossy().starts_with("recording");
    fs::read_dir(localai::data_dir(home)).into_iter().flatten().flatten().filter(ours).map(|e| e.path()).filter(|p| p.is_dir()).collect()
}

/// A recording going on. Dropping it stops the recording, and what was heard stays on the drive.
pub struct Recorder {
    dir: PathBuf,
    began: i64,
    since: Instant,
    stop: Arc<AtomicBool>,
    /// How loud each side was a moment ago (0 to 1000), and whether it ever was.
    levels: Arc<[AtomicU32; 2]>,
    heard: Arc<[AtomicBool; 2]>,
    failed: Arc<AtomicBool>,
    /// The microphone sends nothing any more, not even quiet.
    gone: Arc<AtomicBool>,
    sides: Vec<std::thread::JoinHandle<()>>,
}

impl std::fmt::Debug for Recorder {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Recorder({:?})", self.since.elapsed())
    }
}

/// The sound of one side as 16 kHz mono 16-bit sound: the microphone, or
/// what plays on `speaker`.
fn open_side(others: bool, speaker: &str) -> std::io::Result<Child> {
    let test = if others { "DISCOVERY_TEST_COMPUTER_SOUND" } else { "DISCOVERY_TEST_MICROPHONE_SOUND" };
    if let Ok(cmd) = std::env::var(test) {
        return Command::new("sh").arg("-c").arg(cmd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn();
    }
    let mut c = Command::new("parec");
    c.args(["--raw", "--format=s16le", "--rate=16000", "--channels=1", "--latency-msec=100", "--client-name=Local AI", "--stream-name=Recording"]);
    if others {
        c.arg(if speaker.is_empty() { "--device=@DEFAULT_MONITOR@".to_string() } else { format!("--device={speaker}.monitor") });
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
}

/// The speakers or headphones in use now ("" when it can't be told).
fn speaker_now() -> String {
    if std::env::var_os("DISCOVERY_TEST_COMPUTER_SOUND").is_some() {
        return String::new();
    }
    // A sound server that hangs must not hold the recording up.
    Command::new("timeout").args(["-k", "1", "3", "pactl", "get-default-sink"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// Write one side down until `stop`. The clock decides where sound belongs:
/// while nothing arrives (a microphone is unplugged, the speakers sleep)
/// quiet is written instead, so both sides stay in step.
fn keep_side(others: bool, to: &Path, since: Instant, stop: &AtomicBool, level: &AtomicU32, heard: &AtomicBool, failed: &AtomicBool, gone: &AtomicBool) {
    let Ok(file) = fs::File::create(to) else { return failed.store(true, Ordering::Relaxed) };
    let mut file = std::io::BufWriter::new(file);
    let mut speaker = if others { speaker_now() } else { String::new() };
    let mut child: Option<Child> = None;
    let (mut opened, mut looked, mut written) = (None::<Instant>, Instant::now(), 0u64);
    let mut odd: Option<u8> = None;
    let mut buf = vec![0u8; 6400];
    let mut last = Instant::now();
    let due = || since.elapsed().as_millis() as u64 * RATE as u64 / 1000;
    while !stop.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed) {
        // Headphones went in or out: follow the sound to where it plays now.
        if others && looked.elapsed() > Duration::from_secs(3) {
            looked = Instant::now();
            let now = speaker_now();
            if !now.is_empty() && now != speaker {
                speaker = now;
                if let Some(mut c) = child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                opened = None;
            }
        }
        if child.is_none() && opened.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            opened = Some(Instant::now());
            odd = None;
            child = open_side(others, &speaker).ok();
            if let Some(fd) = child.as_ref().and_then(|c| c.stdout.as_ref()).map(|o| o.as_raw_fd()) {
                // SAFETY: the descriptor belongs to `child`, which is alive here.
                unsafe {
                    let flags = libc::fcntl(fd, libc::F_GETFL);
                    libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
                }
            }
        }
        let got = match child.as_mut().and_then(|c| c.stdout.as_mut()).map(|o| o.read(&mut buf)) {
            Some(Ok(0)) => {
                if let Some(mut c) = child.take() {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                0
            }
            Some(Ok(n)) => n,
            Some(Err(e)) if e.kind() == ErrorKind::Interrupted => continue,
            _ => 0,
        };
        let behind = due().saturating_sub(written);
        let mut quiet = 0u64;
        if got == 0 {
            // Up to a second late is only a full buffer on its way.
            if behind > RATE as u64 {
                quiet = behind - RATE as u64 / 2;
                level.store(0, Ordering::Relaxed);
                gone.store(last.elapsed() > Duration::from_secs(4), Ordering::Relaxed);
            }
        } else if behind > RATE as u64 * 2 {
            quiet = behind - got as u64 / 2;
        }
        let mut wrote = Ok(());
        if quiet > 0 {
            wrote = std::io::copy(&mut std::io::repeat(0).take(quiet * 2), &mut file).map(|_| ());
            written += quiet;
        }
        if got > 0 {
            last = Instant::now();
            gone.store(false, Ordering::Relaxed);
        }
        if got > 0 && wrote.is_ok() {
            // A read can end in the middle of a sample.
            let mut bytes: Vec<u8> = odd.take().into_iter().chain(buf[..got].iter().copied()).collect();
            if bytes.len() % 2 == 1 {
                odd = bytes.pop();
            }
            let samples: Vec<i16> = bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            if !samples.is_empty() {
                let l = voice::ac_rms(&samples);
                level.store((l / 6.0).min(1000.0) as u32, Ordering::Relaxed);
                if l > 60.0 {
                    heard.store(true, Ordering::Relaxed);
                }
                wrote = file.write_all(&bytes);
                written += samples.len() as u64;
            }
        }
        if wrote.is_err() {
            failed.store(true, Ordering::Relaxed);
        }
        if got == 0 {
            std::thread::sleep(Duration::from_millis(40));
        }
    }
    let _ = file.flush();
    if let Some(mut c) = child.take() {
        let _ = c.kill();
        let _ = c.wait();
    }
}

impl Recorder {
    pub fn start(home: &Path) -> Res<Recorder> {
        let dir = localai::data_dir(home).join(localai::new_id("recording-"));
        fs::create_dir_all(&dir).map_err(|e| format!("The recording couldn't be started ({e})."))?;
        if util::free_bytes(&dir).is_ok_and(|b| b < ROOM + (1 << 30)) {
            let _ = fs::remove_dir_all(&dir);
            return Err("There isn't enough room on the drive for a recording. Free up a few GB first, in Ground Control \u{203a} Fix a problem.".into());
        }
        let began = util::now_unix();
        fs::write(dir.join("began"), began.to_string()).map_err(|e| format!("The recording couldn't be started ({e})."))?;
        let mut r = Recorder { dir, began, since: Instant::now(), stop: Arc::default(), levels: Arc::default(), heard: Arc::default(), failed: Arc::default(), gone: Arc::default(), sides: Vec::new() };
        for (i, name) in ["you.raw", "others.raw"].into_iter().enumerate() {
            let (to, since, stop, levels, heard, failed) = (r.dir.join(name), r.since, r.stop.clone(), r.levels.clone(), r.heard.clone(), r.failed.clone());
            // Speakers that sleep send nothing either, and that is fine.
            let gone = if i == 0 { r.gone.clone() } else { Arc::default() };
            r.sides.push(std::thread::spawn(move || keep_side(i == 1, &to, since, &stop, &levels[i], &heard[i], &failed, &gone)));
        }
        Ok(r)
    }

    pub fn name(&self) -> String {
        name_for(self.began)
    }

    pub fn secs(&self) -> u64 {
        self.since.elapsed().as_secs()
    }

    /// How loud the louder side is now, 0 to 1.
    pub fn level(&self) -> f32 {
        self.levels.iter().map(|l| l.load(Ordering::Relaxed)).max().unwrap_or(0) as f32 / 1000.0
    }

    /// Whether the microphone, and the computer, have made any sound yet.
    pub fn heard(&self) -> (bool, bool) {
        (self.heard[0].load(Ordering::Relaxed), self.heard[1].load(Ordering::Relaxed))
    }

    /// The microphone went away while recording (unplugged, or its battery is empty).
    pub fn mic_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }

    /// It has to end now: it is as long as it can be, or the drive is full.
    pub fn must_end(&self) -> bool {
        self.failed.load(Ordering::Relaxed) || self.secs() >= LONGEST || (self.secs() % 20 == 19 && util::free_bytes(&self.dir).is_ok_and(|b| b < ROOM))
    }

    fn end(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for s in self.sides.drain(..) {
            let _ = s.join();
        }
    }

    /// Finish, and keep it as one file in the chat. `save` puts it in that
    /// chat and saves it: only then does what it was made from go.
    pub fn finish(mut self, home: &Path, chat: &str, save: &mut dyn FnMut(&Attachment) -> Res<()>) -> Res<Attachment> {
        self.end();
        keep(home, &self.dir, self.began, chat, save)
    }

    /// Finish, and keep nothing.
    pub fn discard(mut self) {
        self.end();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.end();
    }
}

/// Recordings that never got finished (the computer went off), or couldn't
/// be kept: where each is, and when it began. Asked before a new one starts.
pub fn cut_short(home: &Path) -> Vec<(PathBuf, i64)> {
    let mut out = Vec::new();
    for d in recording_dirs(home) {
        if already_kept(home, &d) {
            continue;
        }
        let long = ["you.raw", "others.raw"].iter().any(|f| fs::metadata(d.join(f)).is_ok_and(|m| m.len() > RATE as u64 * 2 * 5));
        if long {
            let began = fs::read_to_string(d.join("began")).ok().and_then(|t| t.trim().parse().ok()).unwrap_or_else(util::now_unix);
            out.push((d, began));
        } else {
            let _ = fs::remove_dir_all(&d);
        }
    }
    out.sort_by_key(|x| x.1);
    out
}

/// Keep what a recording that was cut short had heard.
pub fn save_cut_short(home: &Path, from: &Path, began: i64, chat: &str, save: &mut dyn FnMut(&Attachment) -> Res<()>) -> Res<Attachment> {
    keep(home, from, began, chat, save)
}

/// Which chat a recording is being put into, and its file there: written
/// down beside the recording before that chat is saved.
const GOES_TO: &str = "goes-to";

/// Whether an earlier try got as far as the chat: the rest is done now, so
/// that it doesn't come back as a second chat. Else what that try left goes.
fn already_kept(home: &Path, from: &Path) -> bool {
    let Ok(t) = fs::read(from.join(GOES_TO)) else { return false };
    let Some((chat, name)) = serde_json::from_slice::<(String, String)>(&t).ok().filter(|x| !x.1.contains('/')) else { return false };
    let file = localai::attachments_dir(home, &chat).join(name);
    if localai::load_chat(home, &chat).is_some() && file.is_file() {
        return hand_over(from, &file).is_ok();
    }
    let _ = fs::remove_file(&file);
    let _ = fs::remove_dir(localai::attachments_dir(home, &chat));
    let _ = fs::remove_file(from.join(GOES_TO));
    false
}

/// The two sides go beside the finished file, and their folder goes.
fn hand_over(from: &Path, kept: &Path) -> std::io::Result<()> {
    for (raw, side) in ["you.raw", "others.raw"].iter().map(|n| from.join(n)).zip(sides_of(kept)) {
        if raw.exists() {
            fs::rename(raw, side)?;
        }
    }
    let _ = fs::remove_dir_all(from);
    Ok(())
}

/// "Recording Dec 24, 3.10 PM", or in the person's own clock.
pub fn name_for(began: i64) -> String {
    format!("Recording {}", util::fmt_time(began, "%b %-d, %-I.%M %p", true))
}

fn keep(home: &Path, from: &Path, began: i64, chat: &str, save: &mut dyn FnMut(&Attachment) -> Res<()>) -> Res<Attachment> {
    let bad = |e: std::io::Error| format!("The recording couldn't be kept ({e}). It is still in {}.", from.display());
    let dir = localai::attachments_dir(home, chat);
    fs::create_dir_all(&dir).map_err(bad)?;
    let (you, others) = (from.join("you.raw"), from.join("others.raw"));
    let wav = dir.join(".mixing.wav");
    if let Err(e) = mix(&you, &others, &wav) {
        // The drive is full: half a copy only takes more of it.
        let _ = fs::remove_file(&wav);
        return Err(bad(e));
    }
    let to = crate::localai_tools::unique(&dir.join(format!("{}.mp3", name_for(began))));
    let kept = squeeze(&wav, &to);
    if kept != wav {
        let _ = fs::remove_file(&wav);
    }
    let kept = if kept == wav {
        let to = to.with_extension("wav");
        fs::rename(&wav, &to).map_err(bad)?;
        to
    } else {
        kept
    };
    // On the drive for good before what it was made from goes: an hour of
    // talking can't be had again.
    fs::File::open(&kept).and_then(|f| f.sync_all()).map_err(bad)?;
    let name = kept.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let a = Attachment { name: name.clone(), path: kept.display().to_string(), image: false };
    // Switched off before the chat knew of it, nobody would ever have found
    // the recording: the folder it came from stays until the chat is saved.
    let goes = serde_json::to_vec(&(chat, &name)).map_err(|e| e.to_string())?;
    if let Err(e) = util::write_atomic(&from.join(GOES_TO), &goes, 0o600).map_err(|e| e.to_string()).and_then(|()| save(&a)) {
        let _ = fs::remove_file(&kept);
        let _ = fs::remove_file(from.join(GOES_TO));
        return Err(format!("The recording couldn't be kept ({e}). It is still in {}.", from.display()));
    }
    hand_over(from, &kept).map_err(bad)?;
    Ok(a)
}

/// The header of a 16-bit mono sound file.
pub fn wav_head(samples: u64, rate: u32) -> [u8; 44] {
    let data = (samples * 2).min(u32::MAX as u64 - 36) as u32;
    let mut h = [0u8; 44];
    h[..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&1u16.to_le_bytes());
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data.to_le_bytes());
    h
}

/// Both sides in one file, to listen back to.
fn mix(a: &Path, b: &Path, to: &Path) -> std::io::Result<()> {
    let len = |p: &Path| fs::metadata(p).map(|m| m.len() / 2).unwrap_or(0);
    let n = len(a).max(len(b));
    let open = |p: &Path| -> Box<dyn Read> {
        match fs::File::open(p) {
            Ok(f) => Box::new(std::io::BufReader::new(f).chain(std::io::repeat(0))),
            Err(_) => Box::new(std::io::repeat(0)),
        }
    };
    let (mut ra, mut rb) = (open(a), open(b));
    let mut out = std::io::BufWriter::new(fs::File::create(to)?);
    out.write_all(&wav_head(n, RATE))?;
    let (mut ba, mut bb) = (vec![0u8; 65536], vec![0u8; 65536]);
    let mut left = n as usize * 2;
    while left > 0 {
        let k = left.min(ba.len());
        ra.read_exact(&mut ba[..k])?;
        rb.read_exact(&mut bb[..k])?;
        for (x, y) in ba[..k].chunks_exact_mut(2).zip(bb[..k].chunks_exact(2)) {
            let s = i16::from_le_bytes([x[0], x[1]]).saturating_add(i16::from_le_bytes([y[0], y[1]]));
            x.copy_from_slice(&s.to_le_bytes());
        }
        out.write_all(&ba[..k])?;
        left -= k;
    }
    out.flush()
}

fn ran(c: &mut Command, made: &Path) -> bool {
    let ok = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) && fs::metadata(made).is_ok_and(|m| m.len() > 400);
    if !ok {
        let _ = fs::remove_file(made);
    }
    ok
}

/// A sound file made small enough to send to a phone (an MP3). Gives back
/// the file that holds the sound: `to`, or `wav` as it was when no program
/// for it is on this computer.
pub fn squeeze(wav: &Path, to: &Path) -> PathBuf {
    if util::have("ffmpeg") && ran(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-i"]).arg(wav).args(["-codec:a", "libmp3lame", "-b:a", "64k"]).arg(to), to) {
        return to.to_path_buf();
    }
    let place = |k: &str, p: &Path| {
        let mut s = std::ffi::OsString::from(format!("{k}="));
        s.push(p);
        s
    };
    if util::have("gst-launch-1.0") && ran(Command::new("gst-launch-1.0").args(["-q", "filesrc"]).arg(place("location", wav)).args(["!", "wavparse", "!", "audioconvert", "!", "audioresample", "!", "lamemp3enc", "target=bitrate", "bitrate=64", "cbr=true", "mono=true", "!", "id3v2mux", "!", "filesink"]).arg(place("location", to)), to) {
        return to.to_path_buf();
    }
    wav.to_path_buf()
}

// ---------------------------------------------------------------- writing it down

/// A program run to its end, or stopped with `stop`.
fn run_stoppable(c: &mut Command, stop: &AtomicBool) -> Res<std::process::Output> {
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| e.to_string())?;
    let read = |r: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut b = Vec::new();
            if let Some(mut r) = r {
                let _ = r.read_to_end(&mut b);
            }
            b
        })
    };
    let out = read(child.stdout.take().map(|o| Box::new(o) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|o| Box::new(o) as Box<dyn Read + Send>));
    let status = loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(e.to_string()),
        }
    };
    Ok(std::process::Output { status, stdout: out.join().unwrap_or_default(), stderr: err.join().unwrap_or_default() })
}

const NO_SOUND: &str = "There is no sound in this file that can be read.";

/// Any sound or video file as 16 kHz mono sound.
fn read_sound(p: &Path, stop: &AtomicBool) -> Res<Vec<i16>> {
    let raw = beside(p, ".reading.raw");
    let mut ok = false;
    if util::have("ffmpeg") {
        ok = run_stoppable(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-y", "-i"]).arg(p).args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le"]).arg(&raw), stop).is_ok_and(|o| o.status.success());
    }
    if !ok && !stop.load(Ordering::Relaxed) && util::have("gst-launch-1.0") {
        let place = |p: &Path| {
            let mut s = std::ffi::OsString::from("location=");
            s.push(p);
            s
        };
        ok = run_stoppable(
            Command::new("gst-launch-1.0").args(["-q", "filesrc"]).arg(place(p)).args(["!", "decodebin", "!", "audioconvert", "!", "audioresample", "!", "audio/x-raw,format=S16LE,rate=16000,channels=1", "!", "filesink"]).arg(place(&raw)),
            stop,
        )
        .is_ok_and(|o| o.status.success());
    }
    let out = if ok { read_raw(&raw) } else { Err(NO_SOUND.into()) };
    let _ = fs::remove_file(&raw);
    out
}

fn read_raw(p: &Path) -> Res<Vec<i16>> {
    let b = fs::read(p).map_err(|e| e.to_string())?;
    Ok(b.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect())
}

/// One step of looking for pauses: 20 ms.
const STEP: usize = RATE as usize / 50;
/// The longest piece heard at once, in steps.
const PIECE: usize = 24 * 50;

/// Where there is talking: pieces of at most 24 seconds, cut at pauses, the
/// long quiet between them left out. (start, end) in samples.
pub(crate) fn pieces(sound: &[i16]) -> Vec<(usize, usize)> {
    let loud: Vec<f32> = sound.chunks(STEP).map(voice::ac_rms).collect();
    if loud.is_empty() {
        return Vec::new();
    }
    let mut sorted = loud.clone();
    sorted.sort_by(f32::total_cmp);
    // The room's own hum: the quietest tenth. Kept low, so soft talking counts.
    let bar = (sorted[sorted.len() / 10] * 2.0).clamp(40.0, 220.0);
    // Stretches with something in them, a second or more of quiet between two.
    let (mut stretches, mut start, mut last) = (Vec::<(usize, usize)>::new(), None::<usize>, 0usize);
    for (i, l) in loud.iter().enumerate() {
        if *l > bar {
            start.get_or_insert(i);
            last = i;
        } else if let Some(s) = start.filter(|_| i - last > 50) {
            stretches.push((s, last + 1));
            start = None;
        }
    }
    if let Some(s) = start {
        stretches.push((s, last + 1));
    }
    let mut out = Vec::new();
    for (s, e) in stretches {
        // A click or a cough isn't words.
        if loud[s..e].iter().filter(|l| **l > bar).count() < 8 {
            continue;
        }
        let (mut from, end) = (s.saturating_sub(12), (e + 15).min(loud.len()));
        while end - from > PIECE {
            // The quietest fifth of a second in the second half of the piece.
            let cut = (from + PIECE / 2..from + PIECE - 10).min_by(|a, b| loud[*a..*a + 10].iter().sum::<f32>().total_cmp(&loud[*b..*b + 10].iter().sum::<f32>())).unwrap_or(from + PIECE - 10) + 5;
            out.push((from * STEP, cut * STEP));
            from = cut;
        }
        out.push((from * STEP, (end * STEP).min(sound.len())));
    }
    out
}

/// One sentence, when it was said (in seconds) and by which side.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    at: f32,
    end: f32,
    side: usize,
    text: String,
}

/// The sentences in what the engine printed for one piece that began at `from`.
fn sentences_of(v: &serde_json::Value, from: f32, side: usize) -> Vec<Line> {
    let (Some(tokens), Some(times)) = (v["tokens"].as_array(), v["timestamps"].as_array()) else { return Vec::new() };
    let mut out: Vec<Line> = Vec::new();
    let mut open = false;
    for (i, t) in tokens.iter().filter_map(|t| t.as_str()).enumerate() {
        let at = from + times.get(i).and_then(|t| t.as_f64()).unwrap_or(0.0) as f32;
        // "3.5" and "e.g." don't end a sentence: the next token has no space.
        if !open || (t.starts_with(' ') && out.last().is_some_and(|l| l.text.ends_with(['.', '?', '!']))) {
            out.push(Line { at, end: at, side, text: String::new() });
            open = true;
        }
        if let Some(l) = out.last_mut() {
            l.text.push_str(t);
            l.end = at;
        }
    }
    for l in &mut out {
        l.text = voice::spaced(l.text.trim());
    }
    out.retain(|l| l.text.chars().any(char::is_alphanumeric));
    out
}

/// What was heard through the speakers and again through the microphone is
/// said once, as the others' words.
fn without_echo(mut lines: Vec<Line>) -> Vec<Line> {
    let others: Vec<Line> = lines.iter().filter(|l| l.side == 1).cloned().collect();
    lines.retain(|l| {
        if l.side == 1 {
            return true;
        }
        let near: String = others.iter().filter(|o| o.at < l.end + 3.0 && o.end > l.at - 3.0).map(|o| format!("{} ", o.text)).collect();
        // One word on its own ("Agreed.") can be an answer, unless the
        // others say it at the very same moment.
        let first = |t: &str| t.split(|c: char| !c.is_alphanumeric()).find(|w| !w.is_empty()).map(str::to_lowercase);
        let same = l.text.split_whitespace().count() < 2 && others.iter().any(|o| (o.at - l.at).abs() < 0.6 && first(&o.text) == first(&l.text));
        !same && !voice::is_echo(&l.text, &near)
    });
    lines.sort_by(|a, b| a.at.total_cmp(&b.at));
    lines
}

/// The lines as they are kept and read: "[4:07] You: …", a new one when
/// someone else speaks, after a pause, or when one gets long.
fn written(lines: &[Line]) -> String {
    let both = lines.iter().any(|l| l.side == 0) && lines.iter().any(|l| l.side == 1);
    let mut out = String::new();
    let (mut before, mut began) = (None::<&Line>, 0.0);
    for l in lines {
        let new = before.is_none_or(|b| b.side != l.side || l.at - b.end > 4.0 || l.at - began > 40.0);
        if new {
            if before.is_some() {
                out.push('\n');
            }
            began = l.at;
            out.push_str(&format!("[{}] {}", clock(l.at as u64), if !both { "" } else if l.side == 0 { "You: " } else { "Others: " }));
        } else {
            out.push(' ');
        }
        out.push_str(&l.text);
        before = Some(l);
    }
    out
}

/// Hear these pieces, in one go of the engine.
fn hear_all(home: &Path, wavs: &[PathBuf], stop: &AtomicBool) -> Res<Vec<serde_json::Value>> {
    let f = addons::voice_files(home);
    let p = &f.parakeet;
    let o = run_stoppable(
        Command::new(&f.stt)
            .arg(format!("--tokens={}", p.join("tokens.txt").display()))
            .arg(format!("--encoder={}", p.join("encoder.int8.onnx").display()))
            .arg(format!("--decoder={}", p.join("decoder.int8.onnx").display()))
            .arg(format!("--joiner={}", p.join("joiner.int8.onnx").display()))
            .arg("--model-type=nemo_transducer")
            .arg(format!("--num-threads={}", voice::threads()))
            .args(wavs),
        stop,
    )
    .map_err(|e| format!("The voice add-on couldn't start ({e}). Remove it in Settings \u{203a} Voice and get it again."))?;
    if stop.load(Ordering::Relaxed) {
        return Ok(Vec::new());
    }
    if !o.status.success() {
        let why = voice::note_failure(home, "writing down a recording", &o.status, &o.stderr);
        return Err(format!("The voice add-on couldn't make out the words ({why}). Details are in ~/.local/state/discovery/local-ai-voice.log."));
    }
    Ok(lines_of(&String::from_utf8_lossy(&o.stdout)))
}

/// Where somebody talks and the engine gave no words for it: it sometimes
/// passes over a whole sentence in the middle of a piece, and hears it well
/// when given that part alone (5.178). In samples from the piece's start.
pub(crate) fn passed_over(sound: &[i16], v: &serde_json::Value) -> Vec<(usize, usize)> {
    let Some(times) = v["timestamps"].as_array() else { return Vec::new() };
    let whole = sound.len() as f64 / RATE as f64;
    let mut at: Vec<f64> = times.iter().filter_map(|t| t.as_f64()).collect();
    at.push(whole + 0.05);
    let (mut out, mut from) = (Vec::new(), 0.0);
    for t in at {
        let to = (t - 0.05).min(whole);
        if to - from > 1.5 {
            let (a, b) = ((from * RATE as f64) as usize, (to * RATE as f64) as usize);
            if crate::localai_turns::voiced_ms(&sound[a..b.min(sound.len())]) >= 700 {
                out.push((a, b.min(sound.len())));
            }
        }
        // A word goes on a little after it is written down.
        from = t + 0.3;
    }
    out
}

/// The words the engine gave between two times, when they are more than a
/// sound or two (as likely a laugh).
fn only_between(v: &serde_json::Value, from: f64, to: f64) -> Option<serde_json::Value> {
    let (tokens, times) = (v["tokens"].as_array()?, v["timestamps"].as_array()?);
    let inside: Vec<(&str, f64)> = tokens.iter().zip(times).filter_map(|(t, at)| Some((t.as_str()?, at.as_f64()?))).filter(|(_, at)| (from..to).contains(at)).skip_while(|(t, _)| !t.starts_with(' ')).collect();
    let words = inside.iter().filter(|(t, _)| t.starts_with(' ')).count();
    (words > 2).then(|| serde_json::json!({ "tokens": inside.iter().map(|x| x.0).collect::<Vec<_>>(), "timestamps": inside.iter().map(|x| x.1).collect::<Vec<_>>() }))
}

/// A part of something said that the engine passed over, with a second from
/// before and after.
pub(crate) struct Missed {
    piece: usize,
    /// When it begins and ends in its piece, and where `sound` begins, in seconds.
    at: (f64, f64),
    from: f64,
    pub(crate) sound: Vec<i16>,
}

/// What the engine printed, a line for each piece, as JSON.
fn lines_of(out: &str) -> Vec<serde_json::Value> {
    out.lines().filter_map(|l| serde_json::from_str(l.trim()).ok()).filter(|v: &serde_json::Value| v["tokens"].is_array()).collect()
}

/// The parts of these pieces that `out` has no words for. None: it can't be told.
pub(crate) fn missed(pieces: &[PathBuf], out: &str) -> Option<Vec<Missed>> {
    let said = lines_of(out);
    if said.len() != pieces.len() {
        return None;
    }
    let rate = RATE as usize;
    let mut all = Vec::new();
    for (piece, (p, v)) in pieces.iter().zip(&said).enumerate() {
        let sound: Vec<i16> = fs::read(p).ok()?.get(44..)?.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        for (a, b) in passed_over(&sound, v) {
            let (x, y) = (a.saturating_sub(rate), (b + rate).min(sound.len()));
            let secs = |n: usize| n as f64 / rate as f64;
            all.push(Missed { piece, at: (secs(a), secs(b)), from: secs(x), sound: sound[x..y].to_vec() });
        }
    }
    Some(all)
}

/// `out` with the words found for what was missed in their places.
pub(crate) fn filled_in(out: &str, missed: &[Missed], found: &str) -> String {
    let (mut said, found) = (lines_of(out), lines_of(found));
    if found.len() != missed.len() {
        return out.to_string();
    }
    let pairs = |v: &serde_json::Value, from: f64| -> Vec<(String, f64)> {
        v["tokens"].as_array().into_iter().flatten().zip(v["timestamps"].as_array().into_iter().flatten()).filter_map(|(t, at)| Some((t.as_str()?.to_string(), at.as_f64()? + from))).collect()
    };
    for (m, v) in missed.iter().zip(&found) {
        let Some(v) = only_between(v, m.at.0 - m.from - 0.25, m.at.1 - m.from) else { continue };
        let mut all = pairs(&said[m.piece], 0.0);
        all.extend(pairs(&v, m.from));
        all.sort_by(|a, b| a.1.total_cmp(&b.1));
        let (tokens, times): (Vec<String>, Vec<f64>) = all.into_iter().unzip();
        said[m.piece] = serde_json::json!({ "text": tokens.concat().trim(), "tokens": tokens, "timestamps": times });
    }
    said.iter().map(|v| format!("{v}\n")).collect()
}

/// Hear whole tracks, piece by piece. `got` takes what the engine printed
/// for each: when it began, in seconds, and in which track. How far it is
/// stands in `note`, and from there it goes on.
fn hear_tracks(home: &Path, tracks: &[Vec<i16>], note: Option<&Path>, stop: &AtomicBool, each: &mut dyn FnMut(u32), got: &mut dyn FnMut(&serde_json::Value, f32, usize)) -> Res<()> {
    let todo: Vec<(usize, usize, usize)> = tracks.iter().enumerate().flat_map(|(i, t)| pieces(t).into_iter().map(move |(a, b)| (i, a, b))).collect();
    let whole: usize = todo.iter().map(|t| t.2 - t.1).sum();
    let dir = util::runtime_dir().join(localai::new_id("discovery-local-ai-hearing-"));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut heard = note.map(kept::<Heard>).filter(|h| h.whole == whole && h.pieces <= todo.len()).unwrap_or(Heard { whole, ..Default::default() });
    heard.said.iter().for_each(|(v, from, side)| got(v, *from, *side));
    let (before, mut rest) = todo.split_at(heard.pieces);
    let mut done: usize = before.iter().map(|t| t.2 - t.1).sum();
    let now = std::cell::RefCell::new(Vec::new());
    let mut got = |v: &serde_json::Value, from: f32, side: usize| {
        got(v, from, side);
        now.borrow_mut().push((v.clone(), from, side));
    };
    let mut wrong = None;
    while !rest.is_empty() && !stop.load(Ordering::Relaxed) {
        // A few minutes at a time: often enough to say how far it is, and
        // seldom enough that opening the engine doesn't count. The first
        // is short, so the first words and any fault come soon.
        let most = RATE as usize * if done == 0 { 60 } else { 240 };
        let (mut n, mut sum) = (0, 0);
        while n < rest.len() && (n == 0 || sum + rest[n].2 - rest[n].1 <= most) {
            sum += rest[n].2 - rest[n].1;
            n += 1;
        }
        let mut wavs = Vec::new();
        for (k, (side, a, b)) in rest[..n].iter().enumerate() {
            let w = dir.join(format!("{k}.wav"));
            if let Err(e) = voice::write_wav(&w, &tracks[*side][*a..*b]) {
                wrong = Some(format!("The recording couldn't be read ({e})."));
            }
            wavs.push(w);
        }
        match hear_all(home, &wavs, stop) {
            Ok(said) => {
                let mut again = Vec::new();
                for ((side, a, b), v) in rest[..n].iter().zip(&said) {
                    got(v, *a as f32 / RATE as f32, *side);
                    again.extend(passed_over(&tracks[*side][*a..*b], v).into_iter().map(|(x, y)| (*side, a + x, a + y)));
                }
                // With a second from before and after: it hears little in a
                // sentence that begins at once.
                let wide = |side: usize, a: usize, b: usize| (a.saturating_sub(RATE as usize), (b + RATE as usize).min(tracks[side].len()));
                let wavs: Vec<PathBuf> = again.iter().enumerate().map(|(k, (side, a, b))| (dir.join(format!("again-{k}.wav")), wide(*side, *a, *b), *side)).filter(|(w, (a, b), side)| voice::write_wav(w, &tracks[*side][*a..*b]).is_ok()).map(|x| x.0).collect();
                if !wavs.is_empty() && wavs.len() == again.len() && !stop.load(Ordering::Relaxed) {
                    // What was heard already counts, whatever becomes of this.
                    for ((side, a, b), v) in again.iter().zip(&hear_all(home, &wavs, stop).unwrap_or_default()) {
                        let from = wide(*side, *a, *b).0;
                        let secs = |n: usize| (n - from) as f64 / RATE as f64;
                        if let Some(v) = only_between(v, secs(*a) - 0.25, secs(*b)) {
                            got(&v, from as f32 / RATE as f32, *side);
                        }
                    }
                }
            }
            Err(e) => wrong = Some(e),
        }
        if wrong.is_some() {
            break;
        }
        done += sum;
        rest = &rest[n..];
        // Stopped while a hole was heard again: these count next time anew.
        if let Some(f) = note.filter(|_| !stop.load(Ordering::Relaxed)) {
            heard.pieces += n;
            heard.said.append(&mut now.borrow_mut());
            write(f, &heard);
        }
        each((done * 100 / whole.max(1)) as u32);
    }
    let _ = fs::remove_dir_all(&dir);
    if let Some(e) = wrong {
        return Err(e);
    }
    Ok(())
}

/// Every word of one of a movie's sound tracks, with its time. Its sound
/// goes straight to memory: a movie's worth isn't written to the drive.
pub(crate) fn words_in(home: &Path, file: &Path, track: usize, stop: &AtomicBool, each: &mut dyn FnMut(u32)) -> Res<Vec<Said>> {
    let o = run_stoppable(Command::new("ffmpeg").args(["-nostdin", "-v", "error", "-i"]).arg(file).args(["-map", &format!("0:a:{track}"), "-ac", "1", "-ar", "16000", "-f", "s16le", "-"]), stop)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(Vec::new());
    }
    if o.stdout.len() < RATE as usize {
        return Err(NO_SOUND.into());
    }
    let sound: Vec<i16> = o.stdout.chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
    drop(o);
    let mut words = Vec::new();
    hear_tracks(home, &[sound], None, stop, each, &mut |v, from, _| words_of_piece(v, from, &mut words))?;
    words.sort_by(|a, b| a.at.total_cmp(&b.at));
    Ok(words)
}

/// The words in what the engine printed: a token that begins with a space
/// begins a word.
fn words_of_piece(v: &serde_json::Value, from: f32, out: &mut Vec<Said>) {
    let (Some(tokens), Some(times)) = (v["tokens"].as_array(), v["timestamps"].as_array()) else { return };
    let before = out.len();
    for (i, t) in tokens.iter().filter_map(|t| t.as_str()).enumerate() {
        let at = from + times.get(i).and_then(|t| t.as_f64()).unwrap_or(0.0) as f32;
        if out.len() == before || t.starts_with(' ') {
            out.push(Said { at, end: at, text: String::new() });
        }
        if let Some(w) = out.last_mut() {
            w.text.push_str(t.trim());
            w.end = at + 0.1;
        }
    }
    let mut n = 0;
    out.retain(|w| {
        n += 1;
        n <= before || !w.text.is_empty()
    });
}

/// Write down what is said in a sound or video file, and keep it beside the
/// file. `each` hears how far it is, 0 to 100. "" when it was stopped.
pub fn write_down(home: &Path, file: &Path, stop: &AtomicBool, each: &mut dyn FnMut(u32)) -> Res<String> {
    if let Some(t) = words_of(file) {
        return Ok(t);
    }
    let sides = sides_of(file);
    let tracks: Vec<Vec<i16>> = if sides.iter().any(|s| s.exists()) { sides.iter().map(|s| read_raw(s).unwrap_or_default()).collect() } else { vec![read_sound(file, stop)?] };
    if stop.load(Ordering::Relaxed) {
        return Ok(String::new());
    }
    let mut lines = Vec::new();
    hear_tracks(home, &tracks, Some(&heard_file(file)), stop, each, &mut |v, from, side| lines.extend(sentences_of(v, from, side)))?;
    if stop.load(Ordering::Relaxed) {
        return Ok(String::new());
    }
    let text = written(&without_echo(lines));
    if text.is_empty() {
        return Err("I couldn't hear any words in it.".into());
    }
    util::write_atomic(&words_file(file), text.as_bytes(), 0o600).map_err(|e| format!("What was said couldn't be kept ({e})."))?;
    // The two sides are only for this; the recording itself stays.
    for s in sides.into_iter().chain([heard_file(file)]) {
        let _ = fs::remove_file(s);
    }
    Ok(text)
}

// ---------------------------------------------------------------- notes

/// The words for the question box and a recording's message.
pub const SUM_UP: &str = "Sum up this recording";

/// The heading the to-dos stand under, so they can be put on the Today list.
const TO_DO: &str = "To do";

/// A time that stands in this text, to show how one is written. A made-up
/// one in the example ("12:30") was copied behind every point of some notes.
fn a_time(text: &str) -> &str {
    let all: Vec<&str> = text.lines().filter_map(|l| l.trim_start_matches(['-', '*', ' ']).strip_prefix('[')?.split_once(']').map(|x| x.0)).filter(|t| t.contains(':') && t.chars().all(|c| c.is_ascii_digit() || c == ':')).collect();
    all.get(all.len() / 2).copied().unwrap_or("0:00")
}

fn notes_ask(name: &str, sides: bool, parts: bool, time: &str) -> String {
    let who = if sides { " \u{201c}You\u{201d} is the person you are writing for, \u{201c}Others\u{201d} is whoever was heard through their computer (it can be several people)." } else { "" };
    let doer = if sides { "start every bullet with who said they will do it, then what (\u{201c}You: call the bank\u{201d}, \u{201c}Others: book the hall\u{201d})" } else { "who, what" };
    let from = if parts { "Below are your own notes on each part of a recording, in order" } else { "Below is what was said in a recording, each line starting with the time" };
    // From notes on notes, the times went missing and a "we'll skip it" turned around.
    let keep = if parts { " Every point ends with its own time from your notes. What was turned down or put off there stays so." } else { "" };
    format!(
        "{from} ({name}).{who} It was written down by a computer, so names and odd words can be misheard.\n\nWrite notes for someone who has no time to listen to it, in the language it was spoken in, with these headings and nothing before them:\n\n## In short\nTwo to four sentences: what it was about and what came of it.\n\n## What was said\nThe points that matter, grouped by subject, as short bullets. Put the time a point starts at its end, as in ({time}).\n\n## Decided\nWhat was agreed. Leave this heading out if nothing was.\n\n## {TO_DO}\nOne bullet for each thing someone said they or someone else will do: {doer}, and by when if it was said. Leave this heading out if there is none.\n\nUse only what was said. Don't guess at a name, a number or a date that isn't there. Don't give a reason for something unless somebody said it.{keep}"
    )
}

fn part_ask(part: usize, of: usize) -> String {
    format!("Below is part {part} of {of} of what was said in a recording, each line starting with the time. Write down everything in it that matters, as short bullets, each starting with the time of the line it comes from, in square brackets as it stands there: the points made, names, numbers, dates, decisions, and who said they will do what. No introduction. Use only what was said.")
}

/// The text in stretches of at most `most` bytes, cut between lines.
fn in_parts(text: &str, most: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        match out.last_mut().filter(|p| p.len() + l.len() < most) {
            Some(p) => {
                p.push('\n');
                p.push_str(l);
            }
            None => out.push(crate::library::clip(l, most).0),
        }
    }
    out
}

/// The parts of a long recording that are nearest to a question, with the
/// line before and after each, in the order they were said.
fn nearest(text: &str, question: &str, most: usize) -> String {
    let words = |t: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).map(|w| w.to_lowercase()).collect::<Vec<_>>();
    let asked: std::collections::HashSet<String> = words(question).into_iter().collect();
    let lines: Vec<&str> = text.lines().collect();
    let mut hits: Vec<(usize, usize)> = lines.iter().enumerate().map(|(i, l)| (words(l).into_iter().collect::<std::collections::HashSet<_>>().iter().filter(|w| asked.iter().any(|a| a == *w || (a.len() > 4 && w.starts_with(&a[..a.char_indices().nth(4).map_or(a.len(), |c| c.0)])))).count(), i)).filter(|h| h.0 > 0).collect();
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut keep, mut size) = (std::collections::BTreeSet::new(), 0);
    'all: for (_, i) in hits {
        for j in i.saturating_sub(1)..(i + 2).min(lines.len()) {
            if keep.contains(&j) {
                continue;
            }
            if size + lines[j].len() > most {
                break 'all;
            }
            size += lines[j].len() + 1;
            keep.insert(j);
        }
    }
    keep.into_iter().map(|i| lines[i]).collect::<Vec<_>>().join("\n")
}

/// Whether this is asked to be summed up as notes: nothing was asked, or just that.
fn wants_notes(text: &str) -> bool {
    let t = text.trim().trim_end_matches(['.', '!', '?']).to_lowercase();
    let t = t.strip_prefix("please ").unwrap_or(&t);
    t.is_empty() || t == SUM_UP.to_lowercase() || ["summarize", "summarise", "sum up", "sum it up", "notes", "take notes", "make notes", "write notes", "transcribe", "write it down"].iter().any(|w| t == *w || ["this", "it", "this recording", "the recording", "this meeting", "the meeting", "this video", "this call", "this lecture"].iter().any(|x| t == format!("{w} {x}") || t == format!("{w} of {x}")))
}

/// What `prepare` did.
pub enum Ready {
    /// No recording has anything to do with this question.
    AsItIs,
    /// Answer this chat instead.
    Instead(Box<Chat>),
    /// It ends here, with these words when something went wrong.
    Ends(Option<String>),
}

const NEEDS_VOICE: &str = "To hear what is said in a recording, Local AI needs its voice (about 0.8 GB, all on this computer). Get it in Settings \u{203a} Voice, then press Try again.";

/// Before an answer: write down any recording in the chat that isn't yet,
/// and turn a plain "sum it up" into what the notes are written from.
pub fn prepare(req: &Request, stop: &AtomicBool, emit: &mut dyn FnMut(Event)) -> Ready {
    let sounds: Vec<&Attachment> = req.chat.msgs.iter().filter(|m| m.user).flat_map(|m| &m.attachments).filter(|a| !a.image && is_sound(Path::new(&a.path))).collect();
    if sounds.is_empty() {
        return Ready::AsItIs;
    }
    let home = &req.home;
    let Some(last) = req.chat.msgs.iter().rposition(|m| m.user) else { return Ready::AsItIs };
    let files = req.chat.msgs.iter().enumerate().filter(|(_, m)| m.user).flat_map(|(i, m)| m.attachments.iter().map(move |a| (i, a)));
    // Carried on, the words are there already, and the notes go on from them.
    for (i, a) in files.filter(|(_, a)| !req.carry_on && !a.image && is_sound(Path::new(&a.path))) {
        let p = Path::new(&a.path);
        if words_of(p).is_some() || !p.exists() {
            continue;
        }
        // A video without sound, sent earlier: its own answer said so, and
        // that mustn't be the answer to everything else in this chat too.
        let earlier = i < last;
        let tried = req.chat.msgs.get(i + 1).is_some_and(|m| !m.user && !m.error.is_empty() && m.error != NEEDS_VOICE);
        if earlier && (tried || !voice::ready(home)) {
            continue;
        }
        if !voice::ready(home) {
            return Ready::Ends(Some(NEEDS_VOICE.into()));
        }
        emit(Event::Status(format!("Listening to {}\u{2026}", a.name)));
        let text = match write_down(home, p, stop, &mut |n| emit(Event::Status(format!("Writing down what was said\u{2026} {n}%")))) {
            Ok(t) => t,
            Err(_) if earlier && !stop.load(Ordering::Relaxed) => continue,
            Err(e) => return Ready::Ends(Some(e)),
        };
        if stop.load(Ordering::Relaxed) {
            return Ready::Ends(None);
        }
        let n = text.split_whitespace().filter(|w| !w.starts_with('[')).count();
        emit(Event::Tool(ToolNote { name: "recording".into(), words: format!("Wrote down {} words from {}", with_commas(n), a.name), ..Default::default() }));
        // The words as a file of their own, to read, search and keep.
        let dir = localai::outputs_dir(home, &req.chat.id);
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Recording".into());
        let to = crate::localai_tools::unique(&dir.join(format!("{stem} - every word.txt")));
        if fs::create_dir_all(&dir).is_ok() && fs::write(&to, text.replace('\n', "\n\n")).is_ok() {
            emit(Event::File(to.display().to_string()));
        }
    }
    let here: Vec<&Attachment> = req.chat.msgs[last].attachments.iter().filter(|a| is_sound(Path::new(&a.path))).collect();
    // As much as `user_text` gives the model of a file.
    let room = (localai::room_for(&req.model) * 2).clamp(2_000, 60_000);
    let question = req.chat.msgs[last].text.clone();
    if let [a] = here[..] {
        if wants_notes(&question) && !(req.carry_on && words_of(Path::new(&a.path)).is_none()) && req.chat.msgs[last].attachments.len() == 1 {
            let text = words_of(Path::new(&a.path)).unwrap_or_default();
            let sides = text.contains("] You: ") && text.contains("] Others: ");
            let mut body = text.clone();
            let mut parts = false;
            if text.len() > room {
                match notes_in_parts(req, Path::new(&a.path), &text, room, stop, emit) {
                    Ok(b) => (body, parts) = (b, true),
                    Err(e) => return Ready::Ends(e),
                }
            }
            emit(Event::Status("Writing the notes\u{2026}".into()));
            let mut chat = req.chat.clone();
            chat.msgs[last].text = format!("{}\n\n---\n{body}", notes_ask(&a.name, sides, parts, a_time(&body)));
            chat.msgs[last].attachments.clear();
            for (g, _, _) in crate::localai_tools::GROUPS {
                if !chat.tools_off.iter().any(|x| x == g) {
                    chat.tools_off.push(g.to_string());
                }
            }
            chat.research = false;
            chat.exact = true;
            // Writing down what is there takes no long thinking, which kept a
            // computer without a graphics chip busy for a quarter of an hour.
            if chat.effort == 1 {
                chat.effort = 0;
            }
            return Ready::Instead(Box::new(chat));
        }
    }
    // A question about a recording longer than the model can keep in mind:
    // the parts nearest to it come along.
    let mut found = String::new();
    for a in &sounds {
        let text = words_of(Path::new(&a.path)).unwrap_or_default();
        if text.len() > room / sounds.len() {
            let near = nearest(&text, &question, room / 4 / sounds.len());
            if !near.is_empty() {
                found.push_str(&format!("\n\n--- The parts of {} nearest to this question ---\n{near}", a.name));
            }
        }
    }
    if found.is_empty() {
        return Ready::AsItIs;
    }
    let mut chat = req.chat.clone();
    chat.msgs[last].text.push_str(&found);
    Ready::Instead(Box::new(chat))
}

fn notes_in_parts(req: &Request, file: &Path, text: &str, room: usize, stop: &AtomicBool, emit: &mut dyn FnMut(Event)) -> std::result::Result<String, Option<String>> {
    let mut parts = in_parts(text, room * 3 / 4);
    // Each part's ask and its notes: cut off, it goes on with the next one.
    let note = parts_file(file);
    let mut there: Vec<(String, String)> = kept(&note);
    // Notes on many parts can be too long again, once or twice over.
    for _ in 0..3 {
        let mut notes = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            emit(Event::Status(format!("Reading part {} of {}\u{2026}", i + 1, parts.len())));
            let ask = format!("{}\n\n---\n{p}", part_ask(i + 1, parts.len()));
            if let Some((_, n)) = there.iter().find(|t| t.0 == ask) {
                notes.push(format!("Part {}:\n{}", i + 1, n.trim()));
                continue;
            }
            let n = localai::one_answer(&req.home, &req.model, &ask, stop).map_err(Some)?;
            if stop.load(Ordering::Relaxed) {
                return Err(None);
            }
            notes.push(format!("Part {}:\n{}", i + 1, n.trim()));
            there.push((ask, n));
            write(&note, &there);
        }
        let all = notes.join("\n\n");
        if all.len() <= room || parts.len() == 1 {
            return Ok(all);
        }
        parts = in_parts(&all, room * 3 / 4);
    }
    Ok(crate::library::clip(&parts.join("\n"), room).0)
}

/// The notes are whole: another try begins from the words again.
pub fn parts_done(chat: &Chat) {
    for a in chat.msgs.iter().flat_map(|m| &m.attachments).filter(|a| !a.image && is_sound(Path::new(&a.path))) {
        let _ = fs::remove_file(parts_file(Path::new(&a.path)));
    }
}

fn with_commas(n: usize) -> String {
    let s = n.to_string();
    s.char_indices().map(|(i, c)| if i > 0 && (s.len() - i) % 3 == 0 { format!(",{c}") } else { c.to_string() }).collect()
}

/// The to-dos in notes on a recording, ready for the Today list.
pub fn to_dos(notes: &str) -> Vec<String> {
    let mut inside = false;
    let mut out = Vec::new();
    for l in notes.lines() {
        let t = l.trim();
        if t.starts_with('#') {
            inside = t.trim_start_matches('#').trim().trim_matches('*').trim_end_matches(':').eq_ignore_ascii_case(TO_DO);
            continue;
        }
        if !inside {
            continue;
        }
        let Some(b) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) else { continue };
        let b = b.trim().trim_start_matches("[ ]").replace("**", "");
        // The time it was said is for the notes, not for a list of things to do.
        let b = b.trim().trim_end_matches('.');
        let b = match b.rsplit_once(" (") {
            Some((rest, t)) if t.ends_with(')') && t.contains(':') && t.trim_end_matches(')').chars().all(|c| c.is_ascii_digit() || ":, -\u{2013}".contains(c)) => rest.trim_end_matches('.'),
            _ => b,
        };
        // On the person's own list, "You" goes without saying.
        let own = b.strip_prefix("You: ").map(|r| r.chars().take(1).flat_map(char::to_uppercase).chain(r.chars().skip(1)).collect::<String>());
        let b = own.as_deref().unwrap_or(b);
        let none = ["none", "nothing", "no "].iter().any(|n| b.to_lowercase().starts_with(n));
        if b.chars().count() > 3 && !none {
            out.push(b.to_string());
        }
    }
    out
}

/// The model for this, when the chat's own is an online one: said plainly
/// before anything is recorded, since the words will leave the computer.
pub fn leaves(model: Option<&Model>) -> Option<String> {
    model.filter(|m| m.online).map(|m| format!("The recording stays here, but its words go to {} to be summed up.", m.name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_sentence_passed_over_is_found_and_only_it_is_taken() {
        // Ten seconds of a voice; the engine gave words up to 2 s and from 6 s on.
        let voice: Vec<i16> = (0..RATE * 10).map(|i| (1..8).map(|k| (i as f32 * k as f32 * 130.0 * std::f32::consts::TAU / RATE as f32).sin() * 2000.0 / k as f32).sum::<f32>() as i16).collect();
        let v = serde_json::json!({ "tokens": [" One", " two", " six", "."], "timestamps": [0.2, 1.5, 6.0, 9.6] });
        let found = passed_over(&voice, &v);
        assert_eq!(found.iter().map(|(a, b)| (a / 1600, b / 1600)).collect::<Vec<_>>(), [(18, 59), (63, 95)]);
        // Quiet is no talking.
        assert!(passed_over(&vec![3; RATE as usize * 10], &v).is_empty());
        let again = serde_json::json!({ "tokens": [" two", "fold", " like", " we", " should", "n't", " six"], "timestamps": [0.1, 1.0, 1.4, 2.0, 2.5, 2.7, 5.5] });
        assert_eq!(only_between(&again, 0.9, 5.0).unwrap()["tokens"], serde_json::json!([" like", " we", " should", "n't"]));
        let hole = Missed { piece: 0, at: (1.8, 5.95), from: 0.8, sound: Vec::new() };
        let all = filled_in(&format!("{v}\n"), &[hole], &again.to_string());
        assert_eq!(voice::heard_text(&all), "One two like we shouldn't six.");
        assert!(only_between(&again, 0.9, 2.4).is_none(), "two words may be a laugh");
    }

    #[test]
    fn words_keep_their_times() {
        let mut out = Vec::new();
        words_of_piece(&json!({ "tokens": [" He", "llo", ",", " you", " "], "timestamps": [0.5, 0.75, 0.9, 1.0, 1.5] }), 10.0, &mut out);
        words_of_piece(&json!({ "tokens": ["Yes", "."], "timestamps": [0.0, 0.25] }), 20.0, &mut out);
        assert_eq!(out.iter().map(|w| (w.text.as_str(), w.at)).collect::<Vec<_>>(), [("Hello,", 10.5), ("you", 11.0), ("Yes.", 20.0)]);
    }

    fn scratch(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-sound-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// Seconds of a loud or silent tone.
    fn tone(secs: f32, loud: i16) -> Vec<i16> {
        (0..(secs * RATE as f32) as usize).map(|i| if i / 40 % 2 == 0 { loud } else { -loud }).collect()
    }

    #[test]
    fn talking_is_cut_at_its_pauses() {
        // Quiet, 3 s of talking, 5 s quiet, 60 s of talking with a dip at 20 s.
        let mut s = tone(2.0, 10);
        s.extend(tone(3.0, 3000));
        s.extend(tone(5.0, 10));
        s.extend(tone(20.0, 3000));
        s.extend(tone(0.4, 10));
        s.extend(tone(40.0, 3000));
        let p = pieces(&s);
        let sec = |x: usize| x as f32 / RATE as f32;
        assert!((sec(p[0].0) - 1.76).abs() < 0.1 && (sec(p[0].1) - 5.3).abs() < 0.1, "{p:?}");
        assert!((sec(p[1].1) - 30.2).abs() < 0.3, "{p:?}");
        assert!(p.iter().all(|(a, b)| b > a && sec(b - a) <= 24.1) && p.last().unwrap().1 == s.len(), "{p:?}");
        // Nothing is lost between two pieces of the same stretch.
        assert!(p[1..].windows(2).all(|w| w[0].1 == w[1].0));
        assert!(pieces(&tone(30.0, 10)).is_empty() && pieces(&[]).is_empty());
        // A click in a silent hour.
        let mut c = tone(10.0, 0);
        c.extend(tone(0.05, 9000));
        c.extend(tone(10.0, 0));
        assert!(pieces(&c).is_empty());
    }

    #[test]
    fn sentences_carry_their_times_and_echoes_go() {
        let v = json!({ "text": "It is 3.5 miles. Ready?", "tokens": [" It", " is", " 3", ".", "5", " m", "iles", ".", " Read", "y", "?"], "timestamps": [0.1, 0.3, 0.5, 0.6, 0.7, 0.9, 1.1, 1.3, 2.0, 2.2, 2.4] });
        let s = sentences_of(&v, 60.0, 0);
        assert_eq!(s.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["It is 3.5 miles.", "Ready?"]);
        assert!((s[1].at - 62.0).abs() < 0.01);
        let l = |at: f32, side: usize, t: &str| Line { at, end: at + 2.0, side, text: t.into() };
        let all = without_echo(vec![l(0.5, 0, "Can you send the budget by Friday"), l(4.0, 0, "Yes, I will."), l(4.2, 0, "Yeah."), l(20.1, 0, "Thanks."), l(0.0, 1, "Can you send the budget by Friday?"), l(20.0, 1, "Thanks.")]);
        let w = written(&all);
        assert_eq!(w, "[0:00] Others: Can you send the budget by Friday?\n[0:04] You: Yes, I will. Yeah.\n[0:20] Others: Thanks.");
        // One side only: no names, it could be anybody in the room.
        assert_eq!(written(&all[1..3]), "[0:04] Yes, I will. Yeah.");
        assert_eq!((clock(7), clock(3907)), ("0:07".into(), "1:05:07".into()));
    }

    #[test]
    fn both_sides_are_kept_in_step_and_in_one_file() {
        let d = scratch("record");
        // One from before that couldn't be kept: a new one leaves it alone.
        let before = localai::data_dir(&d).join("recording");
        fs::create_dir_all(&before).unwrap();
        fs::write(before.join("you.raw"), vec![1u8; 400_000]).unwrap();
        // The microphone talks at once; the computer is silent, then breaks off and is opened again.
        std::env::set_var("DISCOVERY_TEST_MICROPHONE_SOUND", "head -c 200000 /dev/urandom; sleep 30");
        std::env::set_var("DISCOVERY_TEST_COMPUTER_SOUND", "head -c 3201 /dev/zero");
        let r = Recorder::start(&d).unwrap();
        std::thread::sleep(Duration::from_millis(3300));
        assert!(r.heard() == (true, false) && !r.must_end() && r.secs() == 3);
        let a = r.finish(&d, "c1", &mut |_| Ok(())).unwrap();
        std::env::remove_var("DISCOVERY_TEST_MICROPHONE_SOUND");
        std::env::remove_var("DISCOVERY_TEST_COMPUTER_SOUND");
        assert!(a.name.starts_with("Recording ") && Path::new(&a.path).exists() && is_sound(Path::new(&a.path)));
        let [you, others] = sides_of(Path::new(&a.path));
        let len = |p: &Path| fs::metadata(p).unwrap().len();
        assert!(len(&you) >= 200_000 && len(&you) % 2 == 0 && len(&others) % 2 == 0, "{} {}", len(&you), len(&others));
        // Quiet stands in for what never came, up to about a second ago.
        assert!(len(&others) as f32 / 32000.0 > 2.0, "{}", len(&others));
        assert!(recording_dirs(&d) == [before.clone()] && fs::metadata(before.join("you.raw")).unwrap().len() == 400_000);
        forget(Path::new(&a.path));
        assert!(!you.exists() && !others.exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_recording_that_was_cut_short_is_still_there() {
        let d = scratch("cut");
        assert!(cut_short(&d).is_empty());
        // The folder 5.150 used, and one of its own.
        let left = |name: &str, began: &str, len: usize| {
            let r = localai::data_dir(&d).join(name);
            fs::create_dir_all(&r).unwrap();
            fs::write(r.join("began"), began).unwrap();
            fs::write(r.join("you.raw"), vec![1u8; len]).unwrap();
            r
        };
        let r = left("recording", "1766600000", 1000);
        // A second of it isn't worth a word.
        assert!(cut_short(&d).is_empty() && !r.exists());
        let r = left("recording", "1766600000", 400_000);
        assert_eq!(cut_short(&d), [(r.clone(), 1766600000)]);
        let two = left("recording-2", "1766700000", 400_000);
        assert_eq!(cut_short(&d).iter().map(|x| x.1).collect::<Vec<_>>(), [1766600000, 1766700000]);
        let a = save_cut_short(&d, &r, 1766600000, "c2", &mut |_| Ok(())).unwrap();
        assert!(Path::new(&a.path).exists() && cut_short(&d) == [(two.clone(), 1766700000)]);
        // No room for the copy: the recording stays, and no half a copy does.
        fs::remove_file(two.join("you.raw")).unwrap();
        fs::create_dir(two.join("you.raw")).unwrap();
        assert!(save_cut_short(&d, &two, 1766700000, "c3", &mut |_| Ok(())).is_err() && two.exists());
        assert!(!localai::attachments_dir(&d, "c3").join(".mixing.wav").exists());
        let _ = fs::remove_dir_all(d);
    }

    /// Switched off just as it was finished: the file was there, and no chat
    /// knew of it.
    #[test]
    fn a_recording_is_in_its_chat_before_what_it_came_from_goes() {
        let d = scratch("sure");
        let r = localai::data_dir(&d).join("recording-1");
        fs::create_dir_all(&r).unwrap();
        fs::write(r.join("began"), "1766600000").unwrap();
        for n in ["you.raw", "others.raw"] {
            fs::write(r.join(n), vec![1u8; 400_000]).unwrap();
        }
        let chat = |id: &str, a: &Attachment| {
            let mut c = Chat::new("", "m", 1);
            c.id = id.into();
            c.msgs.push(crate::localai::Msg { attachments: vec![a.clone()], ..crate::localai::Msg::ask(SUM_UP) });
            localai::save_chat(&d, &c).map_err(|e| e.0)
        };
        // The chat can't be saved: the recording stays, and is found again.
        assert!(save_cut_short(&d, &r, 1766600000, "c1", &mut |_| Err("full".into())).unwrap_err().contains("still in"));
        assert_eq!(cut_short(&d), [(r.clone(), 1766600000)]);
        assert_eq!(fs::read_dir(localai::attachments_dir(&d, "c1")).unwrap().count(), 0);
        // Off while the chat is being saved: the same, and the lone file goes.
        let mut made = PathBuf::new();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| save_cut_short(&d, &r, 1766600000, "c2", &mut |a| { made = a.path.clone().into(); panic!("off") })));
        assert!(made.is_file() && r.join("you.raw").exists() && r.join("others.raw").exists());
        assert_eq!(cut_short(&d), [(r.clone(), 1766600000)]);
        assert!(!made.exists());
        // Off right after it: in its chat already, and not there twice.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| save_cut_short(&d, &r, 1766600000, "c3", &mut |a| { chat("c3", a).unwrap(); made = a.path.clone().into(); panic!("off") })));
        assert!(cut_short(&d).is_empty() && !r.exists());
        assert!(made.is_file() && sides_of(&made).iter().all(|s| s.is_file()));
        let _ = fs::remove_dir_all(d);
    }

    /// The computer goes off in the middle of an hour: the next try hears
    /// only what wasn't heard, and the notes only read the parts not read.
    #[test]
    fn a_long_recording_goes_on_where_it_was_cut_off() {
        use std::os::unix::fs::PermissionsExt;
        let d = scratch("goes-on");
        let stt = addons::voice_files(&d).stt;
        fs::create_dir_all(stt.parent().unwrap()).unwrap();
        // Once it has heard something, it falls over, one time.
        let calls = d.join("calls");
        let line = r#"{"text":"Well, hello.","tokens":[" Well",","," hello","."],"timestamps":[0.1,0.3,0.5,0.8]}"#;
        fs::write(&stt, format!("#!/bin/sh\ncase \"$*\" in *again-*) ;; *) if [ -s {0} ] && [ ! -e {0}.fell ]; then touch {0}.fell; exit 3; fi;; esac\nfor a; do case $a in *again-*) echo '{{}}';; *.wav) echo x >> {0}; echo '{line}';; esac; done\n", calls.display())).unwrap();
        fs::set_permissions(&stt, fs::Permissions::from_mode(0o755)).unwrap();
        // Ten stretches of sound, half a minute each, with quiet between.
        let sound: Vec<i16> = (0..10).flat_map(|_| (0..16_000 * 20).map(|i| if i / 80 % 2 == 0 { 3000 } else { -3000 }).chain((0..16_000 * 2).map(|_| 0))).collect();
        let f = d.join("talk.wav");
        fs::write(sides_of(&f)[0].clone(), sound.iter().flat_map(|s| i16::to_le_bytes(*s)).collect::<Vec<u8>>()).unwrap();
        let heard = || fs::read_to_string(&calls).unwrap().lines().count();
        let go = || write_down(&d, &f, &AtomicBool::new(false), &mut |_| {});
        assert!(go().is_err() && heard_file(&f).exists());
        let first = heard();
        let all = pieces(&sound).len();
        assert!(first > 0 && first < all, "{first} of {all}");
        let text = go().unwrap();
        assert_eq!((heard(), text.matches("hello").count()), (all, all), "{text}");
        assert!(!heard_file(&f).exists() && text.starts_with("[0:0"), "{text}");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn mixing_adds_both_and_never_wraps() {
        let d = scratch("mix");
        let raw = |v: &[i16]| v.iter().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>();
        fs::write(d.join("a"), raw(&[1, 30_000, -30_000, 5])).unwrap();
        fs::write(d.join("b"), raw(&[2, 30_000, -30_000])).unwrap();
        mix(&d.join("a"), &d.join("b"), &d.join("m.wav")).unwrap();
        let b = fs::read(d.join("m.wav")).unwrap();
        assert_eq!(&b[..4], b"RIFF");
        assert_eq!(b[44..], raw(&[3, i16::MAX, i16::MIN, 5])[..]);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn the_example_time_is_a_real_one() {
        assert_eq!(a_time("[0:01] You: Hi.\n[2:15] Others: Hello.\n[7:40] You: Bye."), "2:15");
        assert_eq!(a_time("Part 1:\n- [3:05] You: call the bank\n- [1:02:09] Others: [laughs]"), "1:02:09");
        assert_eq!(a_time("nothing"), "0:00");
    }

    #[test]
    fn to_dos_come_out_of_the_notes() {
        let n = "## In short\n- Not this.\n\n## To do\n- **You**: send the budget by Friday. (0:32)\n* [ ] Sam: call the bank (the one on Main)\n- None mentioned\n\n## Other\n- nor this one";
        assert_eq!(to_dos(n), ["Send the budget by Friday", "Sam: call the bank (the one on Main)"]);
        assert!(to_dos("## Decided\n- all of it").is_empty());
    }

    #[test]
    fn a_plain_ask_gets_notes_and_a_question_does_not() {
        for t in ["", SUM_UP, "summarize", "Please summarize this meeting.", "transcribe this", "Take notes"] {
            assert!(wants_notes(t), "{t}");
        }
        for t in ["What did Sam say about the budget?", "summarize what Sam said", "translate it"] {
            assert!(!wants_notes(t), "{t}");
        }
    }

    #[test]
    fn a_video_without_words_does_not_end_the_whole_chat() {
        let d = scratch("silent");
        let f = d.join("holiday.mp4");
        fs::write(&f, "no sound").unwrap();
        let ask = |t: &str, with: bool| crate::localai::Msg { attachments: if with { vec![Attachment { name: "holiday.mp4".into(), path: f.display().to_string(), image: false }] } else { vec![] }, ..crate::localai::Msg::ask(t) };
        let said = |e: &str| crate::localai::Msg { error: e.into(), ..Default::default() };
        let mut chat = Chat::new("", "m", 1);
        chat.msgs = vec![ask("What is this?", true), said(NO_SOUND), ask("Never mind. What is 2 + 2?", false)];
        let ready = |chat: Chat| prepare(&Request { home: d.clone(), chat, model: Model::default(), carry_on: false }, &AtomicBool::new(false), &mut |_| {});
        assert!(matches!(ready(chat.clone()), Ready::AsItIs));
        // Asked about itself, it still says what is missing.
        chat.msgs.truncate(1);
        assert!(matches!(ready(chat), Ready::Ends(Some(e)) if e == NEEDS_VOICE));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn long_recordings_are_split_and_searched() {
        let text: String = (0..200).map(|i| format!("[{}] {}", clock(i * 30), if i == 120 { "The plumber quoted four hundred dollars." } else { "We talked about nothing much here, really." })).collect::<Vec<_>>().join("\n");
        let parts = in_parts(&text, 2000);
        assert!(parts.len() > 3 && parts.iter().all(|p| p.len() <= 2000));
        assert_eq!(parts.join("\n"), text);
        let near = nearest(&text, "What did the plumbers quote?", 600);
        assert!(near.contains("four hundred") && near.lines().count() == 3, "{near}");
        assert!(nearest(&text, "Zebras?", 600).is_empty());
        assert_eq!(with_commas(1234567), "1,234,567");
        assert_eq!(with_commas(12), "12");
    }
}
