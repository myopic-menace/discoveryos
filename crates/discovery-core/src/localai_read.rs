//! Long documents: a model keeps only so much in mind at once, so of a
//! document that doesn't fit it gets the beginning and the passages that go
//! with the question, and a tool to read on from any place.

use serde_json::{json, Value};
use crate::localai_meaning::{self as meaning, NEAR};
use std::collections::{BTreeSet, HashMap};

/// About how long a passage is, in bytes.
const PASSAGE: usize = 900;

/// Letters without accents and capitals, so "Cafe" finds "Café". Each letter
/// stays one letter or becomes none, never several.
pub fn plain(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => 'c',
            'ď' | 'đ' => 'd',
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
            'ğ' | 'ģ' | 'ĝ' | 'ġ' => 'g',
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
            'ķ' => 'k',
            'ł' | 'ľ' | 'ļ' | 'ĺ' => 'l',
            'ñ' | 'ń' | 'ň' | 'ņ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
            'ř' | 'ŕ' => 'r',
            'ś' | 'š' | 'ş' | 'ș' => 's',
            'ť' | 'ţ' | 'ț' => 't',
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => 'u',
            'ý' | 'ÿ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            '\u{2019}' => '\'',
            c => c,
        })
        .collect()
}

/// The words of a question that say what it is about.
pub(crate) fn telling(q: &str) -> BTreeSet<String> {
    const COMMON: [&str; 73] = [
        "the", "and", "for", "are", "was", "were", "with", "that", "this", "what", "when", "where", "which", "who", "why", "how", "does", "did", "from", "into", "about", "have", "has", "had", "not", "but", "you", "your", "can", "could", "would", "should", "will", "please", "tell", "say", "says", "said", "give", "show", "find", "file", "document", "pdf", "attached", "attachment", "there", "their", "they", "them", "its", "his", "her", "our", "out", "any", "all", "some", "much", "many", "more", "than", "then", "also", "just", "summarize", "summary", "read", "look", "word", "whether", "might", "mention",
    ];
    words(q).into_iter().filter(|w| (w.len() > 2 || w.bytes().any(|b| b.is_ascii_digit())) && !COMMON.contains(&w.as_str())).collect()
}

fn words(s: &str) -> Vec<String> {
    plain(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .flat_map(|w| {
            // One form for one and many: "cats" goes with "cat".
            let one = |w: &str| if w.len() > 3 && w.ends_with('s') && !w.ends_with("ss") && !["this", "does", "says", "yes"].contains(&w) { w[..w.len() - 1].to_string() } else { w.to_string() };
            if w.chars().any(no_spaces) { pieces(w) } else { vec![one(w)] }
        })
        .collect()
}

/// Chinese, Japanese, Thai and their neighbours write a sentence as one word.
fn no_spaces(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}')
}

/// Such a sentence in pieces of two letters, which is how it is searched
/// (5.161: nothing was ever found in one).
fn pieces(w: &str) -> Vec<String> {
    let c: Vec<char> = w.chars().collect();
    if c.len() == 1 {
        return vec![w.to_string()];
    }
    c.windows(2).map(|p| p.iter().collect()).collect()
}

/// The text in passages, cut at the ends of paragraphs or lines: (from, to) in bytes.
fn passages(t: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    while from < t.len() {
        let mut to = (from + PASSAGE).min(t.len());
        while !t.is_char_boundary(to) {
            to += 1;
        }
        if to < t.len() {
            let mut half = from + (to - from) / 2;
            while !t.is_char_boundary(half) {
                half += 1;
            }
            let late = &t[half..to];
            to = late.rfind("\n\n").map(|i| half + i + 2).or_else(|| late.rfind('\n').map(|i| half + i + 1)).or_else(|| late.rfind(". ").map(|i| half + i + 2)).unwrap_or(to);
        }
        out.push((from, to));
        from = to;
    }
    out
}

/// The passages that go best with `ask`, in the order they stand in the text
/// and at most `most` bytes in all; ones that touch become one. Rare words
/// count for more than ones that are everywhere. `near`: how close each
/// passage is in meaning, where that is known. `always`: so many of the
/// closest count even when none is close. "A parrot" came first under
/// "Birds", and was dropped for not being near enough.
fn best(t: &str, ask: &str, from: usize, most: usize, near: &HashMap<usize, f32>, always: usize) -> Vec<(usize, usize)> {
    let want = telling(ask);
    if want.is_empty() {
        return Vec::new();
    }
    let all: Vec<((usize, usize), Vec<String>)> = passages(t).into_iter().filter(|p| p.1 > from).map(|p| (p, words(&t[p.0..p.1]))).collect();
    let mut seen_in: HashMap<&str, usize> = HashMap::new();
    for (_, w) in &all {
        for k in w.iter().filter(|x| want.contains(*x)).collect::<BTreeSet<_>>() {
            *seen_in.entry(k.as_str()).or_default() += 1;
        }
    }
    let n = all.len() as f64;
    // Words that stand next to each other in the question count once more
    // when they do in the text ("section 97").
    let asked = words(ask);
    let pairs: Vec<(&String, &String)> = asked.iter().zip(asked.iter().skip(1)).filter(|(a, b)| want.contains(*a) && want.contains(*b)).collect();
    let mut scored: Vec<(f64, (usize, usize))> = all
        .iter()
        .filter_map(|(p, w)| {
            let mut score = 0.0;
            for k in &want {
                let times = w.iter().filter(|x| *x == k).count() as f64;
                if times > 0.0 {
                    score += (1.0 + n / seen_in[k.as_str()] as f64).ln() * (times / (times + 1.0));
                }
            }
            for (a, b) in &pairs {
                if w.iter().zip(w.iter().skip(1)).any(|(x, y)| x == *a && y == *b) {
                    score += (1.0 + n).ln();
                }
            }
            (score > 0.0).then_some((score, *p))
        })
        .collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    // Places in the two lists are added up, not scores, which don't compare:
    // what leads either list comes early.
    let mut by_meaning: Vec<(f32, (usize, usize))> = all.iter().filter_map(|(p, _)| Some((*near.get(&p.0)?, *p))).collect();
    by_meaning.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    let close = by_meaning.iter().take_while(|n| n.0 >= NEAR).count();
    by_meaning.truncate(close.max(always));
    by_meaning.retain(|n| n.0 >= NEAR / 2.0);
    if !by_meaning.is_empty() {
        let mut both: HashMap<(usize, usize), f64> = HashMap::new();
        for (i, p) in scored.iter().map(|s| s.1).enumerate().chain(by_meaning.iter().map(|s| s.1).enumerate()) {
            *both.entry(p).or_default() += 1.0 / (4.0 + i as f64);
        }
        scored = both.into_iter().map(|(p, s)| (s, p)).collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    }
    let mut used = 0;
    let mut take: Vec<(usize, usize)> = Vec::new();
    for (_, p) in scored {
        let len = p.1 - p.0;
        if used + len > most {
            break;
        }
        used += len;
        take.push(p);
    }
    take.sort();
    let mut out: Vec<(usize, usize)> = Vec::new();
    for p in take {
        match out.last_mut() {
            Some(l) if l.1 >= p.0 => l.1 = p.1,
            _ => out.push(p),
        }
    }
    out
}

fn place(t: &str, byte: usize) -> usize {
    t[..byte].chars().count()
}

/// A document as it goes with a question: whole when it fits in `most` bytes,
/// else its beginning and what goes with the question, saying so. `name`: for
/// telling the model how to read the rest (None: it has no tools).
///
/// What came out is kept: the same message must read the same at each later
/// question, or the model reads the whole chat again.
pub fn fitting(t: &str, ask: &str, most: usize, name: Option<&str>) -> String {
    if t.len() <= most {
        return t.to_string();
    }
    static KEPT: std::sync::Mutex<Vec<(u64, std::sync::Arc<str>)>> = std::sync::Mutex::new(Vec::new());
    let key = meaning::key_of((t, ask, most, name));
    if let Some(k) = crate::util::held(&KEPT).iter().find(|k| k.0 == key) {
        return k.1.to_string();
    }
    let out = cut_to_fit(t, ask, most, name);
    let mut all = crate::util::held(&KEPT);
    if all.len() >= 40 {
        all.remove(0);
    }
    all.push((key, out.as_str().into()));
    out
}

/// Begin on a long document while its question is still being typed.
pub fn ahead(t: &str, seconds: u64, stop: &std::sync::atomic::AtomicBool) {
    meaning::ahead(t, &passages(t), seconds, stop);
}

/// Will a question about this document wait for it to be read by meaning?
pub fn to_be_read(t: &str, most: usize) -> bool {
    t.len() > most && !meaning::has_read(t, passages(t).len())
}

fn cut_to_fit(t: &str, ask: &str, most: usize, name: Option<&str>) -> String {
    let total = t.chars().count();
    // Room is counted in bytes: three times as many for a Chinese letter as
    // for one of ours, and it takes that much more of the model's memory too
    // (5.161: a long Chinese file pushed the question out).
    let letters = |bytes: usize| (bytes as f64 * total as f64 / t.len() as f64) as usize;
    let start = |chars: usize| {
        let head = crate::library::clip(t, chars).0;
        let upto = t.find(&head).map_or(head.len(), |i| i + head.len());
        (head, upto)
    };
    // Its last lines too: "what does it end with" has them then, and nobody
    // takes the last part shown for the end.
    let mut end = passages(t).last().map_or(0, |p| p.0);
    end = passages(t).iter().map(|p| p.0).find(|a| t.len() - a <= (most / 6).max(PASSAGE)).unwrap_or(end);
    let (mut head, mut upto) = start(letters(most / 3));
    let near = if telling(ask).is_empty() { HashMap::new() } else { meaning::near(t, &passages(t), ask) };
    let picked = best(&t[..end], ask, upto, most / 2, &near, 3);
    if picked.is_empty() {
        (head, upto) = start(letters(most * 5 / 6));
    }
    end = end.max(upto);
    let some = if picked.is_empty() { "" } else { ", the parts that go with the question" };
    let mut out = format!("[Only parts of this document are shown, it is too long: {total} characters. These are its beginning{some} and its end.]\n{head}");
    for (a, b) in picked {
        let a = a.max(upto);
        out.push_str(&format!("\n\n[\u{2026} a part further on, from character {} \u{2026}]\n{}", place(t, a), t[a..b].trim()));
    }
    out.push_str(&format!("\n\n[\u{2026} the end, from character {} \u{2026}]\n{}\n\n(", place(t, end), t[end..].trim()));
    let said = plain(t);
    let never: Vec<String> = telling(ask).into_iter().filter(|w| !said.contains(w.as_str()) && !w.chars().any(no_spaces)).take(6).map(|w| format!("\u{201c}{w}\u{201d}")).collect();
    if !never.is_empty() {
        out.push_str(&format!("Nowhere in the whole document: {}. The app looked through all of it, the parts not shown too, so there's no need to read on for that word. The document may say it in other words: if a part above answers the question, answer from it, else say it isn't in there. ", never.join(", ")));
    }
    match name {
        Some(n) => out.push_str(&format!("For anything the parts above don't answer, call read_document with \"{n}\" and the words to look for, or from_character {} to read on.)", place(t, upto))),
        None => out.push_str("If the parts above don't answer something, say that you can't see it.)"),
    }
    out
}

