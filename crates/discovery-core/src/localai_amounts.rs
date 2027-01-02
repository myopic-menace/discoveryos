//! Sums a question asks for in plain words, worked out by the app and sent
//! along with it: a recipe for more people, a tip split three ways, a price
//! with a discount and tax. Small models scale all lines but one, or split
//! the tip and leave the dinner out.

use crate::localai_read::number;

const NUMBERS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];

/// "6", "six"
fn count(w: &str) -> Option<f64> {
    NUMBERS.iter().position(|n| *n == w).map(|n| n as f64).or_else(|| w.parse::<u32>().ok().map(f64::from)).filter(|n| (1.0..=500.0).contains(n))
}

/// Two places at most, and none that say nothing.
fn short(n: f64) -> String {
    let s = format!("{n:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn bare(t: &str) -> Vec<String> {
    t.to_lowercase().split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '?' | '!' | ';' | '"' | '/' | '-')).map(|w| w.trim_matches(['.', ',', ':', '\'']).to_string()).filter(|w| !w.is_empty()).collect()
}

/// An amount at the start of a line, and how many bytes it takes: "400",
/// "1.5", "1/2", "1 1/2", "1½".
fn amount(t: &str) -> Option<(f64, usize)> {
    const PARTS: [(char, f64); 8] = [('\u{bd}', 0.5), ('\u{bc}', 0.25), ('\u{be}', 0.75), ('\u{2153}', 1.0 / 3.0), ('\u{2154}', 2.0 / 3.0), ('\u{215b}', 0.125), ('\u{215c}', 0.375), ('\u{215d}', 0.625)];
    let part = |t: &str| t.chars().next().and_then(|c| PARTS.iter().find(|p| p.0 == c).map(|p| (p.1, c.len_utf8())));
    if let Some(p) = part(t) {
        return Some(p);
    }
    let end = t.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ',')).unwrap_or(t.len());
    let mut digits = t[..end].trim_end_matches(['.', ',']);
    // "1,000 g" and "1,5 dl"; anything else with a comma ends before it.
    let n: f64 = match digits.split_once(',') {
        Some((a, b)) if b.len() == 3 && a != "0" && !b.contains('.') => format!("{a}{b}").parse().ok()?,
        Some((a, b)) if b.len() < 3 && !b.contains([',', '.']) => format!("{a}.{b}").parse().ok()?,
        Some((a, _)) => {
            digits = a;
            a.parse().ok()?
        }
        None => digits.parse().ok()?,
    };
    let rest = &t[digits.len()..];
    let whole = !digits.contains(['.', ',']);
    let over = |r: &str| -> Option<(f64, usize)> {
        let r = r.strip_prefix('/')?;
        let e = r.find(|c: char| !c.is_ascii_digit()).unwrap_or(r.len());
        r[..e].parse::<f64>().ok().filter(|d| *d > 0.0).map(|d| (d, e + 1))
    };
    if let Some((d, l)) = over(rest).filter(|_| whole) {
        return Some((n / d, digits.len() + l));
    }
    let gap = rest.len() - rest.trim_start_matches(' ').len();
    let after = &rest[gap..];
    if let Some((p, l)) = part(after).filter(|_| whole && gap < 2) {
        return Some((n + p, digits.len() + gap + l));
    }
    if gap == 1 && whole {
        let e = after.find(|c: char| !c.is_ascii_digit()).unwrap_or(after.len());
        if let (Ok(a), Some((d, l))) = (after[..e].parse::<f64>(), over(&after[e..])) {
            return Some((n + a / d, digits.len() + 1 + e + l));
        }
    }
    Some((n, digits.len()))
}

/// For how many a recipe is, and for how many it is wanted: what each
/// amount is to be multiplied with, in words and as a number.
fn times(ask: &str, body: &str) -> Option<(f64, String)> {
    let w = bare(ask.split("\n\n").next().unwrap_or(ask));
    let has = |x: &[&str]| w.iter().any(|w| x.contains(&w.as_str()));
    // Every number of people, and whether it is the recipe's own.
    let found = |w: &[String]| -> Vec<(f64, bool)> {
        let at = |i: usize| w.get(i).map_or("", |x| x.as_str());
        (0..w.len()).filter_map(|i| {
            let n = count(at(i))?;
            let before = if i > 0 { at(i - 1) } else { "" };
            let people = ["people", "persons", "servings", "serving", "portions", "guests", "of", "eaters"].contains(&at(i + 1)) && (at(i + 1) != "of" || at(i + 2) == "us");
            let from = i.saturating_sub(4);
            let own = ["serves", "makes", "servings", "serving", "from", "yields"].contains(&before) || before == "for" && w[from..i].iter().any(|x| ["recipe", "is", "it's", "meant", "serves", "written", "ingredients"].contains(&x.as_str())) && !w[from..i].iter().any(|x| ["make", "cook", "cooking", "need", "want", "scale", "i'm", "we're", "i"].contains(&x.as_str()));
            // "for 20 minutes", "for 2 days"
            let else_ = ["minutes", "min", "mins", "hours", "hour", "days", "weeks", "dollars", "euros", "cups", "g", "ml", "kg"].contains(&at(i + 1));
            (!else_ && (people || own || ["for", "to"].contains(&before))).then_some((n, own))
        }).collect()
    };
    let mine = found(&w);
    let base = mine.iter().find(|x| x.1).map(|x| x.0).or_else(|| (ask != body).then(|| {
        let b = bare(body.get(..body.floor_char_boundary(600)).unwrap_or(body));
        found(&b).iter().find(|x| x.1).map(|x| x.0)
    }).flatten());
    // "For 3 or for 5?"
    if w.windows(3).any(|p| p[0] == "or" && (count(&p[1]).is_some() || p[1] == "for" && count(&p[2]).is_some())) {
        return None;
    }
    let mut wanted: Vec<f64> = mine.iter().filter(|x| !x.1).map(|x| x.0).collect();
    // "A recipe for 2 people ... What is it for 4?"
    if let ([a, b], true) = (&mine[..], wanted.is_empty()) {
        wanted.extend((a.0 != b.0).then_some(b.0));
    }
    if let (Some(b), [n]) = (base, &wanted[..]) {
        return (*n != b).then(|| (n / b, format!("for {} instead of {}", short(*n), short(b))));
    }
    if !wanted.is_empty() {
        return None;
    }
    if has(&["double", "doubled", "twice"]) {
        Some((2.0, "doubled".into()))
    } else if has(&["triple", "tripled"]) {
        Some((3.0, "times three".into()))
    } else if has(&["halve", "halved", "half"]) {
        Some((0.5, "halved".into()))
    } else {
        None
    }
}

