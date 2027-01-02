//! Signs and short forms as people say them (5.180). The voice reads what is
//! written: "$3.50" came out as "dollar 3.50", "1/2 cup" as "one slash two
//! cup", "105 km/h" as "km slash h" and "World War II" as "World War Roman
//! two". Heard by having the voice say them and the ear write them down.
//!
//! Only for the ear: what is on the screen stays as it was written.

/// How many of it: (one, several).
type Unit = (&'static str, &'static str);

/// The short forms that follow a number. Ones that can mean two things are
/// left out ("in", "s", a lone "m").
fn unit(u: &str) -> Option<Unit> {
    Some(match u {
        "mph" => ("mile an hour", "miles an hour"),
        "km/h" | "kph" | "kmh" => ("kilometer an hour", "kilometers an hour"),
        "m/s" => ("meter a second", "meters a second"),
        "km" => ("kilometer", "kilometers"),
        "cm" => ("centimeter", "centimeters"),
        "mm" => ("millimeter", "millimeters"),
        "mi" => ("mile", "miles"),
        "ft" => ("foot", "feet"),
        "kg" => ("kilogram", "kilograms"),
        "g" => ("gram", "grams"),
        "mg" => ("milligram", "milligrams"),
        "lb" | "lbs" => ("pound", "pounds"),
        "oz" => ("ounce", "ounces"),
        "tsp" => ("teaspoon", "teaspoons"),
        "tbsp" | "Tbsp" => ("tablespoon", "tablespoons"),
        "ml" | "mL" => ("milliliter", "milliliters"),
        "L" => ("liter", "liters"),
        "h" | "hr" | "hrs" => ("hour", "hours"),
        "min" | "mins" => ("minute", "minutes"),
        "sec" | "secs" => ("second", "seconds"),
        "ms" => ("millisecond", "milliseconds"),
        "KB" | "kB" => ("kilobyte", "kilobytes"),
        "MB" => ("megabyte", "megabytes"),
        "GB" | "GiB" => ("gigabyte", "gigabytes"),
        "TB" | "TiB" => ("terabyte", "terabytes"),
        "Mbps" | "Mb/s" => ("megabit a second", "megabits a second"),
        "Gbps" | "Gb/s" => ("gigabit a second", "gigabits a second"),
        "MB/s" => ("megabyte a second", "megabytes a second"),
        "GB/s" => ("gigabyte a second", "gigabytes a second"),
        "Hz" => ("hertz", "hertz"),
        "kHz" => ("kilohertz", "kilohertz"),
        "MHz" => ("megahertz", "megahertz"),
        "GHz" => ("gigahertz", "gigahertz"),
        "W" => ("watt", "watts"),
        "kW" => ("kilowatt", "kilowatts"),
        "kWh" => ("kilowatt hour", "kilowatt hours"),
        "\u{b0}F" => ("degree Fahrenheit", "degrees Fahrenheit"),
        "\u{b0}C" => ("degree Celsius", "degrees Celsius"),
        _ => return None,
    })
}

/// "1,250", "3.5", "-5": a number as written.
fn number(t: &str) -> bool {
    let d = t.strip_prefix(['-', '\u{2212}']).unwrap_or(t);
    d.starts_with(|c: char| c.is_ascii_digit()) && d.ends_with(|c: char| c.is_ascii_digit()) && d.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.') && d.matches('.').count() < 2
}

/// "10-15" as "10 to 15".
fn range(t: &str) -> Option<String> {
    let (a, b) = t.split_once(['-', '\u{2013}'])?;
    (number(a) && number(b)).then(|| format!("{a} to {b}"))
}

/// Where the number at the start of a word ends: "65mph" is 65 and mph.
fn split_number(t: &str) -> (&str, &str) {
    let n = t.find(|c: char| !(c.is_ascii_digit() || matches!(c, ',' | '.'))).unwrap_or(t.len());
    t.split_at(n)
}

fn fraction(t: &str) -> Option<&'static str> {
    Some(match t {
        "1/2" | "\u{bd}" => "one half",
        "1/3" | "\u{2153}" => "one third",
        "2/3" | "\u{2154}" => "two thirds",
        "1/4" | "\u{bc}" => "one quarter",
        "3/4" | "\u{be}" => "three quarters",
        "1/8" | "\u{215b}" => "one eighth",
        "3/8" => "three eighths",
        "5/8" => "five eighths",
        "7/8" => "seven eighths",
        _ => return None,
    })
}

