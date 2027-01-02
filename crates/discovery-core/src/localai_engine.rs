//! The voice engine, kept ready while someone talks with Local AI (5.180).
//!
//! sherpa-onnx's own programs load their model, do one thing and end. Loading
//! took four seconds for every sentence said and two for every one heard
//! (four processor cores), so an answer came in pieces with silence between
//! them. Here one helper for hearing and one for speaking load it once.
//!
//! - The helpers are programs of their own (`local-ai --voice-engine hear`
//!   and `say`): a fault in the engine never ends Local AI.
//! - They end by themselves a minute and a half after the last words, or with
//!   Local AI, and give their memory back.
//! - When one can't start or fails, the add-on's own programs do the work as
//!   before, one run for each thing.
//!
//! The library comes with the voice add-on, at the one version this was
//! written for; the layouts below are those of its own c-api.h.

use crate::localai_addons as addons;
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// The argument that makes Local AI a helper.
pub const FLAG: &str = "--voice-engine";
/// Nothing asked for this long: it ends.
const IDLE_MS: i32 = 90_000;
/// With less memory free than this, nothing is kept loaded.
const NEEDS: u64 = 3 << 30;

// ---------------------------------------------------------------- asking a helper

struct Helper {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
}

impl Helper {
    fn start(home: &Path, what: &str) -> Option<Helper> {
        let me = std::env::current_exe().ok().filter(|p| p.file_name().is_some_and(|n| n == "local-ai"))?;
        let mut child = Command::new(me).args([FLAG, what]).env("HOME", home).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        let (to, from) = (child.stdin.take()?, BufReader::new(child.stdout.take()?));
        Some(Helper { child, to, from })
    }

    fn ask(&mut self, q: &Value) -> Option<Value> {
        writeln!(self.to, "{q}").ok()?;
        self.to.flush().ok()?;
        let mut line = String::new();
        self.from.read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

static EAR: Mutex<Option<Helper>> = Mutex::new(None);
static MOUTH: Mutex<Option<Helper>> = Mutex::new(None);
/// A new helper failed: not tried again until Local AI is started anew.
static BROKEN: AtomicBool = AtomicBool::new(false);

fn room() -> bool {
    let free = crate::util::read_opt(Path::new("/proc/meminfo")).and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemAvailable:")?.split_whitespace().next()?.parse::<u64>().ok()));
    free.is_none_or(|kb| kb * 1024 > NEEDS)
}

fn place(what: &str) -> &'static Mutex<Option<Helper>> {
    if what == "hear" { &EAR } else { &MOUTH }
}

fn ask(home: &Path, what: &str, q: &Value) -> Option<Value> {
    if BROKEN.load(Ordering::Relaxed) {
        return None;
    }
    let mut slot = place(what).lock().unwrap_or_else(|e| e.into_inner());
    // One that was there may just have ended for want of work.
    if let Some(a) = slot.as_mut().and_then(|h| h.ask(q)) {
        return Some(a);
    }
    *slot = None;
    if !room() {
        return None;
    }
    let mut new = Helper::start(home, what)?;
    match new.ask(q) {
        Some(a) => {
            *slot = Some(new);
            Some(a)
        }
        None => {
            BROKEN.store(true, Ordering::Relaxed);
            None
        }
    }
}

/// Someone starts to talk: the models are loaded by the time they are done.
pub fn wake(home: &Path, speaking_too: bool) {
    let home = home.to_path_buf();
    std::thread::spawn(move || {
        for what in ["hear", "say"].into_iter().take(1 + speaking_too as usize) {
            if let Ok(mut slot) = place(what).try_lock() {
                let there = slot.as_mut().is_some_and(|h| matches!(h.child.try_wait(), Ok(None)));
                if !there && !BROKEN.load(Ordering::Relaxed) && room() {
                    *slot = Helper::start(&home, what);
                }
            }
        }
    });
}

/// The words in these sounds as sherpa-onnx prints them, a line of JSON for
/// each. None: ask its own program.
pub fn hear(home: &Path, files: &[PathBuf]) -> Option<String> {
    let a = ask(home, "hear", &json!({ "files": files }))?;
    let all: Vec<String> = a["heard"].as_array()?.iter().map(Value::to_string).collect();
    (all.len() == files.len()).then(|| all.iter().map(|l| format!("{l}\n")).collect())
}

/// One sentence made into the sound file `to`. False: ask its own program.
pub fn say(home: &Path, text: &str, voice: usize, speed: f32, to: &Path) -> bool {
    ask(home, "say", &json!({ "text": text, "voice": voice, "speed": speed, "to": to })).is_some_and(|a| a["said"] == true) && to.exists()
}

// ---------------------------------------------------------------- the helper

type Str = *const c_char;

#[repr(C)]
struct Kokoro {
    model: Str,
    voices: Str,
    tokens: Str,
    data_dir: Str,
    length_scale: f32,
    dict_dir: Str,
    lexicon: Str,
    lang: Str,
}

/// SherpaOnnxOfflineTtsConfig, with what isn't used here as room only.
#[repr(C)]
struct Speaking {
    vits: ([Str; 4], [f32; 3], Str),
    num_threads: i32,
    debug: i32,
    provider: Str,
    matcha: ([Str; 5], [f32; 2], Str),
    kokoro: Kokoro,
    kitten: ([Str; 4], f32),
    zipvoice: ([Str; 6], [f32; 4]),
    pocket: ([Str; 7], i32),
    supertonic: [Str; 7],
    rule_fsts: Str,
    max_num_sentences: i32,
    rule_fars: Str,
    silence_scale: f32,
}

/// SherpaOnnxOfflineRecognizerConfig. What follows the model type isn't used
/// here, so it is room only, more than it takes.
#[repr(C)]
struct Hearing {
    sample_rate: i32,
    feature_dim: i32,
    encoder: Str,
    decoder: Str,
    joiner: Str,
    paraformer: Str,
    nemo_ctc: Str,
    whisper: [Str; 4],
    whisper_numbers: [i32; 3],
    tdnn: Str,
    tokens: Str,
    num_threads: i32,
    debug: i32,
    provider: Str,
    model_type: Str,
    rest: [usize; 256],
}

#[repr(C)]
struct Sound {
    samples: *const f32,
    n: i32,
    rate: i32,
}

struct Library(*mut c_void);

impl Library {
    fn open(home: &Path) -> Option<Library> {
        let p = addons::voice_files(home).tts.parent()?.parent()?.join("lib/libsherpa-onnx-c-api.so");
        let p = CString::new(p.to_str()?).ok()?;
        // SAFETY: the file was checked against its checksum when it was fetched.
        let l = unsafe { libc::dlopen(p.as_ptr(), libc::RTLD_NOW) };
        (!l.is_null()).then_some(Library(l))
    }

