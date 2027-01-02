//! Local AI looks its own math and code over before an answer stands.
//!
//! Nothing here asks the model whether it is sure. Sums written in an answer
//! are worked out again here, which takes no time. A question that calls for
//! working something out is worked out a second time by a small program that
//! hasn't seen the answer. Python in an answer is run, in a box with no
//! internet and none of the person's files (`tools::run_unasked`). Only when
//! that shows something wrong is the answer written again, and the new one
//! has to pass the same check to take the old one's place.
//!
//! Answers without sums or code cost nothing extra.

use crate::localai::{self, Event, Request, ToolNote};
use crate::localai_tools as tools;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};

/// The program that runs inside the box and says how the code did.
const IN_BOX: &str = include_str!("localai_check.py");
/// Goes in front of everything the app tells the model here.
const FROM: &str = "(From the app's own check, not the person.) ";
const BLOCK: &str = "Write only that block again, complete, as one ```python block, without a word about the change. Call no tools.";
const AGAIN: &str = "Write your whole answer to the person again with that put right and everything else as it was. Don't mention the check, a mistake or a correction. Call no tools.";

// ------------------------------------------------------------------ sums

/// A sum in an answer that doesn't come out as written.
#[derive(Debug, Clone, PartialEq)]
pub struct Off {
    pub sum: String,
    pub said: String,
    pub is: String,
}

/// Lines about a mistake may hold a wrong sum on purpose, and in other ways
/// of counting 1 + 1 is 10.
const NOT_HERE: [&str; 18] = ["wrong", "incorrect", "mistake", "error", "false", "instead of", "not equal", "isn't", "\u{2260}", "binary", "hex", "octal", "base ", "mod", "clock", "joke", "boolean", "matrix"];

/// Answers write sums for people: signs, bold and LaTeX go.
fn plain(line: &str) -> String {
    let mut t = line.to_string();
    // \frac{a}{b}, from the inside out.
    for _ in 0..8 {
        let Some(i) = t.rfind("\\frac{").or_else(|| t.rfind("\\dfrac{")).or_else(|| t.rfind("\\tfrac{")) else { break };
        let open = i + t[i..].find('{').unwrap_or(0);
        let Some((top, after)) = braces(&t[open..]) else { break };
        let Some((bottom, end)) = t[open + after..].starts_with('{').then(|| braces(&t[open + after..])).flatten() else { break };
        t = format!("{}(({top})/({bottom})){}", &t[..i], &t[open + after + end..]);
    }
    for name in ["\\text{", "\\textbf{", "\\mathbf{", "\\boxed{", "\\mathrm{"] {
        while let Some(i) = t.find(name) {
            let Some((inside, end)) = braces(&t[i + name.len() - 1..]) else { break };
            t = format!("{}{inside}{}", &t[..i], &t[i + name.len() - 1 + end..]);
        }
    }
    for (a, b) in [("\\times", "*"), ("\\cdot", "*"), ("\\div", "/"), ("\\approx", "\u{2248}"), ("\\%", "%"), ("\\left", ""), ("\\right", ""), ("\\,", ""), ("\\;", ""), ("\\!", ""), ("\\quad", " ; "), ("{,}", ","), ("\\$", ""), ("\\(", " "), ("\\)", " "), ("\\[", " "), ("\\]", " "), ("**", ""), ("__", ""), ("$", ""), ("\u{20ac}", ""), ("\u{a3}", ""), ("`", ""), ("&=", "="), ("\u{d7}", "*"), ("\u{b7}", "*"), ("\u{f7}", "/"), ("\u{2212}", "-"), (" \u{2013} ", " - "), ("\u{b2}", "^2"), ("\u{b3}", "^3"), ("% of ", "% * "), (")(", ")*("), ("\u{a0}", " "), ("\u{202f}", " "), ("\u{2009}", " ")] {
        t = t.replace(a, b);
    }
    // 3 x 4 is 3 times 4 only between numbers.
    let c: Vec<char> = t.chars().collect();
    let near = |i: usize, back: bool| -> Option<char> {
        let mut j = i;
        loop {
            j = if back { j.checked_sub(1)? } else { j + 1 };
            match c.get(j) {
                Some(' ') => {}
                other => return other.copied(),
            }
        }
    };
    c.iter().enumerate().map(|(i, &ch)| if ch == 'x' && near(i, true).is_some_and(|p| p.is_ascii_digit() || p == ')') && near(i, false).is_some_and(|n| n.is_ascii_digit() || n == '(') { '*' } else { ch }).collect()
}

/// What is inside the braces `s` starts with, and where they end.
fn braces(s: &str) -> Option<(String, usize)> {
    if !s.starts_with('{') {
        return None;
    }
    let mut deep = 0;
    for (i, c) in s.char_indices() {
        match c {
            '{' => deep += 1,
            '}' => {
                deep -= 1;
                if deep == 0 {
                    return Some((s[1..i].to_string(), i + 1));
                }
            }
            _ => {}
        }
    }
    None
}

fn sum_sign(c: char) -> bool {
    c.is_ascii_digit() || " .,+-*/^%()".contains(c)
}

/// The sum that ends where `s` does, if all of it can be read.
fn sum_before(s: &str) -> Option<String> {
    let from = s.char_indices().rev().take_while(|(_, c)| sum_sign(*c)).last().map(|x| x.0)?;
    let before = s[..from].chars().next_back();
    let mut e = s[from..].trim();
    // "f(2)", "x2 + 1" and "10:30 + 2" are something else.
    if before.is_some_and(|b| b.is_alphanumeric() || "_:'\u{2019}=<>!\u{221a}\\{}[]|~#".contains(b)) && !s[from..].starts_with(' ') || before.is_some_and(|b| "=<>!\u{221a}\\{}[]^_\u{2248}".contains(b)) {
        return None;
    }
    // After words a comma or a full stop still belongs to them.
    while e.starts_with([',', ' ']) || e.starts_with('.') && !e[1..].starts_with(|c: char| c.is_ascii_digit()) {
        e = &e[1..];
    }
    // "15 pages x 1/3 = 5": the sum began before the word.
    let word = s[..from].trim_end().rsplit(' ').next().unwrap_or("").to_lowercase();
    if ["x", "times", "by", "of", "plus", "minus", "over", "than"].contains(&word.as_str()) {
        return None;
    }
    if s[..from].trim().is_empty() {
        // "- 3 + 4 = 7" and "2. 3 + 4 = 7" at the start of a line are lists.
        for mark in ["- ", "* ", "+ "] {
            e = e.strip_prefix(mark).unwrap_or(e).trim_start();
        }
        let n = e.chars().take_while(|c| c.is_ascii_digit()).count();
        if (1..=2).contains(&n) && (e[n..].starts_with(". ") || e[n..].starts_with(") ")) {
            e = e[n + 2..].trim_start();
        }
    }
    a_sum(e).then(|| e.to_string())
}

/// A number, a sign and another number at least, and no two numbers side by side.
fn a_sum(e: &str) -> bool {
    if e.is_empty() || e.starts_with(['+', '*', '/', '^', '%', ')', ',']) || e.starts_with("- ") {
        return false;
    }
    let c: Vec<char> = e.chars().collect();
    let mut signs = 0;
    for i in 0..c.len() {
        if c[i] == ' ' {
            let left = c[..i].iter().rev().find(|x| **x != ' ');
            let right = c[i..].iter().find(|x| **x != ' ');
            if let (Some(l), Some(r)) = (left, right) {
                if (l.is_ascii_digit() || ").%,".contains(*l)) && (r.is_ascii_digit() || *r == '(' || *r == '.') {
                    return false;
                }
            }
        }
        if i > 0 && "+-*/^".contains(c[i]) && c[..i].iter().any(|x| x.is_ascii_digit()) {
            signs += 1;
            // 2019-2024 or 555-0100: a stretch or a phone number.
            if c[i] == '-' && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(|x| x.is_ascii_digit()) {
                return false;
            }
        }
        // 3(4) is left alone.
        if c[i] == '(' && i > 0 && (c[i - 1].is_ascii_digit() || c[i - 1] == '%') {
            return false;
        }
    }
    signs > 0
}

/// A number as it was written: its value, and how far off rounding may put it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Shown {
    value: f64,
    give: f64,
    percent: bool,
}

/// The number that starts `s`, and what comes after it.
fn number_at(s: &str) -> Option<(Shown, &str)> {
    let t = s.trim_start();
    let (minus, t) = match t.strip_prefix('-') {
        Some(r) => (true, r.trim_start()),
        None => (false, t),
    };
    let mut end = 0;
    let c: Vec<char> = t.chars().collect();
    if c.first() == Some(&'.') && c.get(1).is_some_and(|d| d.is_ascii_digit()) {
        end = 1;
    }
    while end < c.len() && (c[end].is_ascii_digit() || ".,".contains(c[end]) && c.get(end + 1).is_some_and(|d| d.is_ascii_digit())) {
        end += 1;
    }
    if end == 0 {
        return None;
    }
    let word: String = c[..end].iter().collect();
    let clean = format!("0{}", word.replace(',', ""));
    let value: f64 = clean.parse().ok()?;
    let give = match clean.split_once('.') {
        Some((_, d)) => 10f64.powi(-(d.len() as i32)),
        None => 1.0,
    };
    let rest = &t[word.len()..];
    let percent = rest.trim_start().starts_with('%');
    Some((Shown { value: if minus { -value } else { value }, give, percent }, rest))
}

