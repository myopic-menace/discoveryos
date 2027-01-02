//! Jobs at set times (build 5.151): "every Friday at 5, write my weekly
//! review". A job runs by itself with the most capable model on this
//! computer, Local AI open or closed, and its answer goes into a chat of its
//! own with a notice.
//!
//! One timer per account wakes at all the times that are set
//! (~/.config/systemd/user/discovery-ai-schedule.timer, written here and
//! only there while a job is set). It starts discovery-ai-schedule.service,
//! which puts what is due on the jobs list (localai_extras) and works
//! through it. Nothing looks at the clock in between.
//!
//! A time that passed while the computer was off or asleep is made up for
//! once, when it is back. Changes a job wants to make still wait as a plan
//! for the person's OK: a job never does them by itself.

use crate::localai::{self, Chat, Msg};
use crate::localai_extras as extras;
use crate::localai_today::{civil_from_days, days_from_civil, days_in_month, local_days, local_unix, weekday};
use crate::util;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const TIMER: &str = "discovery-ai-schedule.timer";
const SERVICE: &str = "discovery-ai-schedule.service";
/// Most jobs one person can set.
pub const MOST: usize = 30;
/// How the answer to such a job is signed (one of localai::JOB_SIGNS).
pub const SIGN: &str = " \u{00b7} scheduled";

/// When a job runs. Exactly one of `days`, `month_day` and `date` is set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct When {
    /// Minutes into the day.
    pub time: u32,
    /// Days of the week, Monday = 0.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub days: Vec<u8>,
    /// Only every other week (5.159): the weeks it runs in are the even (0)
    /// or the odd ones (1), counted from 1970.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every_other: Option<u8>,
    /// Once a month, on this day (the last one in a shorter month).
    #[serde(default)]
    pub month_day: u8,
    /// Only once, on this day (YYYY-MM-DD).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
}

fn is_no(b: &bool) -> bool {
    !b
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: String,
    pub title: String,
    pub task: String,
    pub when: When,
    /// The chat its answers go into ("" until the first one).
    #[serde(default)]
    pub chat: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub on: bool,
    /// Tools it does without: what was off where it was set (from the phone,
    /// commands), so a job is never a way around that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tools_off: Vec<String>,
    /// Set in a chat that had read text somebody else wrote.
    #[serde(default, skip_serializing_if = "is_no")]
    pub outside: bool,
    /// Set, changed or switched on at this moment: only times after it count.
    #[serde(default)]
    pub since: i64,
    /// The last of its times that has been taken care of.
    #[serde(default)]
    pub ran_for: i64,
    /// When it last finished, and what went wrong.
    #[serde(default)]
    pub ran: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn day_of(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    if p.next().is_some() || !(1970..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m as u32) as i64 {
        return None;
    }
    Some(days_from_civil(y, m as u32, d as u32))
}

/// Whole weeks since 1970, a new one each Monday.
fn week_of(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}

impl When {
    /// Every other week from here on, the next of its days included.
    pub fn every_other_week(self, now: i64) -> When {
        let every = When { every_other: None, ..self };
        let first = every.next(now).map(local_days).unwrap_or_else(|| local_days(now));
        When { every_other: Some(week_of(first).rem_euclid(2) as u8), ..every }
    }

    fn on_day(&self, day: i64) -> bool {
        if !self.date.is_empty() {
            return day_of(&self.date) == Some(day);
        }
        if self.month_day > 0 {
            let (y, m, d) = civil_from_days(day);
            return d == (self.month_day as u32).min(days_in_month(y, m));
        }
        self.days.contains(&(weekday(day) as u8)) && self.every_other.is_none_or(|w| week_of(day).rem_euclid(2) == w as i64)
    }

    fn at(&self, day: i64) -> i64 {
        let t = local_unix(day * 86400 + self.time as i64 * 60);
        // The night the clocks go back this time comes twice, and which one
        // the system gives changes from one asking to the next: the job ran
        // twice, or not at all. The first is the timer's.
        let wall = |t: i64| util::fmt_time(t, "%F %H:%M", true);
        if wall(t - 3600) == wall(t) { t - 3600 } else { t }
    }

    /// The next of its times after `now`.
    pub fn next(&self, now: i64) -> Option<i64> {
        let today = local_days(now);
        if !self.date.is_empty() {
            return day_of(&self.date).map(|d| self.at(d)).filter(|t| *t > now);
        }
        (today..today + 63).filter(|d| self.on_day(*d)).map(|d| self.at(d)).find(|t| *t > now)
    }

    /// The last of its times up to `now`.
    pub fn last(&self, now: i64) -> Option<i64> {
        let today = local_days(now);
        if !self.date.is_empty() {
            return day_of(&self.date).map(|d| self.at(d)).filter(|t| *t <= now);
        }
        (0..63).map(|n| today - n).filter(|d| self.on_day(*d)).map(|d| self.at(d)).find(|t| *t <= now)
    }

    pub fn check(&self) -> Result<(), String> {
        if self.time >= 1440 {
            return Err("Say the time like 5 PM or 17:00.".into());
        }
        if !self.date.is_empty() {
            return day_of(&self.date).map(|_| ()).ok_or_else(|| "Write the date like 2027-01-15.".into());
        }
        if self.month_day > 31 || self.month_day == 0 && (self.days.is_empty() || self.days.iter().any(|d| *d > 6)) {
            return Err("Say on which days it should run.".into());
        }
        Ok(())
    }

    /// "Every Friday at 5:00 PM".
    pub fn words(&self) -> String {
        let at = clock(self.time);
        if !self.date.is_empty() {
            let day = day_of(&self.date).map(|d| util::fmt_time(self.at(d), "%A, %B %-d, %Y", true)).unwrap_or_else(|| self.date.clone());
            return format!("Once, on {day} at {at}");
        }
        if self.month_day > 0 {
            let n = self.month_day;
            if n == 31 {
                return format!("On the last day of each month at {at}");
            }
            let th = match n { 1 | 21 | 31 => "st", 2 | 22 => "nd", 3 | 23 => "rd", _ => "th" };
            return format!("On the {n}{th} of each month at {at}");
        }
        let mut d = self.days.clone();
        d.sort();
        d.dedup();
        if self.every_other.is_some() {
            let names: Vec<&str> = d.iter().filter_map(|x| DAYS.get(*x as usize).copied()).collect();
            return match names.split_last() {
                Some((one, [])) => format!("Every other {one} at {at}"),
                Some(_) if d == [0, 1, 2, 3, 4, 5, 6] => format!("Every day of every other week at {at}"),
                Some((last, rest)) => format!("Every other week on {} and {last} at {at}", rest.join(", ")),
                None => format!("At {at}"),
            };
        }
        match d.as_slice() {
            [0, 1, 2, 3, 4, 5, 6] => format!("Every day at {at}"),
            [0, 1, 2, 3, 4] => format!("Every weekday at {at}"),
            [5, 6] => format!("Every weekend day at {at}"),
            _ => {
                let names: Vec<&str> = d.iter().filter_map(|x| DAYS.get(*x as usize).copied()).collect();
                match names.split_last() {
                    Some((last, [])) => format!("Every {last} at {at}"),
                    Some((last, rest)) => format!("Every {} and {last} at {at}", rest.join(", ")),
                    None => format!("At {at}"),
                }
            }
        }
    }

    /// The line for the timer (systemd's calendar format).
    fn calendar(&self) -> String {
        let (h, m) = (self.time / 60, self.time % 60);
        if !self.date.is_empty() {
            return format!("{} {h:02}:{m:02}:00", self.date);
        }
        if self.month_day > 0 {
            // The 30th of February doesn't come: from the 28th on it wakes on
            // each day, and `last` knows which one is meant.
            return if self.month_day > 28 { format!("*-*-28..31 {h:02}:{m:02}:00") } else { format!("*-*-{:02} {h:02}:{m:02}:00", self.month_day) };
        }
        let days: Vec<&str> = (0..7u8).filter(|d| self.days.contains(d)).map(|d| &DAYS[d as usize][..3]).collect();
        format!("{} *-*-* {h:02}:{m:02}:00", days.join(","))
    }
}

/// "5:00 PM".
pub fn clock(minutes: u32) -> String {
    let (h, m) = (minutes / 60 % 24, minutes % 60);
    format!("{}:{m:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" })
}