/// After a whole number: "2 and a half".
fn and_part(f: &str) -> String {
    format!("and {}", f.strip_prefix("one ").map_or(f.to_string(), |x| format!("{} {x}", if x == "eighth" { "an" } else { "a" })))
}

fn money(sign: char) -> Option<(Unit, Unit)> {
    Some(match sign {
        '$' => (("dollar", "dollars"), ("cent", "cents")),
        '\u{20ac}' => (("euro", "euros"), ("cent", "cents")),
        '\u{a3}' => (("pound", "pounds"), ("penny", "pence")),
        _ => return None,
    })
}

fn many(n: &str, u: Unit) -> String {
    format!("{n} {}", if n == "1" { u.0 } else { u.1 })
}

/// "3.50" of this money. `size`: "million" and the like, said before it.
fn amount(n: &str, size: &str, of: (Unit, Unit)) -> String {
    if !size.is_empty() {
        return format!("{n} {size} {}", of.0 .1);
    }
    match n.split_once('.') {
        Some((w, c)) if c.len() == 2 => {
            let c = c.trim_start_matches('0');
            match (w, c) {
                ("0", c) if !c.is_empty() => many(c, of.1),
                (w, "") => many(w, of.0),
                (w, c) => format!("{} and {}", many(w, of.0), many(c, of.1)),
            }
        }
        _ => many(n, of.0),
    }
}

const SIZES: [&str; 4] = ["thousand", "million", "billion", "trillion"];

/// "/month" after a price or an amount.
fn each(t: &str) -> Option<&'static str> {
    Some(match t {
        "month" | "mo" => "a month",
        "year" | "yr" => "a year",
        "week" | "wk" => "a week",
        "day" => "a day",
        "night" => "a night",
        "hour" | "hr" | "h" => "an hour",
        "minute" | "min" => "a minute",
        "second" | "sec" | "s" => "a second",
        "person" => "a person",
        "user" => "a user",
        "lb" => "a pound",
        "kg" => "a kilogram",
        "oz" => "an ounce",
        "gallon" | "gal" => "a gallon",
        "GB" => "a gigabyte",
        "kWh" => "a kilowatt hour",
        _ => return None,
    })
}

fn day(t: &str) -> Option<&'static str> {
    Some(match t {
        "Mon" => "Monday",
        "Tue" | "Tues" => "Tuesday",
        "Wed" => "Wednesday",
        "Thu" | "Thur" | "Thurs" => "Thursday",
        "Fri" => "Friday",
        "Sat" => "Saturday",
        "Sun" => "Sunday",
        _ => return None,
    })
}

/// "1/12/2027" and "2027-01-12" as "January 12, 2027".
fn written_date(t: &str) -> Option<String> {
    let p: Vec<u32> = t.split(['/', '-']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c] = p[..] else { return None };
    let year = |y: u32| (1000..2200).contains(&y);
    let (y, m, d) = if t.contains('/') && year(c) { (c, a, b) } else if !t.contains('/') && year(a) { (a, b, c) } else { return None };
    // The day first, where only that can be meant.
    let (m, d) = if m > 12 && d <= 12 { (d, m) } else { (m, d) };
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    Some(format!("{} {d}, {y}", MONTHS.get(m.checked_sub(1)? as usize).filter(|_| (1..=31).contains(&d))?))
}

/// "1990s" as "nineteen nineties".
fn decade(t: &str) -> Option<String> {
    let n: usize = t.strip_suffix('s').map(|t| t.trim_end_matches(['\'', '\u{2019}'])).filter(|t| t.len() == 4)?.parse().ok()?;
    const TENS: [&str; 10] = ["hundreds", "", "twenties", "thirties", "forties", "fifties", "sixties", "seventies", "eighties", "nineties"];
    let of = match n / 100 {
        17 => "seventeen",
        18 => "eighteen",
        19 => "nineteen",
        20 if n > 2009 => "twenty",
        _ => return None,
    };
    let ten = if n % 100 == 10 { "tens" } else { TENS[n % 100 / 10] };
    (n % 10 == 0 && !ten.is_empty()).then(|| format!("{of} {ten}"))
}

