//! A calendar file: the model says what, when and how often, the app writes
//! it the way calendars read it. A small model asked for a class "every
//! Tuesday but not on February 16" set itself a job instead, or wrote a rule
//! that no calendar takes.

use crate::localai_make as make;
use crate::localai_schedule::{clock, read_time};
use crate::localai_today::{civil_from_days, days_from_civil};
use crate::localai_tools::{Ctx, Outcome};
use serde_json::{json, Value};

pub const TOOL: &str = "make_calendar_file";

const DAYS: [(&str, &str); 7] = [("MO", "Monday"), ("TU", "Tuesday"), ("WE", "Wednesday"), ("TH", "Thursday"), ("FR", "Friday"), ("SA", "Saturday"), ("SU", "Sunday")];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Do they ask for a file that a calendar opens?
pub fn asked(text: &str) -> bool {
    let q = text.to_lowercase();
    let words: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    words.contains(&"ics") || ["calendar file", "calendar invite", "calendar event file", "file for my calendar", "file for the calendar", "file for a calendar", "import into my calendar", "import in my calendar", "open in my calendar"].iter().any(|w| q.contains(w))
}

pub fn offered(ctx: &Ctx) -> bool {
    ctx.chat.msgs.iter().rev().filter(|m| m.user).take(2).any(|m| asked(&m.text)) || ctx.chat.msgs.iter().any(|m| m.files.iter().any(|f| f.ends_with(".ics")))
}

pub fn hint(ask: &str) -> Option<String> {
    asked(ask).then(|| format!("(From the app, not the person: for a calendar file, call {TOOL} once: title, date, start and end, and more_events if there are several. One that comes back every week is one event with repeats, until and not_on. Don't set a job for it, and don't write the .ics yourself.)"))
}

pub fn describe() -> (&'static str, Value) {
    let s = |d: &str| json!({ "type": "string", "description": d });
    let days = |d: &str| json!({ "type": "array", "items": { "type": "string" }, "description": d });
    let mut one = json!({
        "title": s("What it is, like Pottery class"),
        "date": s("The first day, like 2027-01-12"),
        "start": s("Like 6:00 PM; leave out only for a whole day"),
        "end": s("Like 7:30 PM; leave out when they didn't say"),
        "last_day": s("Only for one that goes on for days: its last day"),
        "place": s("Only if they said where"),
        "notes": s("Only if there is more to know"),
        "repeats": { "type": "string", "enum": ["daily", "weekly", "every two weeks", "monthly", "yearly"] },
        "on_days": days("With weekly: the days, like Tuesday"),
        "until": s("With repeats: the last day it may be on"),
        "not_on": days("With repeats: days it is left out"),
        "remind_minutes_before": { "type": "integer" }
    });
    // One event lies open: a small model left the list around it away.
    one["more_events"] = json!({ "type": "array", "items": { "type": "object", "properties": one.clone(), "required": ["title", "date"] }, "description": "Only for several: the second event and the rest, each with the same fields" });
    one["name"] = s("Optional: the file's name, like pottery.ics");
    ("Make a calendar file (.ics) the person opens with their calendar or phone: appointments, birthdays, a class that comes back every week. Give only what they said.", json!({ "type": "object", "properties": one, "required": ["title", "date"] }))
}

/// A day, in days since 1970. One without its year is in `year`.
fn day(t: &str, year: i64) -> Result<i64, String> {
    let n = crate::localai_tables::date(t).or_else(|| crate::localai_tables::date(&format!("{t}, {year}"))).or_else(|| {
        // "Tuesday, January 12, 2027"
        let (w, rest) = t.trim().split_once([',', ' '])?;
        DAYS.iter().any(|d| w.len() > 1 && d.1.to_lowercase().starts_with(&w.to_lowercase())).then(|| crate::localai_tables::date(rest).or_else(|| crate::localai_tables::date(&format!("{rest}, {year}"))))?
    }).ok_or_else(|| format!("\u{201c}{t}\u{201d} isn't a day: write it like 2027-01-12."))?;
    let (y, m, d) = (n / 10_000, (n / 100 % 100) as u32, (n % 100) as u32);
    let at = days_from_civil(y, m, d);
    if civil_from_days(at) != (y, m, d) {
        return Err(format!("There is no {t}."));
    }
    Ok(at)
}

fn compact(n: i64) -> String {
    let (y, m, d) = civil_from_days(n);
    format!("{y:04}{m:02}{d:02}")
}