    /// SAFETY: `F` is the type the library's own header gives this function.
    unsafe fn find<F: Copy>(&self, name: &CStr) -> Option<F> {
        let p = libc::dlsym(self.0, name.as_ptr());
        (!p.is_null() && size_of::<F>() == size_of::<*mut c_void>()).then(|| std::mem::transmute_copy(&p))
    }
}

/// Text that lives as long as the helper.
fn text(t: impl AsRef<std::ffi::OsStr>) -> Str {
    use std::os::unix::ffi::OsStrExt;
    CString::new(t.as_ref().as_bytes()).unwrap_or_default().into_raw()
}

/// Lines from Local AI, until none came for a while or it is gone.
fn serve(mut answer: impl FnMut(&Value) -> Option<Value>) {
    let mut lines = BufReader::new(std::io::stdin().lock());
    let mut out = std::io::stdout().lock();
    loop {
        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        // SAFETY: one descriptor, our own stdin.
        if lines.buffer().is_empty() && unsafe { libc::poll(&mut p, 1, IDLE_MS) } <= 0 {
            return;
        }
        let mut line = String::new();
        if lines.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let a = serde_json::from_str::<Value>(&line).ok().and_then(|q| answer(&q)).unwrap_or_else(|| json!({}));
        if writeln!(out, "{a}").and_then(|_| out.flush()).is_err() {
            return;
        }
    }
}

/// `local-ai --voice-engine hear|say`.
pub fn run(what: &str) {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let threads = crate::localai_voice::threads().parse().unwrap_or(4);
    let Some(lib) = Library::open(&home) else { return };
    // SAFETY: the layouts and types are those of the library's own c-api.h;
    // all zero is how that asks for what goes without saying.
    let _ = unsafe { if what == "hear" { hears(&lib, &home, threads) } else { speaks(&lib, &home, threads) } };
}

unsafe fn speaks(lib: &Library, home: &Path, threads: i32) -> Option<()> {
    let make: unsafe extern "C" fn(*const Speaking) -> *const c_void = lib.find(c"SherpaOnnxCreateOfflineTts")?;
    let say: unsafe extern "C" fn(*const c_void, Str, i32, f32) -> *const Sound = lib.find(c"SherpaOnnxOfflineTtsGenerate")?;
    let done: unsafe extern "C" fn(*const Sound) = lib.find(c"SherpaOnnxDestroyOfflineTtsGeneratedAudio")?;
    let k = addons::voice_files(home).kokoro;
    let mut c: Speaking = std::mem::zeroed();
    c.kokoro.model = text(k.join("model.int8.onnx"));
    c.kokoro.voices = text(k.join("voices.bin"));
    c.kokoro.tokens = text(k.join("tokens.txt"));
    c.kokoro.data_dir = text(k.join("espeak-ng-data"));
    c.kokoro.length_scale = 1.0;
    c.num_threads = threads;
    c.provider = text("cpu");
    c.max_num_sentences = 1;
    let tts = make(&c);
    if tts.is_null() {
        return None;
    }
    serve(|q| {
        let t = CString::new(q["text"].as_str()?.replace('\0', "")).ok()?;
        let s = say(tts, t.as_ptr(), q["voice"].as_i64()? as i32, q["speed"].as_f64()? as f32);
        if s.is_null() {
            return None;
        }
        let (n, rate) = ((*s).n.max(0) as usize, (*s).rate.max(1) as u32);
        let mut b = crate::localai_sound::wav_head(n as u64, rate).to_vec();
        if n > 0 && !(*s).samples.is_null() {
            b.extend(std::slice::from_raw_parts((*s).samples, n).iter().flat_map(|x| ((x.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
        }
        done(s);
        std::fs::write(q["to"].as_str()?, b).ok()?;
        (n > 0).then(|| json!({ "said": true }))
    });
    Some(())
}

/// One of our own sound files: 16 bit, one channel. (sound, samples a second)
fn samples(p: &Path) -> Option<(Vec<f32>, i32)> {
    let b = std::fs::read(p).ok().filter(|b| b.len() > 44 && b[..4] == *b"RIFF" && b[20..24] == [1, 0, 1, 0] && b[34..36] == [16, 0] && b[36..40] == *b"data")?;
    let rate = i32::from_le_bytes(b[24..28].try_into().ok()?);
    Some((b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect(), rate))
}

unsafe fn hears(lib: &Library, home: &Path, threads: i32) -> Option<()> {
    let make: unsafe extern "C" fn(*const Hearing) -> *const c_void = lib.find(c"SherpaOnnxCreateOfflineRecognizer")?;
    let stream: unsafe extern "C" fn(*const c_void) -> *const c_void = lib.find(c"SherpaOnnxCreateOfflineStream")?;
    let take: unsafe extern "C" fn(*const c_void, i32, *const f32, i32) = lib.find(c"SherpaOnnxAcceptWaveformOffline")?;
    let work: unsafe extern "C" fn(*const c_void, *const c_void) = lib.find(c"SherpaOnnxDecodeOfflineStream")?;
    let result: unsafe extern "C" fn(*const c_void) -> Str = lib.find(c"SherpaOnnxGetOfflineStreamResultAsJson")?;
    let result_done: unsafe extern "C" fn(Str) = lib.find(c"SherpaOnnxDestroyOfflineStreamResultJson")?;
    let stream_done: unsafe extern "C" fn(*const c_void) = lib.find(c"SherpaOnnxDestroyOfflineStream")?;
    let p = addons::voice_files(home).parakeet;
    let mut c: Hearing = std::mem::zeroed();
    c.sample_rate = 16_000;
    c.feature_dim = 80;
    c.encoder = text(p.join("encoder.int8.onnx"));
    c.decoder = text(p.join("decoder.int8.onnx"));
    c.joiner = text(p.join("joiner.int8.onnx"));
    c.tokens = text(p.join("tokens.txt"));
    c.num_threads = threads;
    c.provider = text("cpu");
    c.model_type = text("nemo_transducer");
    let ear = make(&c);
    if ear.is_null() {
        return None;
    }
    serve(|q| {
        let mut all = Vec::new();
        for f in q["files"].as_array()? {
            let (x, rate) = samples(Path::new(f.as_str()?))?;
            let s = stream(ear);
            if s.is_null() {
                return None;
            }
            take(s, rate, x.as_ptr(), x.len() as i32);
            work(ear, s);
            let r = result(s);
            let said = if r.is_null() { None } else { serde_json::from_str::<Value>(&CStr::from_ptr(r).to_string_lossy()).ok() };
            if !r.is_null() {
                result_done(r);
            }
            stream_done(s);
            all.push(said?);
        }
        Some(json!({ "heard": all }))
    });
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (where Kokoro's part begins, the whole size), and (tokens, model type, whole).
    const SPEAKING: (usize, usize) = (128, 448);
    const HEARING: (usize, usize, usize) = (104, 128, 608);

    /// The sizes the C compiler gives these in the library's c-api.h (64 bit).
    #[test]
    fn the_layouts_are_the_library_s_own() {
        assert_eq!(size_of::<Kokoro>(), 64);
        assert_eq!(std::mem::offset_of!(Speaking, kokoro), SPEAKING.0);
        assert_eq!(size_of::<Speaking>(), SPEAKING.1);
        assert_eq!((std::mem::offset_of!(Hearing, tokens), std::mem::offset_of!(Hearing, model_type)), (HEARING.0, HEARING.1));
        assert!(size_of::<Hearing>() > HEARING.2);
    }

    #[test]
    fn only_our_own_kind_of_sound_is_read() {
        let d = std::env::temp_dir().join(format!("engine-wav-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("a.wav");
        crate::localai_voice::write_wav(&p, &[0, 16_384, -32_768]).unwrap();
        assert_eq!(samples(&p), Some((vec![0.0, 0.5, -1.0], 16_000)));
        std::fs::write(&p, [7u8; 100]).unwrap();
        assert_eq!(samples(&p), None);
        // No helper from a test, or from another program: its own programs do it.
        assert!(hear(&d, &[p]).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