const UNITS: [&str; 22] = ["g", "gram", "grams", "kg", "ml", "l", "dl", "liter", "liters", "oz", "ounce", "ounces", "lb", "lbs", "pound", "pounds", "cup", "cups", "tbsp", "tsp", "stick", "sticks"];

/// The lines of a recipe in `body` for as many as `ask` wants it for.
pub fn recipe(ask: &str, body: &str) -> Option<String> {
    let low = ask.to_lowercase();
    if body.len() > 20_000 || !["recipe", "cook", "serves", "servings", "ingredients", "bake", "baking", "portions"].iter().any(|w| low.contains(w)) {
        return None;
    }
    let (by, how) = times(ask, body)?;
    // All in one sentence: "for 4 people: 250 g flour, 500 ml milk".
    let body = &plain_numbers(body);
    let inline: String = body.replace([',', ';', ':'], "\n").replace(". ", "\n").replace(" and ", "\n");
    let mut out = scaled(body, by);
    if out.len() < 2 && !body.contains(',') {
        return None;
    }
    if out.len() < 2 {
        out = scaled(&inline, by);
    }
    if !(2..=60).contains(&out.len()) {
        return None;
    }
    Some(format!("(Worked out by the app, exactly, {how}, each amount times {}: {}. Use these amounts and don't work them out again.)", short(by), out.join("; ")))
}

/// "What do I need for 6 people then?", and the recipe stands in something
/// they wrote before.
pub fn recipe_before(ask: &str, said: &[&str]) -> Option<String> {
    let low = ask.to_lowercase();
    if !["people", "servings", "persons", "guests"].iter().any(|w| low.contains(w)) {
        return None;
    }
    said.iter().rev().find(|t| t.to_lowercase().contains("recipe")).and_then(|t| recipe(&format!("{ask} (recipe)"), t))
}

/// "1,000 g" as 1000 and "1,5 l" as 1.5: a comma inside a number.
fn plain_numbers(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let mut out = String::with_capacity(t.len());
    for (i, x) in c.iter().enumerate() {
        if *x == ',' && i > 0 && digit(i - 1) && digit(i + 1) {
            if !(digit(i + 2) && digit(i + 3) && !digit(i + 4)) {
                out.push('.');
            }
        } else {
            out.push(*x);
        }
    }
    out
}

/// Every line that begins with an amount, times `by`.
fn scaled(body: &str, by: f64) -> Vec<String> {
    let mut out = Vec::new();
    for l in body.lines() {
        let l = l.trim().trim_start_matches(['-', '*', '\u{2022}', ' ']);
        if l.chars().count() > 80 {
            continue;
        }
        let Some((n, e)) = amount(l) else { continue };
        let mut rest = &l[e..];
        // "1. Heat the oven", "190 °C", "30 minutes", "4 servings"
        let next = rest.trim_start().to_lowercase();
        if n <= 0.0 || rest.starts_with(['.', ')', ':']) || rest.trim().is_empty() || ["\u{b0}", "min", "hour", "serving", "people", "person", "portion", "degrees", "%"].iter().any(|w| next.starts_with(w)) {
            continue;
        }
        let mut now = short(n * by);
        // "2-3 cloves"
        let to = rest.trim_start().strip_prefix(['-', '\u{2013}']).or_else(|| rest.strip_prefix(" to ")).map(str::trim_start).and_then(|r| amount(r).map(|(n, e)| (n, &r[e..])));
        if let Some((m, r)) = to {
            now = format!("{now} to {}", short(m * by));
            rest = r;
        }
        // "400 g (14 oz)": the same once more, and it wouldn't be.
        let rest = match rest.split_once('(').and_then(|(a, b)| Some((a, b, b.split_once(')')?))) {
            Some((unit, twice, (_, end))) if UNITS.contains(&unit.trim().to_lowercase().trim_end_matches('.')) && twice.trim_start().starts_with(|c: char| c.is_ascii_digit()) => format!("{}{end}", unit.trim_end()),
            _ => rest.to_string(),
        };
        out.push(format!("{now}{}", rest.trim_end_matches(['.', '?'])));
    }
    out
}

/// A tip, a discount or a tax on the one price a question names, and what
/// each pays. None when it isn't plain which percent is what.
pub fn till(ask: &str) -> Option<String> {
    let w = bare(ask);
    if w.len() > 80 || !ask.contains('%') && !w.iter().any(|x| x == "percent") {
        return None;
    }
    let at = |i: usize| w.get(i).map_or("", |x| x.as_str());
    let (mut price, mut tip, mut off, mut tax, mut ways) = (Vec::new(), None, None, None, None);
    for i in 0..w.len() {
        let x = at(i);
        let sign = ["$", "\u{20ac}", "\u{a3}"].into_iter().find(|s| x.contains(s));
        let n = number(x.trim_matches(['$', '\u{20ac}', '\u{a3}', '%']));
        if let Some(n) = n.filter(|_| x.ends_with('%') || at(i + 1) == "percent") {
            let next = i + if x.ends_with('%') { 1 } else { 2 };
            let kind = |x: &str| match x {
                "tip" | "gratuity" => Some(0),
                "off" | "discount" | "reduction" => Some(1),
                "tax" | "vat" => Some(2),
                _ => None,
            };
            // "18% tip", "8.6% sales tax", else "sales tax is 8.6%".
            let k = (next..next + 2).find_map(|j| kind(at(j)))
                .or_else(|| (1..=3).filter(|b| *b <= i).find_map(|b| kind(at(i - b))))?;
            let to = match k { 0 => &mut tip, 1 => &mut off, _ => &mut tax };
            if to.replace(n).is_some() || !(0.0..=100.0).contains(&n) {
                return None;
            }
        } else if let Some(n) = n.filter(|_| sign.is_some() || ["dollars", "euros", "pounds"].contains(&at(i + 1))) {
            price.push((n, sign.unwrap_or("")));
        } else if let Some(n) = count(x) {
            if ["ways", "people", "friends", "persons"].contains(&at(i + 1)) && !(at(i + 1) == "friends" && ask.contains(" me")) || at(i + 1) == "of" && at(i + 2) == "us" {
                if ways.replace(n).is_some_and(|o| o != n) {
                    return None;
                }
            }
        }
    }
    let [(sum, s)] = price[..] else { return None };
    // Which comes first, and what is in the price already, isn't told.
    if tip.is_none() && off.is_none() && tax.is_none() || tip.is_some() && (off.is_some() || tax.is_some()) || ["includ", "already", "before the", "after the", "was the", "originally"].iter().any(|x| ask.to_lowercase().contains(x)) {
        return None;
    }
    let cents = |n: f64| (n * 100.0 + 1e-6).round() / 100.0;
    let mut out = Vec::new();
    let mut now = sum;
    for (p, sign, name) in [(off, -1.0, "off"), (tax, 1.0, "tax"), (tip, 1.0, "tip")] {
        let Some(p) = p else { continue };
        let part = now * p / 100.0;
        now += sign * part;
        out.push(format!("{}% {name} is {s}{:.2}, which makes {s}{:.2}", short(p), cents(part), cents(now)));
    }
    if let Some(n) = ways.filter(|n| *n > 1.0) {
        out.push(format!("split {} ways each pays {s}{:.2}", short(n), cents(now / n)));
    }
    Some(format!("(Worked out by the app, exactly, from {s}{sum:.2}: {}. If that is what they ask, use these numbers and don't work it out again.)", out.join("; ")))
}