/// The sums in an answer that don't come out as written.
pub fn sums_off(text: &str) -> Vec<Off> {
    let mut out: Vec<Off> = Vec::new();
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        let low = line.to_lowercase();
        if fenced || !line.contains(['=', '\u{2248}']) && !line.contains("\\approx") || NOT_HERE.iter().any(|w| low.contains(w)) {
            continue;
        }
        let t = plain(line);
        // Parts between the equals signs, and which sign stands before each.
        let mut parts: Vec<(char, &str)> = Vec::new();
        let (mut from, mut sign) = (0, ' ');
        for (i, c) in t.char_indices().filter(|x| x.1 == '=' || x.1 == '\u{2248}') {
            parts.push((sign, &t[from..i]));
            (from, sign) = (i + c.len_utf8(), c);
        }
        parts.push((sign, &t[from..]));
        for w in parts.windows(2) {
            let (left, (sign, right)) = (w[0].1, w[1]);
            // "<=", "==", ":=" and "+=" are not sums.
            if left.is_empty() || left.ends_with(['<', '>', '!', ':', '+', '-', '*', '/', '~']) || right.is_empty() {
                continue;
            }
            // Between two equals signs the whole part has to be the sum.
            let Some(sum) = sum_before(left).filter(|s| w[0].0 == ' ' || left.trim() == s) else { continue };
            let Some((said, rest)) = number_at(right) else { continue };
            // 12k, 3.2 million, 2:30, 1.5e6, 3/4 and "5 1/2" say more than the number.
            let after = rest.trim_start().to_lowercase();
            if rest.starts_with(|c: char| c.is_alphabetic() || c == ':' || c == '^' || c == '!') || ["million", "billion", "trillion", "thousand", "hundred", "dozen", "* 10^", "*10^", "\u{2026}", "..."].iter().any(|w| after.starts_with(w)) || rest.starts_with(' ') && after.starts_with(|c: char| c.is_ascii_digit() || c == '(') {
                continue;
            }
            let Ok(value) = tools::calc(&sum) else { continue };
            if comes_out(&sum, value, said, sign == '\u{2248}', &after) {
                continue;
            }
            // "3 * 4 = 6 * 2": what follows may be a sum as well.
            let whole: String = right.chars().take_while(|c| sum_sign(*c)).collect();
            let whole = whole.trim().trim_end_matches(['.', ',', '(', '-', '+', '*', ' ']);
            if tools::calc(whole).is_ok_and(|v| (v - value).abs() <= said.give.min(0.01) * 1.0001 + value.abs() * 1e-9) {
                continue;
            }
            let off = Off { sum, said: right[..right.len() - rest.len()].trim().to_string(), is: tools::fmt_num((value * 1e6).round() / 1e6) };
            if !out.contains(&off) {
                out.push(off);
            }
        }
    }
    out
}

/// Is that what the sum comes to, as people round?
fn comes_out(sum: &str, value: f64, said: Shown, about: bool, after: &str) -> bool {
    let whole = said.give == 1.0;
    let mut give = said.give * 1.0001;
    // One that comes out even needs no rounding.
    if !about && ((value / said.give).round() * said.give - value).abs() < 1e-9 * value.abs().max(1.0) {
        give = 1e-6;
    }
    if about && whole {
        // "About 1,200" stands for the nearest hundred.
        let mut v = said.value.abs();
        while v >= 10.0 && v % 10.0 == 0.0 {
            v /= 10.0;
            give *= 10.0;
        }
        give = give.max(value.abs() * 0.05);
    }
    // Long decimals in a sum were rounded before they got there.
    give += rounded_before(sum, value);
    let near = |x: f64| (x - value).abs() <= give + value.abs() * 1e-9;
    near(said.value) || near(said.value / 100.0) && (said.percent || ["cent", "\u{a2}", "percent"].iter().any(|w| after.starts_with(w))) || near(said.value * 100.0) && after.starts_with('$')
}

/// How far a sum can be off because its numbers were rounded: those with
/// three decimals or more, the usual short forms of pi and thirds, and any
/// written as about.
fn rounded_before(sum: &str, value: f64) -> f64 {
    let c: Vec<char> = sum.chars().collect();
    let (mut i, mut off) = (0, 0.0);
    while i < c.len() {
        if !c[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let from = i;
        while i < c.len() && (c[i].is_ascii_digit() || c[i] == '.' || c[i] == ',') {
            i += 1;
        }
        let n: String = c[from..i].iter().collect();
        let n = n.trim_end_matches(['.', ',']).to_string();
        let decimals = n.split_once('.').map(|x| x.1.len()).unwrap_or(0);
        let third = decimals == 2 && ["33", "67", "66", "17", "83", "14"].iter().any(|t| n.ends_with(t));
        if decimals < 3 && !third {
            continue;
        }
        let Ok(v) = n.replace(',', "").parse::<f64>() else { continue };
        let moved = format!("{}{}{}", c[..from].iter().collect::<String>(), v + 10f64.powi(-(decimals as i32)), c[from + n.chars().count()..].iter().collect::<String>());
        if let Ok(other) = tools::calc(&moved) {
            off += (other - value).abs();
        }
    }
    off
}

// ------------------------------------------------- questions to work out

/// Every number in a text, as written.
fn numbers(text: &str) -> Vec<Shown> {
    let t = plain(text);
    let mut out = Vec::new();
    let mut last = ' ';
    let mut skip_to = 0;
    for (i, c) in t.char_indices() {
        if i < skip_to {
            continue;
        }
        if c.is_ascii_digit() && !last.is_alphabetic() {
            if let Some((mut n, rest)) = number_at(&t[i..]) {
                if last == '-' {
                    n.value = -n.value;
                }
                skip_to = t.len() - rest.len();
                out.push(n);
            }
        }
        last = c;
    }
    out
}

/// What an answer gives as its result: the numbers in bold or in a box, and
/// those in its last lines.
fn finals(text: &str) -> Vec<Shown> {
    let mut parts = String::new();
    for (i, p) in text.split("**").enumerate() {
        if i % 2 == 1 {
            parts.push_str(p);
            parts.push('\n');
        }
    }
    for p in text.split("\\boxed").skip(1) {
        if let Some((b, _)) = braces(p) {
            parts.push_str(&b);
            parts.push('\n');
        }
    }
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    for l in lines.iter().rev().take(2).chain(lines.first()) {
        parts.push_str(l);
        parts.push('\n');
    }
    numbers(&parts)
}

fn same(a: Shown, b: f64) -> bool {
    let near = |x: f64| (x.abs() - b.abs()).abs() <= (if b.fract().abs() < 1e-9 && a.give == 1.0 { 0.0 } else { a.give * 1.0001 }) + b.abs() * 1e-6;
    near(a.value) || a.percent && near(a.value / 100.0)
}

const NUMBER_WORDS: [&str; 26] = ["two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve", "sixteen", "twenty", "thirty", "forty", "fifty", "half", "twice", "double", "triple", "thrice", "quarter", "dozen", "third", "fourth", "fifth"];

/// Does this question call for working something out?
pub fn asks_math(q: &str) -> bool {
    // "add(2, 3) == 5" is about code.
    let calls = q.as_bytes().windows(2).any(|w| (w[0].is_ascii_lowercase() || w[0] == b'_') && w[1] == b'(');
    if q.len() > 3000 || q.contains("```") || calls && !q.contains("sqrt(") {
        return false;
    }
    let low = q.to_lowercase();
    let t = format!(" {} ", low.replace(['.', ',', '?', '!', '\n', ':', ';', '(', ')', '-'], " "));
    let has = |w: &[&str]| w.iter().any(|w| t.contains(w));
    if has(&["python", "javascript", "function that", "regex", " sql", "translate", " write a ", " write me ", " write an "]) {
        return false;
    }
    let digits = numbers(q).len();
    let said = t.split_whitespace().filter(|w| NUMBER_WORDS.contains(&w.trim_end_matches('s'))).count();
    // Words about something to write, unless they stand in a sum to work out:
    // "his recipe takes 6 lemons and he makes 4 gallons, how many lemons".
    let counted = digits + said >= 3 && q.contains('?') && has(&["how many", "how much", "how long", "how far"]);
    if !counted && has(&[" code", "script", " program ", " essay", " poem", " story about", "recipe"]) {
        return false;
    }
    let written = low.contains(|c: char| "+*/=^\u{d7}\u{f7}%".contains(c)) && digits >= 2;
    let asks = has(&["how many", "how much", "how long", "how far", "how fast", "how old", "how tall", "calculate", "work out", "what is the", "what's the", "what will", "what was", "total", "percent", "average", "on average", "remain", " left", "altogether", "interest", "probability", "odds ", "chance", "area", "volume", "perimeter", "solve", "find ", "cost", " sum ", "ratio", "per hour", "per month", "divided", " times ", "multiplied", " plus ", " minus ", "square root", "monthly payment", "split"]);
    digits + said >= 2 && (written || asks) || digits >= 1 && has(&["square root", "factorial", "cube root", "squared", "prime factor"])
}

// ------------------------------------------------------------------ code

/// How a piece of code did in the box.
#[derive(Debug, Clone, PartialEq, Default)]
struct Ran {
    /// Which of the answer's blocks this is about.
    part: usize,
    /// "fine", "wrong" or "cannot" (it couldn't be tried here).
    state: String,
    why: String,
    printed: String,
    /// Tests it didn't pass: the test, and what came out.
    failed: Vec<(String, String)>,
    passed: u64,
    /// Calls that don't give what was said of them: the call, what was said, what it gives.
    off: Vec<(String, String, String)>,
}

fn run_code(code: &str, tests: &[String], says: &[String], stop: &AtomicBool) -> Ran {
    let cannot = |why: &str| Ran { state: "cannot".into(), why: why.into(), ..Default::default() };
    if !tools::sandbox_ready() {
        return cannot("running code needs bubblewrap and Python, which aren't on this computer");
    }
    let r = match tools::run_unasked(IN_BOX, &json!({ "code": code, "tests": tests, "says": says }).to_string(), stop) {
        Ok(r) => r,
        Err(e) => return cannot(&e),
    };
    if r.timed_out {
        return cannot(&format!("it was still running after {} seconds", tools::CHECK_SECONDS));
    }
    let Some(v) = r.printed.lines().next_back().and_then(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["state"].is_string()) else {
        return cannot("it couldn't be run here");
    };
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    Ran {
        part: 0,
        state: s("state"),
        why: s("why"),
        printed: s("printed"),
        failed: v["failed"].as_array().into_iter().flatten().map(|f| (f["test"].as_str().unwrap_or("").to_string(), f["got"].as_str().unwrap_or("").to_string())).collect(),
        passed: v["passed"].as_u64().unwrap_or(0),
        off: v["off"].as_array().into_iter().flatten().map(|o| { let s = |k: &str| o[k].as_str().unwrap_or("").to_string(); (s("call"), s("said"), s("got")) }).collect(),
    }
}

/// The fenced blocks of an answer: their language and what is in them.
fn blocks(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut open: Option<(String, String, usize)> = None;
    for l in text.lines() {
        let t = l.trim_start();
        match open.as_mut() {
            Some((lang, body, indent)) => {
                if t.starts_with("```") {
                    out.push((std::mem::take(lang), std::mem::take(body)));
                    open = None;
                } else {
                    let cut = l.chars().take(*indent).take_while(|c| *c == ' ').count();
                    body.push_str(&l[cut..]);
                    body.push('\n');
                }
            }
            None => {
                if let Some(lang) = t.strip_prefix("```") {
                    open = Some((lang.trim().to_lowercase(), String::new(), l.len() - t.len()));
                }
            }
        }
    }
    out
}

/// An answer without its fenced blocks.
fn outside_code(text: &str) -> String {
    let mut fenced = false;
    text.lines().filter(|l| {
        let mark = l.trim_start().starts_with("```");
        fenced ^= mark;
        !fenced && !mark
    }).collect::<Vec<_>>().join("\n")
}

/// The Python in an answer that can stand on its own: the blocks as one
/// program, or the one that goes wrong. None when there is none.
fn python_in(text: &str) -> Vec<String> {
    blocks(text).into_iter().filter(|(l, b)| matches!(l.split_whitespace().next().unwrap_or(""), "python" | "py" | "python3") && !b.contains(">>> ") && b.lines().filter(|l| !l.trim().is_empty()).count() >= 2).map(|x| x.1).collect()
}

/// Run what an answer holds: as one program first, since later blocks often
/// use what earlier ones made, then each by itself.
fn run_all(parts: &[String], tests: &[String], says: &[String], stop: &AtomicBool) -> Ran {
    let whole = run_code(&parts.join("\n"), tests, says, stop);
    if parts.len() < 2 || whole.state == "fine" && whole.failed.is_empty() {
        return whole;
    }
    let each: Vec<Ran> = parts.iter().map(|p| run_code(p, tests, says, stop)).collect();
    // Two ways to write the same thing: each one is a program.
    if each.iter().all(|r| r.state == "fine" && r.failed.is_empty()) {
        return each.into_iter().max_by_key(|r| r.passed).unwrap_or_default();
    }
    match each.iter().position(|r| r.state == "wrong") {
        Some(i) => Ran { part: i, ..each[i].clone() },
        None if whole.state == "wrong" => Ran { state: "cannot".into(), why: "it is a part of something bigger".into(), ..Default::default() },
        None => whole,
    }
}

/// Is there a program in the answer in a language that can't be tried here?
fn other_code(text: &str) -> bool {
    const LANGS: [&str; 24] = ["javascript", "js", "typescript", "ts", "jsx", "tsx", "c", "cpp", "c++", "csharp", "c#", "cs", "rust", "rs", "go", "java", "kotlin", "swift", "php", "ruby", "bash", "sh", "shell", "sql"];
    blocks(text).iter().any(|(l, b)| LANGS.contains(&l.split_whitespace().next().unwrap_or("")) && b.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with(['#', '/'])).count() >= 6)
}