/// A time as people and models write it: "5 PM", "5:30pm", "17:00", "noon".
pub fn read_time(s: &str) -> Result<u32, String> {
    let bad = || "Say the time like 5 PM or 17:00.".to_string();
    let t: String = s.trim().to_lowercase().chars().filter(|c| !c.is_whitespace() && *c != '.').collect();
    match t.as_str() {
        "noon" | "midday" => return Ok(720),
        "midnight" => return Ok(0),
        _ => {}
    }
    let (num, half) = if let Some(n) = t.strip_suffix("am") { (n, Some(0)) } else if let Some(n) = t.strip_suffix("pm") { (n, Some(12)) } else { (t.as_str(), None) };
    let mut parts = num.split(':');
    let part = |x: Option<&str>| x.filter(|x| !x.is_empty() && x.len() <= 2 && x.chars().all(|c| c.is_ascii_digit())).and_then(|x| x.parse::<u32>().ok());
    let h = part(parts.next()).ok_or_else(bad)?;
    let rest = parts.next();
    let m = match rest { Some(_) => part(rest).ok_or_else(bad)?, None => 0 };
    // "17:00:00"
    if parts.next().is_some_and(|x| part(Some(x)).is_none()) || parts.next().is_some() || m > 59 {
        return Err(bad());
    }
    match half {
        Some(add) if (1..=12).contains(&h) => Ok((h % 12 + add) * 60 + m),
        // "17:00 PM"
        Some(12) if (13..24).contains(&h) => Ok(h * 60 + m),
        Some(_) => Err(bad()),
        None if h > 23 => Err(bad()),
        // "5" could be either.
        None if rest.is_none() && h <= 12 => Err(format!("Is that {h} AM or {h} PM?")),
        None => Ok(h * 60 + m),
    }
}

/// Days as people and models write them: "Friday", "every day", "weekdays",
/// "mon, wed", "Monday to Thursday".
pub fn read_days(s: &str) -> Vec<u8> {
    let t = s.to_lowercase();
    // "every day except Sunday": without this it came on Sundays too.
    for but in [" except", " excluding", " apart from", " but"] {
        let Some((all, rest)) = t.split_once(but) else { continue };
        let named = rest.split(|c: char| !c.is_alphabetic()).find(|w| !matches!(*w, "" | "not" | "for" | "on"));
        if named.is_some_and(|w| !read_days(w).is_empty()) {
            let not = read_days(rest);
            return read_days(all).into_iter().filter(|d| !not.contains(d)).collect();
        }
    }
    let has = |w: &[&str]| w.iter().any(|x| t.contains(x));
    if has(&["every day", "everyday", "daily", "all days", "each day"]) {
        return (0..7).collect();
    }
    // "Every morning on weekdays", "every evening, Mondays and Fridays".
    let some = has(&["weekday", "week day", "workday", "work day", "working day", "weekend"]) || DAYS.iter().any(|d| t.contains(&format!("{}s", d.to_lowercase())));
    if !some && has(&["every morning", "every evening", "every night"]) {
        return (0..7).collect();
    }
    let mut out: Vec<u8> = Vec::new();
    if has(&["weekday", "week day", "workday", "work day", "working day"]) {
        out.extend(0..5);
    }
    if has(&["weekend"]) {
        out.extend([5, 6]);
    }
    let mut from: Option<u8> = None;
    let mut range = false;
    for w in t.replace(['-', '\u{2013}'], " to ").split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty()) {
        let day = DAYS.iter().position(|d| {
            let d = d.to_lowercase();
            w.len() >= 3 && (d.starts_with(w) || w.strip_suffix('s').is_some_and(|w| w.len() >= 3 && d.starts_with(w)))
        });
        match day {
            Some(d) => {
                let d = d as u8;
                if let (true, Some(f)) = (range, from) {
                    let mut x = f;
                    while x != d {
                        x = (x + 1) % 7;
                        out.push(x);
                    }
                } else {
                    out.push(d);
                }
                from = Some(d);
                range = false;
            }
            None => range = matches!(w, "to" | "through" | "until" | "till") && from.is_some(),
        }
    }
    out.sort();
    out.dedup();
    out
}

/// "every other Friday", "every two weeks": the days said to come only every
/// other week (all of them for "week"). Without this such a job would quietly
/// run in every one.
pub fn every_other_days(s: &str) -> Vec<u8> {
    let t = s.to_lowercase();
    let words: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let day = |w: &str| -> Vec<u8> { if matches!(w, "week" | "weeks") { (0..7).collect() } else { read_days(w) } };
    let mut out: Vec<u8> = Vec::new();
    for (i, w) in words.iter().enumerate() {
        let next = |n: usize| words.get(i + n).copied().unwrap_or("");
        out.extend(match *w {
            "biweekly" | "fortnight" | "fortnightly" => (0..7).collect(),
            "alternate" => day(next(1)),
            "every" if matches!(next(1), "other" | "second" | "2nd") => day(next(2)),
            "every" if matches!(next(1), "two" | "2") && next(2) == "weeks" => (0..7).collect(),
            _ => vec![],
        });
    }
    out
}

/// The time in a sentence: "every Friday at 5 PM, remind me".
pub fn said_time(s: &str) -> Option<u32> {
    let words: Vec<&str> = s.split_whitespace().map(|w| w.trim_matches(|c: char| ",;!?()\"".contains(c))).collect();
    let at = words.iter().enumerate().filter(|(_, w)| w.eq_ignore_ascii_case("at")).map(|(i, _)| i + 1);
    at.filter_map(|i| {
        let one = words.get(i)?;
        let two = format!("{one} {}", words.get(i + 1).unwrap_or(&""));
        read_time(two.trim_end_matches('.')).or_else(|_| read_time(one.trim_end_matches('.'))).ok()
    })
    .next()
}