/// "We meet at 6:15 PM, be there 45 minutes before": the time that is. A
/// small model had the choir come at six. None with many times in it.
pub fn earlier(text: &str) -> Option<String> {
    if text.len() > 8_000 {
        return None;
    }
    let low = text.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm");
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '!' | '?' | '-')).map(|w| w.trim_end_matches('.')).filter(|w| !w.is_empty()).collect();
    let at = |i: usize| w.get(i).copied().unwrap_or("");
    // Minutes since midnight, and whether it was told with AM or PM.
    let clock = |i: usize| -> Option<(u32, bool)> {
        let x = at(i);
        let (x, half) = match ["am", "pm"].iter().find(|h| x.ends_with(**h) && x.len() > 2) {
            Some(h) => (&x[..x.len() - 2], *h),
            None => (x, ["am", "pm"].into_iter().find(|h| at(i + 1) == *h).unwrap_or("")),
        };
        let (h, m) = x.split_once(':').unwrap_or((x, if half.is_empty() { "x" } else { "00" }));
        let (h, m): (u32, u32) = (h.parse().ok()?, Some(m).filter(|m| m.len() == 2)?.parse().ok()?);
        if m > 59 || h > 23 || !half.is_empty() && !(1..=12).contains(&h) {
            return None;
        }
        Some((match half { "pm" => h % 12 + 12, "am" => h % 12, _ => h } * 60 + m, !half.is_empty()))
    };
    let mut times: Vec<(u32, bool)> = (0..w.len()).filter_map(clock).collect();
    times.sort();
    times.dedup();
    let mut gaps: Vec<u32> = (0..w.len()).filter_map(|i| {
        let n = count(at(i)).or_else(|| (at(i) == "an" || at(i) == "a").then_some(1.0)).or_else(|| (at(i) == "half" && at(i + 1) == "an").then_some(0.5))?;
        let j = if at(i) == "half" { i + 2 } else { i + 1 };
        let each = match at(j) { "minutes" | "minute" | "min" | "mins" => 1.0, "hour" | "hours" => 60.0, _ => return None };
        (["before", "earlier", "beforehand", "ahead", "early"].contains(&at(j + 1)) && at(i.wrapping_sub(1)) != "half").then_some((n * each) as u32)
    }).collect();
    gaps.sort();
    gaps.dedup();
    if times.is_empty() || times.len() > 3 || gaps.is_empty() || gaps.len() > 2 {
        return None;
    }
    let say = |t: u32, halves: bool| if halves { format!("{}:{:02} {}", (t / 60 + 11) % 12 + 1, t % 60, if t < 720 { "AM" } else { "PM" }) } else { format!("{:02}:{:02}", t / 60, t % 60) };
    let all: Vec<String> = times.iter().flat_map(|(t, h)| gaps.iter().filter(move |g| *g <= t).map(move |g| (*t, *h, *g))).map(|(t, h, g)| format!("{g} minutes before {} is {}", say(t, h), say(t - g, h))).collect();
    (!all.is_empty()).then(|| format!("(By the clock: {}.)", all.join("; ")))
}

