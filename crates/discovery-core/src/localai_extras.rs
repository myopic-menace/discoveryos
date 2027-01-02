//! Local AI's smaller helpers (build 5.86):
//! - weather from Open-Meteo (no account, no key) for the weather tool and
//!   the morning brief, for the town set in Settings;
//! - the morning brief: the day, the weather and what finished overnight,
//!   on the first opening of the day when it is switched on;
//! - taste: thumbs up and down on answers, turned into a line in the
//!   instructions (shorter or fuller, lists or prose) once there are a few;
//! - overnight jobs: work asked for "by morning", done by a timer at night
//!   (`discovery ai jobs`), with a notice when each is finished;
//! - timers and a stopwatch, which ring even when the window is closed;
//! - notices on the desktop.

use crate::localai::{self, Chat, Model, Msg};
use crate::localai_night as night;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

// ---------------------------------------------------------------- notices

/// A notice on the desktop, from Local AI.
pub fn notify(title: &str, body: &str) {
    let Ok(mut c) = notice(title, body).spawn() else { return };
    // A job started by systemd ends right after its last notice, and that
    // would end notify-send too before it has told anyone.
    for _ in 0..300 {
        if !matches!(c.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// The same without waiting for it, for a window that has to go on.
pub fn notify_soon(title: &str, body: &str) {
    crate::util::let_go(&mut notice(title, body));
}

fn notice(title: &str, body: &str) -> Command {
    let mut c = Command::new("notify-send");
    // An answer may well begin with a dash, which isn't an option.
    c.args(["-a", "Local AI", "-i", "org.discoveryos.LocalAI", "--", title, body]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

// ---------------------------------------------------------------- weather

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    /// Degrees Fahrenheit and miles an hour (the United States and a few others).
    #[serde(default)]
    pub fahrenheit: bool,
}

fn get_json(url: &str) -> Option<Value> {
    if let Ok(base) = std::env::var("DISCOVERY_TEST_WEATHER") {
        // Tests: a folder with geocode.json and forecast.json.
        let f = if url.contains("geocoding") { "geocode.json" } else { "forecast.json" };
        return fs::read(Path::new(&base).join(f)).ok().and_then(|b| serde_json::from_slice(&b).ok());
    }
    let o = Command::new("curl").args(["-fsS", "--max-time", "12", url]).stdin(Stdio::null()).output().ok()?;
    o.status.success().then(|| serde_json::from_slice(&o.stdout).ok()).flatten()
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Find a town by name.
pub fn find_place(name: &str) -> Option<Place> {
    let v = get_json(&format!("https://geocoding-api.open-meteo.com/v1/search?name={}&count=1&language=en&format=json", enc(name.trim())))?;
    let r = v["results"].get(0)?;
    let cc = r["country_code"].as_str().unwrap_or("");
    let mut label = r["name"].as_str().unwrap_or(name).to_string();
    if let Some(a) = r["admin1"].as_str().filter(|a| *a != label) {
        label = format!("{label}, {a}");
    }
    Some(Place { name: label, lat: r["latitude"].as_f64()?, lon: r["longitude"].as_f64()?, fahrenheit: matches!(cc, "US" | "LR" | "MM" | "BS" | "BZ" | "KY" | "PW") })
}

/// WMO weather codes in plain words.
pub fn sky(code: i64) -> &'static str {
    match code {
        0 => "clear",
        1 => "mostly clear",
        2 => "partly cloudy",
        3 => "cloudy",
        45 | 48 => "foggy",
        51 | 53 | 55 | 56 | 57 => "drizzle",
        61 | 63 | 80 | 81 => "rain",
        65 | 82 => "heavy rain",
        66 | 67 => "freezing rain",
        71 | 73 | 85 => "snow",
        75 | 86 => "heavy snow",
        77 => "snow grains",
        95 => "thunderstorms",
        96 | 99 => "thunderstorms with hail",
        _ => "mixed",
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Weather {
    pub place: String,
    pub now: String,
    /// "Today: rain, 41 to 55°F, 80% chance of rain" and the next two days.
    pub days: Vec<String>,
}

pub fn weather(p: &Place) -> Option<Weather> {
    let units = if p.fahrenheit { "&temperature_unit=fahrenheit&wind_speed_unit=mph" } else { "" };
    let v = get_json(&format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,weather_code,wind_speed_10m&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=3{units}",
        p.lat, p.lon
    ))?;
    let deg = if p.fahrenheit { "\u{00b0}F" } else { "\u{00b0}C" };
    let wind = if p.fahrenheit { "mph" } else { "km/h" };
    let c = &v["current"];
    let now = format!("{}, {:.0}{deg}, wind {:.0} {wind}", sky(c["weather_code"].as_i64().unwrap_or(-1)), c["temperature_2m"].as_f64()?, c["wind_speed_10m"].as_f64().unwrap_or(0.0));
    let d = &v["daily"];
    let mut days = Vec::new();
    for i in 0..3 {
        let (Some(lo), Some(hi)) = (d["temperature_2m_min"][i].as_f64(), d["temperature_2m_max"][i].as_f64()) else { break };
        let rain = d["precipitation_probability_max"][i].as_f64().filter(|r| *r >= 20.0).map(|r| format!(", {r:.0}% chance of rain or snow")).unwrap_or_default();
        let name = match i {
            0 => "Today".to_string(),
            1 => "Tomorrow".to_string(),
            _ => d["time"][i].as_str().and_then(util::Day::parse).map(|day| util::fmt_time(day.to_days() * 86400 + 43200, "%A", false)).unwrap_or_else(|| "After".into()),
        };
        days.push(format!("{name}: {}, {lo:.0} to {hi:.0}{deg}{rain}", sky(d["weather_code"][i].as_i64().unwrap_or(-1))));
    }
    Some(Weather { place: p.name.clone(), now, days })
}

// ---------------------------------------------------------------- morning brief

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Brief {
    pub hello: String,
    pub day: String,
    pub weather: Option<Weather>,
    /// Overnight jobs finished since the last brief: (title, chat id).
    pub done: Vec<(String, String)>,
    /// The same for jobs done at a set time (5.151).
    pub ready: Vec<(String, String)>,
    pub timers: Vec<String>,
    /// Open things on the Today list, and today's calendar (5.128).
    pub today: usize,
    pub events: Vec<String>,
}

pub fn today() -> String {
    util::fmt_time(util::now_unix(), "%Y-%m-%d", true)
}

/// Is a brief due? Only when it is on and today's hasn't been shown.
pub fn brief_due(prefs: &localai::Prefs) -> bool {
    prefs.morning_brief && prefs.brief_day != today()
}

pub fn brief(home: &Path, prefs: &localai::Prefs) -> Brief {
    let hour: u32 = util::fmt_time(util::now_unix(), "%H", true).parse().unwrap_or(9);
    let hello = match hour {
        4..=11 => "Good morning",
        12..=17 => "Good afternoon",
        _ => "Good evening",
    };
    let weather = if prefs.offline { None } else { prefs.place.as_ref().and_then(weather) };
    let (ready, done): (Vec<Job>, Vec<Job>) = jobs(home).into_iter().filter(|j| j.done && !j.told).partition(|j| !j.schedule.is_empty());
    let done = done.into_iter().map(|j| (j.task, j.chat)).collect();
    // Once each, however often it ran.
    let mut told = std::collections::HashSet::new();
    let ready = ready.into_iter().filter(|j| j.error.is_empty() && told.insert(j.schedule.clone())).map(|j| (j.title, j.chat)).collect();
    let t = crate::localai_today::load(home);
    let now = util::now_unix();
    let tonight = crate::localai_today::start_of_today() + 86400;
    let events = t.events.iter().filter(|e| e.start < tonight && (e.end > now || e.all_day)).map(|e| format!("{}{}", if e.all_day { "All day".to_string() } else { util::fmt_time(e.start, "%-I:%M %p", true) }, format!(" \u{00b7} {}", e.title))).collect();
    Brief { hello: hello.into(), day: util::fmt_time(now, "%A, %B %-d", true), weather, done, ready, timers: timers(home).iter().filter(|t| t.ends > now).map(|t| t.label.clone()).collect(), today: t.waiting(), events }
}

/// The brief was seen: not again today, and finished jobs are told.
pub fn brief_seen(home: &Path, prefs: &mut localai::Prefs) {
    prefs.brief_day = today();
    let _ = localai::save_prefs(home, prefs);
    let _ = change_jobs(home, |js| js.iter_mut().filter(|j| j.done).for_each(|j| j.told = true));
}

// ---------------------------------------------------------------- taste

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Rating {
    pub key: String,
    pub liked: bool,
    pub words: usize,
    pub lists: bool,
}

fn taste_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("taste.json")
}

pub fn ratings(home: &Path) -> Vec<Rating> {
    crate::localai_mend::list(&taste_file(home))
}

/// Thumbs up (true), down (false) or neither (None) on an answer.
pub fn rate(home: &Path, chat: &str, index: usize, text: &str, liked: Option<bool>) {
    let key = format!("{chat}/{index}");
    let mut r: Vec<Rating> = ratings(home).into_iter().filter(|x| x.key != key).collect();
    if let Some(l) = liked {
        let lists = text.lines().filter(|l| l.trim_start().starts_with("- ") || l.trim_start().starts_with("* ") || l.trim_start().chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) && l.contains(". ")).count() >= 2;
        r.push(Rating { key, liked: l, words: text.split_whitespace().count(), lists });
    }
    let start = r.len().saturating_sub(60);
    let _ = fs::create_dir_all(localai::data_dir(home));
    let _ = util::write_atomic(&taste_file(home), serde_json::to_string(&r[start..]).unwrap_or_default().as_bytes(), 0o600);
}

pub fn forget_taste(home: &Path) {
    let _ = fs::remove_file(taste_file(home));
    crate::localai_mend::drop_copy(&taste_file(home));
}

/// What the thumbs say, as an instruction, once there are enough of them.
pub fn taste_hint(r: &[Rating]) -> Option<String> {
    let up: Vec<&Rating> = r.iter().filter(|x| x.liked).collect();
    let down: Vec<&Rating> = r.iter().filter(|x| !x.liked).collect();
    if r.len() < 3 || up.is_empty() {
        return None;
    }
    let avg = |v: &[&Rating]| v.iter().map(|x| x.words).sum::<usize>() as f32 / v.len().max(1) as f32;
    let (u, d) = (avg(&up), avg(&down));
    let mut s = Vec::new();
    if !down.is_empty() && d > u * 1.4 {
        s.push(format!("prefers shorter answers (about {} words unless the question needs more)", (u / 10.0).round() as usize * 10));
    } else if !down.is_empty() && d * 1.4 < u {
        s.push(format!("prefers fuller answers (about {} words)", (u / 10.0).round() as usize * 10));
    }
    let share = |v: &[&Rating]| v.iter().filter(|x| x.lists).count() as f32 / v.len().max(1) as f32;
    if !down.is_empty() && share(&up) >= share(&down) + 0.4 {
        s.push("likes lists and steps".into());
    } else if !down.is_empty() && share(&down) >= share(&up) + 0.4 {
        s.push("likes plain paragraphs more than lists".into());
    }
    (!s.is_empty()).then(|| format!("From the person's thumbs up and down: they {}.", s.join(", and ")))
}

/// The same in a few words, for Settings.
pub fn taste_words(r: &[Rating]) -> String {
    match taste_hint(r) {
        Some(h) => h.trim_start_matches("From the person's thumbs up and down: they ").trim_end_matches('.').to_string(),
        None if r.is_empty() => "Nothing yet. Thumbs up or down under an answer quietly teach it what you like.".into(),
        None => format!("{} answer{} rated so far; not enough to go on yet.", r.len(), if r.len() == 1 { "" } else { "s" }),
    }
}

// ---------------------------------------------------------------- overnight jobs

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: String,
    pub chat: String,
    pub task: String,
    pub made: i64,
    #[serde(default)]
    pub done: bool,
    /// The brief has mentioned it.
    #[serde(default)]
    pub told: bool,
    #[serde(default)]
    pub error: String,
    /// A helper thread's job (5.127): the chat that handed it out, and its name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub parent: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// When it started (0 = waiting): a job that started and isn't done is being worked on.
    #[serde(default)]
    pub started: i64,
    /// The wrap-up of a chat's helpers, written into that chat.
    #[serde(default)]
    pub wrap: bool,
    /// A job done at a set time (5.151): which one, and the time it is for
    /// (0 when it was started by hand).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub schedule: String,
    #[serde(default)]
    pub slot: i64,
    /// Tools it does without, as in the chat it was asked for in.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools_off: Vec<String>,
    /// The question in its chat that it answers, by when that was asked: sent
    /// with "Overnight" on, attachments and all. 0: `task` is all there is.
    #[serde(default, skip_serializing_if = "none_asked")]
    pub asked: i64,
    /// Put on the list in a chat that had read text somebody else wrote: its
    /// words are not the person's.
    #[serde(default)]
    pub outside: bool,
}

fn none_asked(at: &i64) -> bool {
    *at == 0
}

struct JobsLock(#[allow(dead_code)] fs::File);

fn jobs_lock(home: &Path) -> Option<JobsLock> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    fs::create_dir_all(localai::data_dir(home)).ok()?;
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(localai::data_dir(home).join("jobs.lock")).ok()?;
    // SAFETY: flock on a descriptor this function owns.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    (r == 0).then_some(JobsLock(f))
}

/// The graphics card's turn for short work (the check-in's sorting): held
/// while it lives, and None while a long job has the card.
pub struct GpuTurn(#[allow(dead_code)] JobsLock);

pub fn gpu_turn(home: &Path) -> Option<GpuTurn> {
    jobs_lock(home).map(GpuTurn)
}

/// How long a job at a set time or a helper may hold the graphics card before the next one gets a
/// turn (it is stopped, and Continue in its chat carries on).
pub const JOB_MINUTES: u64 = 45;

/// Where a job stands, in plain words.
pub fn job_state(j: &Job) -> &'static str {
    if j.done && !j.error.is_empty() {
        "Didn't finish"
    } else if j.done {
        "Done"
    } else if j.started > 0 {
        "Working"
    } else {
        "Waiting"
    }
}

const HELPER_NOTE: &str = "(A helper thread's part of a bigger job: do it fully without asking anything, and end with a short summary of what you found or made.)";

/// Hand part of a big job to a helper thread: a chat of its own, in the
/// same project, that works on it when the queue reaches it.
/// `outside`: the chat had read text somebody else wrote, so the helper is
/// held to the same as if it had read that itself.
pub fn add_helper(home: &Path, parent: &Chat, title: &str, task: &str, outside: bool) -> util::Result<(Chat, Job)> {
    let mut c = Chat::new(&parent.project, &parent.model, 2);
    c.title = title.trim().chars().take(60).collect();
    c.parent = parent.id.clone();
    // The task shows in the helper's chat straight away; its answer follows when its turn comes.
    c.msgs.push(Msg { not_theirs: outside, ..Msg::ask(format!("{}\n\n{HELPER_NOTE}", task.trim())) });
    c.outside = outside;
    c.tools_off = parent.tools_off.clone();
    localai::save_chat(home, &c)?;
    let j = Job { id: localai::new_id("j"), chat: c.id.clone(), task: task.trim().into(), made: util::now_unix(), parent: parent.id.clone(), title: c.title.clone(), outside, ..Default::default() };
    change_jobs(home, |js| js.push(j.clone()))?;
    if !cfg!(test) {
        tonight();
    }
    Ok((c, j))
}

/// The helper jobs a chat handed out, oldest first.
pub fn helpers(home: &Path, parent: &str) -> Vec<Job> {
    jobs(home).into_iter().filter(|j| j.parent == parent && !j.wrap).collect()
}

/// Start the queue now instead of tonight (in the background, as the
/// night timer would, so it carries on with Local AI closed).
pub fn start_jobs() {
    let quiet = |c: &mut Command| c.stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    // The night's service only runs on the charger, and says nothing when it
    // doesn't. Asked for by the person, it runs on battery too (5.148).
    if crate::policy::on_battery() {
        let run = ["--user", "--collect", "--quiet", "--nice=15", "-p", "IOSchedulingClass=idle", "--", "systemd-inhibit", "--what=idle:sleep", "--who=Local AI", "--why=Doing the jobs you started", "discovery", "ai", "jobs"];
        if quiet(Command::new("systemd-run").args(run)) {
            return;
        }
    }
    quiet(Command::new("systemctl").args(["--user", "start", "--no-block", "discovery-ai-jobs.service"]));
}

/// Once every helper of a chat is done: a last job that brings their
/// results together in that chat.
fn wrap_up_if_ready(home: &Path, parent: &str) {
    let js = jobs(home);
    // Only those handed out since the last wrap-up: a chat can ask for
    // helpers again another day.
    let from = js.iter().rposition(|j| j.parent == parent && j.wrap).map_or(0, |i| i + 1);
    let mine: Vec<&Job> = js[from..].iter().filter(|j| j.parent == parent).collect();
    if mine.is_empty() || mine.iter().any(|j| !j.done) {
        return;
    }
    let mut parts = String::new();
    for j in &mine {
        let answer = localai::load_chat(home, &j.chat).and_then(|c| c.msgs.iter().rev().find(|m| !m.user).map(|m| if m.text.trim().is_empty() { m.error.clone() } else { m.text.clone() })).unwrap_or_default();
        parts.push_str(&format!("\n\n## {} ({})\n{}", j.title, job_state(j), crate::library::clip(&answer, 6000).0));
    }
    let task = format!("Your helper threads have finished. Bring their work together for the person: what was done, the main results and anything that needs them. Each helper's own chat has the full detail.{parts}");
    let wrap = Job { id: localai::new_id("j"), chat: parent.into(), task, made: util::now_unix(), parent: parent.into(), title: "Wrap-up".into(), wrap: true, outside: true, ..Default::default() };
    let _ = change_jobs(home, |js| js.push(wrap));
}

fn jobs_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("jobs.json")
}

pub fn jobs(home: &Path) -> Vec<Job> {
    crate::localai_mend::list(&jobs_file(home))
}

/// Change the list of jobs. The window and the night's runner are separate
/// programs that both do this, so each waits for the other's change instead
/// of writing over it (a job added while another finished could be lost).
pub fn change_jobs<T>(home: &Path, change: impl FnOnce(&mut Vec<Job>) -> T) -> util::Result<T> {
    let _turn = crate::localai_mend::turn(&localai::data_dir(home).join("jobs-list.lock"))?;
    let mut js: Vec<Job> = crate::localai_mend::read_list(&jobs_file(home))?;
    let before = js.clone();
    let out = change(&mut js);
    if js != before {
        save_jobs(home, &js)?;
    }
    Ok(out)
}

fn save_jobs(home: &Path, js: &[Job]) -> util::Result<()> {
    fs::create_dir_all(localai::data_dir(home))?;
    // Finished jobs are kept a week, for the brief.
    let week = util::now_unix() - 7 * 86400;
    let keep: Vec<&Job> = js.iter().filter(|j| !j.done || j.made > week).collect();
    util::write_atomic(&jobs_file(home), serde_json::to_string_pretty(&keep).unwrap_or_default().as_bytes(), 0o600)
}

/// Put a job on tonight's list, and make sure the night timer is on.
pub fn add_job(home: &Path, chat: &str, task: &str) -> util::Result<Job> {
    add_job_from(home, chat, task, &[], false)
}

/// The same from a chat: without the tools that are off there, and marked
/// when it had read text somebody else wrote.
pub fn add_job_from(home: &Path, chat: &str, task: &str, tools_off: &[String], outside: bool) -> util::Result<Job> {
    let j = Job { id: localai::new_id("j"), chat: chat.into(), task: task.trim().into(), made: util::now_unix(), tools_off: tools_off.to_vec(), outside, ..Default::default() };
    change_jobs(home, |js| js.push(j.clone()))?;
    if !cfg!(test) {
        tonight();
    }
    Ok(j)
}

/// The question just asked in this chat is for tonight: it stays as it is,
/// and its answer comes right after it.
pub fn add_question(home: &Path, chat: &Chat) -> util::Result<Job> {
    let q = chat.msgs.last().filter(|m| m.user).ok_or_else(|| util::Error("There is no question to leave for tonight.".into()))?;
    let j = Job { id: localai::new_id("j"), chat: chat.id.clone(), task: q.text.clone(), title: if q.text.trim().is_empty() { chat.title.clone() } else { String::new() }, asked: q.at, made: util::now_unix(), ..Default::default() };
    change_jobs(home, |js| js.push(j.clone()))?;
    if !cfg!(test) {
        tonight();
    }
    Ok(j)
}

/// The questions of a chat that wait for the night, or are being worked on.
pub fn for_tonight(home: &Path, chat: &str) -> Vec<Job> {
    jobs(home).into_iter().filter(|j| !j.done && j.asked > 0 && j.chat == chat).collect()
}

impl Job {
    /// Is this the question it answers?
    pub fn is_for(&self, m: &Msg) -> bool {
        m.user && self.asked > 0 && m.at == self.asked && m.text == self.task
    }
}

/// The night timer is on, and the computer stays awake for it.
fn tonight() {
    for args in [&["enable", "--now", "discovery-ai-jobs.timer", "discovery-ai-awake.timer"][..], &["start", "--no-block", "discovery-ai-awake.service"]] {
        let _ = Command::new("systemctl").arg("--user").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}

pub fn cancel_job(home: &Path, id: &str) {
    night::Progress::forget(home, id);
    let _ = change_jobs(home, |js| js.retain(|j| j.id != id));
}

fn add_job_question(chat: &mut Chat, job: &Job, began: i64) {
    let note = if job.wrap {
        "(Written when the helpers were done.)".to_string()
    } else if !job.parent.is_empty() {
        HELPER_NOTE.to_string()
    } else {
        "(Asked to be done overnight.)".to_string()
    };
    if !job.schedule.is_empty() {
        // Replace only the generated question left by an interrupted run.
        // A user's new question may start with the same words as the job.
        if chat.msgs.last().is_some_and(|m| m.user && m.at > 0 && m.not_theirs == job.outside
            && m.text == crate::localai_schedule::question(job, m.at).text)
        {
            chat.msgs.pop();
        }
        chat.msgs.push(crate::localai_schedule::question(job, began));
    } else {
        // A helper's chat normally already holds its exact task. An ordinary
        // unanswered question, however, may have been typed long after this
        // job was queued. Never substitute it for the queued instructions.
        let text = format!("{}\n\n{note}", job.task);
        if !chat.msgs.last().is_some_and(|m| m.user && m.text == text && m.not_theirs == job.outside) {
            chat.msgs.push(Msg { not_theirs: job.outside, ..Msg::ask(text) });
        }
    }
}

/// Do the jobs that are waiting, one after another (the night timer runs
/// this). Each answer goes into the chat it was asked in.
pub fn run_jobs(home: &Path) -> usize {
    work_through(home, false)
}

/// Only the jobs whose set time has come: what is meant for tonight stays
/// for tonight (5.151).
pub fn run_scheduled(home: &Path) -> usize {
    work_through(home, true)
}

/// The next job: one with a set time goes before one for "by morning".
fn next_job(js: Vec<Job>, only_scheduled: bool) -> Option<Job> {
    let mut js: Vec<Job> = js.into_iter().filter(|j| !j.done && (!only_scheduled || !j.schedule.is_empty())).collect();
    let i = js.iter().position(|j| !j.schedule.is_empty()).unwrap_or(0);
    (!js.is_empty()).then(|| js.swap_remove(i))
}

/// Asked for by the person for tonight, not at a set time or by a helper.
fn by_itself(j: &Job) -> bool {
    j.schedule.is_empty() && j.parent.is_empty()
}

fn work_through(home: &Path, only_scheduled: bool) -> usize {
    // One runner at a time (the night timer, a set time, Start now, the
    // command line): the graphics card works on one job, never two. Another
    // one at work may do these too, or only its own: wait for it.
    let began = std::time::Instant::now();
    let _lock = loop {
        if next_job(jobs(home), only_scheduled).is_none() {
            return 0;
        }
        if let Some(l) = jobs_lock(home) {
            break l;
        }
        if began.elapsed().as_secs() > 4 * 3600 {
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_secs(5));
    };
    // A job marked as started by a runner that was stopped (a shutdown) waits again.
    let _ = change_jobs(home, |js| js.iter_mut().filter(|j| !j.done).for_each(|j| j.started = 0));
    // The timer often fires the moment the computer wakes or somebody signs
    // in, before the engine answers: without this the jobs waited another
    // night, without a word (5.148).
    if !localai::wait_for_ollama(120) {
        return 0;
    }
    let prefs = localai::load_prefs(home);
    let models = localai::models(home, &prefs);
    // The best models here that run on this computer, never an online one.
    let room = localai::run_room();
    if night::order(&models, &prefs, false, room).is_empty() {
        return 0;
    }
    let _at_work = (!only_scheduled).then(|| night::AtWork::new(home));
    let mut n = 0;
    // The job that is having its second go.
    let mut again = String::new();
    loop {
        // Somebody is still up and playing: the game has the graphics card.
        // Only when the night timer began this, not Start now.
        while !only_scheduled && std::env::var("TRIGGER_UNIT").is_ok_and(|t| t == "discovery-ai-jobs.timer") && night::NIGHT_MINUTES.saturating_sub(began.elapsed().as_secs() / 60) >= 10 && crate::games::running() {
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
        let waiting = jobs(home);
        let more = waiting.iter().filter(|j| !j.done && by_itself(j)).count() as u64;
        let Some(job) = next_job(waiting, only_scheduled) else { break };
        // What is left of the night. Too little: this one waits for the next.
        let left = night::NIGHT_MINUTES.saturating_sub(began.elapsed().as_secs() / 60);
        if left < 10 {
            break;
        }
        let minutes = if by_itself(&job) { night::share(left, more) } else { JOB_MINUTES.min(left) };
        let _ = change_jobs(home, |js| js.iter_mut().filter(|j| j.id == job.id).for_each(|j| j.started = util::now_unix()));
        let turn = localai::chat_turn(home);
        let mut chat = localai::load_chat(home, &job.chat).unwrap_or_else(|| {
            let mut c = Chat::new("", "", 2);
            c.title = localai::title_for(&job.task);
            c
        });
        if job.asked > 0 {
            // Answered as it was asked: what was said after it comes later.
            let Some(i) = chat.msgs.iter().position(|m| job.is_for(m)) else {
                // Taken back, or its chat is gone.
                drop(turn);
                cancel_job(home, &job.id);
                continue;
            };
            chat.msgs.truncate(i + 1);
            if chat.summary_upto > i {
                chat.summary.clear();
                chat.summary_upto = 0;
            }
        }
        let scheduled = !job.schedule.is_empty();
        let began = util::now_unix();
        let there_before = chat.id == job.chat;
        if job.asked == 0 {
            add_job_question(&mut chat, &job, began);
        }
        let pictures = chat.msgs.last().is_some_and(|q| q.attachments.iter().any(|a| a.image));
        let order = night::order(&models, &prefs, pictures, room);
        let mut p = night::Progress::load(home, &job.id);
        let model = p.begin(&order);
        p.save(home, &job.id);
        let by = model.as_ref().or(order.first()).map(Model::label).unwrap_or_default();
        if scheduled {
            // On the drive too, so the answer joins the question it belongs to.
            let _ = localai::save_chat(home, &chat);
        }
        drop(turn);
        // Ended in the middle by a restart, or by a model that couldn't go on:
        // the answer carries on from there.
        let so_far = p.answer.clone().filter(|a| !scheduled && (!a.text.trim().is_empty() || a.tools.iter().any(|t| !t.failed && !localai::only_looks(&t.name))));
        let carry_on = so_far.is_some();
        chat.msgs.push(Msg { user: false, at: began, by: format!("{by} \u{00b7} {}", if scheduled { "scheduled" } else if job.parent.is_empty() { "overnight" } else if job.wrap { "wrap-up" } else { "helper" }), ..so_far.unwrap_or_default() });
        if let Some(a) = chat.msgs.last_mut() {
            a.text.truncate(a.text.trim_end().len());
        }
        let mut ask = chat.clone();
        if !carry_on {
            ask.msgs.pop();
        }
        if job.asked > 0 {
            if let Some(q) = ask.msgs.iter_mut().rfind(|m| m.user) {
                q.text.push_str("\n\n(To be done overnight: do it fully, without asking anything.)");
            }
        }
        ask.effort = 2;
        if scheduled {
            crate::localai_schedule::recent(&mut ask);
        }
        // Nobody is there to watch it use the computer. And "overnight" in the
        // task must not make it put the same job on the list again.
        ask.tools_off.extend(["computer", "later"].map(String::from));
        // Nor does it get what was off where it was asked for.
        ask.tools_off.extend(job.tools_off.iter().cloned());
        ask.outside |= job.outside;
        let stop = Arc::new(AtomicBool::new(false));
        // One job holds the card for its share at most, then the next gets its turn.
        let done_flag = Arc::new(AtomicBool::new(false));
        let taken_back = Arc::new(AtomicBool::new(false));
        {
            let (stop, done_flag, taken_back) = (stop.clone(), done_flag.clone(), taken_back.clone());
            let (home, id) = (home.to_path_buf(), job.id.clone());
            std::thread::spawn(move || {
                let end = std::time::Instant::now() + std::time::Duration::from_secs(minutes * 60);
                while std::time::Instant::now() < end {
                    if done_flag.load(std::sync::atomic::Ordering::Relaxed) {
                        return;
                    }
                    // Cancelled while it is being done: it stops right there.
                    if crate::localai_mend::read_list::<Job>(&jobs_file(&home)).is_ok_and(|js| !js.iter().any(|j| j.id == id)) {
                        taken_back.store(true, std::sync::atomic::Ordering::Relaxed);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_secs(2));
                }
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            });
        }
        let mut err = None;
        let mut out_of_time = false;
        if let Some(model) = &model {
            let req = localai::Request { home: home.to_path_buf(), chat: ask, model: model.clone(), carry_on };
            let mut keeper = night::Keeper::new();
            let last = chat.msgs.last_mut().expect("just pushed");
            let ran = util::caught_apart(|| localai::run(&req, &stop, &mut |e| {
                match e.clone() {
                    localai::Event::Text(t) => last.text.push_str(&t),
                    localai::Event::Tool(t) => last.tools.push(t),
                    localai::Event::File(f) => last.add_file(f, None),
                    localai::Event::TakeBack(t) => last.take_back(&t),
                    localai::Event::FileInstead(old, f) => last.add_file(f, Some(&old)),
                    localai::Event::Done(e) => err = e,
                    _ => {}
                }
                keeper.note(home, &job.id, &mut p, &e, last);
            }));
            // This one is marked as failed, and the jobs after it get their turn.
            if ran.is_none() {
                err = Some("Something went wrong inside Local AI while it was working on this. Press Try again, or ask in another way.".into());
            }
            if stop.load(std::sync::atomic::Ordering::Relaxed) && err.is_none() {
                last.stopped = true;
                out_of_time = true;
                err = Some(if only_scheduled || more > 1 { format!("Stopped after {minutes} minutes so the other jobs got their turn. Press Continue to carry on.") } else { format!("Stopped after {} hours. Press Continue to carry on.", (minutes + 30) / 60) });
            }
            p.answer = Some(last.clone());
        } else {
            err = Some("None of the models here could finish this. Close big apps before the night, or get a smaller model.".into());
        }
        p.running = false;
        done_flag.store(true, std::sync::atomic::Ordering::Relaxed);
        if taken_back.load(std::sync::atomic::Ordering::Relaxed) {
            night::Progress::forget(home, &job.id);
            continue;
        }
        p.save(home, &job.id);
        // The engine went away under it (restarted, updated): this job gets
        // another go when it is back, and the rest are not marked as failed
        // one after another.
        if err.is_some() && !localai::ollama_up() {
            if localai::wait_for_ollama(120) {
                if again != job.id {
                    again = job.id.clone();
                    continue;
                }
            } else {
                let _ = change_jobs(home, |js| js.iter_mut().filter(|j| j.id == job.id).for_each(|j| j.started = 0));
                break;
            }
        }
        // It couldn't, nearly always for want of memory: the next best one
        // goes on from what there is.
        if let Some(m) = model.as_ref().filter(|_| err.is_some() && !out_of_time && crate::localai_place::missing_now().is_none()) {
            p.fell.push(m.id.clone());
            p.save(home, &job.id);
            if p.fell.len() < 3 && p.another(&order) {
                continue;
            }
        }
        if let (Some(e), Some(last)) = (&err, chat.msgs.last_mut()) {
            last.error = e.clone();
        }
        // The person may have gone on writing in this chat meanwhile (or
        // deleted it): the answer joins what is there now.
        let turn = localai::chat_turn(home);
        let (chat, gone) = match localai::load_chat(home, &job.chat) {
            Some(mut now) => {
                localai::take_in_jobs(&mut now, &chat, false);
                (now, false)
            }
            None => (chat, there_before),
        };
        let mut chat = Chat { updated: util::now_unix(), ..chat };
        // A long job that worked out can be kept as a skill, when the person
        // comes to look (5.151).
        if !scheduled && job.parent.is_empty() && err.is_none() {
            chat.skill_offer = crate::localai_skills::worth_saving(&chat, &prefs);
        }
        let answer = chat.msgs.iter().rev().find(|m| !m.user && m.at == began).cloned();
        if !gone && localai::save_chat(home, &chat).is_err() {
            notify("An overnight job couldn't be saved", "Check that there is room on the drive. The job will be tried again later.");
            break;
        }
        drop(turn);
        let marked = change_jobs(home, |js| {
            if let Some(j) = js.iter_mut().find(|j| j.id == job.id) {
                j.done = true;
                j.chat = chat.id.clone();
                j.error = err.clone().unwrap_or_default();
            }
        });
        if marked.is_err() {
            notify("An overnight job couldn't be marked done", "Check that there is room on the drive.");
            break;
        }
        night::Progress::forget(home, &job.id);
        if scheduled {
            // Its chat was deleted while it waited: this is the new one.
            let job = Job { chat: chat.id.clone(), ..job };
            crate::localai_schedule::finished(home, &job, answer.as_ref().filter(|_| !gone), err.as_deref());
        } else if !job.parent.is_empty() && !job.wrap {
            wrap_up_if_ready(home, &job.parent);
        } else {
            notify(if err.is_none() { if job.wrap { "Your helpers are done" } else { "Done overnight" } } else { "An overnight job didn't finish" }, &chat.title);
        }
        n += 1;
    }
    n
}

// ---------------------------------------------------------------- timers

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Timer {
    pub id: String,
    pub label: String,
    /// When it rings (0 for the stopwatch).
    pub ends: i64,
    /// The stopwatch: when it was started (0 when stopped), and time banked before.
    #[serde(default)]
    pub started: i64,
    #[serde(default)]
    pub banked: i64,
    /// Asked for from the phone, so it is told there too (5.159).
    #[serde(default)]
    pub phone: bool,
    /// It rang; None for one that never says so (set before 5.159).
    #[serde(default)]
    pub rang: Option<bool>,
}

fn timers_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("timers.json")
}

pub fn timers(home: &Path) -> Vec<Timer> {
    let now = util::now_unix();
    let mut all = timers_kept(home);
    all.retain(|t| t.id == "stopwatch" || t.ends > now.saturating_sub(60));
    all
}

pub fn clock_needed(timers: &[Timer], now: i64) -> bool {
    timers.iter().any(|t| if t.id == "stopwatch" { t.started > 0 } else { t.ends > now.saturating_sub(60) })
}

#[cfg(test)]
#[test]
fn clock_is_idle_after_timers_expire_or_stopwatch_pauses() {
    let expired = Timer { id: "t1".into(), ends: 100, ..Default::default() };
    let mut sw = Timer { id: "stopwatch".into(), banked: 30, ..Default::default() };
    assert!(clock_needed(&[expired.clone()], 120));
    assert!(!clock_needed(&[expired.clone(), sw.clone()], 160));
    sw.started = 150;
    assert!(clock_needed(&[expired, sw], 160));
}

/// Change the list of timers. The window, the phone's service and a timer
/// that rings each do, so each waits its turn (5.161: two set at once kept
/// one, and setting any forgot one that ran out while the computer was off
/// before it could be told).
fn change_timers<T>(home: &Path, change: impl FnOnce(&mut Vec<Timer>) -> T) -> util::Result<T> {
    let _turn = crate::localai_mend::turn(&localai::data_dir(home).join("timers.lock"))?;
    let mut all: Vec<Timer> = crate::localai_mend::read_list(&timers_file(home))?;
    let before = all.clone();
    let out = change(&mut all);
    let now = util::now_unix();
    all.retain(|t| t.id == "stopwatch" || t.ends > now - 60 || untold(t, now));
    if all != before {
        util::write_atomic(&timers_file(home), serde_json::to_string(&all)?.as_bytes(), 0o600)?;
    }
    Ok(out)
}

/// Its time is over and nobody was told: for a week, that is still to come.
fn untold(t: &Timer, now: i64) -> bool {
    t.id != "stopwatch" && t.rang == Some(false) && t.ends > now - 7 * 86400
}

pub fn mmss(secs: i64) -> String {
    let s = secs.max(0);
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// Start a timer. It rings with a notice even if Local AI is closed.
/// Have the desktop ring this timer at its time by the clock, to the second
/// (5.135: it could ring up to a minute late before, and a timer running
/// while the computer slept lost that time).
fn ring_at(t: &Timer) -> util::Result<bool> {
    // notify-send, then a sound if the desktop has one.
    let script = "notify-send -a 'Local AI' -u critical -i org.discoveryos.LocalAI -- 'Time is up' \"$1\"; discovery ai rang \"$2\" >/dev/null 2>&1; for s in /usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga /usr/share/sounds/freedesktop/stereo/complete.oga; do [ -f \"$s\" ] && exec pw-play \"$s\"; done";
    let status = Command::new("systemd-run")
        .args(["--user", "--quiet", "--collect", &format!("--unit=discovery-ai-{}", t.id), &format!("--on-calendar=@{}", t.ends), "--timer-property=AccuracySec=200ms", "--description=Local AI timer", "/bin/sh", "-c", script, "timer", &t.label, &t.id])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.success())
}

/// Every timer in the file, also the ones whose time is over.
fn timers_kept(home: &Path) -> Vec<Timer> {
    crate::localai_mend::list(&timers_file(home))
}

/// A timer has rung (what `ring_at` runs says so): on the phone it was asked
/// from too, where the notice on this computer is no use.
pub fn rang(home: &Path, id: &str) {
    let told = change_timers(home, |all| {
        let t = all.iter_mut().find(|t| t.id == id && t.rang == Some(false))?;
        t.rang = Some(true);
        Some(t.clone())
    });
    let t = match told {
        Ok(Some(t)) => t,
        Ok(None) => return,
        // No room to note it down is no reason to keep quiet about it.
        Err(_) => match timers_kept(home).into_iter().find(|t| t.id == id && t.rang == Some(false)) {
            Some(t) => t,
            None => return,
        },
    };
    if t.phone {
        let now = util::now_unix();
        let late = if t.ends < now - 60 { format!(" (it ran out {}, while the computer was off)", crate::localai_schedule::moment(t.ends, now)) } else { String::new() };
        crate::localai_phone::tell(home, &t.label, &format!("\u{23f0} **Time is up:** {}{late}", t.label), &[]);
    }
}

/// Timers whose time came while the computer was off: said when it is back,
/// where they used to be dropped without a word (5.159).
fn missed(home: &Path, now: i64) -> Vec<Timer> {
    timers_kept(home).into_iter().filter(|t| untold(t, now) && t.ends < now - 5).collect()
}

/// Timers still running when the computer was restarted (or the person signed
/// out) are only a note in a file afterwards: set them again (5.135).
pub fn wake_timers(home: &Path) {
    let now = util::now_unix();
    for t in missed(home, now) {
        let was = crate::localai_schedule::moment(t.ends, now);
        notify("A timer ran out while the computer was off", &format!("{} ({was})", t.label));
        rang(home, &t.id);
    }
    for t in timers(home).iter().filter(|t| t.id != "stopwatch" && t.ends > now + 1) {
        let set = util::run(&["timeout", "5", "systemctl", "--user", "is-active", &format!("discovery-ai-{}.timer", t.id)]).map(|o| o.code == 0).unwrap_or(true);
        if !set {
            let _ = ring_at(t);
        }
    }
}

pub fn set_timer(home: &Path, secs: i64, label: &str, phone: bool) -> util::Result<Timer> {
    let id = localai::new_id("t");
    let label = if label.trim().is_empty() { format!("{} timer", mmss(secs)) } else { label.trim().to_string() };
    let t = Timer { id: id.clone(), label: label.clone(), ends: util::now_unix() + secs, phone, rang: Some(false), ..Default::default() };
    if !cfg!(test) && !ring_at(&t)? {
        crate::bail!("The timer couldn't be started. Try again after signing in to the desktop.");
    }
    if let Err(e) = change_timers(home, |all| all.push(t.clone())) {
        if !cfg!(test) {
            let _ = Command::new("systemctl").args(["--user", "stop", &format!("discovery-ai-{id}.timer")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
        return Err(e);
    }
    Ok(t)
}

pub fn cancel_timer(home: &Path, id: &str) {
    let _ = Command::new("systemctl").args(["--user", "stop", &format!("discovery-ai-{id}.timer")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = change_timers(home, |all| all.retain(|t| t.id != id));
}

/// The stopwatch: "start", "stop", "reset" or "read". Gives how long it shows.
pub fn stopwatch(home: &Path, action: &str) -> (i64, bool) {
    let now = util::now_unix();
    let act = |all: &mut Vec<Timer>| {
        let mut sw = all.iter().find(|t| t.id == "stopwatch").cloned().unwrap_or(Timer { id: "stopwatch".into(), label: "Stopwatch".into(), ..Default::default() });
        match action {
            "start" if sw.started == 0 => sw.started = now,
            "stop" if sw.started > 0 => {
                sw.banked += now - sw.started;
                sw.started = 0;
            }
            "reset" => {
                sw.banked = 0;
                sw.started = 0;
            }
            _ => {}
        }
        let shown = sw.banked + if sw.started > 0 { now - sw.started } else { 0 };
        let running = sw.started > 0;
        all.retain(|t| t.id != "stopwatch");
        if running || sw.banked > 0 {
            all.push(sw);
        }
        (shown, running)
    };
    change_timers(home, act).unwrap_or_else(|_| act(&mut timers(home)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-extras-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn weather_is_read_in_plain_words() {
        let d = home("weather");
        fs::write(d.join("geocode.json"), r#"{"results":[{"name":"Denver","latitude":39.74,"longitude":-104.98,"country_code":"US","admin1":"Colorado"}]}"#).unwrap();
        fs::write(d.join("forecast.json"), r#"{"current":{"temperature_2m":41.3,"weather_code":3,"wind_speed_10m":7.9},"daily":{"time":["2026-12-11","2026-12-12","2026-12-13"],"weather_code":[3,71,0],"temperature_2m_max":[48.2,36.0,44.0],"temperature_2m_min":[30.1,22.4,25.0],"precipitation_probability_max":[5,70,0]}}"#).unwrap();
        std::env::set_var("DISCOVERY_TEST_WEATHER", &d);
        let p = find_place("Denver").unwrap();
        assert_eq!(p.name, "Denver, Colorado");
        assert!(p.fahrenheit);
        let w = weather(&p).unwrap();
        std::env::remove_var("DISCOVERY_TEST_WEATHER");
        assert_eq!(w.now, "cloudy, 41\u{00b0}F, wind 8 mph");
        assert_eq!(w.days[0], "Today: cloudy, 30 to 48\u{00b0}F");
        assert_eq!(w.days[1], "Tomorrow: snow, 22 to 36\u{00b0}F, 70% chance of rain or snow");
        assert_eq!(w.days[2], "Sunday: clear, 25 to 44\u{00b0}F");
    }

    #[test]
    fn thumbs_turn_into_a_hint_once_there_are_enough() {
        let h = home("taste");
        rate(&h, "c", 1, "short answer here", Some(true));
        assert_eq!(taste_hint(&ratings(&h)), None);
        let long = "word ".repeat(300);
        rate(&h, "c", 3, &long, Some(false));
        rate(&h, "c", 5, &long, Some(false));
        rate(&h, "c", 7, "also quite short", Some(true));
        let hint = taste_hint(&ratings(&h)).unwrap();
        assert!(hint.contains("shorter answers"), "{hint}");
        // Changing a thumb replaces it.
        rate(&h, "c", 3, &long, None);
        assert_eq!(ratings(&h).len(), 3);
    }

    #[test]
    fn overnight_jobs_answer_the_queued_task_not_an_unanswered_turn() {
        let mut chat = Chat::new("", "m", 1);
        chat.msgs.push(Msg::ask("How tall is the fictional lighthouse?"));
        let job = Job { task: "Compare the three fictional invoices.".into(), outside: true, ..Default::default() };
        // Model must receive its own queued task even if today's chat ended
        // on an unanswered question. The old question is still retained.
        add_job_question(&mut chat, &job, 100);
        assert_eq!(chat.msgs.len(), 2);
        assert_eq!(chat.msgs[0].text, "How tall is the fictional lighthouse?");
        assert_eq!(chat.msgs[1].text, "Compare the three fictional invoices.\n\n(Asked to be done overnight.)");
        assert!(chat.msgs[1].not_theirs);
    }

    #[test]
    fn an_existing_helper_task_is_not_duplicated_but_wrapups_are_not_skipped() {
        let mut chat = Chat::new("", "m", 1);
        let job = Job { task: "Compare hotels.".into(), parent: "parent".into(), ..Default::default() };
        chat.msgs.push(Msg::ask(format!("{}\n\n{HELPER_NOTE}", job.task)));
        add_job_question(&mut chat, &job, 100);
        assert_eq!(chat.msgs.len(), 1);
        chat.msgs.push(Msg::ask("An unrelated question."));
        let wrap = Job { task: "Bring findings together.".into(), parent: "parent".into(), wrap: true, outside: true, ..Default::default() };
        add_job_question(&mut chat, &wrap, 101);
        assert_eq!(chat.msgs.len(), 3);
        assert!(chat.msgs[2].text.starts_with("Bring findings together."));
        assert!(chat.msgs[2].not_theirs);
    }
    #[test]
    fn a_scheduled_retry_replaces_only_its_generated_question() {
        let job = Job { task: "Find the latest fixture.".into(), schedule: "weekly".into(), ..Default::default() };
        let mut chat = Chat::new("", "m", 1);
        chat.msgs.push(Msg::ask("Find the latest fixture. Is the old one archived?"));
        add_job_question(&mut chat, &job, 100);
        assert_eq!(chat.msgs.len(), 2);
        add_job_question(&mut chat, &job, 200);
        assert_eq!(chat.msgs.len(), 2);
        assert_eq!(chat.msgs[0].text, "Find the latest fixture. Is the old one archived?");
        assert_eq!(chat.msgs[1], crate::localai_schedule::question(&job, 200));
    }

    #[test]
    fn jobs_wait_until_done() {
        let h = home("jobs");
        let j = add_job(&h, "c1", "Summarize the PDFs in Documents/Taxes").unwrap();
        assert_eq!(jobs(&h).len(), 1);
        let mut js = jobs(&h);
        js[0].done = true;
        save_jobs(&h, &js).unwrap();
        let mut p = localai::Prefs { morning_brief: true, ..Default::default() };
        assert!(brief_due(&p));
        let b = brief(&h, &p);
        assert_eq!(b.done, vec![("Summarize the PDFs in Documents/Taxes".to_string(), "c1".to_string())]);
        brief_seen(&h, &mut p);
        assert!(!brief_due(&p));
        assert!(brief(&h, &p).done.is_empty());
        cancel_job(&h, &j.id);
        assert!(jobs(&h).is_empty());
    }

    #[test]
    fn the_stopwatch_counts_and_timers_are_kept() {
        let h = home("timers");
        let t = set_timer(&h, 300, "Tea", true).unwrap();
        assert!(missed(&h, util::now_unix() + 200).is_empty());
        assert_eq!(missed(&h, util::now_unix() + 400).len(), 1, "it ran out while the computer was off");
        rang(&h, &t.id);
        assert!(missed(&h, util::now_unix() + 400).is_empty() && timers(&h).iter().any(|x| x.id == t.id));
        assert_eq!(timers(&h).len(), 1);
        assert_eq!(stopwatch(&h, "start").1, true);
        assert_eq!(stopwatch(&h, "stop").1, false);
        stopwatch(&h, "reset");
        cancel_timer(&h, &t.id);
        assert!(timers(&h).is_empty());
        assert_eq!(mmss(75), "1:15");
        assert_eq!(mmss(3725), "1:02:05");
    }
}

#[cfg(test)]
mod helper_tests {
    use super::*;

    #[test]
    fn helpers_are_queued_in_their_own_chats_and_wrapped_up_once() {
        let h = std::env::temp_dir().join(format!("discovery-helpers-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(&h).unwrap();
        let mut parent = Chat::new("p1", "m", 1);
        parent.title = "Plan the trip".into();
        localai::save_chat(&h, &parent).unwrap();
        let (a, _) = add_helper(&h, &parent, "Compare flights", "Find flights", false).unwrap();
        let (b, _) = add_helper(&h, &parent, "Find hotels", "Find hotels", false).unwrap();
        let ca = localai::load_chat(&h, &a.id).unwrap();
        assert_eq!((ca.parent.as_str(), ca.project.as_str(), ca.title.as_str()), (parent.id.as_str(), "p1", "Compare flights"));
        assert_eq!(helpers(&h, &parent.id).iter().map(job_state).collect::<Vec<_>>(), vec!["Waiting", "Waiting"]);
        // One done: no wrap-up yet. Both done: exactly one.
        let mark = |id: &str, err: &str| {
            let mut js = jobs(&h);
            let j = js.iter_mut().find(|j| j.chat == id).unwrap();
            j.done = true;
            j.started = 1;
            j.error = err.into();
            save_jobs(&h, &js).unwrap();
        };
        mark(&a.id, "");
        wrap_up_if_ready(&h, &parent.id);
        assert!(!jobs(&h).iter().any(|j| j.wrap));
        mark(&b.id, "out of time");
        wrap_up_if_ready(&h, &parent.id);
        wrap_up_if_ready(&h, &parent.id);
        let wraps: Vec<Job> = jobs(&h).into_iter().filter(|j| j.wrap).collect();
        assert_eq!(wraps.len(), 1);
        assert_eq!(wraps[0].chat, parent.id);
        assert!(wraps[0].task.contains("## Compare flights (Done)") && wraps[0].task.contains("## Find hotels (Didn't finish)"));
        assert_eq!(helpers(&h, &parent.id).len(), 2);
        // Another day, more helpers in the same chat: they get their own.
        mark(&parent.id, "");
        let (c, _) = add_helper(&h, &parent, "Pack a list", "List what to pack", false).unwrap();
        wrap_up_if_ready(&h, &parent.id);
        assert_eq!(jobs(&h).iter().filter(|j| j.wrap).count(), 1);
        mark(&c.id, "");
        wrap_up_if_ready(&h, &parent.id);
        let wraps: Vec<Job> = jobs(&h).into_iter().filter(|j| j.wrap).collect();
        assert_eq!(wraps.len(), 2);
        assert!(wraps[1].task.contains("## Pack a list") && !wraps[1].task.contains("Compare flights"));
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn jobs_added_at_the_same_moment_are_all_kept() {
        let h = std::env::temp_dir().join(format!("discovery-jobs-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(&h).unwrap();
        std::thread::scope(|s| {
            for t in 0..6 {
                let h = &h;
                s.spawn(move || (0..10).for_each(|n| drop(add_job(h, "c", &format!("job {t} {n}")).unwrap())));
            }
        });
        assert_eq!(jobs(&h).len(), 60);
        let _ = fs::remove_dir_all(&h);
    }
}

// ---------------------------------------------------------------- small apps (5.126)

/// Small apps Local AI made (one .html file each) that the person added to
/// the app menu: kept in a folder of their own, with a menu entry that
/// opens them in the web browser. Removing one takes both away.
fn apps_dir(home: &Path) -> std::path::PathBuf {
    crate::localai::data_dir(home).join("apps")
}

fn app_entry(home: &Path, slug: &str) -> std::path::PathBuf {
    home.join(".local/share/applications").join(format!("discovery-local-ai-app-{slug}.desktop"))
}

/// The app's name from its file name: "tip-calculator-v2.html" → "Tip Calculator".
pub fn app_name(file: &Path) -> String {
    let stem = file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let digits = |c: char| c.is_ascii_digit();
    // The "-v2" of a newer version goes first, so it has the first one's name.
    let bare = stem.trim_end_matches(digits);
    let of = if bare.len() < stem.len() { bare.strip_suffix("-v").or(bare.strip_suffix("_v")).unwrap_or(&stem) } else { &stem };
    let short = of.trim_end_matches(digits).trim_end_matches("-v").trim_end_matches("_v");
    // "2048" is all name (5.147).
    app_title(if short.trim_matches(['-', '_', ' ']).is_empty() { of } else { short })
}

fn app_title(stem: &str) -> String {
    let words: Vec<String> = stem.split(['-', '_', ' ']).filter(|w| !w.is_empty()).map(|w| {
        let mut c = w.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    }).collect();
    if words.is_empty() { "Local AI app".into() } else { words.join(" ") }
}

fn app_slug(name: &str) -> String {
    // The plain letters as ever, so apps added before are still found; any
    // other alphabet keeps its own (5.161).
    if name.is_ascii() {
        return crate::localai_tools::slug(name).replace('_', "-");
    }
    let s: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() || !c.is_ascii() && !c.is_whitespace() && !c.is_control() { c } else { '-' }).take(40).collect();
    let s = s.trim_matches('-');
    if s.is_empty() { "tool".into() } else { s.into() }
}

/// Add a made page to the app menu. Returns its name.
pub fn add_app(home: &Path, file: &Path) -> std::result::Result<String, String> {
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ext != "html" && ext != "htm" {
        return Err("Only a web page can be an app.".into());
    }
    let name = app_name(file);
    let slug = app_slug(&name);
    let dir = apps_dir(home);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let kept = dir.join(format!("{slug}.html"));
    crate::util::copy_over(file, &kept).map_err(|e| format!("It couldn't be copied: {e}"))?;
    menu_entry(home, &name, &slug, &kept)?;
    Ok(name)
}

fn menu_entry(home: &Path, name: &str, slug: &str, kept: &Path) -> std::result::Result<(), String> {
    let entry = app_entry(home, slug);
    if let Some(p) = entry.parent() {
        std::fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let clean = |s: &str| s.chars().filter(|c| !c.is_control()).collect::<String>();
    let text = format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment=A small app made with Local AI\nExec=local-ai --open-page \"{}\"\nIcon=applications-other\nTerminal=false\nCategories=Utility;\nX-Discovery-LocalAI=true\n",
        clean(name),
        clean(&kept.display().to_string()).replace('"', "")
    );
    crate::util::write_atomic(&entry, text.as_bytes(), 0o644).map_err(|e| e.to_string())
}

/// Is this file one of the small apps in the menu?
pub fn is_kept_app(home: &Path, file: &Path) -> bool {
    file.parent() == Some(&apps_dir(home)) && file.extension().is_some_and(|e| e == "html")
}

/// Where an app of this name is kept.
pub fn app_place(home: &Path, name: &str) -> std::path::PathBuf {
    apps_dir(home).join(format!("{}.html", app_slug(name)))
}

/// Put an app the builder made in the menu, over the version before: at the
/// same place, so what was entered in it is still there.
pub fn put_app(home: &Path, name: &str, html: &str) -> std::result::Result<std::path::PathBuf, String> {
    let to = app_place(home, name);
    std::fs::create_dir_all(apps_dir(home)).map_err(|e| e.to_string())?;
    crate::util::write_atomic(&to, html.as_bytes(), 0o600).map_err(|e| e.to_string())?;
    menu_entry(home, name, &app_slug(name), &to)?;
    Ok(to)
}

/// Put a COSMIC app the builder made in the menu. It opens only through
/// Local AI, which seals it off; the entry is ours, with nothing a model
/// wrote but the cleaned name.
pub fn put_cosmic(home: &Path, id: &str, app_id: &str, name: &str) -> std::result::Result<(), String> {
    let name: String = name.chars().filter(|c| !c.is_control() && *c != '\\').collect();
    let entry = app_entry(home, id);
    std::fs::create_dir_all(entry.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
    let text = format!("[Desktop Entry]\nType=Application\nName={name}\nComment=Made with Forge\nExec=local-ai --run-app {id}\nIcon=applications-other\nTerminal=false\nCategories=Utility;\nStartupWMClass={app_id}\nX-Discovery-LocalAI=true\n");
    crate::util::write_atomic(&entry, text.as_bytes(), 0o644).map_err(|e| e.to_string())
}

pub fn remove_cosmic(home: &Path, id: &str) {
    let _ = std::fs::remove_file(app_entry(home, id));
}

/// Is this made page in the app menu already (same name)?
pub fn is_app(home: &Path, file: &Path) -> bool {
    app_entry(home, &app_slug(&app_name(file))).exists()
}

/// The small apps in the menu: (name, kept file).
pub fn apps(home: &Path) -> Vec<(String, std::path::PathBuf)> {
    let mut v: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(apps_dir(home))
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "html")).map(|p| (app_title(&p.file_stem().unwrap_or_default().to_string_lossy()), p)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

pub fn remove_app(home: &Path, name: &str) {
    let slug = app_slug(name);
    let _ = std::fs::remove_file(app_entry(home, &slug));
    let _ = std::fs::remove_file(apps_dir(home).join(format!("{slug}.html")));
}

#[cfg(test)]
mod app_tests {
    use super::*;

    #[test]
    fn a_made_page_becomes_an_app_and_goes_again() {
        let h = std::env::temp_dir().join(format!("discovery-apps-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        std::fs::create_dir_all(&h).unwrap();
        let f = h.join("tip-calculator-v2.html");
        std::fs::write(&f, "<!doctype html><title>Tips</title>").unwrap();
        assert_eq!(app_name(&f), "Tip Calculator");
        assert!(!is_app(&h, &f));
        assert_eq!(add_app(&h, &f).unwrap(), "Tip Calculator");
        assert!(is_app(&h, &f));
        let entry = std::fs::read_to_string(app_entry(&h, "tip-calculator")).unwrap();
        assert!(entry.contains("Name=Tip Calculator\n") && entry.contains("apps/tip-calculator.html\"\n"));
        assert_eq!(apps(&h).len(), 1);
        remove_app(&h, "Tip Calculator");
        assert!(apps(&h).is_empty() && !is_app(&h, &f));
        assert!(add_app(&h, &h.join("notes.txt")).is_err());
        // A name of digits only is a name, and every version of a file has the same one.
        let name = |f: &str| app_name(Path::new(f));
        assert_eq!((name("2048.html"), name("2048-v2.html"), name("budget-2.html"), name("budget-2-v3.html")), ("2048".into(), "2048".into(), "Budget".into(), "Budget".into()));
        let f = h.join("2048.html");
        std::fs::write(&f, "<!doctype html>").unwrap();
        add_app(&h, &f).unwrap();
        assert_eq!(apps(&h)[0].0, "2048");
        remove_app(&h, "2048");
        // Names in other letters stay apart (5.161: each took the last one's place).
        for n in ["\u{441}\u{447}\u{435}\u{442}", "\u{5c0f}\u{8d39}", "\u{939}\u{93f}\u{928}\u{94d}\u{926}\u{940}"] {
            let f = h.join(format!("{n}.html"));
            assert!(!is_app(&h, &f));
            std::fs::write(&f, n).unwrap();
            let name = add_app(&h, &f).unwrap();
            assert!(is_app(&h, &f) && apps(&h).iter().any(|a| a.0 == name && std::fs::read_to_string(&a.1).unwrap() == n));
        }
        assert_eq!(apps(&h).len(), 3);
        for (n, _) in apps(&h) {
            remove_app(&h, &n);
        }
        assert!(apps(&h).is_empty());
        let _ = std::fs::remove_dir_all(&h);
    }
}