/// A date as people and models write it: "2027-01-15", "January 15",
/// "tomorrow", "next Friday". One without a year is the next such day.
pub fn read_date(s: &str, now: i64) -> Result<String, String> {
    use crate::localai_tools::{date_cmd, date_words};
    let t = s.trim();
    if t.is_empty() {
        return Err("Say on which date, like January 15.".into());
    }
    if day_of(t).is_some() {
        return Ok(t.into());
    }
    let bad = |_| "Write the date like January 15 or 2027-01-15.".to_string();
    // `date` reads "15" as three in the afternoon, and one letter as a time
    // zone: both would quietly be today.
    if t.len() == 1 || t.len() <= 4 && t.chars().all(|c| c.is_ascii_digit()) {
        return Err(bad(String::new()));
    }
    let got = date_cmd(&date_words(t).map_err(bad)?, "%Y-%m-%d").map_err(bad)?;
    let day = day_of(&got).ok_or_else(|| bad(String::new()))?;
    let year_said = t.split(|c: char| !c.is_ascii_digit()).any(|n| n.len() == 4) || t.matches(['/', '-', '.']).count() >= 2;
    let words = t.to_lowercase();
    if day < local_days(now) && !year_said && !words.contains("ago") && !words.contains("yesterday") && !words.contains("last") {
        let (y, m, d) = civil_from_days(day);
        return Ok(format!("{:04}-{m:02}-{:02}", y + 1, d.min(days_in_month(y + 1, m))));
    }
    Ok(got)
}

// ---------------------------------------------------------------- the list

fn file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("schedules.json")
}

pub fn all(home: &Path) -> Vec<Schedule> {
    crate::localai_mend::list(&file(home))
}

