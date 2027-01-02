//! The days a question names, with their weekdays. Models are sure of a
//! weekday and wrong: a plan for "January 4 to 10" began on a Friday when it
//! was a Monday.

use crate::localai_today::{civil_from_days, days_from_civil};

const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

/// Most days told of.
const MOST: usize = 14;

fn month(w: &str) -> Option<u32> {
    // "may" and "march" are words of their own: a number beside it decides.
    let w = w.trim_end_matches('.');
    (w.len() >= 3).then(|| MONTHS.iter().position(|m| *m == w || m[..3] == *w || w == "sept" && *m == "september")).flatten().map(|i| i as u32 + 1)
}

fn day(w: &str) -> Option<u32> {
    let w = ["st", "nd", "rd", "th", "."].iter().find_map(|e| w.strip_suffix(e)).unwrap_or(w);
    (w.len() <= 2).then(|| w.parse().ok()).flatten().filter(|d| (1..=31).contains(d))
}

fn year(w: &str) -> Option<i64> {
    (w.len() == 4).then(|| w.parse().ok()).flatten().filter(|y| (1900..2200).contains(y))
}

/// A day that there is.
fn count(y: i64, m: u32, d: u32) -> Option<i64> {
    let n = days_from_civil(y, m, d);
    (civil_from_days(n) == (y, m, d)).then_some(n)
}

type Span = (u32, u32, u32, u32, Option<i64>);