/// "I worked 9:00 to 17:00 with a 30 minute break, 10 to 4 on Tuesday, at
/// $18.40 an hour": the hours, and the pay. A small model made 1,272 dollars
/// of 400. None when a shift may count for several days, or a break for one
/// shift or all of them.
pub fn shifts(ask: &str) -> Option<String> {
    if ask.len() > 4_000 {
        return None;
    }
    let low = ask.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace(['\u{2013}', '\u{2014}', '-'], " - ").replace("/h", " per h").replace("half an hour", "30 minute").replace("half hour", "30 minute").replace("noon", "12 pm").replace("midnight", "12 am");
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '!' | '?')).map(|w| w.trim_end_matches(['.', ':'])).filter(|w| !w.is_empty()).collect();
    let at = |i: usize| w.get(i).copied().unwrap_or("");
    let has = |x: &[&str]| w.iter().any(|w| x.contains(w));
    if !has(&["worked", "work", "shift", "shifts", "hours", "hour"]) || !(["how m", "what do i", "what did i"].iter().any(|x| low.contains(x)) || has(&["earn", "earned", "pay", "paid", "wage", "wages", "total", "altogether", "owed"])) {
        return None;
    }
    // Minutes since midnight, AM or PM, and how many words it takes.
    let clock = |i: usize| -> Option<(u32, &str, usize)> {
        let x = at(i);
        let (x, half, n) = match ["am", "pm"].iter().find(|h| x.ends_with(**h) && x.len() > 2) {
            Some(h) => (&x[..x.len() - 2], *h, 1),
            None => ["am", "pm"].into_iter().find(|h| at(i + 1) == *h).map_or((x, "", 1), |h| (x, h, 2)),
        };
        let (h, m) = x.split_once([':', '.']).unwrap_or((x, "00"));
        let (h, m): (u32, u32) = (h.parse().ok()?, Some(m).filter(|m| m.len() == 2)?.parse().ok()?);
        (m < 60 && h < 25 && (half.is_empty() || (1..=12).contains(&h))).then_some((match half { "pm" => h % 12 + 12, "am" => h % 12, _ => h } * 60 + m, half, n))
    };
    // From word to word, from minute to minute, and as it was written.
    let mut all: Vec<(usize, usize, u32, u32, String)> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        let one = clock(i).and_then(|(a, ha, n)| {
            let (b, hb, m) = clock(i + n + 1).filter(|_| ["to", "-", "until", "till"].contains(&at(i + n)))?;
            let end = i + n + 1 + m;
            (!["hours", "hour", "days", "minutes", "weeks", "people", "times", "percent", "dollars", "euros", "-", "/"].contains(&at(end))).then_some((end, a, ha, b, hb))
        });
        let Some((end, a, ha, b, hb)) = one else {
            i += 1;
            continue;
        };
        // "9 to 5 PM" begins in the morning, "1 to 5 PM" doesn't.
        let a = if ha.is_empty() && hb == "pm" && a < 720 && a + 720 < b { a + 720 } else { a };
        let b = if hb.is_empty() && b <= a && b <= 720 && a <= 780 { b % 720 + 720 } else { b };
        let b = if b <= a { b + 1440 } else { b };
        if b <= a || b - a > 960 {
            return None;
        }
        all.push((i, end, a, b, w[i..end].join(" ")));
        i = end;
    }
    let days = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "mon", "tue", "tues", "wed", "thu", "thurs", "fri", "sat", "sun"];
    if all.is_empty() || all.len() > 14 || w.iter().filter(|w| days.contains(w)).count() > all.len() || has(&["weekdays", "weekday", "daily", "days", "nights", "weeks"]) || low.contains("paid break") && !low.contains("unpaid break") {
        return None;
    }
    // The breaks, each with the place it is told at.
    let breaks: Vec<(usize, u32)> = (0..w.len()).filter_map(|i| {
        let n = count(at(i)).or_else(|| (["an", "a"].contains(&at(i)) && at(i + 1) == "hour").then_some(1.0))?;
        let each = match at(i + 1) { "minute" | "minutes" | "min" | "mins" => 1.0, "hour" | "hours" => 60.0, _ => return None };
        (i + 2..i + 6).any(|j| ["break", "breaks", "lunch", "pause", "off"].contains(&at(j))).then_some((i, (n * each) as u32))
    }).collect();
    let every = has(&["each", "every", "both"]) || low.contains("all of them");
    let none = low.contains("without") || low.contains("no break") || low.contains("no lunch");
    let mut less = vec![0; all.len()];
    if breaks.is_empty() {
        if !none && has(&["break", "breaks", "lunch", "pause"]) {
            return None;
        }
    } else if every {
        if breaks.len() != 1 || none {
            return None;
        }
        less.fill(breaks[0].1);
    } else {
        // One break after the last of several shifts may be meant for all.
        if breaks.len() == 1 && all.len() > 1 && !none && breaks[0].0 >= all[all.len() - 1].1 {
            return None;
        }
        for (p, m) in &breaks {
            let k = all.iter().rposition(|s| s.1 <= *p)?;
            if less[k] > 0 {
                return None;
            }
            less[k] = *m;
        }
    }
    if all.iter().zip(&less).any(|(s, l)| *l >= s.3 - s.2) {
        return None;
    }
    let long = |m: u32| match (m / 60, m % 60) { (h, 0) => format!("{h} hours"), (h, r) => format!("{} hours ({h} hours {r} minutes)", short(f64::from(m) / 60.0)) };
    let mut out: Vec<String> = all.iter().zip(&less).map(|(s, l)| format!("{}{} is {}", s.4, if *l > 0 { format!(" less {l} minutes") } else { String::new() }, long(s.3 - s.2 - l))).collect();
    let sum: u32 = all.iter().zip(&less).map(|(s, l)| s.3 - s.2 - l).sum();
    if all.len() > 1 {
        out.push(format!("together {}", long(sum)));
    }
    let rates: Vec<(char, f64)> = (0..w.len()).filter_map(|i| {
        let x = at(i);
        let sign = x.chars().find(|c| matches!(c, '$' | '\u{20ac}' | '\u{a3}'))?;
        let n: f64 = x.trim_matches(sign).replace(',', ".").parse().ok()?;
        (["an", "per", "a", "each"].contains(&at(i + 1)) && at(i + 2).starts_with('h') || at(i + 1) == "hourly").then_some((sign, n))
    }).collect();
    if let [(sign, n)] = rates[..] {
        if !["overtime", "time and a half", "double", "tax", "extra", "more"].iter().any(|x| low.contains(x)) {
            out.push(format!("at {sign}{n:.2} an hour that is {sign}{:.2}", (n * f64::from(sum) / 60.0 * 100.0).round() / 100.0));
        }
    }
    Some(format!("(Worked out by the app, exactly: {}. If that is what they ask, use these numbers and don't work it out again.)", out.join("; ")))
}

/// Asked in euros, a small model answered in dollars and made up what that
/// was in euros.
pub fn their_money(ask: &str) -> Option<String> {
    let low = ask.to_lowercase();
    let signs: Vec<char> = ['$', '\u{20ac}', '\u{a3}', '\u{a5}'].into_iter().filter(|s| low.contains(*s)).collect();
    let other = ["dollar", "usd", "convert", "exchange", "currency", "translate", "euros to", "pounds to"].iter().any(|w| low.contains(w));
    match signs[..] {
        [s] if s != '$' && !other && low.chars().any(|c| c.is_ascii_digit()) => Some(format!("(The amounts are in {s}: write them with {s}, and convert nothing.)")),
        _ => None,
    }
}