/// Change the list. The window and the timer's program both do, so each
/// waits for the other. Of a damaged list every job that can be read stays
/// (5.161: it was left alone, so nothing could be set any more).
fn change<T>(home: &Path, f: impl FnOnce(&mut Vec<Schedule>) -> Result<T, String>) -> Result<T, String> {
    let _turn = crate::localai_mend::turn(&localai::data_dir(home).join("schedules.lock")).map_err(|e| e.to_string())?;
    let mut list: Vec<Schedule> = crate::localai_mend::read_list(&file(home)).map_err(|e| e.to_string())?;
    let before = list.clone();
    let out = f(&mut list)?;
    if list != before {
        util::write_atomic(&file(home), serde_json::to_string_pretty(&list).unwrap_or_default().as_bytes(), 0o600).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// Set a job, or change one (the same id, or without one the same name).
/// Gives the job, and whether it was there before.
pub fn save(home: &Path, id: &str, title: &str, task: &str, when: When, project: &str) -> Result<(Schedule, bool), String> {
    save_from(home, id, title, task, when, project, &[], false)
}

/// The same for one set in a chat, which goes without the tools that are off
/// there. `outside`: that chat had read text somebody else wrote.
#[allow(clippy::too_many_arguments)]
pub fn save_from(home: &Path, id: &str, title: &str, task: &str, when: When, project: &str, tools_off: &[String], outside: bool) -> Result<(Schedule, bool), String> {
    let task = task.trim();
    if task.is_empty() {
        return Err("Say what the job is.".into());
    }
    when.check()?;
    let now = util::now_unix();
    if !when.date.is_empty() && when.next(now).is_none() {
        return Err("That time has already passed.".into());
    }
    let title: String = if title.trim().is_empty() { localai::title_for(task) } else { title.trim().chars().take(60).collect() };
    let out = change(home, |list| {
        let same = |s: &Schedule| if id.is_empty() { s.title.to_lowercase() == title.to_lowercase() } else { s.id == id };
        if let Some(s) = list.iter_mut().find(|s| same(s)) {
            (s.title, s.task, s.when, s.on, s.since) = (title.clone(), task.into(), when, true, now);
            (s.tools_off, s.outside) = (tools_off.to_vec(), outside);
            return Ok((s.clone(), true));
        }
        if list.len() >= MOST {
            return Err(format!("There are {MOST} jobs already. Remove one first."));
        }
        let s = Schedule { id: localai::new_id("s"), title: title.clone(), task: task.into(), when, project: project.into(), on: true, since: now, tools_off: tools_off.to_vec(), outside, ..Default::default() };
        list.push(s.clone());
        Ok((s, false))
    })?;
    set_timer(home)?;
    Ok(out)
}

pub fn switch(home: &Path, id: &str, on: bool) -> Result<(), String> {
    change(home, |list| {
        let Some(s) = list.iter_mut().find(|s| s.id == id) else { return Ok(()) };
        if on && s.when.next(util::now_unix()).is_none() {
            return Err("That time has already passed: change it first.".into());
        }
        // What came by while it was off isn't made up for.
        if on && !s.on {
            s.since = util::now_unix();
        }
        s.on = on;
        Ok(())
    })?;
    set_timer(home)
}

/// Take a job off the list. Its chat stays.
pub fn remove(home: &Path, id: &str) -> Result<(), String> {
    change(home, |list| {
        list.retain(|s| s.id != id);
        Ok(())
    })?;
    // One that waits for its turn goes too; one being worked on finishes.
    let _ = extras::change_jobs(home, |js| js.retain(|j| j.schedule != id || j.done || j.started > 0));
    set_timer(home)
}

/// The one a person or a model means by a name.
pub fn find(home: &Path, name: &str) -> Option<Schedule> {
    let n = name.trim().to_lowercase();
    let list = all(home);
    if n.is_empty() {
        return None;
    }
    if let Some(s) = list.iter().find(|s| s.id == n || s.title.to_lowercase() == n) {
        return Some(s.clone());
    }
    // Part of a name, when only one has it.
    let mut hits = list.iter().filter(|s| s.title.to_lowercase().contains(&n) || n.contains(&s.title.to_lowercase()));
    match (hits.next(), hits.next()) {
        (Some(s), None) => Some(s.clone()),
        _ => None,
    }
}

/// How a job stands, for the list, beside its `words`: "Next: Friday, January 1".
pub fn state(s: &Schedule, now: i64) -> String {
    let next = s.when.next(now).filter(|_| s.on);
    match next {
        Some(t) => format!("Next: {}", day_words(t, now)),
        // Its time has come, and one before it is still being done.
        None if !s.when.date.is_empty() && s.ran == 0 && (s.on || s.ran_for > 0) => "Waiting for its turn".into(),
        None if s.when.date.is_empty() || s.ran == 0 => "Switched off".into(),
        None => "Done".into(),
    }
}

/// "today", "Friday, January 1".
fn day_words(t: i64, now: i64) -> String {
    match local_days(t) - local_days(now) {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        _ => util::fmt_time(t, "%A, %B %-d", true),
    }
}

/// "today at 5:00 PM", "Friday, January 1 at 5:00 PM".
pub fn moment(t: i64, now: i64) -> String {
    format!("{} at {}", day_words(t, now), util::fmt_time(t, "%-I:%M %p", true))
}

// ---------------------------------------------------------------- the timer

fn timer_text(list: &[Schedule], now: i64) -> Option<String> {
    let mut times: Vec<String> = list.iter().filter(|s| s.on).map(|s| format!("OnCalendar={}\n", s.when.calendar())).collect();
    if times.is_empty() {
        return None;
    }
    // The night the clocks go forward an hour is missing, and the system's
    // timer passes over a time in it: a job for that day alone never came.
    let missing = list.iter().filter(|s| s.on).filter_map(|s| s.when.next(now).filter(|t| util::fmt_time(*t, "%H:%M", true) != format!("{:02}:{:02}", s.when.time / 60, s.when.time % 60)));
    times.extend(missing.map(|t| format!("OnCalendar={}\n", util::fmt_time(t, "%Y-%m-%d %H:%M:%S UTC", false))));
    times.sort();
    times.dedup();
    Some(format!(
        "# Written by Local AI from Settings \u{203a} Schedules; changes made here are lost.\n[Unit]\nDescription=DiscoveryOS: the jobs Local AI does at set times\n\n[Timer]\nUnit={SERVICE}\n{}# A time that passed with the computer off is made up for once.\nPersistent=true\nAccuracySec=15s\n\n[Install]\nWantedBy=timers.target\n",
        times.concat()
    ))
}

/// systemd only ever hears about the signed-in person's own home, so a test
/// or a copy elsewhere never sets a real timer.
fn real(home: &Path) -> bool {
    !cfg!(test) && std::env::var_os("HOME").is_some_and(|h| Path::new(&h) == home)
}

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl").arg("--user").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Make the timer match the list: every time that is set, or no timer at all.
pub fn set_timer(home: &Path) -> Result<(), String> {
    let f = home.join(".config/systemd/user").join(TIMER);
    let want = timer_text(&all(home), util::now_unix());
    let there = fs::read_to_string(&f).ok();
    if want == there {
        return Ok(());
    }
    let Some(text) = want else {
        if real(home) {
            systemctl(&["disable", "--now", TIMER]);
        }
        let _ = fs::remove_file(&f);
        if real(home) {
            systemctl(&["daemon-reload"]);
        }
        return Ok(());
    };
    fs::create_dir_all(f.parent().expect("a folder")).map_err(|e| e.to_string())?;
    util::write_atomic(&f, text.as_bytes(), 0o644).map_err(|e| e.to_string())?;
    if real(home) && !(systemctl(&["daemon-reload"]) && systemctl(&["enable", TIMER]) && systemctl(&["restart", TIMER])) {
        // Not taken for set next time: opening Local AI tries again.
        let _ = fs::remove_file(&f);
        return Err("The job is on the list, but its timer couldn't be started. Sign out and in again, then open Local AI.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- doing them

/// Put every job whose time has come on the jobs list. Gives how many.
pub fn queue_due(home: &Path, now: i64) -> usize {
    put_due(home, now).0
}

/// The same, and whether that went well: a full drive leaves jobs whose
/// time has come where they are, to be tried again (5.161: they counted as
/// done, and one for a single day never came). Each is noted as come only
/// once it is on the jobs list: noted before, a power cut in between lost it
/// without a word.
fn put_due(home: &Path, now: i64) -> (usize, bool) {
    let _turn = queue_turn(home);
    let jobs = extras::jobs(home);
    // Or is it the clock of now that is wrong (an empty clock battery)?
    let right = cfg!(test) || Path::new("/run/systemd/timesync/synchronized").exists();
    let came = |s: &mut Schedule, slot: i64| {
        s.ran_for = slot;
        if !s.when.date.is_empty() {
            s.on = false;
        }
    };
    let due = change(home, |list| {
        // One that ran once stays a week, so its answer can be found from the list.
        list.retain(|s| s.when.date.is_empty() || s.on || s.ran == 0 || s.ran > now - 7 * 86400);
        let mut due = Vec::new();
        for s in list.iter_mut().filter(|s| s.on) {
            // Noted by a clock that was years ahead: from now on it counts again.
            for t in [&mut s.since, &mut s.ran_for] {
                if right && *t > now + 86400 {
                    *t = now;
                }
            }
            let Some(slot) = s.when.last(now).filter(|t| *t > s.since && *t > s.ran_for) else { continue };
            // Last time's is still waiting for its turn: that one will do. Or
            // this one is on the list, and only its note didn't come about.
            if jobs.iter().any(|j| j.schedule == s.id && (!j.done || j.slot == slot)) {
                came(s, slot);
            } else {
                due.push((s.clone(), slot));
            }
        }
        Ok(due)
    });
    let Ok(due) = due else { return (0, false) };
    let mut n = 0;
    let mut well = true;
    for (s, slot) in due {
        if queue(home, &s, slot).is_err() {
            well = false;
            continue;
        }
        n += 1;
        well &= change(home, |list| {
            list.iter_mut().filter(|x| x.id == s.id).for_each(|x| came(x, slot));
            Ok(())
        })
        .is_ok();
    }
    (n, well)
}

/// Do a job now, whatever its time.
pub fn run_now(home: &Path, id: &str) -> Result<(), String> {
    let _turn = queue_turn(home);
    let s = all(home).into_iter().find(|s| s.id == id).ok_or("That job isn't there any more.")?;
    if extras::jobs(home).iter().any(|j| !j.done && j.schedule == s.id) {
        return Ok(());
    }
    queue(home, &s, 0)?;
    if real(home) {
        // One that waits ten minutes to try again takes no "start": now is now.
        let waits = util::run(&["systemctl", "--user", "show", "-p", "SubState", "--value", SERVICE]).is_ok_and(|o| o.out.trim() == "auto-restart");
        systemctl(&[if waits { "restart" } else { "start" }, "--no-block", SERVICE]);
    }
    Ok(())
}

/// Seeing that a job isn't on the list yet and putting it there is one thing:
/// the timer's run and the window could both do it, and it ran twice.
fn queue_turn(home: &Path) -> Option<fs::File> {
    crate::localai_mend::turn(&localai::data_dir(home).join("queue.lock")).ok()
}

/// Only with `queue_turn`.
fn queue(home: &Path, s: &Schedule, slot: i64) -> Result<(), String> {
    let now = util::now_unix();
    let mut j = extras::Job { id: localai::new_id("j"), task: s.task.clone(), made: now, title: s.title.clone(), schedule: s.id.clone(), slot, tools_off: s.tools_off.clone(), outside: s.outside, ..Default::default() };
    j.chat = match localai::load_chat(home, &s.chat).filter(|_| !s.chat.is_empty()) {
        Some(c) => c.id,
        None => {
            // Deleted, or the first time. The question shows straight away.
            let mut c = Chat::new(&s.project, "", 2);
            c.title = s.title.clone();
            c.outside = s.outside;
            c.msgs.push(question(&j, now));
            localai::save_chat(home, &c).map_err(|e| e.to_string())?;
            let id = c.id.clone();
            change(home, |list| {
                list.iter_mut().filter(|x| x.id == s.id).for_each(|x| x.chat = id.clone());
                Ok(())
            })?;
            c.id
        }
    };
    extras::change_jobs(home, |js| js.push(j)).map_err(|e| e.to_string())
}

/// What the timer starts: what is due, one after another. False when a job
/// is still waiting (the engine didn't answer), so it is tried again soon.
pub fn run_due(home: &Path) -> (usize, bool) {
    let now = util::now_unix();
    let mut well = put_due(home, now).1;
    let waits = |j: &extras::Job| !j.done && !j.schedule.is_empty();
    if extras::jobs(home).iter().any(waits) && real(home) && !localai::load_prefs(home).offline {
        // Just awake, or just signed in: the internet takes a moment longer,
        // and a job that looks something up would come back with nothing.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !crate::setup::online() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_secs(4));
        }
    }
    let mut n = extras::run_scheduled(home);
    // The timer is deaf while this runs: what came due meanwhile is next.
    while n > 0 {
        let (more, all_put) = put_due(home, util::now_unix());
        well = all_put;
        if more == 0 {
            break;
        }
        let more = extras::run_scheduled(home);
        if more == 0 {
            break;
        }
        n += more;
    }
    // Without a model it can wait for ever, so that is said at once. One that
    // still couldn't be done half a day later is told too, not tried for
    // good; it had its go just now, since the computer may only be awake again.
    let no_model = extras::jobs(home).iter().any(waits) && localai::ollama_up() && !localai::models(home, &localai::load_prefs(home)).iter().any(|m| !m.online);
    let why = if no_model { "There is no model on this computer to do it with. Get one in Local AI \u{203a} Settings \u{203a} Models." } else { "Local AI's engine didn't answer. Restarting the computer usually helps." };
    let late = extras::change_jobs(home, |js| {
        let mut late = Vec::new();
        for j in js.iter_mut().filter(|j| waits(j) && j.started == 0 && (no_model || j.made < now - 12 * 3600)) {
            j.done = true;
            j.error = why.into();
            late.push(j.clone());
        }
        late
    })
    .unwrap_or_default();
    for j in &late {
        finished(home, j, None, Some(why));
    }
    // The next one-off may have been the last of them.
    let _ = set_timer(home);
    (n, well && !extras::jobs(home).iter().any(|j| !j.done && !j.schedule.is_empty()))
}

/// A scheduled job is done, or couldn't be: the list says when and what went
/// wrong, and the person gets a notice. The one place this is told from.
/// `answer` is None when nothing was written, or its chat was deleted.
pub fn finished(home: &Path, j: &extras::Job, answer: Option<&Msg>, error: Option<&str>) {
    let _ = change(home, |list| {
        for s in list.iter_mut().filter(|s| s.id == j.schedule) {
            s.ran = util::now_unix();
            s.error = error.unwrap_or("").into();
            if answer.is_some() {
                s.chat = j.chat.clone();
            }
        }
        Ok(())
    });
    // A change it wants to make waits for the person, never done by itself.
    let plan = crate::localai_actions::pending(home, &j.chat).is_some_and(|p| answer.is_some_and(|a| p.made >= a.at));
    match (error, answer) {
        (Some(e), _) => extras::notify(&format!("{} didn't finish", j.title), e),
        (None, Some(_)) if plan => extras::notify(&format!("{} has something for you to OK", j.title), "Open its chat in Local AI to see the plan."),
        (None, Some(a)) => extras::notify(&format!("{} is ready", j.title), &first_words(a)),
        (None, None) => {}
    }
    // The same on the person's phone, whole, when one is linked.
    let words = match (error, answer) {
        (Some(e), _) => format!("**{} didn't finish**\n\n{e}", j.title),
        (None, Some(a)) => format!("**{}**\n\n{}{}", j.title, a.text, if plan { "\n\nIt has a plan that waits for your OK in Local AI on your computer." } else { "" }),
        (None, None) => return,
    };
    let files: Vec<PathBuf> = answer.into_iter().flat_map(|a| &a.files).map(PathBuf::from).collect();
    crate::localai_phone::tell(home, &j.title, &words, &files);
}

/// The note under the question, so the answer knows which time it is for.
pub fn note(j: &extras::Job, now: i64) -> String {
    if j.slot == 0 {
        return "(A scheduled job, started by hand. Do it once now, fully, without asking anything. When it runs is taken care of.)".into();
    }
    let at = util::fmt_time(j.slot, "%A, %B %-d, %-I:%M %p", true);
    let late = if now - j.slot > 3600 { " It is done later because the computer was off or busy then." } else { "" };
    format!("(A scheduled job, for {at}.{late} Do it once now, fully, without asking anything. When it runs is taken care of.)")
}

/// What stands in the chat as asked.
pub fn question(j: &extras::Job, now: i64) -> Msg {
    Msg { at: now, not_theirs: j.outside, ..Msg::ask(format!("{}\n\n{}", j.task, note(j, now))) }
}

/// What the model reads of the job's chat: the last times it ran and what
/// was said since, not a year of them.
pub fn recent(chat: &mut Chat) {
    const RUNS: usize = 3;
    let runs: Vec<usize> = chat.msgs.iter().enumerate().filter(|(_, m)| !m.user && m.by.ends_with(SIGN)).map(|(i, _)| i).collect();
    if runs.len() < RUNS {
        return;
    }
    let from = runs[runs.len() - (RUNS - 1)];
    let from = from.checked_sub(1).filter(|q| chat.msgs[*q].user).unwrap_or(from);
    chat.msgs.drain(..from);
    chat.summary.clear();
    chat.summary_upto = 0;
}

/// The start of an answer, for its notice.
pub fn first_words(m: &Msg) -> String {
    let plain: String = m.text.lines().map(|l| l.trim_start_matches(['#', '-', '*', '>', ' '])).filter(|l| !l.trim().is_empty()).take(3).collect::<Vec<_>>().join(" ").replace("**", "");
    if plain.chars().count() <= 140 { plain } else { plain.chars().take(138).collect::<String>().trim_end().to_string() + "\u{2026}" }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(n: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("discovery-schedule-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(&h).unwrap();
        h
    }

    fn at(y: i64, m: u32, d: u32, h: i64, min: i64) -> i64 {
        local_unix(days_from_civil(y, m, d) * 86400 + h * 3600 + min * 60)
    }

    /// Ended as the jobs list is written (here by a limit on how big a file
    /// the program this test starts may write): the job still comes.
    #[test]
    fn a_job_cut_off_as_its_time_comes_is_not_lost() {
        let at = |h: &Path| all(h)[0].when.next(util::now_unix()).unwrap() + 5;
        if let Some(h) = std::env::var_os("DISCOVERY_TEST_CUT_JOB").map(PathBuf::from) {
            let most = libc::rlimit { rlim_cur: 50_000, rlim_max: 50_000 };
            // SAFETY: a limit of this program alone.
            unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &most) };
            queue_due(&h, at(&h));
            return;
        }
        let h = std::env::temp_dir().join(format!("discovery-cut-job-{}", std::process::id()));
        fs::create_dir_all(&h).unwrap();
        extras::add_job(&h, "c", &"long ".repeat(20_000)).unwrap();
        save(&h, "", "Weekly", "look", When { time: 600, days: vec![0], ..Default::default() }, "").unwrap();
        let s = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "localai_schedule::tests::a_job_cut_off_as_its_time_comes_is_not_lost"]).env("DISCOVERY_TEST_CUT_JOB", &h).stdout(std::process::Stdio::null()).status().unwrap();
        assert!(!s.success() && extras::jobs(&h).len() == 1, "it was cut off");
        let t = at(&h);
        assert_eq!((queue_due(&h, t), queue_due(&h, t + 60)), (1, 0));
        assert_eq!(extras::jobs(&h).iter().filter(|j| !j.schedule.is_empty()).count(), 1);
        // On the list and done, but the note of it never came about: not twice.
        extras::change_jobs(&h, |js| js.iter_mut().for_each(|j| j.done = true)).unwrap();
        change(&h, |l| {
            l[0].ran_for = 0;
            Ok(())
        })
        .unwrap();
        assert_eq!((queue_due(&h, t + 60), all(&h)[0].ran_for > 0), (0, true));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn the_time_in_a_sentence() {
        assert_eq!(said_time("Every other Friday at 5 PM, remind me it's payday."), Some(1020));
        assert_eq!(said_time("Look at the news at 7:30am."), Some(450));
        assert_eq!(said_time("every day at noon"), Some(720));
        assert_eq!(said_time("Meet at 5 on Friday"), None, "morning or evening isn't said");
        assert_eq!(said_time("Look at it"), None);
    }

    #[test]
    fn times_and_days_are_read_as_people_write_them() {
        for (s, want) in [("5 PM", 1020), ("5pm", 1020), ("5:30 p.m.", 1050), ("17:00", 1020), ("17:00:00", 1020), ("12 am", 0), ("12pm", 720), ("noon", 720), ("08:05", 485), ("17:00 PM", 1020), ("0:00", 0)] {
            assert_eq!(read_time(s), Ok(want), "{s}");
        }
        assert!(read_time("5").unwrap_err().contains("AM or"));
        for s in ["", "soon", "25:00", "5:75", "13 am", "5:0:0:0", "-5:00", "5:"] {
            assert!(read_time(s).is_err(), "{s}");
        }
        assert_eq!(read_days("Friday"), [4]);
        assert_eq!(read_days("every Friday"), [4]);
        assert_eq!(read_days("Mondays and Thursdays"), [0, 3]);
        assert_eq!(read_days("mon, wed, fri"), [0, 2, 4]);
        assert_eq!(read_days("Monday to Thursday"), [0, 1, 2, 3]);
        assert_eq!(read_days("fri-mon"), [0, 4, 5, 6]);
        assert_eq!(read_days("weekdays"), [0, 1, 2, 3, 4]);
        assert_eq!(read_days("weekends"), [5, 6]);
        assert_eq!(read_days("daily").len(), 7);
        assert_eq!((read_days("every morning").len(), read_days("Every morning on weekdays"), read_days("every evening, Mondays and Fridays")), (7, vec![0, 1, 2, 3, 4], vec![0, 4]));
        assert!(read_days("every month").is_empty() && read_days("every two hours").is_empty() && read_days("s").is_empty());
    }

    #[test]
    fn the_next_and_the_last_time_are_right() {
        // 1 January 2027 is a Friday.
        let fri = When { time: 1020, days: vec![4], ..Default::default() };
        let noon = at(2027, 1, 1, 12, 0);
        assert_eq!(fri.next(noon), Some(at(2027, 1, 1, 17, 0)));
        assert_eq!(fri.last(noon), Some(at(2026, 12, 25, 17, 0)));
        assert_eq!(fri.next(at(2027, 1, 1, 17, 0)), Some(at(2027, 1, 8, 17, 0)));
        assert_eq!(fri.last(at(2027, 1, 1, 17, 0)), Some(at(2027, 1, 1, 17, 0)));
        assert_eq!(fri.words(), "Every Friday at 5:00 PM");
        assert_eq!(fri.calendar(), "Fri *-*-* 17:00:00");
        let last = When { time: 540, month_day: 31, ..Default::default() };
        assert_eq!(last.next(at(2027, 2, 3, 0, 0)), Some(at(2027, 2, 28, 9, 0)));
        assert_eq!(last.last(at(2027, 2, 3, 0, 0)), Some(at(2027, 1, 31, 9, 0)));
        assert_eq!(last.words(), "On the last day of each month at 9:00 AM");
        assert_eq!(When { time: 0, month_day: 22, ..Default::default() }.words(), "On the 22nd of each month at 12:00 AM");
        let once = When { time: 720, date: "2027-01-02".into(), ..Default::default() };
        assert_eq!((once.next(noon), once.last(noon)), (Some(at(2027, 1, 2, 12, 0)), None));
        assert_eq!(once.last(at(2027, 5, 1, 0, 0)), Some(at(2027, 1, 2, 12, 0)));
        assert_eq!(once.words(), "Once, on Saturday, January 2, 2027 at 12:00 PM");
        // Every other week, the next of its days first, over the new year too.
        let pay = fri.clone().every_other_week(noon);
        assert_eq!(pay.next(noon), Some(at(2027, 1, 1, 17, 0)));
        assert_eq!(pay.next(at(2027, 1, 1, 17, 0)), Some(at(2027, 1, 15, 17, 0)));
        assert_eq!((pay.last(at(2027, 1, 9, 0, 0)), pay.last(at(2027, 1, 15, 17, 0))), (Some(at(2027, 1, 1, 17, 0)), Some(at(2027, 1, 15, 17, 0))));
        assert_eq!(fri.clone().every_other_week(at(2027, 1, 1, 18, 0)).next(noon), Some(at(2027, 1, 8, 17, 0)));
        assert_eq!((pay.words().as_str(), pay.calendar().as_str()), ("Every other Friday at 5:00 PM", "Fri *-*-* 17:00:00"));
        assert_eq!(When { days: vec![0, 3], ..pay }.words(), "Every other week on Monday and Thursday at 5:00 PM");
        for (s, want) in [("every other Friday", vec![4]), ("Every second week", (0..7).collect()), ("every two weeks on Friday", (0..7).collect()), ("biweekly", (0..7).collect()), ("alternate Fridays", vec![4]), ("Mondays, and every other fri", vec![4])] {
            assert_eq!(every_other_days(s), want, "{s}");
        }
        for s in ["every Friday", "every other day", "every two days", "every other month", "the other week", "every other thing"] {
            assert!(every_other_days(s).is_empty(), "{s}");
        }
        for (said, days) in [
            ("every day except Sunday", vec![0, 1, 2, 3, 4, 5]),
            ("weekdays, but not on Fridays", vec![0, 1, 2, 3]),
            ("daily except weekends", vec![0, 1, 2, 3, 4]),
            ("Monday to Friday except Tuesday and Thursday", vec![0, 2, 4]),
            ("every day but Monday", vec![1, 2, 3, 4, 5, 6]),
            ("every Friday, all news except sports on Sunday", vec![4, 6]),
            ("every Monday, but short", vec![0]),
        ] {
            assert_eq!(read_days(said), days, "{said}");
        }
        assert_eq!(read_date("2027-01-15", noon).unwrap(), "2027-01-15");
        assert_eq!(read_date("January 15 2028", noon).unwrap(), "2028-01-15");
        let (y, m, d) = civil_from_days(local_days(util::now_unix()) - 40);
        let month = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][m as usize - 1];
        let next = read_date(&format!("{month} {d}"), util::now_unix()).unwrap();
        assert!(next > util::fmt_time(util::now_unix(), "%Y-%m-%d", true), "{y}: {next}");
        // `date` takes "15" for three in the afternoon today.
        for odd in ["15", "2027", " 3 ", "a"] {
            assert!(read_date(odd, noon).is_err(), "{odd}");
        }
        assert!(read_date("20270115", noon).is_ok());
        assert!(read_date("whenever", noon).is_err() && read_date("", noon).is_err());
        assert!(When { date: "2027-02-30".into(), ..Default::default() }.check().is_err() && When::default().check().is_err());
        assert_eq!(When { time: 480, days: vec![4, 0, 2], ..Default::default() }.words(), "Every Monday, Wednesday and Friday at 8:00 AM");
    }

    #[test]
    fn a_job_is_queued_once_for_its_time_and_made_up_for_once() {
        let h = home("due");
        let (s, there) = save(&h, "", "Weekly review", "Write my weekly review", When { time: 1020, days: vec![4], ..Default::default() }, "p1").unwrap();
        assert!(!there);
        let first = s.when.next(util::now_unix()).unwrap();
        assert_eq!(queue_due(&h, first - 1), 0, "not before its time");
        // Three weeks away: once, for the last of them.
        let back = first + 21 * 86400 + 7200;
        assert_eq!(queue_due(&h, back), 1);
        assert_eq!(queue_due(&h, back + 60), 0, "not twice");
        let js = extras::jobs(&h);
        assert_eq!((js.len(), js[0].schedule.as_str(), js[0].slot), (1, s.id.as_str(), s.when.last(back).unwrap()));
        assert!(note(&js[0], back).contains("done later"));
        let c = localai::load_chat(&h, &js[0].chat).unwrap();
        assert_eq!((c.title.as_str(), c.project.as_str()), ("Weekly review", "p1"));
        // The next week, with last week's still waiting: one is enough.
        assert_eq!(queue_due(&h, back + 7 * 86400), 0);
        assert_eq!(extras::jobs(&h).len(), 1);
        // Done, then the next one goes into the same chat.
        extras::change_jobs(&h, |js| js[0].done = true).unwrap();
        assert_eq!(queue_due(&h, back + 14 * 86400), 1);
        assert_eq!(extras::jobs(&h).iter().find(|j| !j.done).unwrap().chat, c.id);
        // Switched off, nothing; on again, the time in between isn't made up for.
        switch(&h, &s.id, false).unwrap();
        assert!(!h.join(".config/systemd/user").join(TIMER).exists());
        assert_eq!(queue_due(&h, back + 60 * 86400), 0);
        // Removed, the one that waited goes too.
        remove(&h, &s.id).unwrap();
        assert!(all(&h).is_empty() && !extras::jobs(&h).iter().any(|j| !j.done));
        let _ = fs::remove_dir_all(&h);
    }

    /// The timer's run and Run now, or two presses, at the same moment.
    #[test]
    fn a_job_pressed_from_two_places_at_once_runs_once() {
        let h = home("twice-at-once");
        let (s, _) = save_from(&h, "", "Poem", "Write a poem", When { time: 1020, days: vec![4], ..Default::default() }, "", &[], false).unwrap();
        for _ in 0..30 {
            extras::change_jobs(&h, |js| js.clear()).unwrap();
            let all = std::sync::Barrier::new(6);
            std::thread::scope(|t| {
                for _ in 0..6 {
                    t.spawn(|| { all.wait(); run_now(&h, &s.id).unwrap() });
                }
            });
            assert_eq!(extras::jobs(&h).len(), 1);
        }
        assert_eq!(localai::list_chats(&h).len(), 1, "and there is one chat for it");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_job_for_once_ends_by_itself_and_the_same_name_changes_a_job() {
        let h = home("once");
        let tomorrow = util::fmt_time(util::now_unix() + 86400, "%Y-%m-%d", true);
        let (s, _) = save(&h, "", "Prices", "Look up prices", When { time: 720, date: tomorrow.clone(), ..Default::default() }, "").unwrap();
        let t = s.when.next(util::now_unix()).unwrap();
        assert!(fs::read_to_string(h.join(".config/systemd/user").join(TIMER)).unwrap().contains(&format!("OnCalendar={tomorrow} 12:00:00\n")));
        assert_eq!(queue_due(&h, t + 5), 1);
        assert!(!all(&h)[0].on);
        let j = extras::jobs(&h).remove(0);
        finished(&h, &j, None, None);
        assert_eq!(state(&all(&h)[0], t + 60), "Done");
        // Said again with other words: the same job, on again.
        let (n, there) = save(&h, "", "prices", "Look up fuel prices", When { time: 480, days: vec![0], ..Default::default() }, "").unwrap();
        assert!(there && n.id == s.id && n.on && all(&h).len() == 1);
        assert_eq!(find(&h, "price").unwrap().id, s.id);
        assert!(save(&h, "", "Old", "x", When { time: 0, date: "2020-01-01".into(), ..Default::default() }, "").unwrap_err().contains("passed"));
        // A list nothing can be read of is kept beside the new one.
        fs::write(file(&h), "{ not a list").unwrap();
        save(&h, "", "New", "x", When { time: 0, days: vec![0], ..Default::default() }, "").unwrap();
        assert_eq!(fs::read_to_string(file(&h).with_extension("json.damaged")).unwrap(), "{ not a list");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_job_that_could_not_be_put_on_the_list_is_not_taken_for_done() {
        let h = home("full");
        let now = util::now_unix();
        let (s, _) = save(&h, "", "Once", "look", When { time: 720, date: util::fmt_time(now + 86400, "%Y-%m-%d", true), ..Default::default() }, "").unwrap();
        let at = s.when.next(now).unwrap() + 5;
        // Its chat can't be written, as on a full drive.
        let chats = localai::data_dir(&h).join("chats");
        let _ = fs::remove_dir_all(&chats);
        fs::write(&chats, "").unwrap();
        assert_eq!(queue_due(&h, at), 0);
        assert!(all(&h)[0].on, "still to be done");
        fs::remove_file(&chats).unwrap();
        assert_eq!(queue_due(&h, at + 600), 1);
        assert_eq!(queue_due(&h, at + 700), 0);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_clock_that_was_wrong_once_does_not_stop_a_job_for_years() {
        let h = home("clock");
        let now = util::now_unix();
        save(&h, "", "News", "news", When { time: 480, days: vec![0, 1, 2, 3, 4, 5, 6], ..Default::default() }, "").unwrap();
        change(&h, |l| {
            l[0].since = now + 5 * 365 * 86400;
            l[0].ran_for = now + 6 * 365 * 86400;
            Ok(())
        })
        .unwrap();
        // Right again: not done at once for a time that has passed, then every day.
        assert_eq!(queue_due(&h, now), 0);
        assert_eq!(queue_due(&h, now + 86400), 1);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn only_the_last_runs_are_read_again() {
        let mut c = Chat::default();
        for n in 0..5 {
            c.msgs.push(Msg::ask(format!("q{n}")));
            c.msgs.push(Msg { text: format!("a{n}"), by: format!("M 7B{SIGN}"), ..Default::default() });
            c.msgs.push(Msg::ask(format!("shorter {n}")));
            c.msgs.push(Msg { text: "ok".into(), by: "M 7B".into(), ..Default::default() });
        }
        c.msgs.push(Msg::ask("q5"));
        recent(&mut c);
        assert_eq!(c.msgs[0].text, "q3");
        assert_eq!(c.msgs.last().unwrap().text, "q5");
    }

    #[test]
    fn the_same_answer_two_weeks_running_is_kept_twice() {
        let week = |n: i64| [Msg { at: n, ..Msg::ask("Anything new?") }, Msg { text: "Nothing new.".into(), at: n, by: format!("M 7B{SIGN}"), ..Default::default() }];
        let mut open = Chat { msgs: week(100).to_vec(), ..Default::default() };
        let saved = Chat { msgs: [week(100), week(200)].concat(), ..Default::default() };
        assert!(localai::take_in_jobs(&mut open, &saved, false));
        assert_eq!(open.msgs, saved.msgs);
        assert!(!localai::take_in_jobs(&mut open, &saved, false));
    }

    /// With a real model behind Ollama: DISCOVERY_REAL_MODEL=qwen3.5:4b.
    #[test]
    #[ignore = "asks a real model"]
    fn a_real_model_sets_a_job_does_it_and_writes_a_skill() {
        let h = home("real");
        let id = std::env::var("DISCOVERY_REAL_MODEL").unwrap();
        let prefs = localai::Prefs::default();
        let model = localai::models(&h, &prefs).into_iter().find(|m| m.id == id).expect("the model");
        let ask = |q: &str| {
            let chat = Chat { msgs: vec![Msg::ask(q)], ..Chat::new("", &id, 1) };
            let req = localai::Request { home: h.clone(), chat, model: model.clone(), carry_on: false };
            let mut out = String::new();
            localai::run(&req, &std::sync::Arc::new(false.into()), &mut |e| match e {
                localai::Event::Text(t) => out.push_str(&t),
                localai::Event::Tool(t) => println!("  tool {}: {}", t.name, t.words),
                localai::Event::Done(Some(e)) => println!("  error {e}"),
                _ => {}
            });
            println!("> {q}\n{out}\n");
        };
        ask("Every Friday at 5, write a short poem about the weekend");
        ask("Which jobs have I set?");
        ask("On weekdays at 7:30 in the morning give me one odd fact about birds");
        for s in all(&h) {
            println!("{} | {} | {}", s.title, s.when.words(), s.task);
        }
        assert!(all(&h).iter().any(|s| s.when == When { time: 1020, days: vec![4], ..Default::default() }));
        let s = all(&h).into_iter().find(|s| s.when.days == [4]).unwrap();
        run_now(&h, &s.id).unwrap();
        assert_eq!(run_due(&h), (1, true));
        run_now(&h, &s.id).unwrap();
        assert_eq!(run_due(&h), (1, true));
        let c = localai::load_chat(&h, &all(&h).into_iter().find(|x| x.id == s.id).unwrap().chat).unwrap();
        c.msgs.iter().for_each(|m| println!("[{}] {}", if m.user { "asked" } else { m.by.as_str() }, m.text));
        assert_eq!((c.msgs.len(), all(&h).len()), (4, 2), "asked and answered twice, and it set no job of its own");
        let t = |n: &str, w: &str| localai::ToolNote { name: n.into(), words: w.into(), ..Default::default() };
        let job = Chat {
            msgs: vec![
                Msg::ask("Compare my last two phone bills and tell me what went up"),
                Msg { text: "The total went from $41.20 to $58.90. Data roaming was new.".into(), tools: vec![t("search_my_files", "Searched your files for phone bill"), t("read_file", "Read Bills/phone-nov.pdf"), t("read_file", "Read Bills/phone-dec.pdf"), t("calculate", "Worked out 58.90-41.20")], ..Default::default() },
                Msg::ask("Put it in a table, only the lines that changed, biggest first, and save it as a spreadsheet"),
                Msg { text: "Saved: three lines changed.".into(), tools: vec![t("calculate", "Worked out 3 differences"), t("save_file", "Made phone-changes.xlsx")], files: vec!["/x/phone-changes.xlsx".into()], ..Default::default() },
            ],
            ..Default::default()
        };
        assert!(crate::localai_skills::worth_saving(&job, &prefs));
        let d = crate::localai_skills::draft(&h, &model, &job, &false.into()).unwrap();
        println!("{}\n{}\n{}", d.name, d.when, d.steps);
        let _ = fs::remove_dir_all(&h);
    }

    /// The nights the clocks change, in the zone `clocks_that_change` sets.
    #[test]
    #[ignore = "started by clocks_that_change, in a zone of its own"]
    fn clocks_that_change_there() {
        assert_eq!(util::fmt_time(1_825_565_400, "%H:%M", true), "01:30");
        // 1:30 comes twice on November 7: the first one is meant, as the
        // timer has it, whatever was asked about before.
        let night = When { time: 90, date: "2027-11-07".into(), ..Default::default() };
        for before in ["2027-01-01", "2027-07-01"] {
            for _ in 0..3 {
                When { time: 0, date: before.into(), ..Default::default() }.last(i64::MAX);
                assert_eq!(night.next(1_825_400_000), Some(1_825_565_400), "after {before}");
            }
        }
        // 2:30 doesn't come on March 14: the timer is told the moment itself.
        let job = |when: When| Schedule { on: true, when, ..Default::default() };
        let gap = When { time: 150, date: "2027-03-14".into(), ..Default::default() };
        let t = gap.next(1_804_900_000).unwrap();
        let line = format!("OnCalendar={}\n", util::fmt_time(t, "%Y-%m-%d %H:%M:%S UTC", false));
        assert!(timer_text(&[job(gap)], 1_804_900_000).unwrap().contains(&line), "{line}");
        let daily = When { time: 150, days: (0..7).collect(), ..Default::default() };
        assert!(timer_text(&[job(daily.clone())], t - 20 * 3600).unwrap().contains(&line));
        assert!(!timer_text(&[job(daily)], t).unwrap().contains("UTC"));
    }

    #[test]
    fn clocks_that_change() {
        if !Path::new("/usr/share/zoneinfo/America/New_York").exists() {
            return;
        }
        let me = std::env::current_exe().unwrap();
        let o = Command::new(me).args(["--ignored", "--exact", "localai_schedule::tests::clocks_that_change_there"]).env("TZ", "America/New_York").output().unwrap();
        let said = String::from_utf8_lossy(&o.stdout).to_string();
        assert!(o.status.success() && said.contains("1 passed"), "{said}{}", String::from_utf8_lossy(&o.stderr));
    }
}