/// The days a text names: month and day of the first and the last of each,
/// with the year if it was said.
fn spans(text: &str) -> Vec<Span> {
    let low = text.to_lowercase().replace(['\u{2013}', '\u{2014}'], "-").replace('-', " - ");
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || ",;:()?!\"/".contains(c)).filter(|x| !x.is_empty()).collect();
    let at = |i: usize| w.get(i).copied().unwrap_or("");
    let to = |x: &str| matches!(x, "-" | "to" | "until" | "till" | "through");
    let mut found: Vec<Span> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        // 2027-01-04
        if let (Some(y), "-", Some(m), "-", Some(d)) = (year(at(i)), at(i + 1), day(at(i + 2)).filter(|m| *m <= 12), at(i + 3), day(at(i + 4))) {
            found.push((m, d, m, d, Some(y)));
            i += 5;
            continue;
        }
        // January 4, January 4 to 10, January 30 to February 2
        if let (Some(m), Some(d)) = (month(at(i)), day(at(i + 1))) {
            let (mut m2, mut d2, mut next) = (m, d, i + 2);
            if to(at(next)) {
                if let (Some(a), Some(b)) = (month(at(next + 1)), day(at(next + 2))) {
                    (m2, d2, next) = (a, b, next + 3);
                } else if let Some(b) = day(at(next + 1)).filter(|b| *b > d && month(at(next + 2)).is_none()) {
                    (d2, next) = (b, next + 2);
                }
            }
            found.push((m, d, m2, d2, year(at(next))));
            i = next;
            continue;
        }
        // 4 January, 4 to 10 January, 4th of January
        if let Some(d) = day(at(i)) {
            let (mut d2, mut next) = (d, i + 1);
            if let Some(b) = day(at(next + 1)).filter(|b| to(at(next)) && *b > d) {
                (d2, next) = (b, next + 2);
            }
            if at(next) == "of" {
                next += 1;
            }
            if let Some(m) = month(at(next)) {
                // "the 5 may be too few"
                if at(next) != "may" || year(at(next + 1)).is_some() || at(i).len() > 2 || matches!(at(i.wrapping_sub(1)), "on" | "the" | "from" | "by" | "until" | "before" | "after" | "since") && !matches!(at(next + 1), "be" | "not" | "have") {
                    found.push((m, d, m, d2, year(at(next + 1))));
                    i = next + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    found
}

/// Today, in days since 1970.
pub fn today() -> i64 {
    let p = |f: &str| crate::util::fmt_time(crate::util::now_unix(), f, true).parse().unwrap_or(0);
    days_from_civil(p("%Y"), p("%m") as u32, p("%d") as u32)
}

/// The same day some months later; the 31st becomes the last of a short month.
fn months_on(day: i64, months: i64) -> i64 {
    let (y, m, d) = civil_from_days(day);
    let n = y * 12 + m as i64 - 1 + months;
    let (y, m) = (n.div_euclid(12), n.rem_euclid(12) as u32 + 1);
    (1..=d).rev().find_map(|d| count(y, m, d)).unwrap_or(day)
}

/// "Is it still under warranty?" beside a receipt with the day it was bought
/// and "3 years": when that ends, by the calendar. Small models were months
/// off, each time another number of them (5.180).
pub fn runs_out(ask: &str, text: &str, today: i64) -> Option<String> {
    let q = ask.to_lowercase();
    if text.len() > 20_000 || !["warrant", "guarant", "expire", "run out", "runs out", "until when", "till when", "how long", "valid", "still ", "covered", "when does", "when do ", "when is", " end"].iter().any(|w| q.contains(w)) {
        return None;
    }
    let (mut from, mut long): (Vec<i64>, Vec<(i64, String)>) = (Vec::new(), Vec::new());
    for line in text.lines().filter(|l| l.len() < 1_000) {
        let low = line.to_lowercase();
        let has = |all: &[&str]| all.iter().any(|w| low.contains(w));
        if has(&["bought", "purchase", "order", "date", "from", "issue", "start", "begin", "began", "signed", "since", "deliver", "install", "sold"]) && !has(&["born", "birth"]) {
            from.extend(spans(line).into_iter().filter_map(|(m, d, _, _, y)| count(y?, m, d)));
        }
        if has(&["warrant", "guarant", "valid", "covered", "good for", "runs for", "lasts", "subscription", "term of"]) {
            let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
            for p in w.windows(2) {
                const COUNT: [&str; 10] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten"];
                let n = p[0].parse::<i64>().ok().or_else(|| COUNT.iter().position(|c| *c == p[0]).map(|i| i as i64 + 1)).filter(|n| (1..=60).contains(n));
                let each = match p[1] { "year" | "years" => 12, "month" | "months" => 1, _ => continue };
                if let Some(n) = n {
                    long.push((n * each, format!("{n} {}{}", if each == 12 { "year" } else { "month" }, if n == 1 { "" } else { "s" })));
                }
            }
        }
    }
    from.sort();
    from.dedup();
    long.sort();
    long.dedup();
    if from.is_empty() || long.is_empty() || from.len() * long.len() > 4 {
        return None;
    }
    let all: Vec<String> = from.iter().flat_map(|f| long.iter().map(move |(n, w)| (*f, *n, w))).map(|(f, n, w)| {
        let end = months_on(f, n);
        format!("{w} from {} is {}{}", date(f), date(end), away(end - today))
    }).collect();
    Some(format!("(By the calendar: {}. The app counted this exactly: give these dates.)", all.join("; ")))
}

fn date(n: i64) -> String {
    let (y, m, d) = civil_from_days(n);
    let name = MONTHS[m as usize - 1];
    format!("{} {d}, {y}", name[..1].to_uppercase() + &name[1..])
}

/// "From Friday 6 PM until Sunday 8 PM": how long that is, in hours.
pub fn stay(text: &str) -> Option<String> {
    if text.len() > 2_000 {
        return None;
    }
    let low = text.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace("noon", "12 pm").replace("midnight", "12 am");
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || ",;()?!".contains(c)).map(|w| w.trim_end_matches('.')).filter(|w| !w.is_empty() && !["at", "the", "morning", "evening", "night", "afternoon"].contains(w)).collect();
    let weekday = |x: &str| DAYS.iter().position(|d| d.to_lowercase() == x);
    let clock = |i: usize| -> Option<u32> {
        let x = w.get(i)?;
        let next = w.get(i + 1).copied().unwrap_or("");
        let (x, half) = match ["am", "pm"].iter().find(|h| x.len() > 2 && x.ends_with(**h)) {
            Some(h) => (&x[..x.len() - 2], *h),
            None => (*x, if ["am", "pm"].contains(&next) { next } else { "" }),
        };
        let (h, m) = x.split_once(':').unwrap_or((x, if half.is_empty() { "no" } else { "00" }));
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        if h > 23 || m > 59 || !half.is_empty() && !(1..=12).contains(&h) {
            return None;
        }
        Some(match half { "pm" => h % 12 + 12, "am" => h % 12, _ => h } * 60 + m)
    };
    let at: Vec<(usize, usize, u32)> = (0..w.len()).filter_map(|i| Some((i, weekday(w[i])?, clock(i + 1)?))).collect();
    let [(i, d1, t1), (j, d2, t2)] = at[..] else { return None };
    if j - i > 5 || !w[i + 1..j].iter().any(|x| ["to", "until", "till", "through", "-"].contains(x)) {
        return None;
    }
    let days = (d2 + 7 - d1) % 7;
    let minutes = (days * 1440) as i64 + t2 as i64 - t1 as i64;
    let minutes = if minutes <= 0 { minutes + 7 * 1440 } else { minutes };
    Some(format!("(By the clock: from {} to {} is {} hours{}. Say that number, and compare it with any limit before you say whether it is too long.)", DAYS[d1], DAYS[d2], minutes / 60, if minutes % 60 > 0 { format!(" and {} minutes", minutes % 60) } else { String::new() }))
}

/// A plan for 4 weeks that has a row for three of them: the days on which
/// the missing ones begin. None when it isn't written by those days.
pub fn weeks_missing(ask: &str, plan: &str, today: i64) -> Option<String> {
    let told = named(ask, today)?;
    let begin: Vec<&str> = told.split_once("weeks begin on ")?.1.split_once(['.', ';'])?.0.split(", ").collect();
    let low = plan.to_lowercase();
    let there = |day: &str| {
        let Some((name, d)) = day.split_once(' ') else { return true };
        let (name, m) = (name.to_lowercase(), month(&name.to_lowercase()).unwrap_or(0));
        let d2: u32 = d.parse().unwrap_or(0);
        [format!("{name} {d}"), format!("{} {d}", &name[..3]), format!("{}. {d}", &name[..3]), format!("{d} {}", &name[..3]), format!("{d}. {}", &name[..3]), format!("{m}/{d}"), format!("{m:02}/{d2:02}"), format!("-{m:02}-{d2:02}"), format!("{d2:02}.{m:02}."), format!("{d}.{m}.")].iter().any(|w| {
            low.match_indices(w.as_str()).any(|(i, _)| !low[i + w.len()..].starts_with(|c: char| c.is_ascii_digit()) && !(w.starts_with(|c: char| c.is_ascii_digit()) && low[..i].ends_with(|c: char| c.is_ascii_digit())))
        })
    };
    let gone: Vec<&str> = begin.iter().copied().filter(|d| !there(d)).collect();
    (!gone.is_empty() && begin.len() - gone.len() >= 2).then(|| format!("They asked for {} weeks, and the one that begins on {} isn't in it. Put it in, in the same way as the others.", begin.len(), gone.join(" and the one on ")))
}

#[test]
fn a_week_of_the_plan_is_missing() {
    let now = count(2027, 1, 2).unwrap();
    let ask = "Make a spreadsheet with a cleaning plan for the next 4 weeks, starting on Monday, January 4. Ana, Ben and Cleo take turns.";
    let plan = "Date Range,Cleaner\nJan 4-10,Ana\nJan 11-17,Ben\nJan 18-24,Cleo\n";
    assert!(weeks_missing(ask, plan, now).unwrap().contains("begins on January 25 isn't"));
    for ok in [format!("{plan}Jan 25-31,Ana\n"), format!("{plan}Jan 25\u{2013}31,Ana\n"), "Week,Who\n1,Ana\n2,Ben\n3,Cleo\n".into(), "2027-01-04,a\n2027-01-11,b\n2027-01-18,c\n2027-01-25,d\n".into(), "1/4,a\n1/11,b\n1/18,c\n1/25,d\n".into(), "01/04/2027,a\n01/11/2027,b\n01/18/2027,c\n01/25/2027,d\n".into()] {
        assert!(weeks_missing(ask, &ok, now).is_none(), "{ok}");
    }
    assert!(weeks_missing("Make a plan for January 4", plan, now).is_none());
}

/// "(Monday 4 January 2027, ...)" for the days in `text`; `today` is counted
/// in days since 1970. A date without a year is the nearest one. None when
/// it names no day, or so many that it is a list and not a question.
pub fn named(text: &str, today: i64) -> Option<String> {
    if text.len() > 2_000 {
        return None;
    }
    let low = text.to_lowercase();
    let found = spans(text);
    if found.is_empty() {
        if let Some((name, n)) = holiday(&low, today) {
            let (y, m, d) = civil_from_days(n);
            let month = MONTHS[m as usize - 1];
            return Some(format!("(By the calendar: {name} is {}, {}{} {d}, {y}{}. The app counted these days exactly: give these numbers.)", DAYS[(n + 3).rem_euclid(7) as usize], month[..1].to_uppercase(), &month[1..], away(n - today)));
        }
    }
    let past = low.split(|c: char| !c.is_alphanumeric()).any(|x| matches!(x, "was" | "were" | "did" | "had" | "last" | "ago" | "since"));
    let mut days: Vec<i64> = Vec::new();
    for (m, d, m2, d2, y) in found {
        let near = |y: i64| count(y, m, d);
        let this = civil_from_days(today).0;
        let Some(first) = (match y {
            Some(y) => near(y),
            None if low.contains("this year") => near(this),
            None if low.contains("next year") => near(this + 1),
            None if low.contains("last year") => near(this - 1),
            // People ask about what is to come: on January 2 "July 4" was
            // taken for the last one, a day nearer (5.181).
            None => [this - 1, this, this + 1].into_iter().filter_map(near).min_by_key(|n| if *n < today && !past { (today - n) * 2 } else { (n - today).abs() }),
        }) else { continue };
        let y = civil_from_days(first).0;
        let last = count(if m2 < m { y + 1 } else { y }, m2, d2).unwrap_or(first);
        // A week or a holiday day by day, something longer by its ends.
        let all: Vec<i64> = if (0..MOST as i64).contains(&(last - first)) { (first..=last).collect() } else { vec![first, last] };
        days.extend(all.into_iter().filter(|n| !days.contains(n)).collect::<Vec<_>>());
    }
    if days.is_empty() || days.len() > MOST {
        return None;
    }
    // "How many days until May 1": counted in the head it came out one short.
    let how_long = ["how many days", "how many weeks", "how many nights", "how many sleeps", "how long", "days until", "days till", "days since", "weeks until", "weeks since", "countdown", "count down", "how far away", "how far off"].iter().any(|w| low.contains(w));
    let between = match (days.iter().min(), days.iter().max()) {
        (Some(a), Some(b)) if how_long && a != b => format!("; from the first of these to the last is {}", spell(b - a)),
        _ => String::new(),
    };
    // "A plan for the next 4 weeks, starting on January 4": a small model
    // left the dates out, or counted them wrong.
    let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let weeks = w.iter().zip(w.iter().skip(1)).find(|(_, b)| **b == "weeks").and_then(|(a, _)| a.parse::<i64>().ok().or_else(|| ["two", "three", "four", "five", "six", "seven", "eight"].iter().position(|x| x == a).map(|i| i as i64 + 2))).filter(|n| (2..=12).contains(n));
    let weeks = match (weeks, &days[..]) {
        (Some(n), [d]) if w.iter().any(|x| ["plan", "schedule", "rota", "calendar", "turns", "table", "spreadsheet"].contains(x)) && w.iter().any(|x| ["starting", "start", "starts", "beginning", "begin", "from"].contains(x)) => {
            let all: Vec<String> = (0..n).map(|i| { let (_, m, d) = civil_from_days(d + 7 * i); let name = MONTHS[m as usize - 1]; format!("{} {d}", name[..1].to_uppercase() + &name[1..]) }).collect();
            format!("; the {n} weeks begin on {}", all.join(", "))
        }
        _ => String::new(),
    };
    let words: Vec<String> = days.iter().map(|n| {
        let (y, m, d) = civil_from_days(*n);
        let name = MONTHS[m as usize - 1];
        format!("{} is {} {d}, {y}{}", DAYS[(n + 3).rem_euclid(7) as usize], name[..1].to_uppercase() + &name[1..], if how_long { away(n - today) } else { String::new() })
    }).collect();
    // "I have weekends only": models called a Tuesday a Saturday.
    let weekends = match days.iter().max() {
        Some(last) if low.contains("weekend") && (1..=92).contains(&(last - today)) => {
            let all: Vec<String> = (today..*last).filter(|n| (n + 3).rem_euclid(7) == 5 && *n + 1 < *last).map(|n| {
                let (_, m, d) = civil_from_days(n);
                let (_, m2, d2) = civil_from_days(n + 1);
                let name = |m: u32| { let n = MONTHS[m as usize - 1]; n[..1].to_uppercase() + &n[1..] };
                format!("Saturday, {} {d} and Sunday, {} {d2}", name(m), name(m2))
            }).collect();
            if all.is_empty() { "; no whole weekend is left before it".into() } else { format!("; the weekends before it are {}", all.join("; ")) }
        }
        _ => String::new(),
    };
    let exact = if how_long { " The app counted these days exactly: give these numbers." } else { "" };
    Some(format!("(By the calendar: {}{between}{weeks}{weekends}.{exact})", words.join("; ")))
}

/// The next one of a holiday the question asks the day of, or how long it is
/// until then: "How long until Christmas?" got 34 days on January 2 (5.181).
fn holiday(low: &str, today: i64) -> Option<(&'static str, i64)> {
    let low = low.replace('\u{2019}', "'");
    if !["how long", "how many", "until", "till", "when is", "when's", "what day", "what date", "how far"].iter().any(|a| low.contains(a)) || low.len() > 120 {
        return None;
    }
    // The n-th of a weekday (0 is Monday) in a month; 0 for its last.
    let nth = |y: i64, m: u32, day: i64, n: i64| {
        if n == 0 {
            let end = count(y, m, 31).or_else(|| count(y, m, 30))?;
            return Some(end - (end + 3 - day).rem_euclid(7));
        }
        let first = count(y, m, 1)?;
        Some(first + (day - (first + 3)).rem_euclid(7) + (n - 1) * 7)
    };
    let easter = |y: i64| {
        let (a, b, c) = (y % 19, y / 100, y % 100);
        let h = (19 * a + b - b / 4 - (b - (b + 8) / 25 + 1) / 3 + 15) % 30;
        let l = (32 + 2 * (b % 4) + 2 * (c / 4) - h - c % 4) % 7;
        let m = (a + 11 * h + 22 * l) / 451;
        let x = h + l - 7 * m + 114;
        count(y, (x / 31) as u32, (x % 31 + 1) as u32)
    };
    type On<'a> = &'a dyn Fn(i64) -> Option<i64>;
    let all: [(&str, &'static str, On); 14] = [
        ("christmas eve", "Christmas Eve", &|y| count(y, 12, 24)),
        ("christmas", "Christmas Day", &|y| count(y, 12, 25)),
        ("new year's eve", "New Year's Eve", &|y| count(y, 12, 31)),
        ("new year", "New Year's Day", &|y| count(y, 1, 1)),
        ("halloween", "Halloween", &|y| count(y, 10, 31)),
        ("valentine", "Valentine's Day", &|y| count(y, 2, 14)),
        ("independence day", "Independence Day", &|y| count(y, 7, 4)),
        ("thanksgiving", "Thanksgiving", &|y| nth(y, 11, 3, 4)),
        ("mother's day", "Mother's Day", &|y| nth(y, 5, 6, 2)),
        ("father's day", "Father's Day", &|y| nth(y, 6, 6, 3)),
        ("memorial day", "Memorial Day", &|y| nth(y, 5, 0, 0)),
        ("labor day", "Labor Day", &|y| nth(y, 9, 0, 1)),
        ("easter", "Easter Sunday", &easter),
        ("st. patrick's day", "St. Patrick's Day", &|y| count(y, 3, 17)),
    ];
    let (_, name, on) = all.into_iter().find(|h| low.contains(h.0))?;
    let this = civil_from_days(today).0;
    [this, this + 1].into_iter().filter_map(on).find(|n| *n >= today).map(|n| (name, n))
}

/// "Spell necessary for me": its letters, which a small model got wrong or
/// took for a question about the word (5.181).
pub fn spelled(text: &str) -> Option<String> {
    let t = text.trim().trim_end_matches(['?', '.', '!']).to_lowercase();
    let t = t.trim_end_matches(" please").trim_end_matches(" for me").trim_end_matches(" please");
    let w = ["how do you spell ", "how do i spell ", "how is ", "can you spell ", "could you spell ", "please spell ", "spell "].iter().find_map(|a| t.strip_prefix(a))?;
    let w = if t.starts_with("how is ") { w.strip_suffix(" spelled")? } else { w };
    let w = w.trim_start_matches("the word ").trim_matches(['"', '\'', '\u{201c}', '\u{201d}']);
    if !(2..=30).contains(&w.chars().count()) || !w.chars().all(char::is_alphabetic) || matches!(w, "it" | "that" | "this" | "check") {
        return None;
    }
    let letters: Vec<String> = w.chars().map(|c| c.to_uppercase().collect()).collect();
    Some(format!("(They want the letters of the word. It is spelled {}.)", letters.join("-")))
}

/// A short spoken question the calendar or the alphabet answers for certain.
/// Given the right day, a small model that doesn't think still said another.
pub fn told(text: &str, today: i64) -> Option<String> {
    let low = text.to_lowercase().replace('\u{2019}', "'");
    if text.split_whitespace().count() > 9 || [" and ", " or ", " if ", "last "].iter().any(|w| low.contains(w)) {
        return None;
    }
    if let Some(s) = spelled(text) {
        let letters = s.trim_end_matches(".)").rsplit(' ').next()?;
        let word = letters.replace('-', "").to_lowercase();
        return Some(format!("{}{} is spelled {}.", word[..1].to_uppercase(), &word[1..], letters.replace('-', ", "))).filter(|_| word.is_ascii());
    }
    if !["how long until", "how long till", "how long is it until", "how long is it till", "how many days until", "how many days till", "how many days is it", "when is", "when's", "what day is", "what date is"].iter().any(|a| low.starts_with(a)) || low.contains("how many days a") {
        return None;
    }
    let (name, n) = holiday(&low, today)?;
    let (y, m, d) = civil_from_days(n);
    let month = MONTHS[m as usize - 1];
    let on = format!("{}, {}{} {d}{}", DAYS[(n + 3).rem_euclid(7) as usize], month[..1].to_uppercase(), &month[1..], if y == civil_from_days(today).0 { String::new() } else { format!(", {y}") });
    Some(match n - today {
        0 => format!("{name} is today."),
        1 => format!("{name} is tomorrow, {on}."),
        days if low.starts_with("how") => format!("{days} days. {name} is on {on}."),
        days => format!("{name} is on {on}. That's {days} days from today."),
    })
}

/// "120 days (that is 17 weeks and 1 day)".
fn spell(n: i64) -> String {
    let s = |n: i64, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    match (n / 7, n % 7) {
        (0, _) => s(n, "day"),
        (w, 0) => format!("{} (that is {})", s(n, "day"), s(w, "week")),
        (w, d) => format!("{} (that is {} and {})", s(n, "day"), s(w, "week"), s(d, "day")),
    }
}

fn away(n: i64) -> String {
    match n {
        0 => ", which is today".into(),
        n if n > 0 => format!(", {} from today", spell(n)),
        n => format!(", {} ago", spell(-n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_days_a_question_names_get_their_weekdays() {
        let now = days_from_civil(2027, 1, 1);
        let n = |t: &str| named(t, now).unwrap_or_default();
        assert_eq!(n("Is January 4, 2027 a holiday?"), "(By the calendar: Monday is January 4, 2027.)");
        assert_eq!(n("Plan my week, January 4 to 10, 2027.").matches(" is ").count(), 7);
        assert!(n("Plan my week, January 4\u{2013}10").ends_with("Sunday is January 10, 2027.)"));
        // Without a year: the nearest.
        assert!(n("We met on December 20").contains("Sunday is December 20, 2026"));
        for (q, day) in [("What day of the week is the 4th of July this year?", "Sunday is July 4, 2027"), ("What day is July 4?", "Sunday is July 4, 2027"), ("What day was July 4?", "Saturday is July 4, 2026"), ("What day is March 3 next year?", "Friday is March 3, 2028")] {
            assert!(n(q).contains(day), "{q} {}", n(q));
        }
        assert!(n("the 3rd of March").contains("Wednesday is March 3, 2027"));
        assert!(n("from Jan. 30 to Feb. 2").contains("Saturday is January 30, 2027") && n("from Jan. 30 to Feb. 2").contains("Tuesday is February 2, 2027"));
        assert!(n("30 December to 2 January").contains("December 30, 2026"));
        assert!(n("born 2000-02-29").contains("Tuesday is February 29, 2000"));
        assert!(n("by 5 May at the latest").contains("Wednesday is May 5, 2027"));
        assert_eq!(n("How many days until May 1, 2027?"), "(By the calendar: Saturday is May 1, 2027, 120 days (that is 17 weeks and 1 day) from today. The app counted these days exactly: give these numbers.)");
        assert!(n("before Saturday, January 16, 2027. I have weekends only").ends_with("; the weekends before it are Saturday, January 2 and Sunday, January 3; Saturday, January 9 and Sunday, January 10.)"));
        assert!(n("How long since December 31?").contains("2026, 1 day ago"));
        assert!(n("How many days from March 3 to March 20, 2027").contains("2 weeks and 3 days"), "{}", n("How many days from March 3 to March 20, 2027"));
        assert!(n("Make a cleaning plan for the next 4 weeks, starting on Monday, January 4.").ends_with("; the 4 weeks begin on January 4, January 11, January 18, January 25.)"));
        assert!(!n("We were away for 4 weeks from January 4").contains("begin on"));
        // From June to September: only its ends.
        assert_eq!(n("closed June 1 to September 1").matches(" is ").count(), 2);
        for no in ["5 may be too few", "the 5 may not fit", "I march 3 miles"[..7].as_ref(), "February 30, 2027", "version 4.10", "3 apples", "", "in January", "2027", "page 12 - 14"] {
            assert_eq!(named(no, now), None, "{no}");
        }
        assert!(named(&"January 4, 2027. ".repeat(200), now).is_none());
    }

    #[test]
    fn when_a_warranty_ends_is_counted() {
        let now = days_from_civil(2027, 1, 2);
        let r = "RECEIPT\nDishwasher, $649.00\nBought on 12 April 2024\nThe maker's warranty runs for 3 years from the day of purchase.\nReturns within 30 days.";
        assert_eq!(runs_out("Is my dishwasher still under warranty?", r, now).unwrap(), "(By the calendar: 3 years from April 12, 2024 is April 12, 2027, 100 days (that is 14 weeks and 2 days) from today. The app counted this exactly: give these dates.)");
        assert!(runs_out("When does the guarantee end?", "Order date: 2026-01-31\nTwo-year guarantee, battery one month guarantee", now).unwrap().contains("February 28, 2026, 308 days"));
        assert_eq!(runs_out("What did the dishwasher cost?", r, now), None);
        assert_eq!(runs_out("Is it still valid?", "Born on 3 May 1990. Valid for 10 years.", now), None);
    }

    #[test]
    fn how_long_a_stay_is() {
        assert_eq!(stay("From Friday 6 PM until Sunday 8 PM, is that too long?").unwrap(), "(By the clock: from Friday to Sunday is 50 hours. Say that number, and compare it with any limit before you say whether it is too long.)");
        assert_eq!(stay("parked Monday at 22:30 to Tuesday 07:15").unwrap(), "(By the clock: from Monday to Tuesday is 8 hours and 45 minutes. Say that number, and compare it with any limit before you say whether it is too long.)");
        for no in ["Friday and Sunday", "We meet Friday 6 PM", "Friday 6 PM or Sunday 8 PM?", ""] {
            assert_eq!(stay(no), None, "{no}");
        }
    }

    #[test]
    fn holidays_and_letters() {
        let now = days_from_civil(2027, 1, 2);
        let n = |t: &str| named(t, now).unwrap_or_default();
        for (q, a) in [("How long until Christmas?", "Christmas Day is Saturday, December 25, 2027, 357 days"), ("When is Thanksgiving?", "Thursday, November 25, 2027"), ("How many days till Halloween", "Sunday, October 31, 2027"), ("When is Easter this year?", "Sunday, March 28, 2027"), ("What day is Mother\u{2019}s Day?", "Sunday, May 9, 2027"), ("When is Memorial Day?", "Monday, May 31, 2027"), ("When's Labor Day?", "Monday, September 6, 2027"), ("How long until New Year's?", "Saturday, January 1, 2028")] {
            assert!(n(q).contains(a), "{q} {}", n(q));
        }
        assert_eq!(named("What should I cook for Christmas?", now), None);
        for (q, a) in [("How long until Christmas?", "357 days. Christmas Day is on Saturday, December 25."), ("When is Easter this year?", "Easter Sunday is on Sunday, March 28. That's 85 days from today."), ("Spell necessary for me.", "Necessary is spelled N, E, C, E, S, S, A, R, Y.")] {
            assert_eq!(told(q, now).as_deref(), Some(a));
        }
        for q in ["How long until Christmas if I skip weekends?", "When is the Christmas dinner at my sister's and who comes along?", "What should I cook for Christmas?", "When is my dentist appointment?"] {
            assert_eq!(told(q, now), None, "{q}");
        }
        assert!(spelled("Spell necessary for me.").unwrap().contains("N-E-C-E-S-S-A-R-Y"));
        assert!(spelled("How is rhythm spelled?").unwrap().contains("R-H-Y-T-H-M"));
        for no in ["Spell check this letter", "How is the weather?", "Spell it", "How do you spell two words", ""] {
            assert_eq!(spelled(no), None, "{no}");
        }
    }

    #[test]
    fn odd_text_is_no_trouble() {
        let bits = ["January", "31", "-", "to", "2027", "may", "0", "99", "é", "Dec.", "of", "th", "1st", ",", "30", "9999", "until"];
        let mut x = 7usize;
        for _ in 0..20_000 {
            let t: Vec<&str> = (0..8).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); bits[(x >> 33) % bits.len()] }).collect();
            let _ = (named(&t.join(" "), 20_000), stay(&t.join(" ")), runs_out("until when is it valid", &format!("valid {} years from {}", x % 70, t.join(" ")), 20_000));
        }
    }
}
