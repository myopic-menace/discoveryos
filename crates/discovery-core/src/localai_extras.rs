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

use crate::localai::{self, Chat, Msg};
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
    let _ = Command::new("notify-send").args(["-a", "Local AI", "-i", "org.discoveryos.LocalAI", title, body]).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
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
    pub timers: Vec<String>,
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
    let done = jobs(home).into_iter().filter(|j| j.done && !j.told).map(|j| (j.task.clone(), j.chat.clone())).collect();
    Brief { hello: hello.into(), day: util::fmt_time(util::now_unix(), "%A, %-d %B", true), weather, done, timers: timers(home).iter().filter(|t| t.ends > util::now_unix()).map(|t| t.label.clone()).collect() }
}

/// The brief was seen: not again today, and finished jobs are told.
pub fn brief_seen(home: &Path, prefs: &mut localai::Prefs) {
    prefs.brief_day = today();
    let _ = localai::save_prefs(home, prefs);
    let Ok(_lock) = job_lock(home) else { return };
    let mut js = jobs(home);
    for j in js.iter_mut().filter(|j| j.done) {
        j.told = true;
    }
    let _ = save_jobs(home, &js);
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
    fs::read(taste_file(home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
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
}

fn jobs_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("jobs.json")
}

pub(crate) fn job_lock(home: &Path) -> util::Result<util::Lock> {
    util::Lock::take_wait(&localai::data_dir(home).join("jobs.lock"), 3)
}

pub fn jobs(home: &Path) -> Vec<Job> {
    fs::read(jobs_file(home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_jobs(home: &Path, js: &[Job]) -> util::Result<()> {
    fs::create_dir_all(localai::data_dir(home))?;
    // Finished jobs are kept a week, for the brief.
    let week = util::now_unix() - 7 * 86400;
    let keep: Vec<&Job> = js.iter().filter(|j| !j.done || j.made > week).collect();
    util::write_atomic(&jobs_file(home), serde_json::to_string_pretty(&keep).unwrap_or_default().as_bytes(), 0o600)
}

/// Put a job on tonight's list, and make sure the night timer is on.
pub fn add_job(home: &Path, chat: &str, task: &str) -> util::Result<Job> {
    let _lock = job_lock(home)?;
    let mut js = jobs(home);
    let j = Job { id: localai::new_id("j"), chat: chat.into(), task: task.trim().into(), made: util::now_unix(), ..Default::default() };
    js.push(j.clone());
    save_jobs(home, &js)?;
    if !cfg!(test) {
        let _ = Command::new("systemctl").args(["--user", "enable", "--now", "discovery-ai-jobs.timer"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    Ok(j)
}

pub fn cancel_job(home: &Path, id: &str) {
    let Ok(_lock) = job_lock(home) else {
        notify("Couldn't cancel the job", "Try again in a moment.");
        return;
    };
    let js: Vec<Job> = jobs(home).into_iter().filter(|j| j.id != id).collect();
    if save_jobs(home, &js).is_err() {
        notify("Couldn't cancel the job", "Check that there is room on the drive.");
    }
}

fn fallback_chat_id(job: &Job) -> String {
    format!("overnight-{}", job.id)
}

/// Called with the queue lock held, before removing the chat itself.
pub(crate) fn cancel_chat_jobs(home: &Path, id: &str) -> util::Result<()> {
    let mut js = jobs(home);
    let before = js.len();
    js.retain(|j| j.chat != id && fallback_chat_id(j) != id);
    if js.len() != before {
        save_jobs(home, &js)?;
    }
    Ok(())
}

fn completed_job<'a>(chat: &'a Chat, job: &Job) -> Option<&'a Msg> {
    chat.msgs.iter().find(|m| !m.user && m.overnight_job == job.id)
}

/// Called with the queue lock held; the durable chat is saved first.
fn finish_job(home: &Path, job: &Job, chat: &Chat, error: &str) -> util::Result<()> {
    let mut js = jobs(home);
    if let Some(j) = js.iter_mut().find(|j| j.id == job.id) {
        j.done = true;
        j.chat = chat.id.clone();
        j.error = error.to_string();
    }
    save_jobs(home, &js)
}

/// Do the jobs that are waiting, one after another (the night timer runs
/// this). Each answer goes into the chat it was asked in.
pub fn run_jobs(home: &Path) -> usize {
    // Manual Run now and the timer must not execute the same job together.
    let Ok(_runner) = util::Lock::take(&localai::data_dir(home).join("jobs-runner.lock")) else { return 0 };
    let prefs = localai::load_prefs(home);
    let models = localai::models(home, &prefs);
    // The most capable model here that runs on this computer, never an online one.
    let room = localai::run_room();
    let Some(model) = models.iter().filter(|m| !m.online).find(|m| room == 0 || m.bytes <= room).or_else(|| models.iter().find(|m| !m.online)).cloned() else { return 0 };
    let mut n = 0;
    loop {
        let Some(job) = jobs(home).into_iter().find(|j| !j.done) else { break };
        let fallback = fallback_chat_id(&job);
        let mut chat = localai::load_chat(home, &fallback).or_else(|| localai::load_chat(home, &job.chat)).unwrap_or_else(|| {
            let mut c = Chat::new("", &model.id, 2);
            c.id = fallback;
            c.title = localai::title_for(&job.task);
            c
        });
        // If the answer reached disk but marking the queue done failed, finish
        // the queue entry without generating or running tools again.
        if let Some(answer) = completed_job(&chat, &job) {
            let Ok(_lock) = job_lock(home) else { break };
            if finish_job(home, &job, &chat, &answer.error).is_err() {
                notify("An overnight job couldn't be marked done", "Check that there is room on the drive.");
                break;
            }
            n += 1;
            continue;
        }
        chat.msgs.push(Msg { user: true, text: format!("{}\n\n(Asked to be done overnight.)", job.task), ..Default::default() });
        chat.msgs.push(Msg { user: false, by: format!("{} \u{00b7} overnight", model.label()), overnight_job: job.id.clone(), ..Default::default() });
        let mut ask = chat.clone();
        ask.msgs.pop();
        ask.effort = 2;
        let req = localai::Request { home: home.to_path_buf(), chat: ask, model: model.clone(), carry_on: false };
        let stop = Arc::new(AtomicBool::new(false));
        let mut err = None;
        {
            let last = chat.msgs.last_mut().expect("just pushed");
            localai::run(&req, &stop, &mut |e| match e {
                localai::Event::Text(t) => last.text.push_str(&t),
                localai::Event::Tool(t) => last.tools.push(t),
                localai::Event::File(f) => last.files.push(f),
                localai::Event::Done(e) => err = e,
                _ => {}
            });
            if let Some(e) = &err {
                last.error = e.clone();
            }
        }
        let Ok(_lock) = job_lock(home) else { break };
        // A deleted chat or cancelled job must not be brought back by a
        // generation that was already in progress.
        if !jobs(home).iter().any(|j| j.id == job.id && !j.done) {
            continue;
        }
        // Keep messages saved by the foreground app while the job ran.
        if let Some(mut latest) = localai::load_chat(home, &chat.id) {
            let pair = chat.msgs.split_off(chat.msgs.len() - 2);
            latest.msgs.extend(pair);
            chat = latest;
        }
        chat.updated = util::now_unix();
        if localai::save_chat(home, &chat).is_err() {
            notify("An overnight job couldn't be saved", "Check that there is room on the drive. The job will be tried again later.");
            break;
        }
        if finish_job(home, &job, &chat, err.as_deref().unwrap_or("")).is_err() {
            notify("An overnight job couldn't be marked done", "Check that there is room on the drive.");
            break;
        }
        notify(if err.is_none() { "Done overnight" } else { "An overnight job didn't finish" }, &chat.title);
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
}

fn timers_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("timers.json")
}

pub fn timers(home: &Path) -> Vec<Timer> {
    fs::read(timers_file(home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_timers(home: &Path, t: &[Timer]) {
    let now = util::now_unix();
    let keep: Vec<&Timer> = t.iter().filter(|x| x.id == "stopwatch" || x.ends > now - 60).collect();
    let _ = fs::create_dir_all(localai::data_dir(home));
    let _ = util::write_atomic(&timers_file(home), serde_json::to_string(&keep).unwrap_or_default().as_bytes(), 0o600);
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
pub fn set_timer(home: &Path, secs: i64, label: &str) -> Timer {
    let id = format!("t{}", util::now_unix_ms());
    let label = if label.trim().is_empty() { format!("{} timer", mmss(secs)) } else { label.trim().to_string() };
    let t = Timer { id: id.clone(), label: label.clone(), ends: util::now_unix() + secs, ..Default::default() };
    let mut all = timers(home);
    all.push(t.clone());
    save_timers(home, &all);
    if !cfg!(test) {
        // notify-send, then a sound if the desktop has one.
        let script = "notify-send -a 'Local AI' -u critical -i org.discoveryos.LocalAI 'Time is up' \"$1\"; for s in /usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga /usr/share/sounds/freedesktop/stereo/complete.oga; do [ -f \"$s\" ] && exec pw-play \"$s\"; done";
        let _ = Command::new("systemd-run")
            .args(["--user", "--quiet", "--collect", &format!("--unit=discovery-ai-{id}"), &format!("--on-active={secs}s"), "--description=Local AI timer", "/bin/sh", "-c", script, "timer", &label])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    t
}

pub fn cancel_timer(home: &Path, id: &str) {
    let _ = Command::new("systemctl").args(["--user", "stop", &format!("discovery-ai-{id}.timer")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let all: Vec<Timer> = timers(home).into_iter().filter(|t| t.id != id).collect();
    save_timers(home, &all);
}

/// The stopwatch: "start", "stop", "reset" or "read". Gives how long it shows.
pub fn stopwatch(home: &Path, action: &str) -> (i64, bool) {
    let now = util::now_unix();
    let mut all = timers(home);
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
    save_timers(home, &all);
    (shown, running)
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
    fn deleting_a_chat_cancels_only_its_jobs() {
        let h = home("deleted-job-chat");
        let a = add_job(&h, "c1", "first").unwrap();
        let b = add_job(&h, "c2", "second").unwrap();
        localai::delete_chat(&h, "c1");
        assert_eq!(jobs(&h).iter().map(|j| &j.id).collect::<Vec<_>>(), vec![&b.id]);
        assert!(jobs(&h).iter().all(|j| j.id != a.id));
        localai::delete_chat(&h, &fallback_chat_id(&b));
        assert!(jobs(&h).is_empty());
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_saved_overnight_answer_can_finish_its_queue_entry_without_rerunning() {
        let h = home("saved-job-answer");
        let j = add_job(&h, "c1", "first").unwrap();
        let mut chat = Chat::new("", "m", 1);
        chat.id = fallback_chat_id(&j);
        chat.msgs.push(Msg { text: "answer".into(), overnight_job: j.id.clone(), ..Default::default() });
        localai::save_chat(&h, &chat).unwrap();
        let saved = localai::load_chat(&h, &chat.id).unwrap();
        assert!(completed_job(&saved, &j).is_some());
        assert!(!jobs(&h)[0].done);
        let _lock = job_lock(&h).unwrap();
        finish_job(&h, &j, &saved, "").unwrap();
        assert!(jobs(&h)[0].done);
        assert_eq!(jobs(&h)[0].chat, chat.id);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn the_stopwatch_counts_and_timers_are_kept() {
        let h = home("timers");
        let t = set_timer(&h, 300, "Tea");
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