fn weekday(n: i64) -> usize {
    (n + 3).rem_euclid(7) as usize
}

fn told(n: i64) -> String {
    let (y, m, d) = civil_from_days(n);
    format!("{}, {} {d}, {y}", DAYS[weekday(n)].1, MONTHS[m as usize - 1])
}

fn escaped(t: &str) -> String {
    t.trim().replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace("\r\n", "\\n").replace('\n', "\\n")
}

/// The days it is on, up to so many.
fn days(first: i64, every: &str, on: &[usize], until: Option<i64>, most: usize) -> Vec<i64> {
    let (_, m0, d0) = civil_from_days(first);
    let week = first - weekday(first) as i64;
    (first..=until.unwrap_or(first + 366 * 3)).filter(|n| {
        let (_, m, d) = civil_from_days(*n);
        match every {
            "" => *n == first,
            "daily" => true,
            "weekly" => on.contains(&weekday(*n)),
            "every two weeks" => on.contains(&weekday(*n)) && (n - week).div_euclid(7) % 2 == 0,
            "monthly" => d == d0,
            _ => (m, d) == (m0, d0),
        }
    }).take(most).collect()
}

/// One event, its lines and how to tell of it.
fn event(v: &Value, this_year: i64) -> Result<(String, String), String> {
    let t = |k: &str| v[k].as_str().map(str::trim).filter(|s| !s.is_empty() && !matches!(s.to_lowercase().as_str(), "none" | "null" | "n/a"));
    let title = t("title").ok_or("Every event needs a title.")?;
    let bad = |e: String| format!("{title}: {e}");
    let mut first = day(t("date").ok_or_else(|| bad("the date is missing.".into()))?, this_year).map_err(bad)?;
    let year = civil_from_days(first).0;
    let time = |k: &str| t(k).map(read_time).transpose().map_err(bad);
    let (from, to) = (time("start")?, time("end")?);
    if from.is_none() && to.is_some() {
        return Err(bad("it has an end and no start: give both times.".into()));
    }
    let every = t("repeats").map(str::to_lowercase).unwrap_or_default();
    if !["", "daily", "weekly", "every two weeks", "monthly", "yearly"].contains(&every.as_str()) {
        return Err(bad("repeats is daily, weekly, every two weeks, monthly or yearly.".into()));
    }
    let listed = |k: &str| -> Vec<String> { match &v[k] {
        Value::String(s) if s.trim().starts_with('[') => serde_json::from_str(s).unwrap_or_default(),
        Value::String(s) => s.split(';').map(str::to_string).collect(), v => v.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect() } };
    let mut on: Vec<usize> = listed("on_days").iter().flat_map(|d| crate::localai_schedule::read_days(d)).map(|d| d as usize).filter(|d| *d < 7).collect();
    on.sort_unstable();
    on.dedup();
    let weekly = every == "weekly" || every == "every two weeks";
    if on.is_empty() || !weekly {
        on = vec![weekday(first)];
    }
    // "Every Tuesday from January 1": the first of them is the 5th.
    while !on.contains(&weekday(first)) {
        first += 1;
    }
    let until = t("until").map(|u| day(u, year)).transpose().map_err(bad)?.filter(|_| !every.is_empty());
    if until.is_some_and(|u| u < first) {
        return Err(bad("until is before the first day.".into()));
    }
    let all = days(first, &every, &on, until, 1_500);
    let mut out: Vec<i64> = listed("not_on").iter().filter(|d| !d.trim().is_empty()).map(|d| day(d, year)).collect::<Result<_, _>>().map_err(bad)?;
    if let Some(u) = until {
        // "November to February, not on January 5": the year after.
        out.iter_mut().filter(|d| **d < first).for_each(|d| { let (y, m, n) = civil_from_days(*d); let later = days_from_civil(y + 1, m, n); if later <= u { *d = later } });
    }
    if every.is_empty() {
        out.clear();
    }
    if let Some(d) = out.iter().find(|d| !all.contains(d)) {
        return Err(bad(format!("{} can't be left out, it isn't on that day anyway. Look at the date again.", told(*d))));
    }
    let last = t("last_day").map(|l| day(l, year)).transpose().map_err(bad)?.unwrap_or(first).max(first);
    let stamp = |n: i64, m: u32| format!("{}T{:02}{:02}00", compact(n), m / 60, m % 60);
    let mut l = vec!["BEGIN:VEVENT".to_string(), format!("SUMMARY:{}", escaped(title))];
    match from {
        Some(a) => {
            l.push(format!("DTSTART:{}", stamp(first, a)));
            // Past midnight, or over several days.
            if let Some(b) = to {
                l.push(format!("DTEND:{}", stamp(if last == first && b <= a { first + 1 } else { last }, b)));
            }
        }
        None => {
            l.push(format!("DTSTART;VALUE=DATE:{}", compact(first)));
            l.push(format!("DTEND;VALUE=DATE:{}", compact(last + 1)));
        }
    }
    if !every.is_empty() {
        let mut r = format!("RRULE:FREQ={}", match every.as_str() { "daily" => "DAILY", "weekly" => "WEEKLY", "every two weeks" => "WEEKLY;INTERVAL=2", "monthly" => "MONTHLY", _ => "YEARLY" });
        if weekly {
            r += &format!(";BYDAY={}", on.iter().map(|d| DAYS[*d].0).collect::<Vec<_>>().join(","));
        }
        if let Some(u) = until {
            r += &format!(";UNTIL={}", from.map_or(compact(u), |_| stamp(u, 23 * 60 + 59)));
        }
        l.push(r);
        l.extend(out.iter().map(|d| from.map_or(format!("EXDATE;VALUE=DATE:{}", compact(*d)), |a| format!("EXDATE:{}", stamp(*d, a)))));
    }
    for (k, name) in [("place", "LOCATION"), ("notes", "DESCRIPTION")] {
        l.extend(t(k).map(|x| format!("{name}:{}", escaped(x))));
    }
    if let Some(m) = v["remind_minutes_before"].as_u64().filter(|m| *m > 0 && *m < 50_000) {
        l.extend(["BEGIN:VALARM".into(), "ACTION:DISPLAY".into(), format!("DESCRIPTION:{}", escaped(title)), format!("TRIGGER:-PT{m}M"), "END:VALARM".into()]);
    }
    l.push("END:VEVENT".into());
    let at = match (from, to) {
        (Some(a), Some(b)) => format!(", {} to {}", clock(a), clock(b)),
        (Some(a), None) => format!(" at {}", clock(a)),
        _ if last > first => format!(" to {}", told(last)),
        _ => ", the whole day".into(),
    };
    let kept: Vec<i64> = all.iter().copied().filter(|d| !out.contains(d)).collect();
    let say = if every.is_empty() {
        format!("{title}: {}{at}", told(first))
    } else {
        let ends = if until.is_some() { format!("{} times, the last on {}", kept.len(), told(*kept.last().ok_or_else(|| bad("nothing is left of it.".into()))?)) } else { "without an end".into() };
        format!("{title}: {every}{at}, first on {}, {ends}{}", told(kept[0]), if out.is_empty() { String::new() } else { format!("; not on {}", out.iter().map(|d| told(*d)).collect::<Vec<_>>().join(" and ")) })
    };
    Ok((l.join("\n"), say))
}