/// "Three legs, 1 hour 45, 50 minutes and 2 hours 35, two stops of 20
/// minutes, we leave at 8:40, when do we arrive?", and the other way around,
/// when to start for it to be ready at seven. A small model lost the twenty
/// minutes twice over. None where a length of time may be something else.
pub fn arrives(ask: &str) -> Option<String> {
    if ask.len() > 1_500 {
        return None;
    }
    let low = ask.to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace(['-', '\u{2013}'], " ").replace("half an hour", "30 minutes").replace("an hour and a half", "90 minutes").replace("a quarter of an hour", "15 minutes").replace("noon", "12 pm");
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '!' | '?' | '/')).map(|w| w.trim_end_matches(['.', ':'])).filter(|w| !w.is_empty()).collect();
    let at = |i: usize| w.get(i).copied().unwrap_or("");
    let has = |x: &[&str]| w.iter().any(|w| x.contains(w));
    if has(&["ago", "before", "earlier", "beforehand", "later", "faster", "slower", "instead", "per", "every", "most", "least", "zone", "tomorrow", "between", "or", "about", "around", "usually", "normally", "after", "in", "within", "into", "including", "included", "includes", "total", "altogether", "all", "whole", "which", "half", "shorter", "less", "save", "saves", "saved", "already", "until"]) || has(&["each"]) && !low.contains(" of ") {
        return None;
    }
    // What is asked for stands right behind "when".
    let asks = (0..w.len()).filter(|i| at(*i) == "when" || at(*i) == "what" && at(i + 1) == "time").find_map(|i| (i + 1..i + 8).find_map(|j| match at(j) {
        "arrive" | "finish" | "finished" | "done" | "ready" | "end" | "over" | "home" | "there" => Some(true),
        "leave" | "start" | "begin" | "set" | "go" | "put" => Some(false),
        _ => None,
    }))?;
    let num = |i: usize| count(at(i)).or_else(|| ["a", "an"].contains(&at(i)).then_some(1.0)).or_else(|| at(i).parse::<f64>().ok().filter(|n| *n > 0.0 && *n < 500.0 && at(i).contains('.')));
    let (hour, minute) = (["hour", "hours", "h", "hr", "hrs"], ["minute", "minutes", "min", "mins", "m"]);
    let mut clocks: Vec<(u32, bool)> = Vec::new();
    let mut all: Vec<(u32, u32)> = Vec::new();
    let mut i = 0;
    while i < w.len() {
        // A time of day: "8:40", "7 pm", "at 7".
        let (x, half) = match ["am", "pm"].iter().find(|h| at(i).ends_with(**h) && at(i).len() > 2) {
            Some(h) => (&at(i)[..at(i).len() - 2], *h),
            None => (at(i), ["am", "pm"].into_iter().find(|h| at(i + 1) == *h).unwrap_or("")),
        };
        let (h, m) = x.split_once(':').unwrap_or((x, if half.is_empty() { "" } else { "00" }));
        if let (Ok(h), true, Ok(m)) = (h.parse::<u32>(), m.len() == 2, m.parse::<u32>()) {
            if h > 23 || m > 59 || !half.is_empty() && !(1..=12).contains(&h) {
                return None;
            }
            clocks.push((match half { "pm" => h % 12 + 12, "am" => h % 12, _ => h } * 60 + m, !half.is_empty()));
            i += 1;
            continue;
        }
        let Some(n) = num(i) else {
            i += 1;
            continue;
        };
        let (each, mut j) = if hour.contains(&at(i + 1)) {
            let and = usize::from(at(i + 2) == "and");
            match num(i + 2 + and).filter(|m| *m < 60.0 && m.fract() == 0.0 && at(i + 2 + and) != "a" && (minute.contains(&at(i + 3 + and)) || and == 0 && at(i + 2).len() == 2 && !hour.contains(&at(i + 3)))) {
                Some(m) => (n * 60.0 + m, i + 3 + and + usize::from(minute.contains(&at(i + 3 + and)))),
                None => (n * 60.0, i + 2),
            }
        } else if minute.contains(&at(i + 1)) && at(i + 1) != "m" {
            (n, i + 2)
        } else {
            i += 1;
            continue;
        };
        // "Two stops of 20 minutes", "two 20 minute stops".
        let times = if i >= 3 && at(i - 1) == "of" { count(at(i - 3)).filter(|_| at(i - 2).ends_with('s')) } else if i >= 1 && at(j).ends_with('s') { count(at(i - 1)) } else { None };
        if at(j) == "each" {
            times?;
            j += 1;
        }
        all.push((each.round() as u32, times.unwrap_or(1.0) as u32));
        i = j;
    }
    let [(clock, halves)] = clocks[..] else { return None };
    // A lone length is no sum, and with "each" left over it isn't known of what.
    if all.len() + all.iter().filter(|a| a.1 > 1).count() < 2 || w.iter().filter(|w| **w == "each").count() > all.iter().filter(|a| a.1 > 1).count() {
        return None;
    }
    let long = |m: u32| match (m / 60, m % 60) { (0, m) => format!("{m} minutes"), (h, 0) => format!("{h} h"), (h, m) => format!("{h} h {m} min") };
    let sum: u32 = all.iter().map(|(m, n)| m * n).sum();
    let t = if asks { clock + sum } else { clock + 7 * 1440 - sum };
    if sum > 2 * 1440 {
        return None;
    }
    let say = |t: u32| { let t = t % 1440; if halves { format!("{}:{:02} {}", (t / 60 + 11) % 12 + 1, t % 60, if t < 720 { "AM" } else { "PM" }) } else { format!("{}:{:02}", t / 60, t % 60) } };
    let parts: Vec<String> = all.iter().map(|(m, n)| if *n > 1 { format!("{n} times {}", long(*m)) } else { long(*m) }).collect();
    let day = match (asks, t / 1440) { (true, 1) => " the next day", (true, 2..) => return None, (false, d) if d < 7 => " the day before", _ => "" };
    Some(format!("(By the clock: {} is {} in all; {} {} that is {}{day}.)", parts.join(" + "), long(sum), if asks { "from" } else { "to be there at" }, say(clock), say(t)))
}

/// "A room of 4 by 5 meters, 2.5 high, paint the walls twice": how much wall
/// that is. A small model had 14, 20 and 75 square meters in one answer.
pub fn walls(ask: &str) -> Option<String> {
    let low = ask.to_lowercase().replace(['\u{d7}', '*'], " by ").replace(" x ", " by ").replace("ft", "feet").replace("square meters", "sqm").replace("square metres", "sqm").replace("m\u{b2}", "sqm").replace("square feet", "sqft").replace("square foot", "sqft");
    let w: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | ',' | ';' | '!' | '?')).map(|w| w.trim_end_matches(['.', ':'])).filter(|w| !w.is_empty()).collect();
    let at = |i: usize| w.get(i).copied().unwrap_or("");
    let has = |x: &[&str]| w.iter().any(|w| x.contains(w));
    if ask.len() > 1_500 || !has(&["walls"]) || !has(&["paint", "painting", "wallpaper", "plaster", "tile", "tiles"]) || has(&["rooms", "ceiling", "ceilings", "only", "except", "without", "outside", "fence"]) || ["two walls", "three walls", "one of the", "two of the", "long walls", "short walls", "longer walls", "shorter walls"].iter().any(|x| low.contains(x)) {
        return None;
    }
    let num = |i: usize| at(i).trim_end_matches('m').parse::<f64>().ok().filter(|n| *n > 0.0 && *n < 200.0);
    let unit = |i: usize| ["m", "meter", "meters", "metres", "feet", "foot"].contains(&at(i));
    let sides: Vec<(f64, f64)> = (0..w.len()).filter_map(|i| { let j = i + 1 + usize::from(unit(i + 1)); (at(j) == "by").then_some(())?; Some((num(i)?, num(j + 1)?)) }).collect();
    let [(a, b)] = sides[..] else { return None };
    let highs: Vec<f64> = (0..w.len()).filter_map(|i| { let j = i + 1 + usize::from(unit(i + 1)); if ["high", "tall"].contains(&at(j)) { num(i) } else if at(i) == "height" { (i + 1..i + 4).find_map(num) } else { None } }).collect();
    let [h] = highs[..] else { return None };
    let q = if has(&["feet", "foot"]) { "square feet" } else { "square meters" };
    let all = 2.0 * (a + b) * h;
    let mut s = format!("the four walls are 2 x ({} + {}) x {} = {} {q}", short(a), short(b), short(h), short(all));
    let off: Vec<f64> = (0..w.len()).filter_map(|i| (["sqm", "sqft"].contains(&at(i + 1)) && (i + 2..i + 7).any(|j| at(j).starts_with("door") || at(j).starts_with("window"))).then(|| num(i)).flatten()).collect();
    let left = match off[..] { [] => all, [o] if o < all => { s.push_str(&format!("; less {} for doors and windows that is {}", short(o), short(all - o))); all - o } _ => return None };
    if has(&["twice"]) || low.contains("two coats") || low.contains("2 coats") {
        s.push_str(&format!("; painted twice that is {} {q}", short(left * 2.0)));
    }
    Some(format!("(Worked out by the app, exactly: {s}. Use these numbers.)"))
}