/// The words of a question that stand nowhere in what was found for it, told
/// so that "Hall: Dove 3" doesn't become the color of the bathroom.
pub fn not_said(found: &str, ask: &str) -> Option<String> {
    let said = plain(found);
    // "Painted" goes with "paint", and "insurance" with "insured".
    let there = |w: &str| said.contains(&w.chars().take(if w.chars().count() > 5 { 5 } else { 9 }).collect::<String>());
    const LOOSE: [&str; 24] = ["color", "number", "should", "note", "anything", "something", "somewhere", "remember", "again", "still", "long", "need", "want", "like", "know", "check", "see", "get", "put", "did", "wrote", "write", "written", "down"];
    let none: Vec<String> = telling(ask).into_iter().filter(|w| w.chars().count() > 3 && !LOOSE.contains(&w.as_str()) && !there(w) && !w.chars().any(no_spaces)).take(5).map(|w| format!("\u{201c}{w}\u{201d}")).collect();
    (!none.is_empty()).then(|| format!("Not said in here: {}. It may be put in other words; if the answer hangs on one of them and nothing here means the same, say that it isn't there instead of taking the nearest thing.", none.join(", ")))
}

/// The passages a question is about, for a document the model doesn't have
/// whole: nothing unless a good part of the question's words are in one.
pub fn about(t: &str, ask: &str, most: usize) -> String {
    let want = telling(ask);
    let enough = want.len().div_ceil(3).max(1);
    let hits = |p: &(usize, usize)| {
        let w: BTreeSet<String> = words(&t[p.0..p.1]).into_iter().collect();
        want.iter().filter(|k| w.contains(*k)).count()
    };
    let near = if want.is_empty() { HashMap::new() } else { meaning::near(t, &passages(t), ask) };
    let close = |p: &(usize, usize)| near.iter().any(|(at, n)| (p.0..p.1).contains(at) && *n >= NEAR + 0.08);
    let parts: Vec<String> = best(t, ask, 0, most, &near, 0).into_iter().filter(|p| hits(p) >= enough || close(p)).map(|(a, b)| t[a..b].trim().to_string()).collect();
    parts.join("\n[\u{2026}]\n")
}

/// A web page in short: its first lines and what goes with the question,
/// or all of it when it is short.
pub fn taste(t: &str, ask: &str, most: usize) -> String {
    let t = t.trim();
    if t.len() <= most {
        return t.to_string();
    }
    let head = crate::library::clip(t, most / 4).0;
    let upto = t.find(&head).map_or(head.len(), |i| i + head.len());
    let mut out = head;
    let picked = best(t, ask, upto, most * 3 / 4, &HashMap::new(), 0);
    if picked.is_empty() {
        return crate::library::clip(t, most).0;
    }
    for (a, b) in picked {
        let part = t[a.max(upto)..b].trim();
        if !part.is_empty() {
            out.push_str(&format!(" [\u{2026}] {part}"));
        }
    }
    out
}

/// Part of a document for a tool: the passages about some words, or what
/// follows from a character on. `most` bytes at a time.
pub fn part(t: &str, looking_for: &str, from: usize, most: usize) -> Value {
    let total = t.chars().count();
    if !looking_for.trim().is_empty() {
        // Exactly these words first, wherever they are.
        let (hay, needle) = (plain(t), plain(looking_for.trim()));
        let exact = hay.matches(&needle).count();
        let found = best(t, looking_for, 0, most, &if t.len() > most { meaning::near(t, &passages(t), looking_for) } else { HashMap::new() }, 0);
        if found.is_empty() {
            return json!({ "characters_in_all": total, "found": false, "note": format!("Nothing about \u{201c}{}\u{201d} was found. Try other words, or read on with from_character.", looking_for.trim()) });
        }
        let parts: Vec<Value> = found.into_iter().map(|(a, b)| json!({ "from_character": place(t, a), "text": t[a..b].trim() })).collect();
        return json!({ "characters_in_all": total, "times_said_exactly": exact, "parts": parts });
    }
    let (text, next) = crate::library::page_part(t, from.min(total), most);
    let mut v = json!({ "characters_in_all": total, "from_character": from.min(total), "text": text });
    match next {
        Some(n) => v["next_from_character"] = json!(n),
        None => v["end"] = json!(true),
    }
    v
}

/// How much of a document a tool hands over at once: what fits well within
/// the model's memory, with room for a few such parts.
pub fn at_once() -> usize {
    (crate::library::ollama_context() as usize).clamp(6_000, 40_000)
}

/// Is this file a table of rows and columns?
pub fn is_table(name: &str) -> bool {
    let n = name.to_lowercase();
    [".csv", ".tsv", ".xlsx", ".xls", ".ods"].iter().any(|e| n.ends_with(e))
}

/// A small, unambiguous table, with every column repeated beside its value.
/// Smaller models sometimes swap neighboring columns or misread identifiers
/// as quantities. This is a bounded representation of the same data; the
/// original stays on disk. No row selection or calculation.
pub fn labelled_rows(name: &str, text: &str) -> Option<String> {
    if text.len() > 2_000 { return None; }
    let low = name.to_lowercase();
    let mut heading = String::new();
    let rows: Vec<Vec<String>> = if is_table(&low) {
        // Use the same CSV/TSV reader as the existing table calculations.
        if text.matches('"').count() % 2 != 0 { return None; }
        let head = text.lines().find(|l| !l.trim().is_empty())?;
        let sep = [',', ';', '\t'].into_iter().max_by_key(|s| head.matches(*s).count()).filter(|s| head.contains(*s))?;
        crate::localai_slides::read_cells(text.trim_start(), sep)
    } else if low.ends_with(".md") || low.ends_with(".markdown") {
        // Only a single ordinary Markdown table with explicit pipe edges.
        // Leave escaped pipes, other text and complicated layouts alone.
        if text.contains("\\|") || text.contains('\u{60}') { return None; }
        let mut tab = Vec::new();
        for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            if line.len() >= 2 && line.starts_with('|') && line.ends_with('|') {
                tab.push(line[1..line.len()-1].split('|').map(|c| c.trim().to_string()).collect::<Vec<_>>());
            } else if !line.starts_with('#') || !tab.is_empty() { return None; } else { heading.push_str(line); heading.push('\n'); }
        }
        if tab.len() < 3 || tab[1].len() != tab[0].len() || !tab[1].iter().all(|c| {
            let d = c.trim_matches(':');
            d.len() >= 3 && d.chars().all(|x| x == '-')
        }) { return None; }
        tab.remove(1);
        tab
    } else { return None; };
    let rows: Vec<_> = rows.into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let head = rows.first()?;
    if !(2..=6).contains(&head.len()) || !(2..=13).contains(&rows.len()) ||
        rows.iter().any(|r| r.len() != head.len() || r.iter().any(|c| c.len() > 100)) { return None; }
    let names: Vec<_> = head.iter().map(|c| c.trim().to_lowercase()).collect();
    if names.iter().any(|n| n.is_empty()) || names.iter().collect::<BTreeSet<_>>().len() != names.len() { return None; }
    let mut out = heading + "Rows, with each column named (all values copied from the table):";
    for row in &rows[1..] {
        let line = head.iter().zip(row).map(|(k,v)| format!("{}: {}", serde_json::json!(k), serde_json::json!(v))).collect::<Vec<_>>().join(", ");
        out.push_str(&format!("\n- {line}"));
        if out.len() > 1_200 { return None; }
    }
    Some(out)
}

/// A number as tables have it: "1,250.00", "$12.50", "-3", "12 %".
pub fn number(cell: &str) -> Option<f64> {
    let c = cell.trim().trim_start_matches(['$', '\u{20ac}', '\u{a3}']).trim_end_matches(['$', '\u{20ac}', '\u{a3}', '%']).trim();
    if c.is_empty() || !c.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+')) {
        return None;
    }
    // Commas only where thousands have them: "3,50" may mean three and a half.
    let whole = c.split('.').next().unwrap_or("");
    if c.contains(',') && (whole.split(',').skip(1).any(|p| p.len() != 3) || c.rfind(',') > c.find('.').or(Some(c.len()))) {
        return None;
    }
    c.replace(',', "").parse().ok()
}

/// Exact decimal arithmetic for a plain table. Do not guess a locale,
/// currency, spreadsheet formula, or how to fill in missing cells.
fn hundredths(cell: &str) -> Option<i128> {
    let cell = cell.trim();
    let (negative, cell) = match cell.strip_prefix('-') {
        Some(x) => (true, x),
        None => (false, cell.strip_prefix('+').unwrap_or(cell)),
    };
    let (whole, fraction) = cell.split_once('.').unwrap_or((cell, ""));
    if whole.is_empty() || whole.len() > 16 || fraction.len() > 2
        || !whole.bytes().chain(fraction.bytes()).all(|c| c.is_ascii_digit()) {
        return None;
    }
    let cents = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i128>().ok()?.checked_mul(10)?,
        _ => fraction.parse::<i128>().ok()?,
    };
    let n = whole.parse::<i128>().ok()?.checked_mul(100)?.checked_add(cents)?;
    Some(if negative { -n } else { n })
}

/// A narrowly phrased question about which group has the largest or smallest
/// total in one plain CSV/TSV. For this the app can provide the exact result.
/// Ambiguous columns, incomplete rows, aggregates, quoting, currencies and
/// more complicated requests stay on the existing model path.
pub(crate) fn exact_group_total(name: &str, text: &str, question: &str, stop: &std::sync::atomic::AtomicBool) -> Option<String> {
    use std::sync::atomic::Ordering;
    if stop.load(Ordering::Relaxed) || text.len() > 256 * 1024 || text.contains('"')
        || question.len() > 220 || question.matches('?').count() != 1
        || !question.trim().ends_with('?') || question.contains(['\n', ';']) {
        return None;
    }
    let between = match std::path::Path::new(name).extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "csv" => ',',
        "tsv" => '\t',
        _ => return None,
    };
    let normalize = |v: &str| v.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    let q = normalize(question.trim().trim_end_matches('?')).replace(',', "");
    let q = q.strip_prefix("which ")?;
    let (group, measure, lowest) = if let Some(g) = q.strip_suffix(" sold the most in total in this file and how much was it exactly") {
        (g, None, false)
    } else if let Some(g) = q.strip_suffix(" sold the most in total in this file") {
        (g, None, false)
    } else {
        let (g, rest, low) = if let Some((g, rest)) = q.split_once(" has the highest total ") {
            (g, rest, false)
        } else if let Some((g, rest)) = q.split_once(" has the lowest total ") {
            (g, rest, true)
        } else { return None; };
        (g, Some(rest.strip_suffix(" in this file")?), low)
    };
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    let header: Vec<_> = lines.next()?.trim_start_matches('\u{feff}').split(between).map(str::trim).collect();
    let names: Vec<_> = header.iter().map(|c| normalize(c)).collect();
    if names.len() < 2 || names.len() > 40 || names.iter().any(|v| v.is_empty())
        || names.iter().collect::<std::collections::BTreeSet<_>>().len() != names.len() {
        return None;
    }
    // A separate currency column may give the numeric cells different units.
    // Leave even a single-currency labeled table to the ordinary reader:
    // this narrow path has no currency conversion or unit-selection rules.
    if names.iter().any(|n| n.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "currency" | "ccy"))) {
        return None;
    }
    let g = names.iter().position(|n| n == group)?;
    let rows: Vec<Vec<&str>> = lines.map(|l| l.split(between).map(str::trim).collect()).collect();
    if rows.is_empty() || rows.len() > 20_000 || rows.iter().any(|r| r.len() != names.len()
        || r.iter().any(|c| matches!(normalize(c).as_str(), "total" | "grand total" | "subtotal" | "sum"))) {
        return None;
    }
    let numeric: Vec<_> = (0..names.len()).filter(|&c| c != g && rows.iter().all(|r| hundredths(r[c]).is_some())).collect();
    let value = if let Some(v) = measure {
        let c = names.iter().position(|n| n == v)?;
        if !numeric.contains(&c) { return None; }
        c
    } else {
        // Only infer a measure when the sole numeric column is explicitly
        // a sales/amount column, not quantity, years, or an identifier.
        let [c] = numeric.as_slice() else { return None; };
        if !matches!(names[*c].as_str(), "amount" | "sales" | "sales amount" | "revenue" | "sales revenue" | "total sales") {
            return None;
        }
        *c
    };
    let mut totals: std::collections::BTreeMap<&str, (i128, usize)> = Default::default();
    for r in &rows {
        if stop.load(Ordering::Relaxed) || r[g].is_empty() || r[g].len() > 100 { return None; }
        let e = totals.entry(r[g]).or_default();
        e.0 = e.0.checked_add(hundredths(r[value])?)?;
        e.1 += 1;
        if totals.len() > 24 { return None; }
    }
    let mut sorted: Vec<_> = totals.into_iter().collect();
    sorted.sort_by(|a, b| if lowest { a.1.0.cmp(&b.1.0) } else { b.1.0.cmp(&a.1.0) });
    let best = sorted.first()?.1.0;
    let escaped = |s: &str| {
        let mut out = String::new();
        for c in s.chars() {
            if matches!(c, '\\' | '\u{60}' | '*' | '_' | '[' | ']' | '<' | '>' | '|') { out.push('\\'); }
            out.push(c);
        }
        out
    };
    let show = |n: i128| {
        let sign = if n < 0 { "-" } else { "" };
        let n = n.abs();
        if n % 100 == 0 { format!("{sign}{}", n / 100) }
        else { format!("{sign}{}.{:02}", n / 100, n % 100) }
    };
    let winners = sorted.iter().take_while(|(_, (sum, _))| *sum == best).map(|(k, _)| escaped(k)).collect::<Vec<_>>();
    let mut out = format!("**{}{}: {} — {}**\n\nI added the {} column by {} using all {} data rows in {}. Group names are treated as written.\n\n",
        if lowest { "Lowest total" } else { "Highest total" }, if winners.len() > 1 { " (tie)" } else { "" }, winners.join(", "), show(best), escaped(header[value]), escaped(header[g]), rows.len(), escaped(name));
    for (k, (sum, n)) in sorted {
        out.push_str(&format!("- {}: {} ({} rows)\n", escaped(k), show(sum), n));
    }
    Some(out)
}

