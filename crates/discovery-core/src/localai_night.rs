//! What an overnight job needs beside its place on the list
//! (localai_extras): the best model for it, a note of how far it is, and a
//! computer that stays awake until it starts.
//!
//! - The model goes by how well it does, not by its size: a file three times
//!   as big can hold the weaker one. Speed doesn't count at night.
//! - How far an answer is stands on the drive, so a restart or a power cut
//!   costs half a minute of it, not the night. The work goes on at the next
//!   sign-in (discovery-ai-resume.service).
//! - A model that runs out of memory hands over to the next best, with what
//!   it had written. One that took the whole computer down with it before it
//!   wrote a word isn't started for that job again.

use crate::localai::{self, Event, Model, Msg, Prefs};
use crate::localai_extras as extras;
use crate::util;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long one night's work may take in all. The service is stopped after
/// five hours (discovery-ai-jobs.service).
pub const NIGHT_MINUTES: u64 = 285;

/// How well a model does, for those somebody has measured: the Intelligence
/// Index of Artificial Analysis (v5.1, December 2026; those that only an
/// older version has are fitted in between). 0: not known.
pub fn standing(m: &Model) -> u32 {
    let id = format!("{} {}", m.id, m.name).to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| id.contains(w));
    // NemoChonk is Mistral 5 Nano under its other name. Squeezed below 45 GB
    // it loops and can't call tools any more.
    let rank = if has(&["mistral-5-nano", "nemochonk", "mistral 5 nano"]) {
        if m.bytes >= 45_000_000_000 { 33 } else { 15 }
    } else if has(&["glimmer-1.5", "glimmer:1.5", "glimmer 1.5"]) {
        31
    } else if has(&["qwen3.8-flash-next"]) {
        26
    } else if has(&["qwen4"]) {
        24
    } else if has(&["qwen3.8"]) {
        20
    } else if has(&["qwen3.5:122b", "qwen3.5-122b"]) {
        18
    } else if has(&["gpt-oss:120b", "gpt-oss-120b"]) {
        14
    } else {
        0
    };
    // Changed by somebody else: after the originals.
    if has(&["unbound", "heretic", "uncensored", "abliterated"]) { rank / 2 } else { rank }
}

/// The models a job is tried with, best first: the person's pick, then by
/// how well they do. Never an online one, and none that can't fit.
pub fn order(models: &[Model], prefs: &Prefs, pictures: bool, room: u64) -> Vec<Model> {
    let mut v: Vec<&Model> = models.iter().filter(|m| !m.online && (room == 0 || m.bytes <= room)).collect();
    if v.is_empty() {
        v = models.iter().filter(|m| !m.online).collect();
    }
    // Kept for looking at the screen, not for thinking.
    if v.iter().any(|m| !m.id.starts_with("qwen3-vl")) {
        v.retain(|m| !m.id.starts_with("qwen3-vl") || pictures && m.vision);
    }
    let picked = |m: &Model| !prefs.night_model.is_empty() && m.id == prefs.night_model;
    v.sort_by_key(|m| std::cmp::Reverse((pictures && m.vision, picked(m), m.tools, standing(m), m.bytes)));
    v.into_iter().cloned().collect()
}

// ---------------------------------------------------------------- how far it is

/// How far a job is, kept until it is done.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// The model at work on it.
    #[serde(default)]
    pub model: String,
    /// Those that couldn't.
    #[serde(default)]
    pub fell: Vec<String>,
    /// At work, unless the runner was ended in the middle.
    #[serde(default)]
    pub running: bool,
    /// How much came of it, thoughts too, now and when this model began.
    #[serde(default)]
    pub grown: usize,
    #[serde(default)]
    pub grown_before: usize,
    /// The answer so far.
    #[serde(default)]
    pub answer: Option<Msg>,
}

/// How often an unfinished answer is written down.
const KEEP_EVERY: Duration = Duration::from_secs(30);

fn place(home: &Path, job: &str) -> PathBuf {
    let name: String = job.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    localai::data_dir(home).join("night").join(format!("{name}.json"))
}

