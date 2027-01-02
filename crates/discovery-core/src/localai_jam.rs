//! Ollama can jam: a request that is broken off just as its last word is on
//! its way (the reading ahead while somebody types, ended by Send) blocks the
//! model's only place for good, and every later question waits without a word
//! until the computer restarts (found Dec 2026 with Ollama 0.40; its handler
//! waits to hand that word to a reader who has gone).
//!
//! Seen from outside: a question gets no answer at all, the model is in
//! memory, and what runs the model does nothing. Long reading, loading and
//! waiting for another chat's turn all keep it busy. Taking the model out of
//! memory frees the place, needs no password, and the question is asked again.
//! The same is looked for in the middle of an answer (a graphics card that
//! didn't come back from sleep), which then goes on from where it was.

use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, Instant};

/// How it is looked at: the time between two looks, and how many quiet ones
/// in a row make a jam.
#[derive(Clone, Copy)]
pub struct Look {
    pub every: Duration,
    pub quiet: u32,
    pub worked: fn() -> Option<u64>,
}

pub const USUAL: Look = Look { every: Duration::from_secs(4), quiet: 5, worked: worked_so_far };

/// The time what runs the models has worked, in ticks of a hundredth of a
/// second, and how often it had to fetch something from the drive. None: there is none, or it can't be seen.
pub fn worked_so_far() -> Option<u64> {
    worked_in(Path::new("/proc"))
}

fn worked_in(proc: &Path) -> Option<u64> {
    let mut all = None;
    for e in fs::read_dir(proc).ok()?.flatten() {
        if !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let words = fs::read(e.path().join("cmdline")).unwrap_or_default();
        let mut words = words.split(|b| *b == 0);
        let program = words.next().unwrap_or_default();
        let program = program.rsplit(|b| *b == b'/').next().unwrap_or_default();
        if !(program == b"llama-server" || program == b"ollama" && words.next() == Some(b"runner")) {
            continue;
        }
        let stat = fs::read_to_string(e.path().join("stat")).unwrap_or_default();
        // Its name stands in brackets and may hold spaces.
        let Some((_, rest)) = stat.rsplit_once(") ") else { continue };
        let n = |i: usize| rest.split(' ').nth(i).and_then(|t| t.parse::<u64>().ok()).unwrap_or(0);
        // A model partly read from the drive waits for that without working:
        // each such wait (a page it had to fetch) counts as a tick.
        *all.get_or_insert(0) += n(11) + n(12) + n(9);
    }
    all
}

/// Watches one question that nothing comes for.
pub struct Watch {
    look: Look,
    at: Instant,
    last: Option<u64>,
    quiet: u32,
}

impl Watch {
    pub fn new(look: Look) -> Watch {
        Watch { look, at: Instant::now(), last: None, quiet: 0 }
    }

    /// Something came: looked at from the start again.
    pub fn again(&mut self) {
        *self = Watch::new(self.look);
    }

    /// Has it stood still long enough to be a jam? Asked often, looks now and then.
    pub fn still(&mut self) -> bool {
        if self.at.elapsed() < self.look.every {
            return false;
        }
        self.at = Instant::now();
        let now = (self.look.worked)();
        // One tick is the program looking after itself.
        let quiet = matches!((self.last, now), (Some(a), Some(b)) if b >= a && b - a <= 1);
        self.last = now;
        self.quiet = if quiet { self.quiet + 1 } else { 0 };
        self.quiet >= self.look.quiet
    }
}

/// The part of the address before "/api/chat", for a chat with Ollama on
/// this computer.
pub fn base(url: &str) -> Option<&str> {
    url.strip_suffix("/api/chat").filter(|b| b.starts_with("http://127.0.0.1:"))
}