#[test]
fn exact_group_totals_preserve_decimals_ties_and_refuse_ambiguity() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let stop = AtomicBool::new(false);
    let t = "division,amount,comment\nA,12.15,first\nB,10.25,first\nA,-2.10,refund\nB,-0.20,refund\nC,-3.50,refund\n";
    let q = "Which division has the highest total amount in this file?";
    let a = exact_group_total("data.csv", t, q, &stop).unwrap();
    assert!(a.contains("tie") && a.contains("A, B — 10.05") && a.contains("all 5 data rows") && a.contains("C: -3.50"), "{a}");
    let low = exact_group_total("data.csv", t, "Which division has the lowest total amount in this file?", &stop).unwrap();
    assert!(low.contains("C — -3.50"), "{low}");
    let tsv = "region\tamount\nNorth\t14\nSouth\t17.35\nNorth\t4.90";
    let sold = "Which region sold the most in total in this file, and how much was it exactly?";
    assert!(exact_group_total("sales.tsv", tsv, sold, &stop).unwrap().contains("North — 18.90"));
    for bad in ["Which division has the highest total amount in this file? Explain why.",
        "Which division has the highest total amount in this file and send it to me?",
        "Which division has the highest total missing in this file?",
        "Which imaginary division has the highest total amount in this file?",
        "Which division has the highest total amount in this file? And which is second?"] {
        assert!(exact_group_total("data.csv", t, bad, &stop).is_none(), "{bad}");
    }
    for bad in ["division,amount\nA,1\nB,\n",
        "division,amount\nA,1\nTotal,1",
        "division,amount\nA,1,extra",
        "division,amount\nA,1.005",
        "division,amount\nA,$1",
        "division,amount\n\"A,1",
        "division,amount,amount\nA,1,3"] {
        assert!(exact_group_total("data.csv", bad, q, &stop).is_none(), "{bad}");
    }
    assert!(exact_group_total("data.tsv", "region\tamount\tunits\nA\t1\t2\nB\t2\t1", sold, &stop).is_none());
    assert!(exact_group_total("data.xlsx", t, q, &stop).is_none());
    stop.store(true, Ordering::Relaxed);
    assert!(exact_group_total("data.csv", t, q, &stop).is_none());
}

#[test]
fn exact_group_total_respects_explicit_currency_columns() {
    let stop = std::sync::atomic::AtomicBool::new(false);
    let q = "Which division has the highest total amount in this file?";
    for t in [
        "division,amount,currency\nA,100,USD\nA,200,EUR\nB,150,USD\nB,100,EUR",
        "division,amount,CCY\nA,100,USD\nA,200,EUR\nB,150,USD\nB,100,EUR",
    ] {
        assert!(exact_group_total("data.csv", t, q, &stop).is_none(), "{t}");
    }
}

/// What a table adds up to, worked out from every row: the sums of its
/// number columns, in all and for each kind in its word columns, and by
/// month. Models get long columns wrong, and leave rows out when they copy
/// them into the calculator. `ask` is the question it is for: the rows with
/// what it names ("Halden", "in October") are added up first. None when it
/// isn't plainly a table.
pub fn sums(t: &str, ask: &str) -> Option<String> {
    // A workbook with several sheets: each on its own.
    if t.starts_with(crate::office::SHEET) {
        let all: Vec<String> = format!("\n{t}").split(&format!("\n{}", crate::office::SHEET)).skip(1).filter_map(|s| {
            let (name, rows) = s.split_once('\n')?;
            Some(format!("Sheet {}: {}", name.trim(), sums_of(rows, ask)?))
        }).take(4).collect();
        return (!all.is_empty()).then(|| all.join("\n"));
    }
    let all: Vec<String> = [doubles(t, ask), shares(t, ask), sums_of(t, ask)].into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join("\n"))
}

/// Is it what part of the whole each one is?
pub fn asks_for_shares(ask: &str) -> bool {
    let low = ask.to_lowercase();
    // "Raise each by 5%" names its percent.
    let part = low.contains(" %") && !low.contains("by ") || low.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "percent" | "percentage" | "percentages" | "share" | "shares"));
    part && ["each", "every", "column"].iter().any(|w| low.contains(w)) && ["everything", "total", "whole", " of all", "of the sum", "overall", "altogether"].iter().any(|w| low.contains(w))
}

/// "How many percent of everything is each one?": the shares of the one
/// number column. A small model added 1200, 400, 300 and 100 up to 2500.
fn shares(t: &str, ask: &str) -> Option<String> {
    if !asks_for_shares(ask) {
        return None;
    }
    let rows = crate::localai_slides::read_csv(t);
    let (head, body) = rows.split_first()?;
    let body: Vec<&Vec<String>> = body.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty()) && !r.iter().any(|c| matches!(c.trim().to_lowercase().as_str(), "total" | "sum" | "grand total"))).collect();
    let columns: Vec<(usize, Vec<f64>)> = (0..head.len()).filter_map(|c| Some((c, body.iter().map(|r| number(r.get(c)?)).collect::<Option<Vec<f64>>>()?))).collect();
    let [(at, all)] = &columns[..] else { return None };
    let sum: f64 = all.iter().sum();
    if !(2..=60).contains(&all.len()) || *at == 0 || sum <= 0.0 || all.iter().any(|n| *n < 0.0) {
        return None;
    }
    let each: Vec<String> = body.iter().zip(all).map(|(r, n)| format!("{} {}%", r[0].trim(), crate::localai_tools::fmt_num((n / sum * 1000.0).round() / 10.0))).collect();
    Some(format!("{} adds up to {}. Shares of it: {}. The app worked these out: use them as they are.", head[*at].trim(), crate::localai_tools::fmt_num((sum * 100.0).round() / 100.0), each.join("; ")))
}

#[test]
fn shares_of_everything_are_worked_out() {
    let t = "Category,Amount\nRent,1200\nFood,400\nTravel,300\nOther,100\n";
    let ask = "Add a column that says how many percent of everything each one is.";
    for t in [t.to_string(), format!("{t}Total,2000\n")] {
        let s = worked_out("spending.csv", &t, ask).unwrap();
        assert!(s.contains("Amount adds up to 2000. Shares of it: Rent 60%; Food 20%; Travel 15%; Other 5%."), "{s}");
    }
    assert!(shares(t, "Raise each price by 5% and give me the new total").is_none());
    assert!(shares(t, "What did I spend in total?").is_none() && shares(t, "Raise all my prices by 5%.").is_none());
    assert!(shares("Name,May,June\nA,1,2\nB,3,4\n", ask).is_none());
}

/// Whether the words are about entries that are there more than once.
pub fn about_doubles(ask: &str) -> bool {
    let q = ask.to_lowercase();
    ["duplicate", "double entr", "double row", "double line", "double contact", "doubled", "doubles", "dupes", "repeated", "more than once", "listed twice", "nobody twice", "no one twice", "nothing twice", "without repeats", "no repeats", "in there twice", "appear twice", "appears twice", "same email", "same e-mail", "same row", "same number twice", "dedup", "de-dup"].iter().any(|w| q.contains(w))
}

/// The rows of a table that are there more than once, and the table without
/// them, for a question about that. Models took the first ones out too, or
/// an entry whose address only looked alike.
fn doubles(t: &str, ask: &str) -> Option<String> {
    if !about_doubles(ask) {
        return None;
    }
    let lines: Vec<&str> = t.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty()).collect();
    let head = lines.first()?;
    let between = [',', ';', '\t'].into_iter().max_by_key(|s| head.matches(*s).count()).filter(|s| head.contains(*s))?;
    let rows = crate::localai_slides::read_cells(&lines.join("\n"), between);
    // A cell that runs over several lines: then a row is no line.
    if rows.len() != lines.len() || rows.len() < 3 || rows.len() > 20_000 || rows.iter().any(|r| r.len() != rows[0].len()) {
        return None;
    }
    let q = format!(" {} ", ask.to_lowercase().replace("e-mail", "email").replace(|c: char| !c.is_alphanumeric(), " "));
    let names: Vec<String> = rows[0].iter().map(|c| c.trim().to_lowercase().replace("e-mail", "email")).collect();
    let by: Vec<usize> = (0..names.len()).filter(|i| {
        let n = names[*i].split_whitespace().next().unwrap_or("");
        n.len() > 2 && q.contains(&format!("same {n}"))
    }).collect();
    let all: Vec<usize> = (0..names.len()).collect();
    let (by, what) = if by.is_empty() { (all, "words in every column".to_string()) } else { let w = by.iter().map(|i| rows[0][*i].trim()).collect::<Vec<_>>().join(" and "); (by, w) };
    let mut seen: std::collections::HashMap<Vec<String>, usize> = Default::default();
    let (mut twice, mut stay) = (Vec::new(), vec![*head]);
    for (i, r) in rows.iter().enumerate().skip(1) {
        let key: Vec<String> = by.iter().map(|k| r[*k].trim().to_lowercase()).collect();
        // Nothing in it is no sameness.
        if key.iter().all(|c| c.is_empty()) {
            stay.push(lines[i]);
            continue;
        }
        match seen.get(&key) {
            Some(first) => twice.push(format!("row {i} ({}) is the same as row {first}", lines[i].trim())),
            None => {
                seen.insert(key, i);
                stay.push(lines[i]);
            }
        }
    }
    let n = twice.len();
    if n == 0 {
        return Some(format!("(Worked out by the app from every row: no two rows are the same in {what}, capitals aside.)"));
    }
    let more = if n > 40 { format!("; and {} more", n - 40) } else { String::new() };
    twice.truncate(40);
    let mut out = format!("(Worked out by the app from every row, the heading not counted: {n} row{} there again with the same {what}, capitals aside: {}{more}. Without {} {} rows stay", if n == 1 { " is" } else { "s are" }, twice.join("; "), if n == 1 { "it" } else { "them" }, stay.len() - 1);
    let whole = stay.join("\n");
    if whole.len() <= 3_000 {
        out.push_str(&format!(". If they want it cleaned up, this is the whole list without them; save it as it is:\n{whole}\n)"));
    } else {
        out.push_str(".)");
    }
    Some(out)
}