/// A program Local AI is about to hand over as a file: what is wrong with it,
/// for the model to put right. Python is run, a shell script and JSON are read.
pub fn file_problem(ext: &str, content: &str, stop: &AtomicBool) -> Option<String> {
    match ext {
        "py" if tools::sandbox_ready() => {
            let r = run_code(content, &[], &[], stop);
            (r.state == "wrong").then(|| format!("{PROGRAM_ERROR} {}", r.why))
        }
        "sh" if tools::sandbox_ready() => {
            let r = tools::run_unasked("import subprocess, sys\nr = subprocess.run(['bash', '-n'], input=sys.stdin.read(), capture_output=True, text=True)\nprint('read', r.stderr[:300] if r.returncode else '')", content, stop).ok()?;
            let why = r.printed.trim().strip_prefix("read")?.trim().to_string();
            (!why.is_empty()).then(|| format!("{PROGRAM_ERROR} {}", why.replace("bash: ", "").replace('\n', " ")))
        }
        "json" => serde_json::from_str::<Value>(content).err().map(|e| format!("{PROGRAM_ERROR} {e}")),
        _ => None,
    }
}

/// Starts what `file_problem` found.
pub const PROGRAM_ERROR: &str = "It stops with an error:";

/// The program in what a model wrote: the first fenced block, or all of it.
fn program_in(text: &str) -> String {
    blocks(text).into_iter().map(|b| b.1).find(|b| !b.trim().is_empty()).unwrap_or_else(|| text.trim().trim_matches('`').to_string())
}

// ------------------------------------------------------------- the check

/// What is needed to look an answer over.
pub struct Look<'a> {
    pub req: &'a Request,
    pub stop: &'a AtomicBool,
    /// What the model was sent for the answer, and its tools: sent again as
    /// they were, the model needn't read the chat a second time.
    pub prompt: Vec<Value>,
    pub tools: Value,
    /// Running code is switched on.
    pub code_on: bool,
    /// The names of the tools the answer used.
    pub used: Vec<String>,
}

/// What came of the look.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Verdict {
    /// A better answer, to stand in place of the first.
    pub instead: Option<String>,
    /// For the chat, in a few words, when something was really checked.
    pub done: Option<&'static str>,
    /// To go under the answer: what is still wrong or couldn't be checked.
    pub note: Option<String>,
}

/// Tools that leave the question one that can be worked out from its own words.
const OWN_WORK: [&str; 4] = ["calculate", "dates", "run_python", "more_tools"];

/// Will the answer to this be worked out a second time? Then a spoken answer
/// waits for that: what is said out loud can't be taken back.
pub fn worked_twice(req: &Request, code_on: bool) -> bool {
    code_on && !req.model.online && takes_time(req) && question(req).is_some_and(|q| asks_math(&q))
}

/// What the program that works out a spoken question can use. Written anew
/// each time, telling the time took longer than the question, and went wrong.
const CLOCK: &str = r#"def am(h, m=0):
    return h % 12 * 60 + m
def pm(h, m=0):
    return am(h, m) + 720
def clock(t):
    t = int(round(t)) % 1440
    return f"{(t // 60 - 1) % 12 + 1}:{t % 60:02d} {'AM' if t < 720 else 'PM'}"
def span(t):
    h, m = divmod(int(round(t)) % 1440 if t < 0 else int(round(t)), 60)
    return " and ".join(f"{n} {w}{'s' * (n != 1)}" for n, w in ((h, "hour"), (m, "minute")) if n) or "no time"
def between(a, b):
    return (b - a) % 1440
"#;

/// Asked before the question itself: examples keep the program to a few lines.
const BY_PROGRAM: &str = r#"Answer with a few lines of Python only, which print the answer as one short sentence. The functions am(hour, minute), pm(hour, minute), clock(time), span(minutes), which writes "2 hours and 5 minutes", and between(start, end) are there already. Every time and every length is in minutes. Breakfast is am, dinner and bedtime are pm. Three examples:

"The film starts at 7:20 in the evening and runs 2 hours, and the walk home is 10 minutes. When am I home?"
```python
start = pm(7, 20)
film = 2 * 60
walk = 10
print(f"You're home at {clock(start + film + walk)}.")
```
"We drive 120 miles at 40 miles an hour and want to be there for dinner at 7. When do we leave?"
```python
dinner = pm(7)
drive = 120 / 40 * 60
print(f"You should leave at {clock(dinner - drive)}.")
```
"My night shift goes from 10 to 6, with three breaks of 15 minutes, at $21 an hour. What do I make?"
```python
shift = between(pm(10), am(6))
breaks = 3 * 15
pay = (shift - breaks) / 60 * 21
print(f"You make ${pay:,.2f} for {span(shift - breaks)} of work.")
```
If the question isn't one to work out, or a number it takes isn't known, write only print("NONE"). Now the question, in one ```python block:"#;

/// Several numbers and something to find out: "the flight is at 6:15, I want
/// to be there two hours before and the drive is 50 minutes, when do I leave".
fn several_steps(q: &str) -> bool {
    if q.len() > 500 || !q.contains('?') {
        return false;
    }
    let low = q.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| low.contains(w));
    // A year or a place's clock is for the model to know.
    if has(&["time is it", "world cup", "who won", "in history", "recipe", "invented", "was born"]) {
        return false;
    }
    let number = |w: &&str| NUMBER_WORDS.contains(w) || w.starts_with(|c: char| c.is_ascii_digit()) && !(w.len() == 4 && (w.starts_with("19") || w.starts_with("20")));
    let numbers = low.split(|c: char| c.is_whitespace() || c == '-').map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(number).count();
    let time = has(&["when ", "what time", "how early", "how late", "how long"]) && has(&["minute", "hour", " at ", "a.m", "p.m", " am", " pm", ":"]);
    let money = has(&[" each", " pay", " owe", " cost", "altogether", " total", " left", "per hour", "an hour", "how much"]) && (low.contains(['$', '%', '\u{20ac}', '\u{a3}']) || has(&["dollar", "euro", "percent", "cents", "each", "left"]));
    numbers >= 2 && time || numbers >= 3 && money
}

/// "340.0 minutes" as people say it, "5 hours and 40 minutes".
fn in_hours(line: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for w in line.split(' ') {
        let long = out.last().and_then(|n| n.parse::<f64>().ok()).filter(|n| (120.0..6000.0).contains(n) && w.starts_with("minutes"));
        if let Some(n) = long {
            let (h, m) = (n.round() as u32 / 60, n.round() as u32 % 60);
            let end = w.trim_start_matches("minutes");
            out.pop();
            out.push(if m == 0 { format!("{h} hours{end}") } else { format!("{h} hours and {m} minute{}{end}", if m == 1 { "" } else { "s" }) });
        } else {
            // "40.0 hours"
            out.push(w.strip_suffix(".0").filter(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or(w).to_string());
        }
    }
    out.join(" ")
}

fn localai_now(what: &str) -> i64 {
    crate::util::fmt_time(crate::util::now_unix(), what, true).parse().unwrap_or(1)
}

/// Talking, a model on this computer answers without thinking first, and then
/// got questions of several steps wrong two times in three. So it writes a
/// small program instead, and what that prints is the answer (5.181).
pub fn worked_out_loud(req: &Request, code_on: bool, stop: &AtomicBool, status: &mut dyn FnMut(&str)) -> Option<String> {
    if req.chat.spoken && !req.carry_on {
        let asked = req.chat.msgs.iter().rfind(|m| m.user).filter(|m| m.attachments.is_empty())?;
        let (y, m, d) = (localai_now("%Y"), localai_now("%m"), localai_now("%d"));
        let today = crate::localai_today::days_from_civil(y, m as _, d as _);
        let known = |q: &str| crate::localai_days::told(q, today).or_else(|| crate::localai_quick::answer(q, today));
        // "And three?" is about the question before it.
        let said: Vec<&str> = req.chat.msgs.iter().filter(|m| m.user).map(|m| m.text.as_str()).collect();
        if let Some(t) = known(&asked.text).or_else(|| crate::localai_quick::whole(&said).and_then(|q| known(&q))) {
            return Some(t);
        }
    }
    if !req.chat.spoken || req.chat.effort != 1 || !code_on || req.model.online || req.carry_on || !cfg!(test) && !tools::sandbox_ready() {
        return None;
    }
    let m = req.chat.msgs.iter().rfind(|m| m.user)?;
    if !m.attachments.is_empty() || !several_steps(&m.text) {
        return None;
    }
    status("Working it out\u{2026}");
    let ask = format!("{BY_PROGRAM}\n{}", m.text);
    let look = Look { req, stop, prompt: Vec::new(), tools: Value::Null, code_on, used: Vec::new() };
    // Said when two programs come to the same: one alone was wrong one time in
    // five, and a wrong time said for certain is worse than none.
    let mut came: Vec<(Vec<f64>, String)> = Vec::new();
    for heat in [0.2, 0.5, 0.7, 0.7] {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let Some(code) = look.say(vec![json!({ "role": "user", "content": ask })], false, heat, 350, Some("sum")).map(|said| program_in(&said)) else { continue };
        // One that only prints words has worked nothing out.
        if !code.contains(" = ") {
            return None;
        }
        let r = run_code(&format!("{CLOCK}{code}"), &[], &[], stop);
        let line = r.printed.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("").trim().replace("minutes minutes", "minutes").replace("hours hours", "hours");
        let line = in_hours(&line);
        if line.contains("NONE") {
            return None;
        }
        let a_sentence = line.len() < 200 && line.split_whitespace().count() > 3 && line.starts_with(char::is_uppercase) && !line.contains(['{', '}', '\\']) && !line.contains(" -");
        if r.state != "fine" || !a_sentence {
            continue;
        }
        let said: Vec<f64> = numbers(&line).iter().map(|n| n.value).collect();
        if said.is_empty() {
            continue;
        }
        if came.iter().any(|c| c.0.len() == said.len() && c.0.iter().zip(&said).all(|(a, b)| close(*a, *b))) {
            return Some(if line.ends_with(['.', '!', '?']) { line } else { line + "." });
        }
        came.push((said, line));
    }
    None
}

/// "Quick" asks for speed: then only what takes no time is checked.
fn takes_time(req: &Request) -> bool {
    req.chat.effort > 0 || cfg!(test) && std::env::var_os("CHECK_QUICK").is_some()
}

fn question(req: &Request) -> Option<String> {
    req.chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.clone())
}

impl Look<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Is this one to work out a second time, from the question's own words?
    fn twice_too(&self, q: &str) -> bool {
        asks_math(q) && worked_twice(self.req, self.code_on) && self.used.iter().all(|t| OWN_WORK.contains(&t.as_str()))
    }

    /// Look an answer over. `status` is told when it takes more than a moment.
    pub fn over(&self, text: &str, status: &mut dyn FnMut(&str)) -> Verdict {
        let q = question(self.req).unwrap_or_default();
        // The project builder has built and run its code already.
        if self.used.iter().any(|t| t == "build_app") {
            return Verdict::default();
        }
        let parts = python_in(text);
        // Code the person sent and the answer quotes may be what's wrong.
        let parts: Vec<String> = parts.into_iter().filter(|p| !squeezed(&q).contains(&squeezed(p))).collect();
        let mut ran = None;
        if !parts.is_empty() && self.code_on {
            let v = self.code(&q, text, &parts, status);
            ran = v.done;
            // A program that works something out: that is looked at too.
            if v.instead.is_some() || v.note.is_some() || !self.twice_too(&q) {
                return v;
            }
        }
        if self.code_on && other_code(text) {
            return Verdict { note: Some("*I haven't tried this code: only Python can be run here.*".into()), ..Default::default() };
        }
        let mut v = self.sums(&q, text, status);
        v.done = v.done.or(ran);
        // Talking, people wait for the first word: one sum of two numbers, the
        // kind the calculator does, isn't worked out again (5.181).
        let small = self.req.chat.spoken && numbers(&q).len() <= 2 && q.len() < 120;
        if self.stopped() || v.note.is_some() || small || !self.twice_too(&q) || !text.contains(|c: char| c.is_ascii_digit()) {
            return v;
        }
        let now = v.instead.clone().unwrap_or_else(|| text.to_string());
        let twice = self.twice(&now, status);
        v.instead = twice.instead.or(v.instead);
        v.done = twice.done.or(v.done);
        v.note = twice.note;
        v
    }

    /// The sums written in the answer.
    fn sums(&self, q: &str, text: &str, status: &mut dyn FnMut(&str)) -> Verdict {
        let asked = sums_off(q);
        let off = |t: &str| sums_off(t).into_iter().filter(|o| !asked.contains(o)).collect::<Vec<_>>();
        let wrong = off(text);
        if wrong.is_empty() {
            return Verdict::default();
        }
        status("Putting a sum right\u{2026}");
        let list: Vec<String> = wrong.iter().take(6).map(|o| format!("{} is {}, not {}.", o.sum, o.is, o.said)).collect();
        let ask = format!("{FROM}The person hasn't got your answer yet. In it, {} Go through what follows from that too. {AGAIN} If it was meant to be wrong, write only KEEP.", list.join(" "));
        let new = self.again(text, &ask, false);
        match new {
            Some(new) if new == "KEEP" => Verdict::default(),
            Some(new) if off(&new).is_empty() => Verdict { instead: Some(new), done: Some("Checked the sums"), note: None },
            _ if self.stopped() => Verdict::default(),
            _ => Verdict { note: Some(format!("*A sum above is off: {} is {}, not {}.*", wrong[0].sum, wrong[0].is, wrong[0].said)), ..Default::default() },
        }
    }

    /// Work the question out again with a program that hasn't seen the answer.
    fn twice(&self, text: &str, status: &mut dyn FnMut(&str)) -> Verdict {
        status("Checking the math\u{2026}");
        let ask = |how: &str| format!("{FROM}Don't answer yet. Work this out with a short Python 3 program first: {how} A night goes past midnight, so add 24 hours to the morning. Print one thing only: the number the question asks for (the last one, if it asks for several). No input, files or internet. If it isn't something to work out, or a number it takes isn't known, the program is just print(\"NONE\"). Call no tools: the program is run for you. Write only the program, in one ```python block.");
        let steps = ask("give every number in the question a variable with a clear name, then work step by step.");
        let first = match self.worked_out(&steps, 0.2) {
            Work::Failed if !self.stopped() => self.worked_out(&steps, 0.7),
            w => w,
        };
        if self.stopped() {
            return Verdict::default();
        }
        let could_not = Verdict { note: Some("*I couldn't check the math in this answer.*".into()), ..Default::default() };
        let (code, first) = match first {
            Work::Number(c, n) => (c, n),
            Work::NotMath => return Verdict::default(),
            Work::Failed => return could_not,
        };
        if agrees(text, first) {
            return Verdict { done: Some("Worked it out twice"), ..Default::default() };
        }
        // The program can be the one that is wrong: a second one decides, and
        // a third where those two don't agree either.
        let again = ask("read the question twice, write what it asks for as a comment, then each step with a comment saying why. Leave every sum to the program.");
        let mut came = vec![(code, first)];
        let (code, first) = loop {
            let next = self.worked_out(&again, 0.7);
            if self.stopped() {
                return Verdict::default();
            }
            if let Work::Number(c, n) = next {
                if agrees(text, n) {
                    return Verdict { done: Some("Worked it out twice"), ..Default::default() };
                }
                if let Some(two) = came.iter().find(|o| close(o.1, n)) {
                    break two.clone();
                }
                came.push((c, n));
            } else {
                came.push((String::new(), f64::NAN));
            }
            if came.len() > 2 {
                return Verdict { note: Some("*Worked out again, this didn't come to the same every time, so check it before you rely on it.*".into()), ..Default::default() };
            }
        };
        let differs = || Verdict { note: Some(format!("*Worked out a second way, this came to {}, so check it before you rely on it.*", tools::fmt_num((first * 100.0).round() / 100.0))), ..Default::default() };
        let result = tools::fmt_num((first * 1e4).round() / 1e4);
        status("Going over the math again\u{2026}");
        let say = format!("{FROM}The person hasn't got your answer yet. Two programs written from the question alone both came to {result}, not to what you wrote. One of them:\n```python\n{}\n```\nRead the question again word by word and find which is right. If your answer was right after all, write only KEEP. If not: {AGAIN}", code.trim());
        match self.again(text, &say, self.req.chat.effort > 0) {
            Some(new) if new == "KEEP" => differs(),
            Some(new) if agrees(&new, first) && sums_off(&new).is_empty() => Verdict { instead: Some(new), done: Some("Worked it out twice"), note: None },
            _ if self.stopped() => Verdict::default(),
            _ => differs(),
        }
    }

    fn worked_out(&self, ask: &str, heat: f64) -> Work {
        let Some(said) = self.say(vec![json!({ "role": "user", "content": ask })], false, heat, 700, Some("sum")) else { return Work::Failed };
        let code = program_in(&said);
        let r = run_code(&code, &[], &[], self.stop);
        if r.state != "fine" {
            return Work::Failed;
        }
        if r.printed.contains("NONE") {
            return Work::NotMath;
        }
        // Models print the numbers they were given too, whatever they are told:
        // the last line holds the answer.
        let last = r.printed.lines().rfind(|l| !l.trim().is_empty()).unwrap_or("");
        match numbers(last).last() {
            Some(n) => Work::Number(code, n.value),
            None => Work::NotMath,
        }
    }

    /// Run the code in the answer, and try it on a few cases.
    fn code(&self, q: &str, text: &str, parts: &[String], status: &mut dyn FnMut(&str)) -> Verdict {
        status("Trying the code\u{2026}");
        let said = |t: &str| vec![q.to_string(), outside_code(t)];
        let ran = run_all(parts, &[], &said(text), self.stop);
        if self.stopped() {
            return Verdict::default();
        }
        if ran.state == "cannot" {
            return Verdict { note: Some(format!("*I couldn't try this code here: {}.*", ran.why)), ..Default::default() };
        }
        if ran.state == "wrong" {
            let ask = format!("{FROM}The person hasn't got your answer yet. This code in it was run and stopped with this: {}\n```python\n{}```\nFind the cause and put it right. {BLOCK} If it is meant to fail, write only KEEP.", ran.why, parts[ran.part]);
            return match self.other_block(text, &parts[ran.part], &ask) {
                Fixed::Yes(new) => Verdict { instead: Some(new), done: Some("Ran the code"), note: None },
                Fixed::Stands => Verdict::default(),
                Fixed::No if self.stopped() => Verdict::default(),
                Fixed::No => Verdict { note: Some(format!("*This code stopped with an error when I ran it: {}*", ran.why)), ..Default::default() },
            };
        }
        let good = Verdict { done: Some("Ran the code"), ..Default::default() };
        // What the question or the answer says comes out, against what does.
        if let Some((call, was_said, got)) = ran.off.first().cloned() {
            status("Putting the code right\u{2026}");
            let list: Vec<String> = ran.off.iter().take(4).map(|(c, s, g)| format!("`{c}` is said to give {s}, but running it gives {g}.")).collect();
            let ask = format!("{FROM}The person hasn't got your answer yet. The code in it was run: {} Go by what the person asked for to see which is right, the code or the words, and put the other right. {AGAIN}", list.join(" "));
            // Only the code came back, bare: it belongs where the old code stood.
            let new = self.again(text, &ask, false).and_then(|n| if blocks(&n).is_empty() && parts.len() == 1 { swapped(text, &parts[0], &n) } else { Some(n) });
            return match new {
                Some(new) if python_in(&new).len() >= parts.len() && holds(&run_all(&python_in(&new), &[], &said(&new), self.stop)) => Verdict { instead: Some(new), ..good },
                _ if self.stopped() => Verdict::default(),
                _ => Verdict { note: Some(format!("*When I ran it, `{call}` gave {got}, not {was_said}.*")), ..good },
            };
        }
        good
    }

    /// The answer with one block of its code written again, if that one works.
    fn other_block(&self, text: &str, old: &str, ask: &str) -> Fixed {
        let new = if self.req.model.online {
            let all = format!("Someone asked:\n{}\n\n{ask}", question(self.req).unwrap_or_default());
            localai::one_answer(&self.req.home, &self.req.model, &all, self.stop).ok()
        } else {
            self.say(vec![json!({ "role": "assistant", "content": text }), json!({ "role": "user", "content": ask })], false, 0.3, old.len() / 2 + 700, Some("code"))
        };
        let Some(new) = new else { return Fixed::No };
        if is_keep(&new) {
            return Fixed::Stands;
        }
        let code = program_in(&new);
        match swapped(text, old, &code).filter(|t| works(t, self.stop)) {
            Some(t) => Fixed::Yes(t),
            None => Fixed::No,
        }
    }

    /// The answer once more, with what a bigger model found wrong in it.
    pub(crate) fn with_these(&self, text: &str, wrong: &str) -> Option<String> {
        self.again(text, &format!("{FROM}The person hasn't got your answer yet. Someone who read it over found this wrong:\n{wrong}\nHold each of these against the question. {AGAIN} If none of them is right, write only KEEP."), false)
    }

    /// The answer once more, with what was found. Only "KEEP" when it stands.
    fn again(&self, text: &str, ask: &str, think: bool) -> Option<String> {
        let new = if self.req.model.online {
            // Long answers would be cut short this way: those keep a note instead.
            if text.len() > 4000 {
                return None;
            }
            let all = format!("Someone asked:\n{}\n\nYou wrote this answer:\n{text}\n\n{ask}", question(self.req).unwrap_or_default());
            localai::one_answer(&self.req.home, &self.req.model, &all, self.stop).ok()?
        } else {
            self.say(vec![json!({ "role": "assistant", "content": text }), json!({ "role": "user", "content": ask })], think, 0.3, text.len() / 2 + 800 + if think { 4000 } else { 0 }, None)?
        };
        let new = new.trim().to_string();
        if is_keep(&new) {
            return Some("KEEP".into());
        }
        // A bare "You're right, it's 12" is no answer to stand in its place.
        let whole = new.len() * 3 >= text.len() && !new.contains("KEEP") && !new.contains("From the app");
        (whole && !localai::repeating(&new)).then_some(new)
    }

    /// What it wrote, the tools it called, and whether it was cut short.
    fn send(&self, body: &Value) -> Option<(String, Vec<Value>, bool)> {
        let (mut out, mut calls, mut cut, mut failed) = (String::new(), Vec::<Value>::new(), false, false);
        localai::stream_lines(&format!("{}/api/chat", localai::OLLAMA), &[], body, self.stop, &mut |l| {
            let Ok(v) = serde_json::from_str::<Value>(l) else { return };
            out.push_str(v["message"]["content"].as_str().unwrap_or(""));
            calls.extend(v["message"]["tool_calls"].as_array().cloned().unwrap_or_default());
            cut |= v["done_reason"] == "length";
            failed |= v["error"].is_string();
        })
        .ok()?;
        (!failed).then_some((out, calls, cut))
    }

    /// Ask the model on this computer something after the same chat. `call`:
    /// what is asked for ("code", "sum") may also come as a call to the tool
    /// that runs or saves it.
    fn say(&self, more: Vec<Value>, think: bool, heat: f64, most: usize, call: Option<&str>) -> Option<String> {
        if self.req.model.online || self.stopped() {
            return None;
        }
        #[cfg(test)]
        if let Some(said) = tests::stand_in(&more) {
            return said;
        }
        let mut msgs = self.prompt.clone();
        msgs.extend(more);
        let mut options = localai::run_options(&self.req.model.id);
        localai::careful(&mut options);
        options["temperature"] = json!(heat);
        options["num_predict"] = json!(most);
        let mut body = json!({ "model": self.req.model.id, "messages": msgs, "stream": true, "options": options });
        if self.tools.as_array().is_some_and(|t| !t.is_empty()) {
            body["tools"] = self.tools.clone();
        }
        if self.req.model.think {
            body["think"] = json!(think);
        }
        // A tool call too garbled to read ends in an error: then without tools.
        let first = self.send(&body);
        let (mut out, mut calls, mut cut) = match first {
            None if body["tools"].is_array() && !self.stopped() => {
                body["tools"] = json!([]);
                self.send(&body)?
            }
            r => r?,
        };
        // Asking for a tool instead of writing: told once that there is none
        // to wait for. Sent on top of the rest, so nothing is read again.
        let wrote = |c: &Value| ["code", "content", "expression"].iter().any(|k| c["function"]["arguments"][*k].is_string());
        if out.trim().is_empty() && !calls.is_empty() && !calls.iter().any(wrote) && !self.stopped() {
            let msgs = body["messages"].as_array_mut()?;
            msgs.push(json!({ "role": "assistant", "content": "", "tool_calls": [calls[0]] }));
            msgs.push(json!({ "role": "tool", "tool_name": calls[0]["function"]["name"], "content": "No tool is needed or there now. Write it yourself, as text, just as asked: it is run for you." }));
            (out, calls, cut) = self.send(&body)?;
        }
        if let Some(i) = out.rfind("</think>") {
            out = out[i + 8..].to_string();
        }
        if cfg!(test) && std::env::var_os("CHECK_TRACE").is_some() {
            eprintln!("--- {}\n>>> {out}\n{calls:?} cut {cut}\n", msgs_end(&body));
        }
        if cut || self.stopped() {
            return None;
        }
        if out.trim().is_empty() && call.is_some() {
            let a = &calls.first()?["function"]["arguments"];
            out = match (a["code"].as_str().or(a["content"].as_str()), a["expression"].as_str().filter(|_| call == Some("sum"))) {
                (Some(c), _) => c.to_string(),
                (_, Some(e)) => format!("print({:.12})", tools::calc(e).ok()?),
                _ => return None,
            };
        }
        (!out.trim().is_empty()).then(|| out.trim().to_string())
    }
}