pub fn tool(ctx: &Ctx, v: &Value) -> Outcome {
    let err = |e: String| Outcome { result: json!({ "error": e }), words: "Couldn't make the calendar file".into(), file: None };
    let year = civil_from_days(crate::localai_days::today()).0;
    let several = |k: &str| -> Vec<Value> { match &v[k] { Value::Array(a) => a.clone(), Value::Object(_) => vec![v[k].clone()], Value::String(s) => serde_json::from_str(s).unwrap_or_default(), _ => Vec::new() } };
    let mut given: Vec<Value> = Some(v.clone()).filter(|v| v["title"].is_string()).into_iter().collect();
    for e in several("events").into_iter().chain(several("more_events")) {
        // The first one again in the list of the others.
        if !given.iter().any(|g| ["title", "date", "start"].iter().all(|k| g[*k] == e[*k])) {
            given.push(e);
        }
    }
    if given.is_empty() {
        return err("Say what it is in title and when in date.".into());
    }
    let all: Result<Vec<_>, _> = given.iter().map(|e| event(e, year)).collect();
    let all = match all {
        Ok(a) => a,
        Err(e) => return err(format!("{e} Nothing was saved: call {TOOL} again with all the events.")),
    };
    let text = format!("BEGIN:VCALENDAR\n{}\nEND:VCALENDAR", all.iter().map(|e| e.0.as_str()).collect::<Vec<_>>().join("\n"));
    let name = v["name"].as_str().map(str::trim).filter(|n| !n.is_empty()).map(|n| n.trim_end_matches(".ics").to_string()).unwrap_or_else(|| given[0]["title"].as_str().unwrap_or("calendar").trim().to_string());
    match make::save(ctx, &format!("{name}.ics"), &text) {
        Ok(m) => Outcome {
            result: json!({ "saved": true, "file": m.path.file_name().map(|n| n.to_string_lossy().into_owned()), "in_it": all.iter().take(40).map(|e| e.1.clone()).collect::<Vec<_>>(), "note": "The person sees the file under your answer. Say in a sentence or two what is in it, with these days and times, and that opening it adds it to their calendar." }),
            words: format!("Made {}", m.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            file: Some(m.path.display().to_string()),
        },
        Err(e) => err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_every_week_but_one() {
        let (e, say) = event(&json!({ "title": "Pottery, class", "date": "2027-01-12", "start": "6:00 PM", "end": "7:30 PM", "repeats": "weekly", "on_days": ["Tuesday"], "until": "March 30, 2027", "not_on": ["February 16"] }), 2026).unwrap();
        assert_eq!(e, "BEGIN:VEVENT\nSUMMARY:Pottery\\, class\nDTSTART:20270112T180000\nDTEND:20270112T193000\nRRULE:FREQ=WEEKLY;BYDAY=TU;UNTIL=20270330T235900\nEXDATE:20270216T180000\nEND:VEVENT");
        assert_eq!(say, "Pottery, class: weekly, 6:00 PM to 7:30 PM, first on Tuesday, January 12, 2027, 11 times, the last on Tuesday, March 30, 2027; not on Tuesday, February 16, 2027");
        assert_eq!(event(&json!({ "title": "Pottery, class", "date": "2027-01-12", "start": "6:00 PM", "end": "7:30 PM", "repeats": "weekly", "on_days": "[\"Tuesday\"]", "until": "2027-03-30", "not_on": "[\"2027-02-16\"]" }), 2026).unwrap().0, e);
        assert!(event(&json!({ "title": "x", "date": "2027-01-12", "end": "7 PM" }), 2026).unwrap_err().contains("no start"));
        // A day it isn't on, and a day there isn't.
        for (k, v2) in [("not_on", json!(["2027-02-17"])), ("date", json!("2027-02-30")), ("until", json!("2027-01-01"))] {
            let mut v = json!({ "title": "Class", "date": "2027-01-12", "start": "18:00", "repeats": "weekly", "until": "2027-03-30" });
            v[k] = v2;
            assert!(event(&v, 2027).is_err(), "{k}");
        }
    }

    #[test]
    fn other_events() {
        let go = |v: Value| event(&v, 2027).unwrap();
        // From a Friday on, every Monday and Wednesday.
        let (e, say) = go(json!({ "title": "Gym", "date": "Friday, January 1, 2027", "start": "7 AM", "repeats": "weekly", "on_days": ["Monday", "Wednesday"] }));
        assert!(e.contains("DTSTART:20270104T070000\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE\n") && say.ends_with("without an end"), "{e} {say}");
        let (e, _) = go(json!({ "title": "Trip", "date": "2027-05-30", "last_day": "2027-06-02" }));
        assert!(e.contains("DTSTART;VALUE=DATE:20270530\nDTEND;VALUE=DATE:20270603\n"), "{e}");
        let (e, _) = go(json!({ "title": "Party", "date": "2027-12-31", "start": "9 PM", "end": "1 AM", "remind_minutes_before": 60 }));
        assert!(e.contains("DTEND:20280101T010000\n") && e.contains("TRIGGER:-PT60M"), "{e}");
        let (e, _) = go(json!({ "title": "Ana's birthday", "date": "2027-03-04", "repeats": "yearly" }));
        assert!(e.contains("RRULE:FREQ=YEARLY\n"), "{e}");
        // Over the new year.
        let (e, _) = go(json!({ "title": "Choir", "date": "2027-11-02", "start": "7 PM", "repeats": "every two weeks", "until": "2028-02-22", "not_on": ["January 11"] }));
        assert!(e.contains("INTERVAL=2;BYDAY=TU") && e.contains("EXDATE:20280111T190000"), "{e}");
    }

    #[test]
    fn only_for_a_file() {
        for yes in ["Make a calendar file for my class", "an .ics with these dates", "I want a file for my calendar"] {
            assert!(asked(yes), "{yes}");
        }
        for no in ["What's on my calendar?", "Put a list of topics in a file", "Remind me every Tuesday"] {
            assert!(!asked(no), "{no}");
        }
    }
}