#[test]
fn rows_that_are_there_twice_are_told() {
    let t = "Name,Email\nAna Ruiz,ana@ruiz.example\nBen Cole,ben@cole.example\nAna Ruiz,ana@ruiz.example\nDora Finch,dora@finch.example\nben cole,BEN@cole.example\nDora Finch,dora.finch@work.example\n";
    let s = worked_out("contacts.csv", t, "Take out the double entries (same email address).").unwrap();
    assert!(s.contains("2 rows are there again with the same Email") && s.contains("row 5 (ben cole,BEN@cole.example) is the same as row 2") && s.contains("4 rows stay"), "{s}");
    assert!(s.ends_with("Name,Email\nAna Ruiz,ana@ruiz.example\nBen Cole,ben@cole.example\nDora Finch,dora@finch.example\nDora Finch,dora.finch@work.example\n)"), "{s}");
    // No column named: only what is the same all over.
    assert!(worked_out("c.csv", t, "Are there any duplicates?").unwrap().contains("2 rows are there again with the same words in every column"));
    assert!(worked_out("c.csv", t, "Who is Dora?").is_none());
    assert!(worked_out("c.csv", "a,b\n1,x\n2,y\n", "any duplicates?").unwrap().contains("no two rows are the same"));
}

/// The same for the tables inside a document or a page, as office.rs and
/// library.rs write them: each row on a line of its own that starts with a
/// bar. At most three, of those that add up to something.
pub fn sums_inside(t: &str, ask: &str) -> Option<String> {
    let mut out: Vec<String> = Vec::new();
    let mut table = String::new();
    for l in t.lines().chain([""]) {
        if let Some(r) = l.trim().strip_prefix('|') {
            let cells: Vec<String> = r.strip_suffix('|').unwrap_or(r).split('|').map(|c| c.replace(['\t', '"'], " ").trim().to_string()).collect();
            // The line of dashes under a head written in Markdown.
            if !cells.iter().all(|c| !c.is_empty() && c.chars().all(|c| "-: ".contains(c))) {
                table.push_str(&format!("{}\n", cells.join("\t")));
            }
            continue;
        }
        if !table.is_empty() {
            let name = table.lines().next().unwrap_or("").split('\t').find(|c| !c.is_empty()).unwrap_or("").to_string();
            out.extend(sums_of(&table, ask).map(|s| format!("The table that starts with {name}: {s}")));
            table.clear();
            if out.len() == 3 {
                break;
            }
        }
    }
    (!out.is_empty()).then(|| out.join("\n"))
}

/// "Sam: book the hall" in the notes of a meeting, asked for "my tasks,
/// I'm Sam": the lines that are theirs. Small models take everybody's.
/// None when no one in the list is named in the question.
pub fn whose(t: &str, ask: &str) -> Option<String> {
    let lines: Vec<(&str, &str)> = t.lines().filter_map(|l| {
        let l = l.trim().trim_start_matches(|c: char| matches!(c, '-' | '*' | '\u{2022}' | '[' | ']') || c.is_whitespace());
        let (who, what) = l.split_once(':')?;
        let who = who.trim().trim_matches('*').trim();
        let words = who.split_whitespace().count();
        ((1..=2).contains(&words) && who.chars().next().is_some_and(char::is_uppercase) && who.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'' | '\u{2019}' | '.')) && !what.trim_matches([' ', '*']).is_empty()).then_some((who, l))
    }).collect();
    let said = |n: &str| ask.split(|c: char| !(c.is_alphanumeric() || c == '-')).any(|w| w == n);
    let theirs = |who: &str| said(who.split_whitespace().next().unwrap_or(who));
    let mut names: Vec<&str> = lines.iter().map(|l| l.0).collect();
    names.sort_unstable();
    names.dedup();
    let named: Vec<&str> = names.iter().copied().filter(|n| theirs(n)).collect();
    let [one] = named[..] else { return None };
    // "Date: …, Place: …" are no people, and one of them may be in a question.
    if names.len() < 2 || lines.len() < 3 || !(ask.contains(&format!("I'm {one}")) || ask.contains(&format!("I\u{2019}m {one}")) || ask.contains(&format!("I am {one}")) || ask.contains(&format!("name is {one}")) || ask.contains(&format!("{one}'s")) || ask.contains(&format!("{one}\u{2019}s")) || ask.contains(&format!("for {one}"))) {
        return None;
    }
    let all: Vec<String> = lines.iter().filter(|l| l.0 == one).take(20).map(|l| format!("\u{201c}{}\u{201d}", l.1)).collect();
    Some(format!("For {one} there are only these: {}. The other lines are for other people: leave them out if only {one}'s are asked for.", all.join(", ")))
}

#[test]
fn only_their_own_lines() {
    let t = "Garden group, January 2\n- Sam: order the seed catalog\n- Mei: call the city about the tap\n- Sam: book the hall for March 6\n- Otto: sweep the shed\n";
    for ask in ["Put my tasks from the notes on my to-do list. I'm Sam.", "What are Sam's tasks?", "my name is Sam, what do I have to do?"] {
        let w = whose(t, ask).unwrap();
        assert!(w.contains("seed catalog") && w.contains("the hall") && !w.contains("tap") && !w.contains("shed"), "{w}");
    }
    assert!(whose(t, "Put the tasks from the notes on my to-do list.").is_none());
    assert!(whose(t, "I'm Ana, what are my tasks?").is_none());
    assert!(whose("Date: May 4\nPlace: the hall\nTime: noon\n", "What's the Date?").is_none());
    assert!(whose("Sam: a\nMei: b\nOtto: c\n", "Compare Sam's and Mei's").is_none());
}

/// The sums of a file by its name: a table, or the tables in a document.
pub fn worked_out(name: &str, t: &str, ask: &str) -> Option<String> {
    if is_table(name) {
        return sums(t, ask);
    }
    sums_inside(t, ask).or_else(|| if name.to_lowercase().ends_with(".pdf") { sums_inside(&by_place(t)?, ask) } else { None })
}

/// The tables of a PDF, where only the place on the line says which column
/// a number is in (a bank statement: paid out, paid in, balance), as rows
/// with bars. A table that isn't plain in every row is left out whole: sums
/// that miss a row are worse than none.
fn by_place(t: &str) -> Option<String> {
    type Cell = (usize, usize, String);
    let cells = |l: &str| -> Vec<Cell> {
        let c: Vec<char> = l.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).collect();
        let (mut out, mut i): (Vec<Cell>, usize) = (Vec::new(), 0);
        while i < c.len() {
            if c[i] == ' ' {
                i += 1;
                continue;
            }
            let from = i;
            while i < c.len() && !(c[i] == ' ' && c.get(i + 1).is_none_or(|n| *n == ' ')) {
                i += 1;
            }
            out.push((from, i, c[from..i].iter().collect()));
        }
        out
    };
    // "Rent 840.00" in one cell: two columns ran into each other.
    let ran_in = |x: &str| x.split_once(' ').is_some() && x.rsplit(' ').next().is_some_and(|w| number(w).is_some() && w.len() > 3 && matches!(w.as_bytes()[w.len() - 3], b'.' | b','));
    let aside = |x: &str| ["total", "subtotal", "sum", "opening", "closing", "balance", "brought", "carried", "start", "end"].contains(&x.to_lowercase().split(|c: char| !c.is_alphanumeric()).next().unwrap_or(""));
    let mut tables: Vec<String> = Vec::new();
    let mut head: Vec<Cell> = Vec::new();
    let (mut rows, mut ends, mut sound): (Vec<Vec<String>>, Vec<Vec<(usize, usize)>>, bool) = (Vec::new(), Vec::new(), true);
    let close = |head: &[Cell], rows: &mut Vec<Vec<String>>, ends: &mut Vec<Vec<(usize, usize)>>, sound: bool, tables: &mut Vec<String>| {
        // Numbers of one column stand under each other, by their end or start.
        let even = |v: &mut dyn Iterator<Item = usize>| { let v: Vec<usize> = v.collect(); v.iter().max().zip(v.iter().min()).is_none_or(|(a, b)| a - b <= 2) };
        let straight = ends.iter().all(|e| even(&mut e.iter().map(|x| x.1)) || even(&mut e.iter().map(|x| x.0)));
        if sound && straight && rows.len() > 3 {
            let bar = |r: &[String]| format!("|{}|\n", r.iter().map(|c| c.replace('|', "/")).collect::<Vec<_>>().join("|"));
            tables.push(bar(&head.iter().map(|c| c.2.clone()).collect::<Vec<_>>()) + &rows.iter().map(|r| bar(r)).collect::<String>());
        }
        rows.clear();
        ends.clear();
    };
    for l in t.lines().take(20_000) {
        let c = cells(l);
        let any = c.iter().any(|x| number(&x.2).is_some());
        if c.len() < 2 && !any {
            sound &= head.is_empty() || !c.iter().any(|x| ran_in(&x.2));
            continue;
        }
        if !any {
            // The same head again at the top of the next page.
            if c.len() == head.len() && c.iter().zip(&head).all(|(a, b)| a.2 == b.2) {
                head = c;
                continue;
            }
            if c.len() > 2 && c.iter().all(|x| x.2.chars().any(char::is_alphabetic) && !x.2.chars().any(|c| c.is_ascii_digit())) {
                close(&head, &mut rows, &mut ends, sound, &mut tables);
                (ends, head, sound) = (vec![Vec::new(); c.len()], c, true);
                continue;
            }
        }
        if head.is_empty() || c.iter().any(|x| ran_in(&x.2)) {
            sound = false;
            continue;
        }
        if aside(&c[0].2) && c.len() < head.len() {
            continue;
        }
        let mut row = vec![String::new(); head.len()];
        let mut last = None;
        for (from, to, text) in c {
            let shared = |h: &Cell| to.min(h.1) as i64 - from.max(h.0) as i64;
            let Some(at) = (0..head.len()).max_by_key(|&i| shared(&head[i])) else { break };
            // Beside every head, or under two of them: not plain which.
            let two = (0..head.len()).filter(|&i| shared(&head[i]) > 0).count() > 1;
            if last.is_some_and(|l| at <= l) || two || shared(&head[at]) < -3 {
                sound = false;
                break;
            }
            if number(&text).is_some() {
                if ends.len() != head.len() {
                    ends = vec![Vec::new(); head.len()];
                }
                ends[at].push((from, to));
            }
            (row[at], last) = (text, Some(at));
        }
        rows.push(row);
    }
    close(&head, &mut rows, &mut ends, sound, &mut tables);
    (!tables.is_empty()).then(|| tables.join("\n"))
}