fn roman(t: &str) -> Option<u32> {
    const ALL: [&str; 21] = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV", "XV", "XVI", "XVII", "XVIII", "XIX", "XX"];
    ALL.iter().position(|r| *r == t && !t.is_empty()).map(|n| n as u32)
}

const COUNTED: [&str; 16] = ["Chapter", "War", "Part", "Act", "Volume", "Vol", "Phase", "Type", "Book", "Level", "Class", "Stage", "Section", "Appendix", "Title", "Episode"];

fn capital(t: &str) -> bool {
    t.starts_with(|c: char| c.is_uppercase())
}

/// "5th", "42nd".
fn ordinal(t: &str) -> bool {
    let (n, end) = split_number(t);
    !n.is_empty() && ["st", "nd", "rd", "th"].contains(&end)
}

/// A word without the brackets, quotes and full stops around it: (before, it, after).
fn bare(w: &str) -> (&str, &str, &str) {
    let a = w.find(|c: char| !matches!(c, '(' | '[' | '"' | '\'' | '\u{201c}' | '\u{2018}')).unwrap_or(w.len());
    let b = w.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'', '\u{201d}', '\u{2019}']).len().max(a);
    (&w[..a], &w[a..b], &w[b..])
}

/// One word by itself, when it is one of the above: what is said instead.
/// `before` and `next` are its neighbours, `used` is set when `next` is said
/// with it.
fn word(core: &str, before: &str, next: &str, used: &mut bool) -> Option<String> {
    let counted = number(before) || range(before).is_some() || fraction(before).is_some();
    // Money, and what it is for: "$10/month".
    if let Some(of) = core.chars().next().and_then(money) {
        let rest = &core[core.chars().next().map_or(0, char::len_utf8)..];
        let (main, per) = rest.split_once('/').map_or((rest, ""), |(a, b)| (a, b));
        let per = if per.is_empty() { String::new() } else { format!(" {}", each(per)?) };
        if let Some((a, b)) = main.split_once(['-', '\u{2013}']) {
            let b = b.trim_start_matches(|c| money(c).is_some());
            return (number(a) && number(b)).then(|| format!("{a} to {}{per}", many(b, of.0)));
        }
        let (n, end) = split_number(main);
        let n = if number(n) { n } else { return None };
        let size = match end {
            "" if SIZES.contains(&next) => {
                *used = true;
                next
            }
            "" => "",
            "k" | "K" => "thousand",
            "M" | "m" => "million",
            "B" | "bn" => "billion",
            _ => return None,
        };
        return Some(amount(n, size, of) + &per);
    }
    if let Some(f) = fraction(core) {
        return Some(if before.chars().all(|c| c.is_ascii_digit()) && !before.is_empty() { and_part(f) } else { f.into() });
    }
    // "1½".
    if let Some((i, f)) = core.char_indices().last().and_then(|(i, _)| Some((i, fraction(&core[i..])?))).filter(|(i, _)| number(&core[..*i])) {
        return Some(format!("{} {}", &core[..i], and_part(f)));
    }
    if core == "24/7" {
        return Some("24 7".into());
    }
    if let Some(d) = written_date(core).or_else(|| decade(core)) {
        return Some(d);
    }
    // "7/10", and not "7/10 of a mile".
    if let Some((a, b)) = core.split_once('/').filter(|(a, b)| next != "of" && !matches!(before, "on" | "by" | "until" | "from" | "to" | "due") && matches!(*b, "10" | "100") && a.len() <= 3 && number(a)) {
        return Some(format!("{a} out of {b}"));
    }
    // 5'10".
    if let Some((f, i)) = core.split_once(['\'', '\u{2032}']).filter(|(f, _)| f.len() == 1 && number(f)) {
        let i = i.trim_end_matches(['"', '\u{2033}', '\u{201d}', '\'']);
        if i.parse::<u8>().is_ok_and(|i| i < 12) {
            return Some(format!("{f} foot {i}"));
        }
    }
    // An address of a computer: each dot.
    if core.matches('.').count() == 3 && core.split('.').all(|p| p.parse::<u8>().is_ok()) {
        return Some(core.replace('.', " dot "));
    }
    if core == "approx" {
        return Some("approximately".into());
    }
    // "10-15 min", "10-15%".
    if let Some(r) = range(core.trim_end_matches('%')).filter(|_| core.ends_with('%') || unit(next).is_some()) {
        return Some(if core.ends_with('%') { format!("{r}%") } else { r });
    }
    if counted {
        if let Some(u) = unit(core) {
            return Some(if before == "1" || fraction(before).is_some() { u.0 } else { u.1 }.into());
        }
    }
    let (n, end) = split_number(core);
    if number(n) && !end.is_empty() {
        if let Some(u) = unit(end) {
            return Some(many(n, u));
        }
        // "2h 15m".
        let hours = ["h", "hr"].iter().any(|h| before.strip_suffix(h).is_some_and(number));
        if end == "m" && hours {
            return Some(many(n, ("minute", "minutes")));
        }
        if let Some(per) = end.strip_prefix('/').and_then(each) {
            return Some(format!("{n} {per}"));
        }
    }
    if let Some((a, b)) = core.split_once(['\u{2013}', '-']) {
        if let (Some(a), Some(b)) = (day(a), day(b)) {
            return Some(format!("{a} to {b}"));
        }
    }
    // "Sat" and "Sun" are words too: days only before a date.
    let dated = next.starts_with(|c: char| c.is_ascii_digit()) || ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"].iter().any(|m| next.starts_with(m));
    if let Some(d) = day(core).filter(|_| dated || !["Wed", "Sat", "Sun"].contains(&core)) {
        return Some(d.into());
    }
    if let Some(n) = roman(core) {
        if COUNTED.contains(&before) || (core.len() > 1 && core != "IV" && core != "XX" && capital(before)) {
            return Some(n.to_string());
        }
    }
    let road = match core {
        "Ave" => "Avenue",
        "Blvd" => "Boulevard",
        "Rd" => "Road",
        "Hwy" => "Highway",
        "St" if (capital(before) || ordinal(before)) && !capital(next) => "Street",
        "St" if capital(next) => "Saint",
        _ => "",
    };
    if !road.is_empty() {
        return Some(road.into());
    }
    if core.contains('+') && core.len() > 2 && core.split('+').all(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric())) && !core.split('+').all(number) {
        return Some(core.replace("Ctrl", "Control").replace('+', " "));
    }
    if core == "Ctrl" {
        return Some("Control".into());
    }
    // A place on the computer: each folder after the other.
    if let Some(p) = core.strip_prefix("~/").or_else(|| core.strip_prefix('/').filter(|p| p.contains('/'))) {
        return Some(p.trim_end_matches('/').replace('/', ", "));
    }
    // "and/or", "he/she", but not a date.
    if core.contains('/') && core.split('/').all(|p| p.len() > 1 && p.chars().all(char::is_alphabetic)) {
        return Some(core.replace('/', " "));
    }
    None
}