/// What one of these is counted in, and how many of that one of them has:
/// (weight, 0.001 kg), (volume, 1 l), (pieces, 1).
fn unit(w: &str) -> Option<(char, f64, bool)> {
    Some(match w.trim_matches(|c: char| !c.is_alphanumeric()) {
        "g" | "gr" | "gram" | "grams" => ('w', 0.001, true),
        "kg" | "kilo" | "kilos" | "kilogram" | "kilograms" => ('w', 1.0, true),
        "oz" | "ounce" | "ounces" => ('w', 0.0625, false),
        "lb" | "lbs" | "pound" | "pounds" => ('w', 1.0, false),
        "ml" => ('v', 0.001, true),
        "l" | "liter" | "liters" | "litre" | "litres" => ('v', 1.0, true),
        "piece" | "pieces" | "pcs" | "rolls" | "tabs" | "tablets" | "count" | "ct" | "bags" | "eggs" | "sheets" => ('p', 1.0, true),
        _ => return None,
    })
}

/// "Which is cheapest per kilo?": each price for the same amount, and which is
/// the lowest. A small model worked all four out right, and then named the
/// wrong one. From a table with a size and a price, or from the question.
pub fn per_unit(ask: &str, body: &str) -> Option<String> {
    let q = format!(" {} ", ask.to_lowercase());
    if !["cheap", "better value", "best value", "better deal", "best deal", "unit price", "better buy", "best buy", " per kilo", " per kg", " per lit", " per piece", " per pound", " per ounce", " per 100"].iter().any(|w| q.contains(w)) || body.len() > 20_000 {
        return None;
    }
    // (name, size, price), and what the size is counted in.
    let mut all: Vec<(String, f64, String, (char, f64, bool))> = Vec::new();
    let sep = [',', ';', '\t'].into_iter().max_by_key(|s| body.lines().next().map_or(0, |l| l.matches(*s).count()))?;
    let rows = crate::localai_slides::read_cells(body.trim(), sep);
    let head: Vec<String> = rows[0].iter().map(|c| c.to_lowercase()).collect();
    let price = head.iter().position(|h| h.contains("price") || h.contains("cost"));
    if let Some(p) = price.filter(|_| rows.len() > 2 && rows.len() < 40 && rows.iter().all(|r| r.len() == rows[0].len())) {
        let of_cell = |c: &str| -> Option<(f64, (char, f64, bool))> {
            let (n, end) = amount(c.trim())?;
            Some((n, unit(c.trim()[end..].trim().to_lowercase().as_str())?))
        };
        let size = (0..head.len()).filter(|c| *c != p).find_map(|c| {
            let u = head[c].split(|x: char| !x.is_alphanumeric()).filter(|w| !w.is_empty()).rev().find_map(unit);
            rows[1..].iter().map(|r| match u { Some(u) => number(&r[c]).map(|n| (n, u)), None => of_cell(&r[c]) }).collect::<Option<Vec<_>>>()
        })?;
        for (r, (n, u)) in rows[1..].iter().zip(size) {
            number(&r[p])?;
            all.push((r[0].trim().to_string(), n, r[p].trim().to_string(), u));
        }
    } else {
        // "500 g for 1.45 or 2 kg for $4.90"
        for part in ask.split(['\n', ';', '?']).flat_map(|l| l.split(" or ")).flat_map(|l| l.split(", ")).flat_map(|l| l.split(" vs ")) {
            let w: Vec<String> = part.split_whitespace().map(|w| w.trim_matches([',', '.', '(', ')', ':']).to_lowercase()).collect();
            let (mut size, mut cost, mut i) = (None, None, 0);
            while i < w.len() {
                let glued = w[i].find(|c: char| c.is_alphabetic()).filter(|e| *e > 0).and_then(|e| Some((w[i][..e].parse::<f64>().ok()?, unit(&w[i][e..])?)));
                if let Some(s) = glued {
                    if size.replace(s).is_some() { return None; }
                } else if let Some(n) = number(&w[i]) {
                    if let Some(u) = w.get(i + 1).and_then(|x| unit(x)).filter(|_| !w[i].starts_with(['$', '\u{20ac}', '\u{a3}'])) {
                        if size.replace((n, u)).is_some() { return None; }
                        i += 1;
                    } else if cost.replace(w[i].clone()).is_some() {
                        return None;
                    }
                }
                i += 1;
            }
            if let (Some((n, u)), Some(c)) = (size, cost) {
                all.push((part.trim().to_string(), n, c, u));
            }
        }
    }
    let first = all.first()?.3;
    if all.len() < 2 || all.iter().any(|a| (a.3 .0, a.3 .2) != (first.0, first.2) || a.1 <= 0.0) {
        return None;
    }
    let name = match (first.0, first.2) { ('w', true) => "kg", ('w', false) => "pound", ('v', _) => "liter", _ => "piece" };
    let sign = all[0].2.chars().next().filter(|c| matches!(c, '$' | '\u{20ac}' | '\u{a3}')).map(String::from).unwrap_or_default();
    let mut each: Vec<(String, f64)> = all.iter().map(|a| Some((a.0.clone(), number(&a.2)? / (a.1 * a.3 .1)))).collect::<Option<_>>()?;
    each.sort_by(|a, b| a.1.total_cmp(&b.1));
    // For one piece, cents have parts that matter.
    let show = |n: f64| if n < 1.0 { format!("{n:.3}") } else { format!("{n:.2}") };
    let list = each.iter().map(|e| format!("{}: {sign}{} per {name}", e.0, show(e.1))).collect::<Vec<_>>().join("; ");
    Some(format!("(Worked out by the app, exactly, the cheapest first: {list}. So the cheapest per {name} is {}.)", each[0].0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheapest_for_the_same_amount() {
        let t = "Rice,Weight (g),Price\nGolden Field,500,1.45\nLotus,2000,4.90\nMill Road,1000,2.60\nAmberley,5000,13.50\n";
        let s = per_unit("which is cheapest per kilo", t).unwrap();
        assert!(s.contains("Lotus: 2.45 per kg; Mill Road: 2.60 per kg; Amberley: 2.70 per kg; Golden Field: 2.90 per kg. So the cheapest per kg is Lotus"), "{s}");
        let s = per_unit("Best value?", "Soap,Size,Price\nA,500 ml,$3.00\nB,1.5 l,$7.50\nC,250 ml,$2.00\n").unwrap();
        assert!(s.contains("is B.") && s.contains("$5.00 per liter"), "{s}");
        let q = "What's the better deal, 500 g for $1.45 or 2 kg for $4.90?";
        let s = per_unit(q, q).unwrap();
        assert!(s.contains("$2.45 per kg") && s.contains("is 2 kg for $4.90"), "{s}");
        let q = "which is cheaper: 12 rolls for 7.99 or 30 rolls for 18.50";
        assert!(per_unit(q, q).unwrap().contains("0.617 per piece"));
        for q in ["Which hotel is cheapest?", "Is 500 g for 2 kg cheaper?", "cheap flights to Oslo on May 5 or May 9", "is a kg of rice or 2 l of milk for 3.00 cheaper"] {
            assert!(per_unit(q, q).is_none(), "{q}");
        }
        assert!(per_unit("which is cheapest", "Hotel,Stars,Price\nA,3,90\nB,4,120\n").is_none());
    }

    #[test]
    fn a_time_before_another_is_told() {
        let e = |t: &str| earlier(t).unwrap_or_default();
        assert_eq!(e("we now meet on Tuesday 23 March at 6:15 PM in the gym. The choir should be there 45 minutes before. Tickets are free."), "(By the clock: 45 minutes before 6:15 PM is 5:30 PM.)");
        assert_eq!(e("Boarding at 14:20, come two hours earlier."), "(By the clock: 120 minutes before 14:20 is 12:20.)");
        assert_eq!(e("Doors at 1pm, be there half an hour early"), "(By the clock: 30 minutes before 1:00 PM is 12:30 PM.)");
        assert!(e("at 12:30 a.m., an hour before").is_empty(), "the day before isn't told");
        for no in ["Bake it 20 minutes before the guests come", "It starts at 6:15 PM", "ratio 3:10, 2 minutes before 99:99", "1:00 2:00 3:00 4:00, 5 minutes before"] {
            assert!(!e(no).contains("99"), "{no}");
            assert!(no.contains("3:10") || e(no).is_empty(), "{no}: {}", e(no));
        }
    }

    #[test]
    fn a_recipe_is_scaled_line_by_line() {
        let r = "This recipe is for 4, I'm cooking for 6. What do I need?\n\n400 g chickpeas\n2 onions\n300 ml coconut milk\n1 tsp cumin\n1 1/2 cups rice\n\u{bd} lemon\n2-3 cloves of garlic";
        let s = recipe(r, r).unwrap();
        assert!(s.contains("for 6 instead of 4, each amount times 1.5: 600 g chickpeas; 3 onions; 450 ml coconut milk; 1.5 tsp cumin; 2.25 cups rice; 0.75 lemon; 3 to 4.5 cloves of garlic."), "{s}");
        // In one sentence, and asked about again later.
        let one = "This is my pancake recipe for 4 people: 250 g flour, 500 ml milk, 2 eggs, 30 g butter, 1 pinch of salt. What do I need for 6?";
        let s = recipe(one, one).unwrap();
        assert!(s.contains("375 g flour; 750 ml milk; 3 eggs; 45 g butter; 1.5 pinch of salt."), "{s}");
        let again = recipe_before("OK, write me the shopping list for the 6 people version after all. I already have the salt and the butter.", &[one, "How are you?"]).unwrap();
        assert!(again.contains("375 g flour"), "{again}");
        assert!(recipe_before("How many people can I make it for then, and how much flour is that?", &[one]).is_none());
        let s = recipe("I have a recipe for 2 people: 1,5 l stock, 1,000 g potatoes. What is it for 4?", "I have a recipe for 2 people: 1,5 l stock, 1,000 g potatoes. What is it for 4?").unwrap();
        assert!(s.contains("3 l stock; 2000 g potatoes."), "{s}");
        // From a file, with its steps and oven left alone.
        let file = "Plum cake\nServes 8\n\n- 200g flour\n- 4 eggs\n\n1. Heat the oven to 180 \u{b0}C.\n2. Bake it.\n40 minutes";
        let s = recipe("Can you make this recipe for two people?", file).unwrap();
        assert!(s.contains("for 2 instead of 8") && s.contains("50g flour; 1 eggs.") , "{s}");
        assert!(recipe("Double this recipe please", file).unwrap().contains("doubled, each amount times 2: 400g flour; 8 eggs"));
        for (a, b) in [("What's in this recipe?", file), ("How long do I cook this for 8 people?", file), ("Is this recipe ok for 3 or for 5?", file), ("My recipe is for 4, I need it for 6", "My recipe is for 4, I need it for 6"), ("Cook it for 20 minutes?", "2 eggs\n3 plums")] {
            assert!(recipe(a, b).is_none(), "{a}: {:?}", recipe(a, b));
        }
    }

    #[test]
    fn tips_discounts_and_tax_are_worked_out() {
        let s = till("Dinner was $86.40. We want to leave an 18% tip and split it three ways. How much does each of us pay?").unwrap();
        assert!(s.contains("18% tip is $15.55, which makes $101.95; split 3 ways each pays $33.98"), "{s}");
        let s = till("A coat costs $249.99, it's 15% off, and sales tax is 8.6%. What do I pay at the till?").unwrap();
        assert!(s.contains("15% off is $37.50, which makes $212.49; 8.6% tax is $18.27, which makes $230.77"), "{s}");
        assert!(till("What's a 20 percent tip on \u{20ac}45?").unwrap().contains("\u{20ac}9.00, which makes \u{20ac}54.00"));
        for no in ["What is 17% of 2,340?", "I got 15% off and paid $85, what was the price before the discount?", "20% off $50 or $60?", "The $120 already includes 19% VAT", "My $500 grew 4%", "18% tip or 20% tip on $40?", "50% of people tip"] {
            assert!(till(no).is_none(), "{no}: {:?}", till(no));
        }
    }

    #[test]
    fn odd_words_are_no_trouble() {
        let bits = ["$", "5%", "1/", "/2", "\u{bd}", "1 ", "for", "4", "recipe", "serves", "\n", "é", "-", "tip", "$9", "0", "999999999999", "three", "ways", "6:15", "pm", "minutes", "before", "an", "hour", " ", "9", "to", "8:15", "by", "2.5", "high", "of", "stops", "each", "1/0", "%"];
        let mut x = 11usize;
        for _ in 0..20_000 {
            let t: String = (0..9).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); format!("{} ", bits[(x >> 33) % bits.len()]) }).collect();
            let _ = (recipe(&format!("recipe {t}"), &t), till(&t), earlier(&t), shifts(&format!("how much pay {t}")), arrives(&format!("{t} when do we arrive")), walls(&format!("paint walls {t}")));
        }
    }
}