#[test]
fn a_statement_as_a_pdf_adds_up() {
    let page = "Account statement, December 2026\nOpening balance 1200.00\n\nDate         Description            Paid out   Paid in   Balance\n1 Dec        Rent Hillside Homes     840.00               360.00\n2 Dec        Green Grocer              43.15              316.85\n4 Dec        Salary Northwind Ltd              2315.50   2632.35\n5 Dec        Bakery Lindt               8.75             2623.60\n             card 1234\n9 Dec        Refund Shoe Barn                    49.99   2673.59\n\u{c}Date         Description            Paid out   Paid in   Balance\n10 Dec       Green Grocer              29.90             2643.69\nClosing balance                                         2643.69\nPage 1 of 1\n";
    let s = worked_out("s.pdf", page, "how much went to Green Grocer?").unwrap();
    for w in ["6 rows", "Paid out (only 4 of the rows have one): sum 921.8,", "Paid in (only 2 of the rows have one): sum 2365.49", "Green Grocer): 2 rows, sum of Paid out 73.05"] {
        assert!(s.contains(w), "{w} in {s}");
    }
    assert!(worked_out("s.txt", page, "").is_none());
    // A row that isn't plain: nothing is said at all.
    for (a, b) in [("Bakery Lindt               8.75 ", "Bakery Lindt and its cafe 8.75 "), ("2 Dec        Green Grocer              43.15              316.85", "2 Dec        Green Grocer                     43.15       316.85")] {
        let odd = page.replace(a, b);
        assert!(odd != page && worked_out("s.pdf", &odd, "").is_none(), "{b}");
    }
    assert!(by_place("Some words here.\nAnd more, 12.50 in all.\n\n").is_none());
}

/// The days and the money of a column, written one way, when every cell in it
/// plainly is one: a bank's list has "03/14/2026" and "-$43.15", or "14.03.2026"
/// and "-1.043,15".
fn one_way(rows: &mut [Vec<String>], c: usize) {
    let full: Vec<String> = rows.iter().filter_map(|r| r.get(c)).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    if full.is_empty() {
        return;
    }
    let mut set = |f: &dyn Fn(&str) -> Option<String>| {
        if full.iter().all(|x| f(x).is_some()) {
            for x in rows.iter_mut().filter_map(|r| r.get_mut(c)).filter(|x| !x.trim().is_empty()) {
                *x = f(x.trim()).unwrap_or_default();
            }
        }
    };
    // "03/14/2026": which comes first shows in a day past the twelfth.
    let parts = |x: &str| -> Option<(u32, u32, u32)> {
        let day = x.split(' ').next()?;
        let p: Vec<&str> = day.split(['/', '.', '-']).collect();
        let n: Vec<u32> = p.iter().filter_map(|p| p.parse().ok()).collect();
        (p.len() == 3 && n.len() == 3 && p[2].len() == 4 && p[0].len() <= 2 && p[1].len() <= 2 && (1..=31).contains(&n[0]) && (1..=31).contains(&n[1])).then(|| (n[0], n[1], n[2]))
    };
    if let Some(all) = full.iter().map(|x| parts(x)).collect::<Option<Vec<_>>>() {
        let (day_first, month_first) = (all.iter().any(|d| d.0 > 12), all.iter().any(|d| d.1 > 12));
        if day_first != month_first {
            set(&|x| parts(x).map(|(a, b, y)| if day_first { format!("{y}-{b:02}-{a:02}") } else { format!("{y}-{a:02}-{b:02}") }));
        }
        return;
    }
    if full.iter().all(|x| number(x).is_some()) {
        return;
    }
    let bare = |x: &str| -> Option<(bool, String)> {
        let x = x.replace(['\u{a0}', '\u{202f}'], " ").replace('\u{2212}', "-");
        let (x, owed) = match x.strip_prefix('(').and_then(|x| x.strip_suffix(')')) { Some(x) => (x.to_string(), true), None => (x, false) };
        let low = |c: char| matches!(c, '$' | '\u{20ac}' | '\u{a3}' | ' ');
        let x = x.trim_matches(low);
        let (x, minus) = match x.strip_prefix('-').or_else(|| x.strip_suffix('-')) { Some(x) => (x, true), None => (x.strip_prefix('+').unwrap_or(x), false) };
        let x = x.trim_matches(low);
        (x.starts_with(|c: char| c.is_ascii_digit()) && x.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ','))).then(|| (owed || minus, x.to_string()))
    };
    let signed = |minus: bool, x: f64| format!("{}{x}", if minus { "-" } else { "" });
    set(&|x| bare(x).and_then(|(m, x)| Some(signed(m, number(&x)?))));
    // A comma for the cents, in every cell.
    set(&|x| {
        let (m, x) = bare(x)?;
        let (whole, cents) = x.rsplit_once(',')?;
        let plain = cents.len() == 2 && !whole.contains(',') && whole.split('.').skip(1).all(|p| p.len() == 3);
        plain.then(|| format!("{}.{cents}", whole.replace('.', "")).parse().ok()).flatten().map(|x| signed(m, x))
    });
}

#[test]
fn a_banks_own_list_adds_up() {
    let us = "Date,Description,Amount\n03/14/2026,Grocer,-$43.15\n03/20/2026,Salary,\"$2,315.50\"\n04/02/2026,Grocer,-$10.00\n04/03/2026,Books,-$5.25\n";
    let s = sums(us, "How much did I spend in March?").unwrap();
    for w in ["Date in month 03): 2 rows, sum of Amount 2272.35", "Amount below zero: 3 rows, sum -58.4; above zero: 1 rows, sum 2315.5", "2026-04"] {
        assert!(s.contains(w), "{w} in {s}");
    }
    let eu = "Datum;Text;Betrag\n14.03.2026;Markt;-1.043,15\n02.04.2026;Lohn;2.315,50\n03.04.2026;Markt;-10,00\n05.04.2026;Buch;-5,25\n";
    let s = sums(eu, "").unwrap();
    assert!(s.contains("Betrag: sum 1257.1") && s.contains("2026-03 -1043.15"), "{s}");
    // No day past the twelfth: nobody knows which is the month.
    assert!(!sums("Date,Amount\n03/04/2026,1\n03/05/2026,2\n03/06/2026,3\n03/07/2026,4\n", "").unwrap().contains("month"));
    let mut odd = vec![vec!["(5.00)".to_string()], vec!["7".into()], vec!["".into()]];
    one_way(&mut odd, 0);
    assert_eq!(odd, [["-5"], ["7"], [""]]);
    let mut words = vec![vec!["3,50".to_string()], vec!["n/a".into()]];
    one_way(&mut words, 0);
    assert_eq!(words, [["3,50"], ["n/a"]]);
}

/// "$12,000 at 6% a year over 4 years": what a loan costs a month, and the
/// interest in all. Small models know the formula and still get it wrong.
pub fn loan(ask: &str) -> Option<String> {
    let low = ask.to_lowercase().replace('\u{a0}', " ");
    let words: Vec<&str> = low.split(|c: char| c.is_whitespace() || matches!(c, '-' | '(' | ')' | '?' | '!' | ';' | '/')).map(|w| w.trim_end_matches(['.', ',', ':'])).filter(|w| !w.is_empty()).collect();
    let has = |all: &[&str]| words.iter().any(|w| all.contains(w));
    if words.len() > 120 || !has(&["borrow", "borrowed", "borrowing", "loan", "loans", "mortgage", "finance", "financing", "financed"]) || has(&["down", "deposit", "fee", "fees", "extra", "already", "left", "remaining", "balloon", "compound", "simple"]) {
        return None;
    }
    let (mut amounts, mut rates, mut terms): (Vec<(f64, &str)>, Vec<f64>, Vec<u32>) = (Vec::new(), Vec::new(), Vec::new());
    for (i, w) in words.iter().enumerate() {
        let next = words.get(i + 1).copied().unwrap_or("");
        let sign = ["$", "\u{20ac}", "\u{a3}"].into_iter().find(|s| w.contains(s));
        let bare = w.trim_matches(['$', '\u{20ac}', '\u{a3}', '%']);
        let (bare, by) = match bare.strip_suffix('k') { Some(b) if b.ends_with(|c: char| c.is_ascii_digit()) => (b, 1000.0), _ => (bare, 1.0) };
        let Some(n) = number(bare).map(|n| n * by) else { continue };
        if w.ends_with('%') || matches!(next, "%" | "percent" | "apr") {
            rates.push(n);
        } else if matches!(next, "year" | "years" | "yr" | "yrs") {
            terms.push((n * 12.0).round() as u32);
        } else if matches!(next, "month" | "months") {
            terms.push(n as u32);
        } else if sign.is_some() || matches!(next, "dollars" | "euros" | "pounds") {
            amounts.push((n, sign.unwrap_or("")));
        }
    }
    rates.dedup();
    terms.dedup();
    let [(sum, sign)] = amounts[..] else { return None };
    if rates.is_empty() || terms.is_empty() || rates.len() * terms.len() > 4 || sum < 100.0 || rates.iter().any(|r| !(0.1..=60.0).contains(r)) || terms.iter().any(|t| !(2..=600).contains(t)) {
        return None;
    }
    let mut out = Vec::new();
    for r in &rates {
        for n in &terms {
            let m = r / 1200.0;
            let pay = sum * m / (1.0 - (1.0 + m).powi(-(*n as i32)));
            out.push(format!("at {r}% a year over {n} months: {sign}{pay:.2} a month, {sign}{:.2} paid back in all, of which {sign}{:.2} is interest", pay * f64::from(*n), pay * f64::from(*n) - sum));
        }
    }
    Some(format!("(Worked out by the app, exactly, for {sign}{sum} paid back in equal monthly payments: {}. If that is what they ask, use these numbers and don't work it out again.)", out.join("; ")))
}

#[test]
fn a_loan_is_worked_out() {
    let s = loan("I'm borrowing $12,000 for a car at 6% a year, paid back monthly over 4 years. What's the monthly payment and how much interest do I pay in all?").unwrap();
    assert!(s.contains("$281.82 a month, $13527.38 paid back in all, of which $1527.38 is interest"), "{s}");
    let s = loan("Is a 250k\u{20ac} mortgage at 3.5% cheaper over 20 years or 30 years?").unwrap();
    assert!(s.contains("over 240 months: \u{20ac}1449.90 a month") && s.contains("over 360 months: \u{20ac}1122.61"), "{s}");
    for q in ["I borrowed $20 from Ana", "I have $5,000 at 4% for 3 years, what will it be?", "A $300,000 mortgage at 6% over 30 years with $60,000 down?", "What is a loan?"] {
        assert!(loan(q).is_none(), "{q}");
    }
}

#[test]
fn a_timesheet_is_added_up_in_hours() {
    let t = "Name,Date,Start,End,Break (min)\nMia,2027-01-04,09:00,17:00,30\nLeo,2027-01-04,08:30,14:45,0\nMia,2027-01-05,10:00,18:30,45\nLeo,2027-01-06,09:15,17:00,30\nMia,2027-01-07,09:00,13:00,0\n";
    let s = sums(t, "How many hours did Mia and Leo each work?").unwrap();
    assert!(s.contains("19.25") && s.contains("13.5") && s.contains("32.75"), "{s}");
    let s = sums(&"Day,In,Out\nMon,9:00 AM,5:30 PM\nTue,10 PM,6 AM\nWed,9:00 AM,1:00 PM\nThu,8:15 AM,12:00 PM\n".to_string(), "How many hours was I there?").unwrap();
    assert!(s.contains("sum 24.25"), "{s}");
    // A break nobody can tell the size of, and times that aren't.
    for t in ["Name,Start,End,Break\nMia,9:00,17:00,1\nLeo,9:00,17:00,0.5\nAda,9:00,17:00,1\nBo,9:00,17:00,1\n", "Trip,From,To\nA,Ulm,Bonn\nB,Ulm,Kiel\nC,Bonn,Ulm\nD,Ulm,Jena\n"] {
        assert!(!sums(t, "How long?").unwrap_or_default().contains("Hours"), "{t}");
    }
}

