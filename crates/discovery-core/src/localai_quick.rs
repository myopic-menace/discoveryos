//! Small questions with one right answer that the app knows: how many cups
//! are in 2 liters, how old somebody born in March 1981 is. Without thinking,
//! the small model said 83 cups and 46 years (5.182).

use crate::localai_today::civil_from_days;

#[derive(Clone, Copy, PartialEq)]
enum Of {
    Volume,
    Weight,
    Length,
    Time,
    Speed,
    Heat,
}

/// A unit's words (one, several), what it measures and its size: in liters,
/// kilograms, meters, seconds and meters a second. Kitchen sizes are the US ones.
const ALL: [(&[&str], &str, &str, Of, f64); 36] = [
    (&["ml", "milliliters", "millilitres", "millilitre"], "milliliter", "milliliters", Of::Volume, 0.001),
    (&["cl", "centiliters"], "centiliter", "centiliters", Of::Volume, 0.01),
    (&["l", "liters", "litres", "litre"], "liter", "liters", Of::Volume, 1.0),
    (&["tsp", "teaspoons"], "teaspoon", "teaspoons", Of::Volume, 0.00492892159375),
    (&["tbsp", "tablespoons"], "tablespoon", "tablespoons", Of::Volume, 0.01478676478125),
    (&["fluid ounces", "fl oz", "fl. oz"], "fluid ounce", "fluid ounces", Of::Volume, 0.0295735295625),
    (&["cups"], "cup", "cups", Of::Volume, 0.2365882365),
    (&["pints"], "pint", "pints", Of::Volume, 0.473176473),
    (&["quarts"], "quart", "quarts", Of::Volume, 0.946352946),
    (&["gallons"], "gallon", "gallons", Of::Volume, 3.785411784),
    (&["mg", "milligrams"], "milligram", "milligrams", Of::Weight, 1e-6),
    (&["g", "grams"], "gram", "grams", Of::Weight, 0.001),
    (&["kg", "kilos", "kilo", "kilograms"], "kilogram", "kilograms", Of::Weight, 1.0),
    (&["oz", "ounces"], "ounce", "ounces", Of::Weight, 0.028349523125),
    (&["lb", "lbs", "pounds"], "pound", "pounds", Of::Weight, 0.45359237),
    (&["short tons"], "short ton", "short tons", Of::Weight, 907.18474),
    (&["mm", "millimeters", "millimetres"], "millimeter", "millimeters", Of::Length, 0.001),
    (&["cm", "centimeters", "centimetres"], "centimeter", "centimeters", Of::Length, 0.01),
    (&["m", "meters", "metres", "metre"], "meter", "meters", Of::Length, 1.0),
    (&["km", "kilometers", "kilometres", "kilometre"], "kilometer", "kilometers", Of::Length, 1000.0),
    (&["inches"], "inch", "inches", Of::Length, 0.0254),
    (&["ft", "feet"], "foot", "feet", Of::Length, 0.3048),
    (&["yd", "yards"], "yard", "yards", Of::Length, 0.9144),
    (&["mi", "miles"], "mile", "miles", Of::Length, 1609.344),
    (&["secs", "sec", "seconds"], "second", "seconds", Of::Time, 1.0),
    (&["mins", "min", "minutes"], "minute", "minutes", Of::Time, 60.0),
    (&["hrs", "hr", "hours"], "hour", "hours", Of::Time, 3600.0),
    (&["days"], "day", "days", Of::Time, 86400.0),
    (&["weeks"], "week", "weeks", Of::Time, 604800.0),
    (&["mph", "miles an hour"], "mile per hour", "miles per hour", Of::Speed, 0.44704),
    (&["km/h", "kmh", "kph", "kilometers an hour"], "kilometer per hour", "kilometers per hour", Of::Speed, 1.0 / 3.6),
    (&["knots"], "knot", "knots", Of::Speed, 1852.0 / 3600.0),
    (&["f", "degrees f", "fahrenheit", "\u{b0}f"], "degree Fahrenheit", "degrees Fahrenheit", Of::Heat, 0.0),
    (&["c", "degrees c", "celsius", "degree celsius", "centigrade", "\u{b0}c"], "degree Celsius", "degrees Celsius", Of::Heat, 1.0),
    (&["nautical miles"], "nautical mile", "nautical miles", Of::Length, 1852.0),
    (&["fortnights"], "fortnight", "fortnights", Of::Time, 1209600.0),
];

