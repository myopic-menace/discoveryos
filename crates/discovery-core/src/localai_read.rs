//! Long documents: a model keeps only so much in mind at once, so of a
//! document that doesn't fit it gets the beginning and the passages that go
//! with the question, and a tool to read on from any place.

use serde_json::{json, Value};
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
    const COMMON: [&str; 70] = [
        "the", "and", "for", "are", "was", "were", "with", "that", "this", "what", "when", "where", "which", "who", "why", "how", "does", "did", "from", "into", "about", "have", "has", "had", "not", "but", "you", "your", "can", "could", "would", "should", "will", "please", "tell", "say", "says", "said", "give", "show", "find", "file", "document", "pdf", "attached", "attachment", "there", "their", "they", "them", "its", "his", "her", "our", "out", "any", "all", "some", "much", "many", "more", "than", "then", "also", "just", "summarize", "summary", "read", "look", "word",
    ];
    words(q).into_iter().filter(|w| (w.len() > 2 || w.bytes().any(|b| b.is_ascii_digit())) && !COMMON.contains(&w.as_str())).collect()
}

fn words(s: &str) -> Vec<String> {
    plain(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .flat_map(|w| {
            // One form for one and many: "sections" goes with "section".
            let one = |w: &str| if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") { w[..w.len() - 1].to_string() } else { w.to_string() };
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
/// count for more than ones that are everywhere.
fn best(t: &str, ask: &str, from: usize, most: usize) -> Vec<(usize, usize)> {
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
pub fn fitting(t: &str, ask: &str, most: usize, name: Option<&str>) -> String {
    let total = t.chars().count();
    if t.len() <= most {
        return t.to_string();
    }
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
    let picked = best(&t[..end], ask, upto, most / 2);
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
        out.push_str(&format!("Nowhere in the whole document: {}. ", never.join(", ")));
    }
    match name {
        Some(n) => out.push_str(&format!("For anything the parts above don't answer, call read_document with \"{n}\" and the words to look for, or from_character {} to read on.)", place(t, upto))),
        None => out.push_str("If the parts above don't answer something, say that you can't see it.)"),
    }
    out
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
    let parts: Vec<String> = best(t, ask, 0, most).into_iter().filter(|p| hits(p) >= enough).map(|(a, b)| t[a..b].trim().to_string()).collect();
    parts.join("\n[\u{2026}]\n")
}

/// Part of a document for a tool: the passages about some words, or what
/// follows from a character on. `most` bytes at a time.
pub fn part(t: &str, looking_for: &str, from: usize, most: usize) -> Value {
    let total = t.chars().count();
    if !looking_for.trim().is_empty() {
        // Exactly these words first, wherever they are.
        let (hay, needle) = (plain(t), plain(looking_for.trim()));
        let exact = hay.matches(&needle).count();
        let found = best(t, looking_for, 0, most);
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

#[cfg(test)]
mod tests {
    use super::*;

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
        // The same each time: a model keeps what it has read.
        assert_eq!(f, fitting(&t, "Where does the boiler key hang?", 6_000, Some("rules.pdf")));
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