/// The hours of each row of a timesheet: a start, an end, perhaps a break.
/// Models read 8:30 to 14:45 as 6.15, and forgot the breaks.
fn hours_worked(names: &[String], rows: &[Vec<String>]) -> Option<Vec<f64>> {
    let has = |n: &str, w: &[&str]| n.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|x| w.contains(&x));
    let only = |w: &[&str]| { let c: Vec<usize> = (0..names.len()).filter(|c| has(&names[*c], w)).collect(); (c.len() == 1).then(|| c[0]) };
    if names.iter().any(|n| has(n, &["hours", "worked", "duration", "length"])) {
        return None;
    }
    let (from, to) = (only(&["start", "started", "from", "begin", "begins", "in", "arrived"])?, only(&["end", "ended", "ends", "to", "until", "out", "finish", "finished", "left", "stop"])?);
    let breaks = names.iter().position(|n| has(n, &["break", "breaks", "lunch", "pause"]));
    let clock = |x: &str| -> Option<f64> {
        let x = x.trim().to_lowercase().replace('.', "");
        let (x, half) = ["am", "pm"].iter().find_map(|h| x.strip_suffix(h).map(|r| (r.trim().to_string(), *h))).unwrap_or((x, ""));
        let mut p = x.split(':').map(|p| p.parse::<u32>().ok());
        let (h, m) = (p.next()??, p.next().unwrap_or(if half.is_empty() { None } else { Some(0) })?);
        (h < 25 && m < 60 && (half.is_empty() || (1..=12).contains(&h))).then(|| f64::from(match half { "pm" => h % 12 + 12, "am" => h % 12, _ => h } * 60 + m))
    };
    let off = |x: &str| -> Option<f64> {
        let x = x.trim().to_lowercase();
        if x.contains(':') {
            return clock(&x);
        }
        let x = ["minutes", "mins", "min", "m"].iter().find_map(|u| x.strip_suffix(u)).unwrap_or(&x).trim();
        // "0.5" would be half an hour, and "1" nobody knows.
        if matches!(x, "" | "-" | "no" | "none") { Some(0.0) } else { x.parse::<f64>().ok().filter(|n| *n == 0.0 || (5.0..=240.0).contains(n)) }
    };
    rows.iter().map(|r| {
        let at = |c: usize| r.get(c).map_or("", |x| x.as_str());
        let (a, b) = (clock(at(from))?, clock(at(to))?);
        let all = if b < a { b + 1440.0 - a } else { b - a } - breaks.map_or(Some(0.0), |c| off(at(c)))?;
        (0.0..=960.0).contains(&all).then(|| (all / 60.0 * 100.0).round() / 100.0)
    }).collect()
}

/// How the sums of just the rows a question is about begin.
pub const NAMED: &str = "Rows this question names";