impl Progress {
    pub fn load(home: &Path, job: &str) -> Progress {
        fs::read(place(home, job)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    /// A full drive only costs the way back after a power cut.
    pub fn save(&self, home: &Path, job: &str) {
        let f = place(home, job);
        let _ = fs::create_dir_all(f.parent().expect("a folder"));
        let _ = util::write_atomic(&f, serde_json::to_string(self).unwrap_or_default().as_bytes(), 0o600);
    }

    pub fn forget(home: &Path, job: &str) {
        let _ = fs::remove_file(place(home, job));
    }

    /// The model that takes it on now. One that was ended before anything
    /// came may have taken the computer with it: not that one again.
    pub fn begin(&mut self, order: &[Model]) -> Option<Model> {
        if std::mem::take(&mut self.running) && self.grown <= self.grown_before && !self.model.is_empty() {
            self.fell.push(self.model.clone());
        }
        let m = order.iter().find(|m| !self.fell.contains(&m.id))?.clone();
        self.model = m.id.clone();
        self.running = true;
        self.grown_before = self.grown;
        Some(m)
    }

    /// Is there another one to try?
    pub fn another(&self, order: &[Model]) -> bool {
        order.iter().any(|m| !self.fell.contains(&m.id))
    }
}

/// Writes an answer down while it grows.
pub struct Keeper {
    last: Instant,
}

impl Keeper {
    pub fn new() -> Keeper {
        Keeper { last: Instant::now() }
    }

    pub fn note(&mut self, home: &Path, job: &str, p: &mut Progress, e: &Event, answer: &Msg) {
        p.grown += match e {
            Event::Text(t) | Event::Thinking(t) => t.len(),
            Event::Tool(_) | Event::File(_) => 1,
            _ => return,
        };
        // The first words at once: they say that this model can. A file made
        // or a step taken too, so that it isn't done twice after a cut.
        let took = match e {
            Event::Tool(t) => !t.failed && !localai::only_looks(&t.name),
            Event::File(_) => true,
            _ => false,
        };
        if took || self.last.elapsed() >= KEEP_EVERY || p.grown_before == 0 && p.answer.is_none() {
            self.last = Instant::now();
            p.answer = Some(answer.clone());
            p.save(home, job);
        }
    }
}

impl Default for Keeper {
    fn default() -> Self {
        Self::new()
    }
}

/// Stands on the drive while the night's jobs are being done. Still there at
/// the next sign-in, the computer went off in the middle, and they go on.
pub struct AtWork(PathBuf);

impl AtWork {
    pub fn new(home: &Path) -> AtWork {
        let f = localai::data_dir(home).join("night-at-work");
        let _ = util::write_atomic(&f, b"", 0o600);
        AtWork(f)
    }
}

impl Drop for AtWork {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The minutes one job gets: an even share of what is left of the night.
pub fn share(left: u64, waiting: u64) -> u64 {
    (left / waiting.max(1)).max(left.min(extras::JOB_MINUTES))
}

// ---------------------------------------------------------------- staying awake

/// In minutes after midnight: from when the computer is kept awake for the
/// night's jobs, and until when (they start between 2:30 and 3).
const EVENING: u32 = 21 * 60;
const STARTED: u32 = 3 * 60 + 10;

pub fn in_the_evening(minutes: u32) -> bool {
    !(STARTED..EVENING).contains(&minutes)
}

fn minutes_now() -> u32 {
    let t = util::fmt_time(util::now_unix(), "%H:%M", true);
    t.split_once(':').and_then(|(h, m)| Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)).unwrap_or(0)
}

/// Keep the computer awake until tonight's jobs start. COSMIC puts one that
/// nobody touches to sleep after half an hour, and the jobs then ran in the
/// morning instead.
pub fn stay_up(home: &Path) {
    let waits = || extras::jobs(home).iter().any(|j| !j.done && j.started == 0 && j.schedule.is_empty());
    let mut awake = None;
    while in_the_evening(minutes_now()) && waits() && !crate::policy::on_battery() {
        awake.get_or_insert_with(|| util::KeepAwake::new("Local AI", "A job is set for tonight"));
        std::thread::sleep(Duration::from_secs(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(id: &str, gb: u64, vision: bool) -> Model {
        Model { id: id.into(), name: id.into(), tools: true, vision, bytes: gb * 1_000_000_000, ..Default::default() }
    }

    fn ids(v: &[Model]) -> Vec<&str> {
        v.iter().map(|m| m.id.as_str()).collect()
    }

    #[test]
    fn the_best_one_works_at_night_not_the_biggest() {
        let mut here = vec![model("llama3.3:70b", 43, false), model("qwen4:35b-a3b", 37, true), model("mistral-5-nano:95b-a7b", 53, false), model("muse-glimmer-unbound:30b-q8", 32, true), model("muse-glimmer:1.5-30b", 17, true), model("qwen3-vl:8b", 6, true), model("giant", 120, false)];
        here.push(Model { online: true, ..model("claude", 0, true) });
        let mut p = Prefs::default();
        let room = 83_000_000_000;
        assert_eq!(ids(&order(&here, &p, false, room)), ["mistral-5-nano:95b-a7b", "muse-glimmer:1.5-30b", "qwen4:35b-a3b", "llama3.3:70b", "muse-glimmer-unbound:30b-q8"]);
        // A picture needs one that can see it.
        assert_eq!(order(&here, &p, true, room)[0].id, "muse-glimmer:1.5-30b");
        // The person's pick goes first, as long as it can run.
        p.night_model = "qwen4:35b-a3b".into();
        assert_eq!(order(&here, &p, false, room)[0].id, "qwen4:35b-a3b");
        p.night_model = "giant".into();
        assert_eq!(order(&here, &p, false, room)[0].id, "mistral-5-nano:95b-a7b");
        // From Hugging Face under its other name; crushed, it isn't worth it.
        assert_eq!(standing(&model("hf.co/unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF:UD-Q4_K_XL", 53, false)), 33);
        assert!(standing(&model("hf.co/unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF:UD-IQ2_XXS", 27, false)) < 24);
        assert!(order(&[Model { online: true, ..model("claude", 0, true) }], &p, false, room).is_empty());
    }

    #[test]
    fn one_that_took_the_computer_down_is_not_started_again() {
        let here = [model("a", 50, false), model("b", 20, false)];
        let mut p = Progress::default();
        assert_eq!(p.begin(&here).unwrap().id, "a");
        // The power went while it was writing: the same one goes on.
        p.grown = 400;
        assert_eq!(p.begin(&here).unwrap().id, "a");
        // Gone again before a word came.
        assert_eq!(p.begin(&here).unwrap().id, "b");
        assert!(!p.another(&here[..1]) && p.another(&here));
        assert!(p.begin(&here).is_none(), "nobody is left");
    }

    #[test]
    fn a_night_is_shared_out() {
        assert_eq!(share(NIGHT_MINUTES, 1), NIGHT_MINUTES);
        assert_eq!(share(NIGHT_MINUTES, 3), 95);
        assert_eq!(share(NIGHT_MINUTES, 20), extras::JOB_MINUTES);
        assert_eq!(share(10, 4), 10);
        assert!(in_the_evening(22 * 60) && in_the_evening(60) && !in_the_evening(8 * 60) && !in_the_evening(20 * 60));
    }

    #[test]
    fn how_far_it_is_outlives_the_runner() {
        let h = std::env::temp_dir().join(format!("discovery-night-{}", std::process::id()));
        let mut p = Progress::default();
        p.begin(&[model("a", 1, false)]);
        p.save(&h, "j1");
        let mut k = Keeper::new();
        let mut a = Msg { text: "First words".into(), ..Default::default() };
        k.note(&h, "j1", &mut p, &Event::Text("First words".into()), &a);
        assert_eq!(Progress::load(&h, "j1").answer.unwrap().text, "First words");
        // Not written down for every word.
        a.text.push_str(" and more");
        k.note(&h, "j1", &mut p, &Event::Text(" and more".into()), &a);
        assert_eq!(Progress::load(&h, "j1").answer.unwrap().text, "First words");
        let t = localai::ToolNote { name: "save_file".into(), words: "Saved a.txt".into(), ..Default::default() };
        a.tools.push(t.clone());
        k.note(&h, "j1", &mut p, &Event::Tool(t), &a);
        assert_eq!(Progress::load(&h, "j1").answer.unwrap(), a);
        Progress::forget(&h, "j1");
        assert_eq!(Progress::load(&h, "j1"), Progress::default());
        let w = AtWork::new(&h);
        assert!(localai::data_dir(&h).join("night-at-work").exists());
        drop(w);
        assert!(!localai::data_dir(&h).join("night-at-work").exists());
        let _ = fs::remove_dir_all(&h);
    }
}