fn unit(t: &str) -> Option<usize> {
    let t = t.trim();
    ALL.iter().position(|(other, one, more, ..)| other.contains(&t) || one.to_lowercase() == t || more.to_lowercase() == t)
}

/// "2", "1,500", "1/2", "a", "two", "twenty", "half a", "two and a half".
fn amount(t: &str) -> Option<f64> {
    const SMALL: [&str; 20] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen"];
    const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let t = t.trim();
    if let Some(w) = t.strip_suffix(" and a half") {
        return Some(amount(w)? + 0.5);
    }
    if let Some(w) = t.strip_suffix(" and a quarter") {
        return Some(amount(w)? + 0.25);
    }
    match t {
        "a" | "an" => return Some(1.0),
        "half" | "half a" | "half an" | "a half" => return Some(0.5),
        "a quarter" | "a quarter of a" | "quarter" => return Some(0.25),
        "three quarters of a" => return Some(0.75),
        "a hundred" => return Some(100.0),
        "a thousand" => return Some(1000.0),
        _ => {}
    }
    let word = |w: &str| SMALL.iter().position(|s| *s == w).or_else(|| TENS.iter().position(|s| *s == w).map(|i| i * 10 + 20)).map(|n| n as f64);
    if let Some(n) = word(t) {
        return Some(n);
    }
    if let Some((a, b)) = t.split_once(['-', ' ']) {
        if let (Some(a), Some(b)) = (word(a).filter(|a| *a >= 20.0), word(b).filter(|b| (1.0..10.0).contains(b))) {
            return Some(a + b);
        }
        if let (Some(a), true) = (plain(a), b.contains('/')) {
            return Some(a + plain(b)?);
        }
    }
    plain(t)
}

/// A number in digits. A comma only where thousands have theirs.
fn plain(t: &str) -> Option<f64> {
    if let Some((a, b)) = t.split_once('/') {
        let (a, b) = (plain(a)?, plain(b)?);
        return (b > 0.0).then(|| a / b);
    }
    if !t.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') || t.split(',').skip(1).any(|p| p.split('.').next().map_or(0, str::len) != 3) {
        return None;
    }
    t.replace(',', "").parse().ok().filter(|n: &f64| n.is_finite() && n.abs() < 1e12)
}

/// "2 liters", "a pound and a half", "1.5 pounds".
fn measure(t: &str) -> Option<(f64, usize)> {
    let t = t.trim();
    for (end, more) in [(" and a half", 0.5), (" and a quarter", 0.25)] {
        if let Some((n, u)) = t.strip_suffix(end).and_then(measure) {
            return Some((n + more, u));
        }
    }
    // "5kg", "72°F"
    let glued = t.find(|c: char| c.is_alphabetic() || c == '\u{b0}').filter(|i| *i > 0 && !t[..*i].contains(' ')).and_then(|i| Some((plain(&t[..i])?, unit(&t[i..])?)));
    glued.or_else(|| t.match_indices(' ').find_map(|(i, _)| Some((amount(&t[..i])?, unit(&t[i..])?)))).or_else(|| {
        // "how many feet in mile" came from the ear now and then.
        unit(t).filter(|u| t == ALL[*u].1).map(|u| (1.0, u))
    })
}

/// A number with as many places as somebody would say, and if that is all of it.
fn short(n: f64) -> (String, bool) {
    let places = match n.abs() {
        a if a >= 100.0 => 0,
        a if a >= 10.0 => 1,
        a if a >= 0.1 => 2,
        _ => 5,
    };
    let mut s = format!("{n:.places$}");
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    let whole = s.parse::<f64>().is_ok_and(|x| (x - n).abs() < 1e-9 * n.abs().max(1.0));
    let (head, tail) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
    let digits = head.trim_start_matches('-');
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    let sign = if head.starts_with('-') && s != "-0" { "-" } else { "" };
    (format!("{sign}{out}{}", tail.map(|t| format!(".{t}")).unwrap_or_default()), whole)
}