#[test]
fn amounts_stay_in_their_money() {
    assert!(their_money("A liter costs \u{20ac}1.72").unwrap().contains("with \u{20ac}"));
    for no in ["It costs $5", "What is \u{20ac}20 in dollars?", "Is \u{20ac}5 or $5 more?", "The \u{20ac} sign", "Convert \u{a3}5"] {
        assert!(their_money(no).is_none(), "{no}");
    }
}

#[test]
fn a_trip_in_parts_and_four_walls() {
    for (q, x) in [
        ("The trip has three legs: 1 hour 45, 50 minutes and 2 hours 35, with two stops of 20 minutes. If we leave at 8:40, when do we arrive?", "1 h 45 min + 50 minutes + 2 h 35 min + 2 times 20 minutes is 5 h 50 min in all; from 8:40 that is 14:30.)"),
        ("The dough rests 1 hour 30 minutes, then bakes 45 minutes and cools half an hour. What time do I start to have it ready at 7 PM?", "is 2 h 45 min in all; to be there at 7:00 PM that is 4:15 PM.)"),
        ("We drive 6 hours and 15 minutes with two 30 minute breaks. We set off at 5:30 pm. When will we be there?", "is 7 h 15 min in all; from 5:30 PM that is 12:45 AM the next day.)"),
    ] {
        assert!(arrives(q).unwrap_or_default().ends_with(x), "{q}: {:?}", arrives(q));
    }
    for q in ["The film is 2 hours long and starts at 8:15. When is it over?", "I take a pill every 6 hours and 30 minutes, first at 8:00, when am I done?", "We leave at 8:40, the trip takes 2 hours 30, after 1 hour we stop for 20 minutes, when do we arrive?", "The drive takes 3 hours including a 20 minute stop. We leave at 9:00, when do we arrive?", "The flight is 2 hours and 1 hour of it over sea, leaving at 9:00, 3 hours in total. When do we arrive?", "The train takes 2 hours 10 and the bus 3 hours 5. We leave at 9:00, which is faster?", "We have 3 rooms, each 20 minutes, and an hour of lunch. Start 9:00, when are we done?", "When do we arrive?"] {
        assert!(arrives(q).is_none(), "{q}: {:?}", arrives(q));
    }
    let s = walls("A room is 4 by 5 meters and 2.5 meters high, with 4 square meters of door and window. I want to paint the walls twice. A liter covers 10 square meters and a can holds 2.5 liters. How many cans do I need?").unwrap();
    assert!(s.contains("= 45 square meters; less 4 for doors and windows that is 41; painted twice that is 82 square meters"), "{s}");
    assert!(walls("The walls of my 12 x 10 ft room, 8 feet tall: how much paint?").unwrap().contains("= 352 square feet."));
    for q in ["Paint the walls blue", "I paint two walls of a room, 4 by 5 meters and 2.5 meters high: how much paint?", "How much paint for a 4 by 5 meter floor?", "The walls and the ceiling of a room, 4 by 5 meters, 2.5 meters high: how much paint?"] {
        assert!(walls(q).is_none(), "{q}");
    }
}