fn msgs_end(body: &Value) -> String {
    body["messages"].as_array().and_then(|m| m.last()).and_then(|m| m["content"].as_str()).unwrap_or("").to_string()
}

enum Fixed {
    Yes(String),
    Stands,
    No,
}

fn is_keep(s: &str) -> bool {
    s.trim_matches(|c: char| !c.is_alphanumeric()) == "KEEP"
}

/// The answer with this block's code changed for other code.
fn swapped(text: &str, old: &str, new: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let want: Vec<&str> = old.lines().map(str::trim).collect();
    let at = (0..lines.len().saturating_sub(want.len())).find(|i| lines[*i].trim_start().starts_with("```") && lines[i + 1..].iter().zip(&want).filter(|(a, b)| a.trim() == **b).count() == want.len())?;
    let indent: String = lines[at].chars().take_while(|c| *c == ' ').collect();
    let mut out: Vec<String> = lines[..=at].iter().map(|l| l.to_string()).collect();
    out.extend(new.trim_end().lines().map(|l| if l.is_empty() { String::new() } else { format!("{indent}{l}") }));
    out.extend(lines[at + 1 + want.len()..].iter().map(|l| l.to_string()));
    Some(out.join("\n"))
}

enum Work {
    Number(String, f64),
    NotMath,
    Failed,
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= a.abs().max(b.abs()) * 1e-3 + 1e-9
}