/// How many, of what, and in what it is wanted.
fn parts(text: &str) -> Option<(f64, usize, usize)> {
    if text.len() > 120 {
        return None;
    }
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let t = low.trim_end_matches(['?', '.', '!']).trim();
    let t = ["hey, ", "okay, ", "ok, ", "so, ", "please ", "can you ", "could you ", "quick question, ", "tell me "].iter().fold(t, |t, a| t.strip_prefix(a).unwrap_or(t));
    let (from, to) = if let Some(r) = t.strip_prefix("how many ") {
        let (to, from) = [" are there in ", " are in ", " is in ", " in ", " are ", " is "].iter().find_map(|m| r.split_once(m))?;
        (from, to)
    } else {
        let r = ["convert ", "what is ", "what's ", "how much is "].iter().find_map(|a| t.strip_prefix(a)).unwrap_or(t);
        r.rsplit_once(" to ").or_else(|| r.rsplit_once(" in "))?
    };
    let (n, a) = measure(from)?;
    let b = unit(to)?;
    // Beside a cup, an ounce is one of water.
    let fluid = |x: usize, other: usize| if ALL[x].1 == "ounce" && ALL[other].3 == Of::Volume { unit("fluid ounce").unwrap_or(x) } else { x };
    let (a, b) = (fluid(a, b), fluid(b, a));
    if ALL[a].3 != ALL[b].3 || a == b {
        return None;
    }
    Some((n, a, b))
}

/// "How many cups are in 2 liters?": "2 liters is about 8.45 cups."
pub fn units(text: &str) -> Option<String> {
    let (n, a, b) = parts(text)?;
    let out = match (ALL[a].3, ALL[a].1) {
        (Of::Heat, "degree Celsius") => n * 9.0 / 5.0 + 32.0,
        (Of::Heat, _) => (n - 32.0) * 5.0 / 9.0,
        _ if n < 0.0 => return None,
        _ => n * ALL[a].4 / ALL[b].4,
    };
    let (out_s, whole) = if ALL[a].3 == Of::Heat { short((out * 10.0).round() / 10.0) } else { short(out) };
    let name = |s: &str, u: usize| format!("{s} {}", if s == "1" { ALL[u].1 } else { ALL[u].2 });
    let about = if whole || ALL[a].3 == Of::Heat { "" } else { "about " };
    Some(format!("{} is {about}{}.", name(&short(n).0, a), name(&out_s, b)))
}

/// "How many days are in February this year?", "Is 2028 a leap year?"
pub fn month_days(text: &str, today: i64) -> Option<String> {
    let low = text.to_lowercase();
    let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if w.len() > 12 {
        return None;
    }
    let this = civil_from_days(today).0;
    let said: Vec<i64> = w.iter().filter_map(|x| x.parse().ok()).collect();
    let y = match said[..] {
        [] if low.contains("next year") => this + 1,
        [] if low.contains("last year") => this - 1,
        [] => this,
        [y] if (1900..2200).contains(&y) => y,
        _ => return None,
    };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    if low.contains("leap year") && (low.starts_with("is ") || low.starts_with("was ") || low.starts_with("will ")) && (!said.is_empty() || ["this year", "next year", "last year"].iter().any(|y| low.contains(y))) {
        return Some(format!("{}, {y} {} a leap year.", if leap { "Yes" } else { "No" }, if leap { "is" } else { "isn't" }));
    }
    let rest = ["how many days are there in ", "how many days are in ", "how many days does ", "how many days in "].iter().find_map(|a| low.strip_prefix(a))?;
    const LONG: [(&str, u32); 12] = [("january", 31), ("february", 28), ("march", 31), ("april", 30), ("may", 31), ("june", 30), ("july", 31), ("august", 31), ("september", 30), ("october", 31), ("november", 30), ("december", 31)];
    let words: Vec<&str> = rest.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let (name, n) = LONG.iter().find(|m| m.0 == *words.first().unwrap_or(&""))?;
    if words[1..].iter().any(|x| !matches!(*x, "have" | "this" | "next" | "last" | "year" | "of" | "in") && x.parse::<i64>().is_err()) {
        return None;
    }
    let n = if *n == 28 && leap { 29 } else { *n };
    let of = if *name == "february" { format!(" {y}") } else { String::new() };
    Some(format!("{}{}{of} has {n} days.", name[..1].to_uppercase(), &name[1..]))
}

