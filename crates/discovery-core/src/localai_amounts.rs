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

#[cfg(test)]
mod tests {
    use super::*;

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
        let bits = ["$", "5%", "1/", "/2", "\u{bd}", "1 ", "for", "4", "recipe", "serves", "\n", "é", "-", "tip", "$9", "0", "999999999999", "three", "ways", "6:15", "pm", "minutes", "before", "an", "hour", " ", "1/0", "%"];
        let mut x = 11usize;
        for _ in 0..20_000 {
            let t: String = (0..9).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); format!("{} ", bits[(x >> 33) % bits.len()]) }).collect();
            let _ = (recipe(&format!("recipe {t}"), &t), till(&t), earlier(&t));
        }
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