fn sums_of(t: &str, ask: &str) -> Option<String> {
    const MOST: usize = 2_000;
    let head = t.lines().find(|l| !l.trim().is_empty())?;
    let between = [',', ';', '\t'].into_iter().max_by_key(|s| head.matches(*s).count()).filter(|s| head.contains(*s))?;
    let mut rows = crate::localai_slides::read_cells(t.trim_start(), between);
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    let mut names: Vec<String> = rows.first()?.iter().map(|c| c.trim().to_string()).collect();
    if names.iter().any(|n| number(n).is_some()) || names.iter().filter(|n| !n.is_empty()).count() < 2 {
        return None;
    }
    let is_total = |r: &Vec<String>| r.iter().find(|c| !c.trim().is_empty()).is_some_and(|c| ["total", "sum", "grand total", "subtotal"].contains(&c.trim().trim_end_matches(':').to_lowercase().as_str()));
    let own_total = rows[1..].iter().any(is_total);
    let mut rows: Vec<Vec<String>> = rows.drain(1..).filter(|r| !is_total(r)).collect();
    for c in 0..names.len() {
        one_way(&mut rows, c);
    }
    let n = rows.len();
    if n < 4 || rows.iter().filter(|r| r.len() == names.len()).count() * 10 < n * 9 {
        return None;
    }
    let timed = hours_worked(&names, &rows);
    if let Some(h) = &timed {
        for (r, h) in rows.iter_mut().zip(h) {
            r.resize(names.len(), String::new());
            r.push(h.to_string());
        }
        names.push("Hours".into());
    }
    let cell = |r: &Vec<String>, c: usize| r.get(c).map_or(String::new(), |x| x.trim().to_string());
    let (mut numbers, mut kinds, mut days, mut words_in) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (c, name) in names.iter().enumerate().filter(|x| !x.1.is_empty()) {
        let full: Vec<String> = rows.iter().map(|r| cell(r, c)).filter(|x| !x.is_empty()).collect();
        if full.is_empty() {
            continue;
        }
        let low = name.to_lowercase();
        let label = ["id", "no", "nr", "number", "phone", "zip", "code", "year"].iter().any(|w| low.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w));
        // "Bill 401, 402, 403": what a row is called, and nothing to add up.
        let whole: Vec<i64> = full.iter().filter_map(|x| x.parse().ok()).collect();
        let named_so = ["bill", "invoice", "order", "ref", "reference", "ticket", "account", "receipt", "case", "row", "room", "week"].iter().any(|w| low.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w));
        let label = label || whole.len() == full.len() && whole.iter().collect::<BTreeSet<_>>().len() == whole.len() && (named_so || c == 0 && whole.windows(2).all(|w| w[1] == w[0] + 1));
        let month = |x: &String| x.len() >= 10 && x.is_char_boundary(10) && x[..10].split('-').map(|p| (p.len(), p.parse::<u32>().is_ok())).eq([(4, true), (2, true), (2, true)]);
        if full.iter().all(month) {
            days.push(c);
        } else if full.iter().all(|x| number(x).is_some()) {
            if !label {
                numbers.push(c);
            }
        } else {
            words_in.push(c);
            let kinds_of: BTreeSet<&String> = full.iter().collect();
            if (2..=12).contains(&kinds_of.len()) && kinds_of.len() * 2 <= n {
                kinds.push(c);
            }
        }
    }
    if numbers.is_empty() {
        return None;
    }
    let show = |x: f64| crate::localai_tools::fmt_num((x * 1e6).round() / 1e6);
    let mut parts = vec![format!("{n} rows{}", if own_total { " (without the total the table has itself)" } else { "" })];
    if timed.is_some() {
        parts.push("Hours, worked out by the app for each row: from start to end, less the break".into());
    }
    for &c in numbers.iter().take(5) {
        let all: Vec<f64> = rows.iter().filter_map(|r| number(&cell(r, c))).collect();
        let sum: f64 = all.iter().sum();
        let filled = if all.len() < n { format!(" (only {} of the rows have one)", all.len()) } else { String::new() };
        parts.push(format!("{}{filled}: sum {}, average {}, smallest {}, largest {}", names[c], show(sum), show((sum / all.len() as f64 * 100.0).round() / 100.0), show(all.iter().copied().fold(f64::INFINITY, f64::min)), show(all.iter().copied().fold(f64::NEG_INFINITY, f64::max))));
        // A bank's list: what went out and what came in are in one column.
        let out: Vec<f64> = all.iter().copied().filter(|x| *x < 0.0).collect();
        if !out.is_empty() && out.len() < all.len() {
            let gone: f64 = out.iter().sum();
            parts.push(format!("{} below zero: {} rows, sum {}; above zero: {} rows, sum {}", names[c], out.len(), show(gone), all.iter().filter(|x| **x > 0.0).count(), show(sum - gone)));
        }
    }
    // The rows the question is about.
    let said = format!(" {} ", ask.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let named = |x: &str| {
        let x = x.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        x.len() > 1 && (said.contains(&format!(" {x} ")) || said.contains(&format!(" {x}s ")))
    };
    const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];
    let months: Vec<String> = MONTHS.iter().enumerate().filter(|(_, m)| if **m == "may" { said.contains(" in may ") || said.contains(" of may ") } else { said.contains(&format!(" {m} ")) }).map(|(i, _)| format!("-{:02}-", i + 1)).collect();
    let mut only: Vec<(usize, Vec<String>)> = words_in.iter().filter_map(|&c| {
        let v: BTreeSet<String> = rows.iter().map(|r| cell(r, c)).filter(|x| named(x)).collect();
        (!v.is_empty() && v.len() <= 4).then(|| (c, v.into_iter().collect()))
    }).collect();
    // "Without the rent": its rows go out, and the sum is of all the others.
    let out_now = |x: &str| {
        let x = x.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        ["without", "except", "except for", "excluding", "not counting", "apart from", "leave out", "leaving out", "ignore", "ignoring", "minus", "other than", "not including"].iter().any(|w| ["", "the ", "my ", "our ", "any "].iter().any(|a| said.contains(&format!(" {w} {a}{x} ")) || said.contains(&format!(" {w} {a}{x}s "))))
    };
    let mut not: Vec<(usize, String)> = Vec::new();
    for (c, v) in &mut only {
        v.retain(|x| if out_now(x) { not.push((*c, x.clone())); false } else { true });
    }
    only.retain(|o| !o.1.is_empty());
    // "Except in June": left to the sums by month below.
    if MONTHS.iter().any(|m| out_now(m) || out_now(&format!("in {m}"))) {
        (only, not) = (Vec::new(), Vec::new());
    } else if let Some(d) = days.first().filter(|_| !months.is_empty()) {
        only.push((*d, months));
    }
    if !only.is_empty() || !not.is_empty() {
        let fits = |r: &&Vec<String>| !not.iter().any(|(c, x)| cell(r, *c) == *x) && only.iter().all(|(c, v)| { let x = cell(r, *c); if days.contains(c) { v.iter().any(|m| x.get(4..).is_some_and(|x| x.starts_with(m.as_str()))) } else { v.contains(&x) } });
        let hit: Vec<&Vec<String>> = rows.iter().filter(fits).collect();
        let what: Vec<String> = only.iter().map(|(c, v)| format!("{}{} {}", names[*c], if days.contains(c) { " in month" } else { "" }, v.iter().map(|x| x.trim_matches('-')).collect::<Vec<_>>().join(" or "))).chain(not.iter().map(|(c, x)| if only.is_empty() { format!("all but {x}") } else { format!("{} not {x}", names[*c]) })).collect();
        let what = what.join(" and ");
        let what = if only.is_empty() { format!("{what}; the total without it is this one") } else { what };
        let each: Vec<String> = numbers.iter().take(5).map(|&c| { let all: Vec<f64> = hit.iter().filter_map(|r| number(&cell(r, c))).collect(); format!("sum of {} {}, average {}", names[c], show(all.iter().sum()), show((all.iter().sum::<f64>() / all.len().max(1) as f64 * 100.0).round() / 100.0)) }).collect();
        parts.insert(0, format!("{NAMED} ({what}): {} rows, {}", hit.len(), each.join("; ")));
    }
    // "Which bills are late?": what was due before today, and isn't paid.
    let asks_late = ["late", "overdue", "past due", "due", "expired", "expire", "expires", "unpaid", "deadline", "deadlines", "outstanding"].iter().any(|w| said.contains(&format!(" {w} ")));
    let has = |c: &usize, w: &[&str]| names[*c].to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|x| w.contains(&x));
    if let Some(&d) = days.iter().find(|c| has(c, &["due", "deadline", "expires", "expiry", "expiration", "until", "by", "return"])).filter(|_| asks_late) {
        let today = crate::util::fmt_time(crate::util::now_unix(), "%Y-%m-%d", true);
        let open = |x: &str| ["no", "n", "unpaid", "open", "not yet", "not paid", "pending", "false", "outstanding", "", "-"].contains(&x.to_lowercase().as_str());
        let settled = |x: &str| ["yes", "y", "paid", "done", "true", "settled", "closed", "returned", "x", "\u{2713}"].contains(&x.to_lowercase().as_str());
        // Only a column in which every cell plainly says one or the other.
        let paid = (0..names.len()).find(|&c| has(&c, &["paid", "status", "settled", "done", "returned", "closed"]) && rows.iter().all(|r| { let x = cell(r, c); open(&x) || settled(&x) }));
        let waits: Vec<&Vec<String>> = rows.iter().filter(|r| paid.is_none_or(|p| open(&cell(r, p)))).collect();
        let name = |r: &Vec<String>| (0..names.len()).filter(|c| *c != d && Some(*c) != paid && !numbers.contains(c)).take(2).map(|c| cell(r, c)).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
        let told = |rows: Vec<&&Vec<String>>| -> String {
            let sums: Vec<String> = numbers.iter().take(2).map(|&c| format!("sum of {} {}", names[c], show(rows.iter().filter_map(|r| number(&cell(r, c))).sum()))).collect();
            let list: Vec<String> = rows.iter().take(12).map(|r| format!("{} ({})", name(r), cell(r, d))).collect();
            let more = if rows.len() > 12 { format!(" and {} more", rows.len() - 12) } else { String::new() };
            if rows.is_empty() { "none".into() } else { format!("{} rows, {}: {}{more}", rows.len(), sums.join("; "), list.join(", ")) }
        };
        let still = paid.map_or(String::new(), |p| format!(" and {} still open", names[p]));
        parts.insert(0, format!("{NAMED} ({} before today, {today}{still}): {}. {} today or later{still}: {}", names[d], told(waits.iter().filter(|r| cell(r, d).get(..10).is_some_and(|x| *x < today[..])).collect()), names[d], told(waits.iter().filter(|r| cell(r, d).get(..10).is_some_and(|x| *x >= today[..])).collect())));
    }
    let groups: Vec<(usize, bool)> = kinds.iter().take(4).map(|c| (*c, false)).chain(days.iter().take(1).map(|c| (*c, true))).collect();
    for (g, by_month) in groups {
        for &c in numbers.iter().take(3) {
            let mut by: std::collections::BTreeMap<String, (f64, usize)> = Default::default();
            for r in &rows {
                let (k, Some(v)) = (cell(r, g), number(&cell(r, c))) else { continue };
                let k = if by_month { k.chars().take(7).collect() } else if k.is_empty() { "(empty)".into() } else { k };
                let e = by.entry(k).or_default();
                *e = (e.0 + v, e.1 + 1);
            }
            if by.len() > 24 {
                continue;
            }
            let mut list: Vec<(String, (f64, usize))> = by.into_iter().collect();
            if !by_month {
                list.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
            }
            let list: Vec<String> = list.into_iter().map(|(k, (v, m))| format!("{k} {} ({m} rows)", show(v))).collect();
            parts.push(format!("sum of {} by {}{}: {}", names[c], if by_month { "month of " } else { "" }, names[g], list.join(", ")));
        }
    }
    // "Which month was the best overall?": across, where only down was added up.
    let mut ready = String::new();
    let across = ["overall", "in total", "all together", "altogether", "combined", "best", "worst", "total for every", "total for each", "totals for every", "totals for each", "total per", "totals per", "total of every", "total of each", "row total", "row totals", "total column", "column with the total", "column for the total", "total in every", "total in each"].iter().any(|w| said.contains(&format!(" {w} ")));
    let adds_up = |c: &usize| !["price", "rate", "percent", "average", "avg", "age", "score", "grade", "total", "sum", "qty", "quantity", "balance", "temperature", "test"].iter().any(|w| names[*c].to_lowercase().contains(w)) && !names[*c].contains('%');
    let label = (0..names.len()).find(|c| words_in.contains(c) || days.contains(c));
    if let Some(l) = label.filter(|_| across && not.is_empty() && only.is_empty() && !own_total && n <= 200 && numbers.len() > 1 && numbers.iter().all(adds_up)) {
        let of = |r: &Vec<String>| numbers.iter().filter_map(|c| number(&cell(r, *c))).sum::<f64>();
        let all: Vec<(String, f64)> = rows.iter().map(|r| (cell(r, l), of(r))).collect();
        let most = all.iter().fold(&all[0], |a, b| if b.1 > a.1 { b } else { a });
        let least = all.iter().fold(&all[0], |a, b| if b.1 < a.1 { b } else { a });
        let list = if n <= 31 { format!("{}. ", all.iter().map(|(k, v)| format!("{k} {}", show(*v))).collect::<Vec<_>>().join(", ")) } else { String::new() };
        let what = numbers.iter().map(|c| names[*c].as_str()).collect::<Vec<_>>().join(" + ");
        parts.insert(0, format!("Each row added up ({what}): {list}The most: {} {}, the least: {} {}, all together {}", most.0, show(most.1), least.0, show(least.1), show(all.iter().map(|x| x.1).sum())));
        // Asked for in the file: the whole table, so no row is typed wrong.
        if n <= 60 && ["add", "put", "make", "give", "include", "insert"].iter().any(|w| said.contains(&format!(" {w} "))) && names.len() == rows[0].len() {
            let tidy = |x: &str| if x.contains([',', '"']) { format!("\"{}\"", x.replace('"', "\"\"")) } else { x.to_string() };
            let row = |r: Vec<String>, end: &str| format!("{},{end}\n", r.iter().map(|x| tidy(x)).collect::<Vec<_>>().join(","));
            ready.push_str(&row(names.clone(), "Total"));
            for r in &rows {
                ready.push_str(&row((0..names.len()).map(|c| cell(r, c)).collect(), &show(of(r))));
            }
            let last = (0..names.len()).map(|c| if c == l { "Total".into() } else if numbers.contains(&c) { show(rows.iter().filter_map(|r| number(&cell(r, c))).sum()) } else { String::new() }).collect();
            ready.push_str(&row(last, &show(all.iter().map(|x| x.1).sum())));
        }
    }
    // A bank's list, where a name has too few rows to be a kind: what comes
    // again, what was really spent. Models added those up by looking, and
    // counted money put aside as spent.
    let c = numbers[0];
    if let Some(&g) = words_in.iter().find(|g| !kinds.contains(g)).filter(|_| rows.iter().any(|r| number(&cell(r, c)).is_some_and(|x| x < 0.0))) {
        let mut by: std::collections::BTreeMap<String, Vec<(f64, String)>> = Default::default();
        for r in &rows {
            if let Some(v) = number(&cell(r, c)) {
                by.entry(cell(r, g)).or_default().push((v, days.first().map_or(String::new(), |d| cell(r, *d))));
            }
        }
        let sum_of = |v: &[(f64, String)]| v.iter().map(|x| x.0).sum::<f64>();
        let mut list: Vec<(&String, &Vec<(f64, String)>)> = by.iter().filter(|x| !x.0.is_empty()).collect();
        list.sort_by(|a, b| sum_of(a.1).total_cmp(&sum_of(b.1)));
        if list.len() <= 24 && list.iter().any(|x| x.1.len() > 1) {
            let told: Vec<String> = list.iter().map(|(k, v)| {
                let when: Vec<&str> = v.iter().map(|x| x.1.as_str()).filter(|x| !x.is_empty()).collect();
                let same = v.len() > 1 && v.iter().all(|x| x.0 == v[0].0);
                let more = if same && when.len() == v.len() && v.len() < 5 { format!(", each {}, on {}", show(v[0].0), when.join(" and ")) } else if same { format!(", each {}", show(v[0].0)) } else { String::new() };
                format!("{k} {}{}", show(sum_of(v)), if v.len() > 1 { format!(" ({} times{more})", v.len()) } else { String::new() })
            }).collect();
            parts.push(format!("sum of {} by {}: {}", names[c], names[g], told.join(", ")));
        }
        let has = |k: &str, w: &[&str]| k.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|x| w.contains(&x));
        let sum = |f: &dyn Fn(&str, f64) -> bool| -> f64 { by.iter().flat_map(|(k, v)| v.iter().map(move |x| (k, x.0))).filter(|(k, x)| f(k, *x)).map(|x| x.1).sum() };
        let aside = |k: &str| has(k, &["transfer", "savings"]);
        let back = |k: &str| has(k, &["refund", "refunded", "reversal"]);
        let (moved, refunds, gone) = (sum(&|k, x| x < 0.0 && aside(k)), sum(&|k, x| x > 0.0 && back(k)), sum(&|_, x| x < 0.0));
        if moved < 0.0 || refunds > 0.0 {
            let mut less = Vec::new();
            if moved < 0.0 { less.push(format!("the {} put aside or moved", show(-moved))) }
            if refunds > 0.0 { less.push(format!("the {} refunded", show(refunds))) }
            parts.push(format!("really spent, without {}: {}", less.join(" and "), show(moved - gone - refunds)));
        }
    }
    let about = parts.iter().find(|p| p.starts_with(NAMED) && p.len() < 400).cloned();
    let mut out = String::from("(Worked out by the app from every row of this table, exactly; use these instead of adding up yourself. ");
    for p in parts {
        if out.len() + p.len() > MOST {
            break;
        }
        out.push_str(&p);
        out.push_str(". ");
    }
    // Among ten sums a small model added the rows up by hand, and left one
    // out. What it is about stands last, where it isn't missed.
    if let Some(p) = about.filter(|_| out.len() > 400) {
        out.push_str(&format!("So for this question, already added up: {p}."));
    }
    if !ready.is_empty() {
        out.push_str(&format!("If they want these totals in the file, this is the whole table with them; save it with save_file as it is:\n{ready}"));
    }
    Some(format!("{})", out.trim_end()))
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_was_found_is_not_taken_for_something_else() {
        let t = super::not_said("paint.txt Hall: Dove 3. Bedroom: Moss 11.", "Which color did I paint the bathroom? It should be in my notes.").unwrap();
        assert!(t.contains("bathroom") && !t.contains("paint"), "{t}");
        assert_eq!(super::not_said("Boiler key: blue box", "Where is the boiler key?"), None);
    }

    use super::*;

    #[test]
    fn a_banks_list_says_what_came_again_and_what_was_spent() {
        let t = "date,description,amount\n2026-12-01,Salary,2900.00\n2026-12-02,Rent,-1150.00\n2026-12-03,Grocer,-84.20\n2026-12-05,Streamly,-15.99\n2026-12-08,Transfer to savings,-300.00\n2026-12-12,Grocer,-92.10\n2026-12-14,Streamly,-15.99\n2026-12-18,Grocer refund,12.00\n2026-12-20,Bus pass,-60.00\n";
        let s = sums(t, "Where did my money go?").unwrap();
        assert!(s.contains("sum of amount by description: Rent -1150, Transfer to savings -300, Grocer -176.3 (2 times), Bus pass -60, Streamly -31.98 (2 times, each -15.99, on 2026-12-05 and 2026-12-14), Grocer refund 12, Salary 2900"), "{s}");
        assert!(s.contains("really spent, without the 300 put aside or moved and the 12 refunded: 1406.28"), "{s}");
        // A list of bills has neither.
        assert!(!sums(&t.replace('-', ""), "Where?").is_some_and(|s| s.contains("really spent") || s.contains("by description")));
    }

    #[test]
    fn what_is_late_is_told_by_todays_date() {
        let t = "Bill,Customer,Due,Amount,Paid\n401,Hale,2020-11-03,120.00,yes\n402,Okoye,2020-11-19,310.50,no\n403,Brandt,2020-12-02,89.90,no\n404,Silva,2199-02-11,240.00,no\n405,Hale,2020-12-15,75.00,yes\n";
        let s = sums(t, "Which bills are late and not paid?").unwrap();
        assert!(s.contains("Paid still open): 2 rows, sum of Amount 400.4: 402 Okoye (2020-11-19), 403 Brandt (2020-12-02).") && s.contains("today or later and Paid still open: 1 rows, sum of Amount 240: 404 Silva"), "{s}");
        // Nothing about late when nobody asks, and a gap in the dates is no day.
        assert!(!sums(t, "How much did Hale pay?").unwrap().contains("before today"));
        let s = sums(&t.replace("403,Brandt,2020-12-02", "403,Brandt,"), "What is overdue?").unwrap();
        assert!(s.contains("1 rows, sum of Amount 310.5: 402 Okoye"), "{s}");
    }

    #[test]
    fn tables_in_documents_and_on_every_sheet_add_up() {
        let doc = "# Report\nMembers: 58 | 41.\n\n| Item | In | Out |\n|---|---|---|\n| Fees | $2,320 |  |\n| Sale | $1,145 |  |\n| Water |  | $612 |\n| Shed |  | $1,890 |\n| Soil |  | $437 |\n\nMore text.\n| one | two |\n";
        let s = worked_out("r.docx", doc, "what did we spend?").unwrap();
        assert!(s.starts_with("The table that starts with Item") && s.contains("Out (only 3 of the rows have one): sum 2939") && s.contains(": sum 3465"), "{s}");
        assert!(!s.contains('\n'), "only the one that adds up: {s}");
        // As a web page's text has them.
        assert!(sums_inside("| What | Price\n| A | 4\n| B | 5\n| C | 6\n| D | 7", "").is_some_and(|s| s.contains("Price: sum 22")));
        assert!(sums_inside("| a | b |\n\n|\n||", "").is_none() && sums_inside("no table", "").is_none());
        let book = "Sheet: May\nitem,cost\na,1\nb,2\nc,3\nd,4\n\nSheet: June\nitem,cost\na,10\nb,20\nc,30\nd,40\n";
        let s = worked_out("b.xlsx", book, "").unwrap();
        assert!(s.contains("Sheet May: ") && s.contains("cost: sum 10,") && s.contains("Sheet June: ") && s.contains("cost: sum 100,"), "{s}");
    }

    fn handbook() -> String {
        (1..=200).map(|n| format!("Section {n}. Rules for item {n}\n\nEveryone keeps the yard tidy and the gate closed. {}\n\n", if n == 97 { "The café's boiler key hangs behind the blue door, code 4471." } else { "Nothing special here, the usual rules hold for all who come and go through the hall." })).collect()
    }

    #[test]
    fn a_long_document_brings_what_the_question_is_about() {
        let t = handbook();
        assert_eq!(fitting("short", "x", 100, None), "short");
        let f = fitting(&t, "Where does the boiler key hang?", 6_000, Some("rules.pdf"));
        assert!(f.len() < 7_500 && f.contains("\nSection 1.") && f.contains("Section 200.") && f.contains("code 4471") && f.contains("read_document with \"rules.pdf\""), "{f}");
        assert!(fitting(&t, "What does section 97 say?", 6_000, None).contains("code 4471"));
        // Without anything to go by, as much of the beginning as fits.
        let s = fitting(&t, "Summarize this, please", 6_000, None);
        assert!(s.contains("Section 25.") && !s.contains("that go with") && !s.contains("read_document"));
        assert!(fitting(&t, "What does section 480 say about zebras?", 6_000, None).contains("Nowhere in the whole document: \u{201c}480\u{201d}, \u{201c}zebra\u{201d}"));
        let s = taste(&t, "Where does the boiler key hang?", 1_500);
        assert!(s.len() < 1_700 && s.starts_with("Section 1.") && s.contains("code 4471"), "{s}");
        assert!(taste(&t, "zebras", 1_500).len() <= 1_510 && taste("Short.", "x", 1_500) == "Short.");
        // The same each time: a model keeps what it has read.
        assert_eq!(f, fitting(&t, "Where does the boiler key hang?", 6_000, Some("rules.pdf")));
    }

    #[test]
    fn short_table_rows_keep_exact_column_value_pairs() {
        let md = "# Rota\n| Day | Morning | Evening |\n|---|---|---|\n| Thursday | Dev | Imani |\n";
        let csv = "name,phone,role\nDev,555-0135,desk\nImani,555-0177,\"desk, evening\"\n";
        let a = labelled_rows("rota.md", md).unwrap();
        let b = labelled_rows("people.csv", csv).unwrap();
        assert!(a.contains(r#""Day": "Thursday", "Morning": "Dev", "Evening": "Imani""#));
        assert!(b.contains(r#""name": "Imani", "phone": "555-0177", "role": "desk, evening""#));
        assert!(labelled_rows("x.csv", "a,a\n1,2").is_none());
        assert!(labelled_rows("x.csv", "a,b\n1").is_none());
        assert!(labelled_rows("x.md", "| a | b |\n|---|---|\n| x \\| y | z |").is_none());
        assert!(labelled_rows("x.md", "| a | b |\n|---|---|\n| x | y |\nOther text").is_none());
        assert!(labelled_rows("x.txt", csv).is_none());
        assert!(labelled_rows("x.md", "|").is_none());
    }

    #[test]
    fn a_table_is_added_up_from_every_row() {
        let t = "date,region,amount\n2026-01-03,North,10\n2026-01-09,South,\"1,200.50\"\n2026-02-01,North,5\n2026-02-02,South,1\n";
        let s = sums(t, "").unwrap();
        for x in ["4 rows", "sum 1216.5", "South 1201.5 (2 rows), North 15 (2 rows)", "2026-01 1210.5 (2 rows), 2026-02 6 (2 rows)", "largest 1200.5"] {
            assert!(s.contains(x), "{x}: {s}");
        }
        let s = sums(t, "How much did we sell in the North in January?").unwrap();
        assert!(s.contains("(region North and date in month 01): 1 rows, sum of amount 10"), "{s}");
        assert!(sums("day,kind,n\n2026-01-03,a,10\n,a,2\n2026-01-09,b,3\n2026-02-02,b,4\n", "a in january").is_none_or(|s| !s.contains("NaN")));
        assert!(!sums(t, "What does it say?").unwrap().contains("this question names"));
        // Across the columns, when they ask for the best month overall.
        let t = "Month,Shop,Market,Online\nJanuary,1200,310,455\nFebruary,980,265,610\nMarch,1430,420,390\nApril,1105,515,720\n";
        let s = sums(t, "Which month was the best overall?").unwrap();
        assert!(s.contains("(Shop + Market + Online): January 1965, February 1855, March 2240, April 2340. The most: April 2340, the least: February 1855, all together 8400") && !s.contains("whole table"), "{s}");
        let s = sums(t, "Add a total for every month and a total row at the bottom.").unwrap();
        assert!(s.contains("Month,Shop,Market,Online,Total\nJanuary,1200,310,455,1965\n") && s.contains("\nTotal,4715,1510,2175,8400)"), "{s}");
        assert!(!sums(t, "What does it say?").unwrap().contains("added up (") && !sums("item,qty,price\na,1,2\nb,2,3\nc,3,4\nd,1,1\n", "What is the total for each item?").is_some_and(|s| s.contains("added up (")));
        let s = sums("what,amount\nRent,900\nFood,312.40\nBus,48\nCinema,22\n", "Biggest first please, and without the rent.").unwrap();
        assert!(s.contains("(all but Rent; the total without it is this one): 3 rows, sum of amount 382.4"), "{s}");
        let s = sums(t, "How much in the North, except in June?").unwrap();
        assert!(!s.contains(NAMED), "{s}");
        // Its own total isn't counted twice, and labels aren't added up.
        let s = sums("id;name;price\n1;a;2\n2;b;3\n3;c;4\n4;d;5\nTotal;;14\n", "").unwrap();
        assert!(s.contains("4 rows (without the total") && s.contains("price: sum 14") && !s.contains("id: sum"), "{s}");
        // Loose text and tiny tables are left alone.
        assert!(sums("a;b\nx;3,50\ny;4,2\nz;1,000\nw;2,00", "").is_none());
        assert!(sums("Dear Ana, hello,\nhow are you, and how\nis the cat", "").is_none() && sums("a,b\n1,2", "").is_none() && sums("", "").is_none());
        assert_eq!((number("$1,250.00"), number("12 %"), number("1.234,5"), number("12-3")), (Some(1250.0), Some(12.0), None, None));
        assert!(is_table("Sales.CSV") && !is_table("sales.txt"));
    }

    #[test]
    fn languages_without_spaces_are_searched_too() {
        // "The usual rules hold in the hall." many times, and once "The boiler's key is behind the blue door."
        let usual = "\u{5927}\u{5385}\u{91cc}\u{901a}\u{5e38}\u{7684}\u{89c4}\u{5219}\u{90fd}\u{9002}\u{7528}\u{3002}\n\n";
        let t = format!("{}\u{9505}\u{7089}\u{94a5}\u{5319}\u{5728}\u{84dd}\u{8272}\u{7684}\u{95e8}\u{540e}\u{9762}\u{3002}\n\n{}", usual.repeat(1500), usual.repeat(1500));
        // "Where is the boiler key?"
        let ask = "\u{9505}\u{7089}\u{7684}\u{94a5}\u{5319}\u{5728}\u{54ea}\u{91cc}\u{ff1f}";
        let f = fitting(&t, ask, 6_000, None);
        assert!(f.contains("\u{84dd}\u{8272}") && !f.contains("Nowhere"), "{f}");
        assert!(about(&t, ask, 4_000).contains("\u{84dd}\u{8272}"));
        assert!(part(&t, "\u{9505}\u{7089}", 0, 4_000)["parts"][0]["text"].as_str().unwrap().contains("\u{84dd}\u{8272}"));
    }

    #[test]
    fn the_rest_can_be_read_to_the_end() {
        let t = handbook();
        let v = part(&t, "cafe boiler", 0, 6_000);
        assert!(v["parts"][0]["text"].as_str().unwrap().contains("4471"));
        assert_eq!(part(&t, "zeppelin", 0, 6_000)["found"], false);
        let (mut from, mut all) = (0, String::new());
        for _ in 0..100 {
            let v = part(&t, "", from, 5_000);
            all.push_str(v["text"].as_str().unwrap());
            match v["next_from_character"].as_u64() {
                Some(n) => from = n as usize,
                None => break,
            }
        }
        assert!(all.contains("Section 97.") && all.contains("Section 200."));
        assert_eq!(part(&t, "", usize::MAX, 5_000)["end"], true);
        // Letters of any length don't trip it.
        let odd = "äöü€😀 ".repeat(3_000);
        assert!(fitting(&odd, "wo ist die Brücke?", 4_000, None).chars().count() < 5_500);
        part(&odd, "äöü", 7, 4_000);
    }
}

#[test]
fn what_a_question_is_about_stands_last() {
    let t: String = std::iter::once("day,client,hours\n".to_string()).chain((1..=30).map(|d| format!("2026-10-{d:02},{},{}\n", ["Halden", "Moss & Co", "Riverside"][d % 3], d % 5 + 1))).collect();
    let s = sums(&t, "How many hours did I work for Halden in October?").unwrap();
    assert!(s.rsplit("So for this question").next().unwrap().contains("Halden"), "{s}");
}