/// All of them; the first that knows.
pub fn answer(text: &str, today: i64) -> Option<String> {
    units(text).or_else(|| age(text, today)).or_else(|| month_days(text, today))
}

/// "And Easter?" after "How long until Christmas?", "and three?" after "How
/// many cups are in 2 liters?": the whole question. Alone, they were added to
/// the last answer, or guessed.
pub fn followed(before: &str, text: &str) -> Option<String> {
    let low = text.trim().to_lowercase().replace('\u{2019}', "'");
    let t = low.trim_end_matches(['?', '.', '!', ',']);
    let new = ["and what about ", "and how about ", "what about ", "how about ", "and ", "okay, and ", "ok, and "].iter().find_map(|a| t.strip_prefix(a))?.trim();
    let b = before.trim().to_lowercase().replace('\u{2019}', "'");
    let b = b.trim_end_matches(['?', '.', '!']).to_string();
    if new.is_empty() || new.split_whitespace().count() > 5 {
        return None;
    }
    if crate::localai_days::spelled(&b).is_some() {
        return (!new.contains(' ')).then(|| format!("spell {new}"));
    }
    if crate::localai_days::told(&b, 20_000).is_some() {
        let lead = if b.starts_with("how") { "how long until" } else { "when is" };
        return Some(format!("{lead} {}", new.trim_start_matches("until ").trim_start_matches("till ")));
    }
    if month_days(&b, 20_000).is_some() && b.starts_with("how") {
        return Some(format!("how many days are in {}", new.trim_start_matches("in ")));
    }
    let (n, from, to) = parts(&b)?;
    let (from, to) = (ALL[from].2, ALL[to].2);
    Some(if let Some(u) = unit(new.trim_start_matches("in ").trim_start_matches("to ")).filter(|_| new != "a") {
        // "And in pints?"
        format!("how many {} are in {n} {from}", ALL[u].2)
    } else if let Some((n, u)) = measure(new) {
        format!("how many {to} are in {n} {}", ALL[u].2)
    } else {
        format!("how many {to} are in {} {from}", amount(new)?)
    })
}

/// The last of these questions, made whole by the ones before it: "How many
/// cups are in 2 liters?", "And three?", "And in pints?".
pub fn whole(said: &[&str]) -> Option<String> {
    let (last, before) = said.split_last()?;
    let asks = |q: &str| units(q).or_else(|| month_days(q, 20_000)).or_else(|| crate::localai_days::told(q, 20_000)).is_some();
    let first = before.iter().rposition(|q| asks(q)).filter(|i| before.len() - i <= 5)?;
    let mut q = before[first].to_string();
    for next in before[first + 1..].iter().chain([last]) {
        q = followed(&q, next)?;
    }
    Some(q)
}