/// Is what the program came to among the answer's results?
fn agrees(text: &str, worked: f64) -> bool {
    finals(text).iter().any(|f| same(*f, worked))
}

fn holds(r: &Ran) -> bool {
    r.state == "fine" && r.failed.is_empty() && r.off.is_empty()
}

pub(crate) fn works(text: &str, stop: &AtomicBool) -> bool {
    let parts = python_in(text);
    if parts.is_empty() {
        return false;
    }
    let r = run_all(&parts, &[], &[], stop);
    r.state == "fine" && r.failed.is_empty()
}

fn squeezed(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The line in the chat that says something was checked.
pub fn mark(words: &str) -> Event {
    Event::Tool(ToolNote { name: "checked".into(), words: words.into(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// What a stand-in model says next, and what it was asked.
        static SAYS: std::cell::RefCell<Option<(Vec<&'static str>, Vec<String>)>> = const { std::cell::RefCell::new(None) };
    }

    pub fn stand_in(more: &[Value]) -> Option<Option<String>> {
        SAYS.with_borrow_mut(|s| {
            let (says, asked) = s.as_mut()?;
            asked.push(more.last().and_then(|m| m["content"].as_str()).unwrap_or("").to_string());
            Some(if says.is_empty() { None } else { Some(says.remove(0).to_string()) })
        })
    }

    /// Look over an answer with a stand-in model: the verdict and what it was asked.
    fn look(q: &str, answer: &str, says: &[&'static str]) -> (Verdict, Vec<String>) {
        look_with(1, q, answer, says)
    }

    fn look_with(effort: u8, q: &str, answer: &str, says: &[&'static str]) -> (Verdict, Vec<String>) {
        SAYS.set(Some((says.to_vec(), Vec::new())));
        let mut chat = localai::Chat::new("", "m", effort);
        chat.msgs.push(localai::Msg::ask(q));
        let req = Request { home: std::path::PathBuf::from("/nonexistent"), chat, model: localai::Model { id: "m".into(), tools: true, ..Default::default() }, carry_on: false };
        let v = Look { req: &req, stop: &AtomicBool::new(false), prompt: Vec::new(), tools: Value::Null, code_on: true, used: Vec::new() }.over(answer, &mut |_| {});
        (v, SAYS.take().unwrap().1)
    }

    #[test]
    fn everyday_answers_cost_nothing() {
        for (q, a) in [("How are you?", "Fine, thanks!"), ("When was the moon landing?", "On 20 July 1969, with 3 men aboard."), ("How do I update?", "Run this:\n```bash\nsudo pacman -Syu\n```")] {
            assert_eq!(look(q, a, &[]), (Verdict::default(), Vec::new()));
        }
    }

    #[test]
    fn spoken_questions_of_several_steps_are_worked_out_first() {
        for q in ["I need to be at the airport two hours before my flight at 6:15 a.m. and the drive is 50 minutes. When should I leave?", "I go to bed at 11.30 and my alarm is at 6.45. How long do I sleep?", "Three of us split an $84 bill plus 20% tip. What does each of us pay?", "My shift starts at 9. It takes me 25 minutes to get ready, 15 to eat and 35 to drive. When do I have to get up?"] {
            assert!(several_steps(q), "{q}");
        }
        for q in ["When did the war end, in 1944 or 1945?", "What's 23 times 17?", "What time is it in Tokyo when it is 9 pm in Chicago?", "Set a timer for 10 minutes and one for 25.", "Who won the world cup at 3 goals to 0, and how long was it?", "How are you?", "Remind me at 9:30 tomorrow?", "Wake me when it is 7?"] {
            assert!(!several_steps(q), "{q}");
        }
        for (line, said) in [("It takes 340.0 minutes.", "It takes 5 hours and 40 minutes."), ("You need 45 minutes.", "You need 45 minutes."), ("You work 40.0 hours a week.", "You work 40 hours a week."), ("That's 240 minutes, or so.", "That's 4 hours, or so.")] {
            assert_eq!(in_hours(line), said);
        }
        let run = |spoken: bool, says: &[&'static str]| {
            SAYS.set(Some((says.to_vec(), Vec::new())));
            let mut chat = localai::Chat { spoken, ..localai::Chat::new("", "m", 1) };
            chat.msgs.push(localai::Msg::ask("My flight is at 6:15 and the drive is 50 minutes. When do I leave?"));
            let req = Request { home: std::path::PathBuf::from("/nonexistent"), chat, model: localai::Model { id: "m".into(), tools: true, ..Default::default() }, carry_on: false };
            worked_out_loud(&req, true, &AtomicBool::new(false), &mut |_| {})
        };
        assert!(run(false, &["print('You leave at 5:25 AM')"]).is_none(), "typed: it thinks for itself");
        if !tools::sandbox_ready() {
            return;
        }
        let Some(said) = run(true, &["```python\nflight = am(6, 15)\nprint(f'You leave at {clock(flight - 50)}, {span(between(pm(11, 30), flight + 30))} on')\n```", "x = oops", "```python\nf = am(6, 15)\nprint(f'You should leave at {clock(f - 50)}, {span(f + 30 + 30)} on.')\n```"]) else { return };
        assert_eq!(said, "You should leave at 5:25 AM, 7 hours and 15 minutes on.");
        for no in ["x = 1\nprint('NONE')", "print(5)", "oops(", "print('You leave at 5 as always')"] {
            assert!(run(true, &[no; 4]).is_none(), "{no}");
        }
        // Each time something else: nothing is said for certain.
        assert!(run(true, &["x = 1\nprint('You leave at 1:10 AM')", "x = 1\nprint('You leave at 2:10 AM')", "x = 1\nprint('You leave at 3:10 AM')"]).is_none());
    }

    const EGGS: &str = "3 boxes hold 24 eggs each. 17 are sold. How many are left?";

    #[test]
    fn a_wrong_sum_is_put_right_or_said() {
        let q = "Tell me about dozens";
        let (v, asked) = look(q, "Three of them: 12 \u{d7} 3 = 35 eggs.", &["Three of them: 12 \u{d7} 3 = 36 eggs."]);
        assert_eq!(v.instead.as_deref(), Some("Three of them: 12 \u{d7} 3 = 36 eggs."));
        assert!(asked.len() == 1 && asked[0].contains("12 * 3 is 36, not 35."), "{asked:?}");
        // No better the second time: said plainly, and the answer stays.
        let (v, _) = look(q, "Three of them: 12 \u{d7} 3 = 35 eggs.", &["Three of them: 12 \u{d7} 3 = 37 eggs."]);
        assert!(v.instead.is_none() && v.note.unwrap().contains("12 * 3 is 36, not 35"));
        assert_eq!(look(q, "12 \u{d7} 3 = 35, as Orwell put it.", &["KEEP"]).0, Verdict::default());
        // The person's own wrong sum, repeated to them.
        assert_eq!(look("Is 2 + 2 = 5?", "You wrote 2 + 2 = 5.", &["print('NONE')"]).0.instead, None);
    }

    #[test]
    fn math_is_worked_out_twice_and_two_against_one_decide() {
        if !box_here() {
            return;
        }
        let twice = Some("Worked it out twice");
        let (v, asked) = look(EGGS, "**55 eggs** are left.", &["```python\nprint(3 * 24 - 17)\n```"]);
        assert_eq!((v.done, v.instead, v.note, asked.len()), (twice, None, None, 1));
        assert!(!asked[0].contains("55"), "the program must not see the answer");
        // The first program is the one that is wrong.
        let (v, _) = look(EGGS, "**55 eggs** are left.", &["```python\nprint(24 - 17)\n```", "```python\nprint(72 - 17)\n```"]);
        assert_eq!((v.done, v.instead, v.note), (twice, None, None));
        // Two programs against the answer, and the new answer agrees with them.
        let p = "```python\nprint(3 * 24 - 17)\n```";
        let (v, _) = look(EGGS, "**54 eggs** are left.", &[p, p, "**55 eggs** are left."]);
        assert_eq!((v.done, v.instead.as_deref(), v.note), (twice, Some("**55 eggs** are left."), None));
        // It stands by its answer, or can't put it right: said, not hidden.
        for says in [vec![p, p, "KEEP"], vec![p, p, "**53 eggs** are left."]] {
            let (v, _) = look(EGGS, "**54 eggs** are left.", &says);
            assert!(v.instead.is_none() && v.done.is_none() && v.note.unwrap().contains("this came to 55"));
        }
        // Where two programs differ a third decides; three different ones decide nothing.
        let (nine, seven) = ("```python\nprint(9)\n```", "```python\nprint(7)\n```");
        let (v, _) = look(EGGS, "**54 eggs** are left.", &[p, nine, p, "**55 eggs** are left."]);
        assert_eq!((v.done, v.instead.as_deref(), v.note), (twice, Some("**55 eggs** are left."), None));
        let (v, _) = look(EGGS, "**55 eggs** are left.", &[seven, nine, p]);
        assert_eq!((v.done, v.instead, v.note), (twice, None, None));
        for says in [vec![p, nine, seven], vec![p, nine, "no"]] {
            let (v, _) = look(EGGS, "**54 eggs** are left.", &says);
            assert!(v.instead.is_none() && v.done.is_none() && v.note.unwrap().contains("the same every time"));
        }
        assert!(look(EGGS, "**55 eggs** are left.", &["```python\nprint(\n```", "no"]).0.note.unwrap().contains("couldn't check"));
        assert_eq!(look(EGGS, "**55 eggs** are left.", &["```python\nprint('NONE')\n```"]).0, Verdict::default());
    }

    #[test]
    fn code_is_tried_and_only_put_right_for_good_reason() {
        if !box_here() {
            return;
        }
        let q = "Write a Python function add that adds two numbers";
        let a = "Here you go:\n\n```python\ndef add(a, b):\n    return a - b\n```\n\nEnjoy.";
        let good = a.replace("a - b", "a + b");
        // It stops with an error: put right, or said.
        let bad = a.replace("    return a - b", "    return a - b)");
        let (v, _) = look(q, &bad, &["```python\ndef add(a, b):\n    return a + b\n```"]);
        assert!(v.instead.unwrap().contains("a + b"));
        let (v, _) = look(q, &bad, &["```python\ndef add(a, b:\n```"]);
        assert!(v.instead.is_none() && v.note.unwrap().contains("SyntaxError"));
        // What the person or the answer says comes out has to come out, at no cost when it does.
        let (v, asked) = look("Write add, so that add(2, 3) == 5", &good, &[]);
        assert_eq!((v.done, v.note, asked.len()), (Some("Ran the code"), None, 0));
        let fixed = "Here you go:\n\n```python\ndef add(a, b):\n    return a + b\n```\n\nEnjoy.";
        let (v, asked) = look("Write add, so that add(2, 3) == 5", a, &[fixed]);
        assert!(v.instead.as_deref() == Some(fixed) && asked[0].contains("`add(2, 3)` is said to give 5, but running it gives -1."), "{asked:?}");
        // Only the code comes back, without its frame: the rest of the answer stays.
        let (v, _) = look("Write add, so that add(2, 3) == 5", a, &["def add(a, b):\n    return a + b"]);
        assert_eq!(v.instead.as_deref(), Some(fixed));
        // Words without the code are no answer.
        let (v, _) = look("Write add, so that add(2, 3) == 5", a, &["The function now adds both numbers and gives them back, enjoy using it."]);
        assert!(v.instead.is_none() && v.note.unwrap().contains("gave -1, not 5"));
        let claim = format!("{good}\n\n`add(1, 2)` returns `4`.");
        let (v, _) = look(q, &claim, &["```python\ndef add(a, b):\n    return a + b\n```\n`add(1, 2)` returns `4`."]);
        assert!(v.instead.is_none() && v.note.unwrap() == "*When I ran it, `add(1, 2)` gave 3, not 4.*");
        // Not to be tried here: said.
        let (v, _) = look(q, "```python\nimport not_here_at_all\nnot_here_at_all.go()\n```", &[]);
        assert_eq!(v.note.as_deref(), Some("*I couldn't try this code here: it needs not_here_at_all.*"));
    }

    fn off(t: &str) -> Vec<String> {
        sums_off(t).into_iter().map(|o| format!("{} is {} not {}", o.sum, o.is, o.said)).collect()
    }

    #[test]
    fn sums_that_do_not_come_out_are_found() {
        for (t, want) in [
            ("So 12 \u{d7} 37 = 434 eggs.", "12 * 37 is 444 not 434"),
            ("$1,200 \u{d7} 1.05 = $1,265", "1,200 * 1.05 is 1260 not 1,265"),
            ("$$ 17 \\times 0.35 = 5.85 $$", "17 * 0.35 is 5.95 not 5.85"),
            ("15% of 80 = 14", "15% * 80 is 12 not 14"),
            ("- 40 + 25 + 10 = 85", "40 + 25 + 10 is 75 not 85"),
            ("2. 100 / 8 = 12.4", "100 / 8 is 12.5 not 12.4"),
            ("\\frac{3}{4} + 1 = 1.5", "((3)/(4)) + 1 is 1.75 not 1.5"),
            ("**10 - 3 x 2 = 14**", "10 - 3 * 2 is 4 not 14"),
            ("Total: 5 + 6 = 11 + 4 = 16", "11 + 4 is 15 not 16"),
        ] {
            assert_eq!(off(t), [want], "{t}");
        }
    }

    #[test]
    fn right_sums_and_other_things_with_an_equals_sign_are_left_alone() {
        for t in [
            "12 \u{d7} 37 = 444", "100 / 3 = 33.33", "100 / 3 \u{2248} 33", "2/3 = 0.67", "2 / 3 = 0.66", "5/20 \u{d7} 100 = 25%", "3/12 = 25%", "$3.00 / 4 = 75 cents",
            "33.33 \u{d7} 3 = 100", "3.14 \u{d7} 5^2 = 78.54", "x + 3 = 7", "2x + 3 = 7", "f(2) = 4", "y = 3x + 2", "3(4) + 2 = 14", "1 + 1 = 10 in binary", "It is wrong to say 2 + 2 = 5.",
            "a = 5, b = 3 \u{d7} 2 = 6", "2019-2024 = 5 years", "13 / 4 = 3 remainder 1", "3 \u{d7} 4 = 12 \u{d7} 2 = 24", "3 * 4 = 6 * 2", "90 / 60 = 1 hour 30 minutes", "2 + 2 = 4k", "3 \u{d7} 1.1 million = 3.3 million",
            "1.5 \u{d7} 2 = 3 million", "10:30 + 2 = 12:30", "1 1/2 + 3 = 4.5", "if 3 + 4 >= 8", "1,234 \u{d7} 987 \u{2248} 1,200,000", "7 / 2 = 3 1/2", "5! = 120", "240,000 \u{d7} 0.004167 = 1,000",
            "```\n3 + 4 = 8\n```", "| 3 + 4 | = 7 |", "2 + 3\u{b2} = 11", "\u{221a}16 + 3 = 7", "Room 4 - 2 = 2 beds", "10^3 = 1,000", ".20*30 = 6", "so .4 \u{d7} 2 = .8", "15 pages x 1/3 = 5 pages", "7 \u{d7} 8 = 56. 3 + 4 = 7.",
        ] {
            assert_eq!(off(t), Vec::<String>::new(), "{t}");
        }
    }

    #[test]
    fn only_questions_to_work_out_are_worked_out_twice() {
        for q in ["A shop sells 3 boxes of 24 eggs. How many eggs?", "What's 17% of 240?", "If I save $50 a month at 4% for ten years, how much will I have?", "12*37", "What is the square root of 2025?", "Split a bill of $84 between three people", "His recipe for a gallon takes 6 lemons. He makes 4 gallons and 1 more, how many lemons does he need?"] {
            assert!(asks_math(q), "{q}");
        }
        for q in ["How are you?", "How many people live in Denver?", "What happened in 1969 and 1972?", "Write a Python function that adds 2 and 3", "Write a story about 3 bears and 7 dwarves", "Tell me about World War 2", "A recipe for 4 people with 2 onions", "Write a script that counts how many of 3, 5 and 7 are odd?", "Plan a trip for two"] {
            assert!(!asks_math(q), "{q}");
        }
    }

    #[test]
    fn an_answer_is_held_against_what_the_program_came_to() {
        assert!(agrees("3 \u{d7} 24 = 72, minus 17.\n\nThere are **55 eggs** left.", 55.0));
        assert!(!agrees("3 \u{d7} 24 = 72, minus 17.\n\nThere are **54 eggs** left.", 55.0));
        assert!(agrees("She earned **$5.95** and has **55** left.", 55.0));
        assert!(agrees("That is about **33.3%**.", 33.333333));
        assert!(agrees("You'd have **$1,234.57**.", 1234.5678));
        assert!(!agrees("You'd have **$1,234**.", 1300.0));
    }

    #[test]
    fn code_is_found_in_an_answer() {
        assert_eq!(python_in("Here:\n```python\ndef f():\n    return 1\n```\nand\n```bash\npip install x\ny\n```"), ["def f():\n    return 1\n"]);
        assert!(python_in("```python\nprint(1)\n```").is_empty(), "a single line isn't a program");
        let t = "Here:\n\n  ```python\n  a = 1\n  b = a.x\n  ```\nDone.";
        assert_eq!(swapped(t, &python_in(t)[0], "a = 1\nif a:\n    b = 2").unwrap(), "Here:\n\n  ```python\n  a = 1\n  if a:\n      b = 2\n  ```\nDone.");
    }

    #[test]
    fn a_program_in_a_file_is_looked_over() {
        let go = AtomicBool::new(false);
        assert!(file_problem("json", "{\"a\": 1,}", &go).is_some() && file_problem("json", "{\"a\": 1}", &go).is_none());
        if box_here() {
            assert!(file_problem("py", "import sys\nprint(sys.argv[1)", &go).unwrap().contains("SyntaxError"));
            assert_eq!(file_problem("py", "import sys\nprint(sys.argv[1])", &go), None);
            assert_eq!(file_problem("py", "name = input()\nprint(name)", &go), None);
            assert!(file_problem("sh", "if true; then\necho hi\n", &go).unwrap().contains("syntax error"));
            assert_eq!(file_problem("sh", "for f in *; do echo \"$f\"; done\n", &go), None);
        }
        assert!(other_code("```js\na\nb\nc\nd\ne\nf\n```") && !other_code("```bash\nsudo pacman -Syu\n```"));
    }

    fn box_here() -> bool {
        // Where the box can't be made (some build machines) nothing is run.
        tools::sandbox_ready() && run_code("x = 1", &[], &[], &AtomicBool::new(false)).state == "fine"
    }

    #[test]
    fn code_is_tried_in_the_box() {
        if !box_here() {
            return;
        }
        let go = AtomicBool::new(false);
        let run = |c: &str, t: &[&str]| run_code(c, &t.iter().map(|x| x.to_string()).collect::<Vec<_>>(), &[], &go);
        assert_eq!(run("print(6*7)", &[]).printed.trim(), "42");
        let r = run("def f(x):\n    return x + 1", &["assert f(1) == 2", "assert f(1) == 3", "assert g(1) == 1"]);
        assert_eq!((r.state.as_str(), r.passed, r.failed), ("fine", 1, vec![("assert f(1) == 3".to_string(), "2".to_string())]));
        for (c, why) in [("def f(:\n  1", "SyntaxError"), ("a = [1]\nprint(a[3])", "IndexError"), ("def f(x):\n    return math.sqrt(x)", "never imported"), ("x = '1' + 1", "TypeError"), ("def f(n):\n    return f(n)\nf(1)", "RecursionError")] {
            let r = run(c, &[]);
            assert!(r.state == "wrong" && r.why.contains(why), "{c}: {r:?}");
        }
        for c in ["import pandas_not_here\nprint(1)", "n = input('Name? ')\nprint(n)", "open('/home/x/notes.txt').read()", "print(total)", "import urllib.request\nurllib.request.urlopen('http://example.com')", "import os\nos.abort()"] {
            assert_eq!(run(c, &[]).state, "cannot", "{c}");
        }
    }

    /// Right programs that need what the box hasn't: nobody is told that
    /// they are wrong.
    #[test]
    fn what_the_box_lacks_is_no_mistake_of_the_program() {
        if !box_here() {
            return;
        }
        let go = AtomicBool::new(false);
        let run = |c: &str| run_code(c, &[], &[], &go);
        for c in ["import sys\nfor l in sys.stdin.readlines():\n    print(l)", "import sys\nd = sys.stdin.buffer.read()", "import sys\nprint(sys.stdin.fileno())", "import os\nk = os.environ['API_KEY']", "import sys\n_, a, b = sys.argv", "import subprocess\nsubprocess.run(['false'], check=True)", "import locale\nlocale.setlocale(locale.LC_ALL, 'xx_XX')"] {
            assert_eq!(run(c).state, "cannot", "{c}");
        }
        for (c, says) in [("import sys\nsys.stdout.reconfigure(encoding='utf-8')\nsys.stdout.buffer.write(b'hi')", "hi"), ("import sys\nsys.stdout.writelines(['a', 'b'])", "ab"), ("import pickle\nclass A:\n    x = 3\nprint(pickle.loads(pickle.dumps(A())).x)", "3")] {
            let r = run(c);
            assert_eq!((r.state.as_str(), r.printed.trim()), ("fine", says), "{c}: {}", r.why);
        }
    }

    #[test]
    fn the_box_for_unasked_code_is_shut() {
        if !box_here() {
            return;
        }
        let go = AtomicBool::new(false);
        let see = run_code("import os, socket\nprint(sorted(os.listdir('/')), os.listdir('/tmp'), sorted(os.environ))\nprint([i[1] for i in socket.if_nameindex()])", &[], &[], &go).printed;
        assert!(!see.contains("home") && !see.contains("etc") && !see.contains("root") && see.contains("[]"), "{see}");
        assert!(!see.contains("eth") && !see.contains("wl") && !see.contains("en"), "{see}");
        for c in ["open('/usr/x', 'w')", "import subprocess\nsubprocess.run(['unshare', '-U', 'true'], check=True, capture_output=True)", "f = open('/tmp/big', 'wb')\nfor _ in range(200): f.write(b'0' * 1000000)", "x = bytearray(3 * 10**9)"] {
            assert_ne!(run_code(c, &[], &[], &go).state, "fine", "{c}");
        }
        // Endless code ends, and so does printing without end.
        let t = std::time::Instant::now();
        assert_eq!(run_code("while True: print('x' * 1000)", &[], &[], &go).state, "cannot");
        assert!(t.elapsed().as_secs() < 20);
    }

    /// Known right sums and code, which must all be left alone:
    /// CHECK_RIGHT=file cargo test -p discovery-core left_alone -- --ignored --nocapture
    /// One JSON object a line: {"text": ..} or {"code": .., "tests": [..]}.
    #[test]
    #[ignore]
    fn right_answers_are_left_alone() {
        let (mut n, mut bad) = (0, 0);
        for l in std::fs::read_to_string(std::env::var("CHECK_RIGHT").unwrap()).unwrap().lines() {
            let v: Value = serde_json::from_str(l).unwrap();
            n += 1;
            if let Some(q) = v["q"].as_str() {
                if !asks_math(q) {
                    bad += 1;
                    println!("{q}\n");
                }
            } else if let Some(t) = v["text"].as_str() {
                let o = off(t);
                if !o.is_empty() {
                    bad += 1;
                    println!("{o:?}\n   {t}\n");
                }
            } else {
                let tests: Vec<String> = v["tests"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_string()).collect();
                let r = run_code(v["code"].as_str().unwrap(), &tests, &[v["says"].as_str().unwrap_or("").to_string()], &AtomicBool::new(false));
                if !holds(&r) {
                    bad += 1;
                    println!("{} {} {:?} {:?}\n{}\n", r.state, r.why, r.failed, r.off, v["code"].as_str().unwrap());
                }
            }
        }
        println!("{bad} of {n} right ones were called wrong or couldn't be tried");
    }

    /// Real questions to a real model, with what the check did to each answer:
    /// CHECK_ASK=in.jsonl CHECK_OUT=out.jsonl DISCOVERY_TEST_MODEL=qwen3.5:4b CHECK_EFFORT=0 cargo test -p discovery-core real_questions -- --ignored
    #[test]
    #[ignore]
    fn real_questions_to_a_real_model() {
        use std::io::Write;
        let home = std::env::temp_dir().join(localai::new_id("check-"));
        std::fs::create_dir_all(&home).unwrap();
        let id = std::env::var("DISCOVERY_TEST_MODEL").unwrap();
        let model = localai::models(&home, &localai::load_prefs(&home)).into_iter().find(|m| m.id == id).expect("the model is there");
        let effort: u8 = std::env::var("CHECK_EFFORT").ok().and_then(|e| e.parse().ok()).unwrap_or(1);
        let mut out = std::fs::File::options().create(true).append(true).open(std::env::var("CHECK_OUT").unwrap()).unwrap();
        for l in std::fs::read_to_string(std::env::var("CHECK_ASK").unwrap()).unwrap().lines() {
            let mut v: Value = serde_json::from_str(l).unwrap();
            let mut chat = localai::Chat::new("", &id, effort);
            chat.msgs.push(localai::Msg::ask(v["q"].as_str().unwrap()));
            let req = Request { home: home.clone(), chat, model: model.clone(), carry_on: false };
            let (start, mut text, mut first, mut looked) = (std::time::Instant::now(), String::new(), None::<String>, 0.0);
            let (mut used, mut status, mut end) = (Vec::new(), Vec::new(), None);
            // An answer known to be right or wrong ("given") goes straight to the check.
            if let Some(given) = v["given"].as_str().map(str::to_string) {
                let prompt = vec![json!({ "role": "user", "content": v["q"] })];
                let look = Look { req: &req, stop: &AtomicBool::new(false), prompt, tools: Value::Null, code_on: true, used: Vec::new() }.over(&given, &mut |_| {});
                v["came"] = json!(format!("{look:?}"));
                v["final"] = json!(format!("{}{}", look.instead.as_deref().unwrap_or(&given), look.note.map(|n| format!("\n\n{n}")).unwrap_or_default()));
                v["seconds"] = json!([0.0, start.elapsed().as_secs_f64()]);
                v["first"] = json!(given);
                v["checked"] = json!(true);
                writeln!(out, "{v}").unwrap();
                continue;
            }
            localai::run(&req, &std::sync::Arc::new(AtomicBool::new(false)), &mut |e| match e {
                Event::Text(t) => text.push_str(&t),
                Event::TakeBack(t) => text.truncate(text.len() - t.len()),
                Event::Status(w) => {
                    if first.is_none() && ["Checking", "Trying", "Putting a sum"].iter().any(|x| w.starts_with(x)) {
                        first = Some(text.clone());
                        looked = start.elapsed().as_secs_f64();
                    }
                    status.push(w);
                }
                Event::Tool(t) => used.push(format!("{}: {}", t.name, t.words)),
                Event::Done(e) => end = e,
                _ => {}
            });
            let all = start.elapsed().as_secs_f64();
            v["first"] = json!(first.clone().unwrap_or_else(|| text.clone()));
            v["final"] = json!(text);
            v["checked"] = json!(first.is_some());
            v["seconds"] = json!([if first.is_some() { looked } else { all }, all]);
            v["used"] = json!(used);
            v["status"] = json!(status);
            v["error"] = json!(end);
            writeln!(out, "{v}").unwrap();
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn odd_text_does_no_harm() {
        let bits = ["\\boxed", "\\boxed{", "}", "{", "\u{539f}", "\u{e9}", "=", " = ", "3", "4.5", ".", ",", "+", "-", "*", "/", "^", "%", "(", ")", " ", "\n", "```", "```python\n", "~~~", "\\frac{", "\\text{", "**", "x", "\u{2248}", "\u{1f600}", "\u{a0}", "$", "1/3", "\u{2212}", "12", "'", "\"", "\t", "- ", "\u{130}", "of", "about ", "\u{b2}", "\u{663}"];
        let mut n = 7u64;
        for _ in 0..60_000 {
            let mut t = String::new();
            for _ in 0..(n >> 7) % 14 + 1 {
                n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                t.push_str(bits[(n >> 33) as usize % bits.len()]);
            }
            n = n.wrapping_mul(6364136223846793005).wrapping_add(1);
            let r = std::panic::catch_unwind(|| {
                sums_off(&t);
                asks_math(&t);
                finals(&t);
                blocks(&t);
                outside_code(&t);
                python_in(&t);
                program_in(&t);
                other_code(&t);
                agrees(&t, 3.0);
                squeezed(&t);
                swapped(&t, "3", "4");
            });
            assert!(r.is_ok(), "{t:?}");
        }
    }
}