/// Is the model in memory? Only a plain yes counts.
pub fn in_memory(base: &str, model: &str) -> bool {
    let o = crate::localai::ollama_curl().args(["-sS", "--max-time", "4", &format!("{base}/api/ps")]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let v: Value = o.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or(Value::Null);
    v["models"].as_array().is_some_and(|a| a.iter().any(|m| m["name"] == model || m["model"] == model))
}

/// The names of the models in memory.
pub fn all_in_memory(base: &str) -> Vec<String> {
    let o = crate::localai::ollama_curl().args(["-sS", "--max-time", "4", &format!("{base}/api/ps")]).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let v: Value = o.ok().and_then(|o| serde_json::from_slice(&o.stdout).ok()).unwrap_or(Value::Null);
    v["models"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str().map(String::from)).collect()
}

/// Ask for the model to be taken out of memory.
pub fn take_out(base: &str, model: &str) -> bool {
    let body = json!({ "model": model, "keep_alive": 0 }).to_string();
    let o = crate::localai::ollama_curl().args(["-sSf", "--max-time", "20", "-H", "content-type: application/json", "-d", &body, &format!("{base}/api/generate")]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    o.is_ok_and(|s| s.success())
}

/// Take the model out of memory, which ends what jams it.
pub fn free(base: &str, model: &str) -> bool {
    crate::util::log(&format!("Local AI: Ollama stood still with {model}; taking it out of memory and asking again"));
    let went = take_out(base, model);
    // It is gone a moment later.
    for _ in 0..20 {
        if !in_memory(base, model) {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    went
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_runs_the_models_counts() {
        let d = std::env::temp_dir().join(format!("discovery-jam-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let put = |pid: &str, cmd: &str, stat: &str| {
            fs::create_dir_all(d.join(pid)).unwrap();
            fs::write(d.join(pid).join("cmdline"), cmd.replace(' ', "\0")).unwrap();
            fs::write(d.join(pid).join("stat"), stat).unwrap();
        };
        put("10", "/usr/bin/ollama serve", "10 (ollama) S 1 1 1 0 -1 0 0 0 0 0 900 100 0 0 20 0");
        put("11", "/usr/bin/discovery ai", "11 (discovery) S 1 1 1 0 -1 0 0 0 0 0 900 100 0 0 20 0");
        assert_eq!(worked_in(&d), None);
        put("12", "/usr/lib/ollama/llama-server --model x", "12 (llama) server) S 1 1 1 0 -1 0 0 0 0 0 70 5 0 0 20 0");
        put("13", "/usr/bin/ollama runner --port 1", "13 (ollama) S 1 1 1 0 -1 0 0 0 0 0 20 1 0 0 20 0");
        assert_eq!(worked_in(&d), Some(96));
        put("13", "/usr/bin/ollama runner --port 1", "13 (ollama) S 1 1 1 0 -1 0 0 0 7 0 20 1 0 0 20 0");
        assert_eq!(worked_in(&d), Some(103), "it waits for the drive, which is no jam");
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn it_has_to_stand_still_for_a_while() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static N: AtomicU64 = AtomicU64::new(0);
        fn busy() -> Option<u64> { Some(N.fetch_add(5, Ordering::Relaxed)) }
        let look = |worked| Look { every: Duration::ZERO, quiet: 3, worked };
        let mut w = Watch::new(look(busy));
        assert!((0..50).all(|_| !w.still()), "it works");
        let mut w = Watch::new(look(|| None));
        assert!((0..50).all(|_| !w.still()), "nobody knows");
        let mut w = Watch::new(look(|| Some(7)));
        assert_eq!((0..4).map(|_| w.still()).collect::<Vec<_>>(), [false, false, false, true]);
    }

    #[test]
    fn only_ollama_here_is_freed() {
        assert_eq!(base("http://127.0.0.1:11434/api/chat"), Some("http://127.0.0.1:11434"));
        assert_eq!(base("https://api.example.com/api/chat"), None);
        assert_eq!(base("http://127.0.0.1:11434/api/pull"), None);
    }
}