/// The words as the voice should say them.
pub fn said(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let (a, core, z) = bare(words[i]);
        let before = i.checked_sub(1).map_or("", |j| words[j]);
        // A full stop or comma in between parts them.
        let before = if before.ends_with(['.', ',', ';', ':', ')']) && !before.starts_with("Vol") { "" } else { bare(before).1 };
        let (next, after) = match words.get(i + 1) {
            Some(n) if z.is_empty() || z == "." => (bare(n).1, bare(n).2),
            _ => ("", ""),
        };
        let mut used = false;
        let mut w = match core {
            "\u{203a}" => {
                // "Settings › Network": one after the other.
                if let Some(l) = out.last_mut() {
                    l.push(',');
                }
                i += 1;
                continue;
            }
            "\u{2248}" => "about".into(),
            "\u{2265}" => "at least".into(),
            "\u{2264}" => "at most".into(),
            "\u{b1}" => "plus or minus".into(),
            _ => match word(core, before, next, &mut used) {
                Some(s) => {
                    // The full stop of a short form is none of the sentence's.
                    let end = if used { after } else if s.contains(" foot ") { z.trim_start_matches(['"', '\u{201d}']) } else { z };
                    let short = end == "." && !used && i + 1 < words.len() && !core.starts_with(|c: char| c.is_ascii_digit() || money(c).is_some()) && (s == "Saint" || !capital(words[i + 1]));
                    format!("{a}{s}{}", if short { "" } else { end.strip_prefix('.').filter(|e| e.starts_with([',', ';', ':'])).unwrap_or(end) })
                }
                None => words[i].to_string(),
            },
        };
        // "my_file" is two words.
        if w.contains('_') {
            w = w.replace('_', " ");
        }
        out.push(w);
        i += 1 + used as usize;
    }
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::said;

    #[test]
    fn signs_and_short_forms_are_said_as_people_do() {
        for (written, spoken) in [
            ("The bill is $3.50, and the rent is $1,250.", "The bill is 3 dollars and 50 cents, and the rent is 1,250 dollars."),
            ("($0.99) $1 $2.05 $3.00", "(99 cents) 1 dollar 2 dollars and 5 cents 3 dollars"),
            ("It costs \u{20ac}20 or \u{a3}17.", "It costs 20 euros or 17 pounds."),
            ("about $2.5 million, or $40k", "about 2.5 million dollars, or 40 thousand dollars"),
            ("$10/month, $5-$10, $5-10", "10 dollars a month, 5 to 10 dollars, 5 to 10 dollars"),
            ("It is 72\u{b0}F outside, or 22 \u{b0}C.", "It is 72 degrees Fahrenheit outside, or 22 degrees Celsius."),
            ("Add 1/2 cup of sugar and 3/4 tsp of salt.", "Add one half cup of sugar and three quarters teaspoon of salt."),
            ("1 1/2 cups, 2\u{bd} cups, 2 3/4 cups", "1 and a half cups, 2 and a half cups, 2 and three quarters cups"),
            ("65 mph, about 105 km/h.", "65 miles an hour, about 105 kilometers an hour."),
            ("1.5 TB, with 230GB free, 1 lb, 10-15 min", "1.5 terabytes, with 230 gigabytes free, 1 pound, 10 to 15 minutes"),
            ("The movie is 2h 15m long.", "The movie is 2 hours 15 minutes long."),
            ("Chapter IV covers World War II. Act I.", "Chapter 4 covers World War 2. Act 1."),
            ("Dr. Smith lives on 5th St. near Main Ave.", "Dr. Smith lives on 5th Street near Main Avenue."),
            ("St. Louis", "Saint Louis"),
            ("Open Mon\u{2013}Fri, and Sat 9 to 5", "Open Monday to Friday, and Saturday 9 to 5"),
            ("Press Ctrl+C, then Super + H.", "Press Control C, then Super + H."),
            ("Settings \u{203a} Network", "Settings, Network"),
            ("It's in ~/Documents/taxes_2026.pdf.", "It's in Documents, taxes 2026.pdf."),
            ("On 1/12/2027, 13/1/2027 or 2027-01-12.", "On January 12, 2027, January 13, 2027 or January 12, 2027."),
            ("The 1990s, the 1920's and the 2010s.", "The nineteen nineties, the nineteen twenties and the twenty tens."),
            ("A 7/10, 85/100, and 7/10 of a mile", "A 7 out of 10, 85 out of 100, and 7/10 of a mile"),
            ("She is 5'10\" tall, on Tue., Jan. 5", "She is 5 foot 10 tall, on Tuesday, Jan. 5"),
            ("The router is at 192.168.1.1.", "The router is at 192 dot 168 dot 1 dot 1."),
            ("milk and/or eggs, 24/7", "milk and or eggs, 24 7"),
        ] {
            assert_eq!(said(written), spoken, "{written}");
        }
    }

    #[test]
    fn ordinary_words_stay_as_they_are() {
        for t in ["The part I like, in the 30s, on 1/5.", "I sat in the sun. She wed in May.", "Version 5.176 is 3x faster, a 25% improvement.", "At 10:30 AM on Jan 5, 2027, the score was 3-2.", "2 + 2 = 4", "Call (555) 123-4567.", "Is it 5? 6 h is enough.", "I want 2. Min is a name.", ""] {
            assert_eq!(said(t).replace("6 hours", "6 h"), t);
        }
    }
}