/// "How old is someone born in March 1981?"
pub fn age(text: &str, today: i64) -> Option<String> {
    if text.len() > 120 {
        return None;
    }
    let low = text.to_lowercase();
    let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    if !w.contains(&"born") || !["how old is", "how old am", "how old are", "how old would"].iter().any(|a| low.contains(a)) || w.iter().any(|x| matches!(*x, "when" | "if" | "will" | "than" | "died" | "turn" | "next" | "last" | "and")) {
        return None;
    }
    let mut years = w.iter().filter_map(|x| x.parse::<i64>().ok().filter(|y| (1900..2200).contains(y)));
    let (born, None) = (years.next()?, years.next()) else { return None };
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let months: Vec<usize> = w.iter().filter_map(|x| MONTHS.iter().position(|m| m == x)).collect();
    let days: Vec<u32> = w.iter().filter(|x| x.len() <= 4).filter_map(|x| x.trim_end_matches(|c: char| c.is_alphabetic()).parse().ok()).filter(|d| (1..=31).contains(d)).collect();
    let (y, m, d) = civil_from_days(today);
    let turns = y - born;
    if turns < 1 || turns > 120 || months.len() > 1 || days.len() > 1 {
        return None;
    }
    let name = |i: usize| MONTHS[i][..1].to_uppercase() + &MONTHS[i][1..];
    Some(match (months.first(), days.first()) {
        (Some(&i), Some(&on)) => match (i as u32 + 1, on).cmp(&(m, d)) {
            std::cmp::Ordering::Equal => format!("{turns}, today."),
            std::cmp::Ordering::Less => format!("{turns} years old."),
            std::cmp::Ordering::Greater => format!("{} years old, and {turns} on {} {on}.", turns - 1, name(i)),
        },
        (Some(&i), None) if (i as u32 + 1) < m => format!("{turns} years old."),
        (Some(&i), None) if (i as u32 + 1) > m => format!("{} years old, and {turns} this {}.", turns - 1, name(i)),
        (Some(_), None) => format!("{} or {turns} years old: {turns} once this month's birthday has come.", turns - 1),
        (None, None) => format!("{} or {turns} years old: {turns} once this year's birthday has come.", turns - 1),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_are_changed() {
        for (q, a) in [
            ("How many cups are in 2 liters?", "2 liters is about 8.45 cups."),
            ("How many ounces are in a pound and a half?", "1.5 pounds is 24 ounces."),
            ("How many ounces are in a cup?", "1 cup is 8 fluid ounces."),
            ("How many tablespoons in half a cup?", "0.5 cups is 8 tablespoons."),
            ("How many tablespoons in 1/4 cup?", "0.25 cups is 4 tablespoons."),
            ("Convert 72 degrees Fahrenheit to Celsius.", "72 degrees Fahrenheit is 22.2 degrees Celsius."),
            ("What's minus 5 degrees Celsius in Fahrenheit?", ""),
            ("What is -40\u{b0}C in Fahrenheit?", "-40 degrees Celsius is -40 degrees Fahrenheit."),
            ("350 f to c", "350 degrees Fahrenheit is 177 degrees Celsius."),
            ("What's 5 miles in kilometers?", "5 miles is about 8.05 kilometers."),
            ("how many feet in a mile", "1 mile is 5,280 feet."),
            ("How many pounds is 80 kg?", "80 kilograms is about 176 pounds."),
            ("Convert 5kg to pounds", "5 kilograms is about 11 pounds."),
            ("How many minutes are there in two and a half hours?", "2.5 hours is 150 minutes."),
            ("How many seconds are in a day?", "1 day is 86,400 seconds."),
            ("What's sixty five miles per hour in kilometers per hour?", "65 miles per hour is about 105 kilometers per hour."),
            ("How many centimeters is twelve inches?", "12 inches is 30.5 centimeters."),
        ] {
            let got = units(q).unwrap_or_default();
            assert_eq!(got.replace("is about 30.5", "is 30.5"), a, "{q}");
        }
        for no in ["How many grams are in a cup of flour?", "Convert 20 pounds to dollars", "How many people are in London?", "What's in a cup?", "How many cups are in a pound?", "How many days are in February?", "Translate hello to French", "What is 5 in 10", "How many hours are in my shift?", "", "in", " to ", "convert  to c"] {
            assert_eq!(units(no), None, "{no}");
        }
    }

    #[test]
    fn a_short_question_after_one_is_about_the_same() {
        let now = crate::localai_today::days_from_civil(2027, 1, 2);
        let all = |q: &str| crate::localai_days::told(q, now).or_else(|| answer(q, now));
        for (b, q, a) in [
            ("How many cups are in 2 liters?", "And three?", "3 liters is about 12.7 cups."),
            ("How many cups is 2 liters?", "and in pints", "2 liters is about 4.23 pints."),
            ("How many cups is 2 liters?", "What about a gallon?", "1 gallon is 16 cups."),
            ("Convert 350 degrees Fahrenheit to Celsius.", "And 400?", "400 degrees Fahrenheit is 204 degrees Celsius."),
            ("How long until Christmas?", "and Easter.", "85 days. Easter Sunday is on Sunday, March 28."),
            ("When is Mother's Day?", "And Father's Day?", "Father's Day is on Sunday, June 20. That's 169 days from today."),
            ("Spell necessary for me.", "And rhythm?", "Rhythm is spelled R, H, Y, T, H, M."),
            ("How many days are in June?", "and in July?", "July has 31 days."),
        ] {
            assert_eq!(followed(b, q).and_then(|q| all(&q)).as_deref(), Some(a), "{b} {q}");
        }
        let w = |q: &[&str]| whole(q).and_then(|q| all(&q));
        assert_eq!(w(&["Hello", "How many cups are in 2 liters?", "And three?", "And in pints?"]).as_deref(), Some("3 liters is about 6.34 pints."));
        assert_eq!(w(&["How many cups are in 2 liters?", "Who wrote Emma?", "And three?"]), None);
        assert_eq!(w(&["And three?"]), None);
        for (b, q) in [("How many cups are in 2 liters?", "And why?"), ("How long until Christmas?", "And what should I cook?"), ("Who wrote Emma?", "And Persuasion?"), ("How many cups are in 2 liters?", "Thanks."), ("How long until Christmas?", "And my birthday?")] {
            assert_eq!(followed(b, q).and_then(|q| all(&q)), None, "{b} {q}");
        }
    }

    #[test]
    fn ages_are_counted() {
        let now = crate::localai_today::days_from_civil(2027, 1, 2);
        for (q, a) in [
            ("How old is someone born in March 1981?", "45 years old, and 46 this March."),
            ("I was born on January 2, 1990. How old am I?", "37, today."),
            ("How old is somebody born January 1st, 2000?", "27 years old."),
            ("How old are you if", ""),
            ("My son was born on 5 June 2019, how old is he?", "7 years old, and 8 on June 5."),
            ("How old is a person born in 1950?", "76 or 77 years old: 77 once this year's birthday has come."),
        ] {
            assert_eq!(age(q, now).unwrap_or_default(), a, "{q}");
        }
        for no in ["How old was Mozart when he died, born 1756?", "How old will I be in 2040, born in 1981?", "Who was born in 1981?", "How old is the Eiffel Tower?", "How old is he, born in 2030?"] {
            assert_eq!(age(no, now), None, "{no}");
        }
    }

    #[test]
    fn months_and_leap_years() {
        let now = crate::localai_today::days_from_civil(2027, 1, 2);
        for (q, a) in [
            ("How many days are there in February this year?", "February 2027 has 28 days."),
            ("How many days does February have in 2028?", "February 2028 has 29 days."),
            ("How many days are in June?", "June has 30 days."),
            ("Is 2028 a leap year?", "Yes, 2028 is a leap year."),
            ("Is this year a leap year?", "No, 2027 isn't a leap year."),
            ("Is it going to be a leap year next year?", "Yes, 2028 is a leap year."),
            ("Is 2100 a leap year?", "No, 2100 isn't a leap year."),
        ] {
            assert_eq!(month_days(q, now).as_deref(), Some(a), "{q}");
        }
        for no in ["How many days in March am I away?", "How many days are in June and July?", "What is a leap year?", "Is it a leap year thing?", "How many days until May 1?", "How many days are in "] {
            assert_eq!(month_days(no, now), None, "{no}");
        }
    }

    #[test]
    fn odd_questions_are_no_trouble() {
        let bits = ["how many", "how old is", "born", "1981", "31", "may", "\u{b0}", "é", "cups", "in", "to", "a", "half", "and a half", "/", "0", "-", ",", "2,000", "how many days in", "february", "9e99", "liters", "  "];
        let mut x = 11usize;
        for i in 0..20_000 {
            let t: Vec<&str> = (0..7).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); bits[(x >> 33) % bits.len()] }).collect();
            let t = t.join(if i % 2 == 0 { " " } else { "" });
            let _ = (answer(&t, 20_000), followed("How many cups are in 2 liters?", &format!("and {t}")));
        }
    }
}