#[test]
fn hours_worked_are_added_up() {
    let s = |t: &str| shifts(t).unwrap_or_default();
    let three = s("I worked 9:00 to 17:00 on Monday with a 30 minute break, 10:00 to 16:00 on Tuesday without one, and 8:15 to 17:15 on Friday with a 45 minute break. At $18.40 an hour, what do I get?");
    for x in ["less 30 minutes is 7.5 hours", "10:00 to 16:00 is 6 hours", "is 8.25 hours (8 hours 15 minutes)", "together 21.75 hours (21 hours 45 minutes)", "at $18.40 an hour that is $400.20"] {
        assert!(three.contains(x), "{x}: {three}");
    }
    for (t, x) in [
        ("My shifts were Mon 9-5, Tue 9-5:30 and Wed 12-6, half an hour unpaid break each day. How many hours is that?", "together 21 hours."),
        ("I worked from 10 PM to 6 AM at \u{20ac}15/hour, how much is that?", "is 8 hours; at \u{20ac}15.00 an hour that is \u{20ac}120.00"),
        ("How many hours did I work? 8am - 4:30pm with an hour for lunch", "less 60 minutes is 7.5 hours"),
        ("I work 1 to 5 PM, what do I earn at $20 per hour?", "is 4 hours; at $20.00 an hour that is $80.00"),
        ("Worked 9 to noon today, $12 an hour. What did I earn?", "is 3 hours; at $12.00 an hour that is $36.00"),
    ] {
        assert!(s(t).contains(x), "{t}: {}", s(t));
    }
    // A shift for several days, a break for one or all, and no shifts.
    for t in [
        "I work Monday to Friday 9 to 5, how many hours is that?",
        "I worked 9 to 5 on Monday and 9 to 5 on Tuesday with a 30 minute break, how many hours?",
        "How much do 5 to 7 hours of work cost?",
        "Plan my day: work 9 to 5, gym 6 to 7",
        "I worked 9 to 5 with a short break, how many hours?",
        "I worked 3 days from 9 to 5, how many hours?",
        "The shop is open 9 to 5. Write a sign.",
    ] {
        assert!(shifts(t).is_none(), "{t}: {}", s(t));
    }
}

#[test]
fn amounts_written_other_ways_are_scaled_too() {
    let r = "Pancakes, serves 2\n\n1 to 2 cups milk\n1,5 dl cream\n1,000 g flour\n400 g (14 oz) tomatoes\n1 (14 oz) can beans\n2 eggs";
    let s = recipe("Scale this recipe for 3 people", r).unwrap();
    for w in ["1.5 to 3 cups milk", "2.25 dl cream", "1500 g flour", "600 g tomatoes", "1.5 (14 oz) can beans", "3 eggs"] {
        assert!(s.contains(w), "{w} in {s}");
    }
}
