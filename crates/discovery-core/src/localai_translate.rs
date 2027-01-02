//! A file in another language, with everything else as it was. The app goes
//! through it bit by bit and puts each one back in its place: a small model
//! that writes a whole document anew loses its table, its bold words, and
//! makes euros of dollars.

use crate::localai_make as make;
use crate::localai_tools::{Ctx, Outcome};
use crate::{localai, localai_word::Word};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

pub const TOOL: &str = "translate_file";

/// So much at once, in texts and in letters.
const AT_ONCE: (usize, usize) = (14, 1_400);

fn kind(name: &str) -> Option<&'static str> {
    let n = name.to_lowercase();
    ["docx", "srt", "vtt", "txt", "md", "csv", "xlsx"].into_iter().find(|e| n.ends_with(&format!(".{e}")))
}

pub fn offered(ctx: &Ctx) -> bool {
    ctx.chat.msgs.iter().any(|m| m.attachments.iter().any(|a| !a.image && kind(&a.name).is_some()) || m.files.iter().any(|f| kind(f).is_some()))
}

/// "Translate this document into Spanish": how, for a model that would write
/// it all out.
pub fn hint(names: &[&str], ask: &str) -> Option<String> {
    let q = ask.to_lowercase();
    let [name] = names else { return None };
    let whole = ["paragraph", "sentence", "the first", "the last", "the word", "the part", "section", "the title", "mean"].iter().all(|w| !q.contains(w));
    (kind(name).is_some() && whole && (q.contains("translat") || q.contains("version of this") && q.contains(" in ")) && !q.contains("summar")).then(|| {
        format!("(From the app, not the person: to translate the whole file, don't write the translation yourself. Call {TOOL} with \"file\": \"{name}\" and the language: the app goes through all of it, keeps how it looks and saves the new file.)")
    })
}

/// A text with its places left out: what is to be translated, and a way back.
enum Bit {
    As(String),
    Text(usize),
}

/// The lines of a plain text or Markdown: signs in front, cells and code stay.
fn lines(text: &str) -> (Vec<Bit>, Vec<String>) {
    let (mut bits, mut units): (Vec<Bit>, Vec<String>) = (Vec::new(), Vec::new());
    let mut code = false;
    // A paragraph broken by hand after 70 letters or so is one.
    let mut long = false;
    for l in text.split_inclusive('\n') {
        let body = l.trim_end_matches(['\n', '\r']);
        let end = &l[body.len()..];
        if body.trim_start().starts_with("```") {
            code = !code;
        }
        if code || body.trim().is_empty() || body.trim_start().starts_with("```") {
            bits.push(Bit::As(l.into()));
            long = false;
            continue;
        }
        if body.trim_start().starts_with('|') {
            for (i, c) in body.split('|').enumerate() {
                if i > 0 {
                    bits.push(Bit::As("|".into()));
                }
                let t = c.trim();
                let at = c.find(t).unwrap_or(0);
                bits.push(Bit::As(c[..at].into()));
                bits.push(Bit::Text(units.len()));
                units.push(t.into());
                bits.push(Bit::As(c[at + t.len()..].into()));
            }
            bits.push(Bit::As(end.into()));
            long = false;
            continue;
        }
        let sign = body.len() - body.trim_start_matches([' ', '\t', '#', '>', '-', '*', '+', '\u{2022}']).len();
        // "**Bold** first" isn't a list.
        let sign = if body[..sign].ends_with("**") { sign - 2 } else if sign > 0 && !body[..sign].ends_with([' ', '\t']) { body.len() - body.trim_start().len() } else { sign };
        let number = body[sign..].chars().take_while(|c| c.is_ascii_digit()).count();
        let sign = if number > 0 && number < 4 && body[sign + number..].starts_with([')', '.']) && body[sign + number + 1..].starts_with(' ') { sign + number + 2 } else { sign };
        if sign == 0 && long {
            // Goes on with the line before: its end is taken out again.
            bits.pop();
            units.last_mut().unwrap().push_str(&format!(" {}", body.trim_end()));
        } else {
            bits.push(Bit::As(body[..sign].into()));
            bits.push(Bit::Text(units.len()));
            units.push(body[sign..].trim_end().into());
        }
        bits.push(Bit::As(end.into()));
        // Two spaces at the end of a line of Markdown break it.
        long = body.chars().count() > 55 && !body.ends_with("  ") && !body.trim_start().starts_with('#');
    }
    (bits, units)
}

/// Subtitles: the numbers and the times stay, each text is one.
fn cues(text: &str) -> (Vec<Bit>, Vec<String>) {
    let (mut bits, mut units): (Vec<Bit>, Vec<String>) = (Vec::new(), Vec::new());
    let mut said: Vec<&str> = Vec::new();
    let mut on = false;
    for l in text.split_inclusive('\n').chain([""]) {
        if l.trim().is_empty() {
            if !said.is_empty() {
                let last = said[said.len() - 1];
                bits.push(Bit::Text(units.len()));
                units.push(said.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" "));
                bits.push(Bit::As(last[last.trim_end_matches(['\n', '\r']).len()..].into()));
                said.clear();
            }
            on = false;
            bits.push(Bit::As(l.into()));
        } else if on {
            said.push(l);
        } else {
            on = l.contains("-->");
            bits.push(Bit::As(l.into()));
        }
    }
    (bits, units)
}

fn joined(bits: &[Bit], new: &[String]) -> String {
    bits.iter().map(|b| match b { Bit::As(s) => s.as_str(), Bit::Text(i) => new[*i].as_str() }).collect()
}

/// Two lines under a picture, not one long one.
fn two_lines(t: &str) -> String {
    let all = t.chars().count();
    if all <= 42 {
        return t.into();
    }
    let at = t.char_indices().enumerate().filter(|(_, (_, c))| *c == ' ').min_by_key(|(n, _)| n.abs_diff(all / 2)).map(|(_, (i, _))| i);
    at.map_or(t.to_string(), |i| format!("{}\n{}", &t[..i], &t[i + 1..]))
}

fn to_translate(t: &str) -> bool {
    let w = t.trim();
    w.chars().filter(|c| c.is_alphabetic()).count() > 1 && !(w.split_whitespace().count() == 1 && (w.contains('@') || w.contains("://") || w.starts_with("www.")))
}

/// What must come out as it went in: money's signs and longer numbers.
fn lost(old: &str, new: &str) -> Option<String> {
    for s in ['$', '\u{20ac}', '\u{a3}', '\u{a5}'] {
        if old.matches(s).count() > new.matches(s).count() {
            return Some(s.to_string());
        }
    }
    let digits = |t: &str| {
        let c: Vec<char> = t.chars().collect();
        let keep = |i: usize| c[i].is_ascii_digit() || ",.-\u{a0}\u{202f} ".contains(c[i]) && i > 0 && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(|d| d.is_ascii_digit());
        (0..c.len()).map(|i| if !keep(i) { ' ' } else if c[i].is_ascii_digit() { c[i] } else { '\u{1}' }).filter(|c| *c != '\u{1}').collect::<String>()
    };
    let n = digits(new);
    digits(old).split(' ').find(|d| d.len() > 2 && !n.contains(d)).map(str::to_string)
}

fn wrong(old: &str, new: &str) -> bool {
    new.trim().is_empty() || lost(old, new).is_some() || old.trim() == new.trim() && old.split_whitespace().filter(|w| w.chars().all(|c| c.is_lowercase())).count() > 3
}

/// The translation of each text, and those that still look wrong.
fn all(units: &[String], language: &str, ask: &mut dyn FnMut(&str, &Value) -> Result<String, String>) -> Result<(Vec<String>, Vec<String>), String> {
    let mut done: HashMap<&str, String> = HashMap::new();
    let mut todo: Vec<&str> = Vec::new();
    for u in units {
        let t = u.trim();
        if to_translate(t) && !todo.contains(&t) {
            todo.push(t);
        }
    }
    let mut some = |texts: &[&str], more: &str| -> Result<Vec<Option<String>>, String> {
        let key = |i: usize| format!("{:02}", i + 1);
        let given: Map<String, Value> = texts.iter().enumerate().map(|(i, t)| (key(i), json!(t))).collect();
        let shape = json!({ "type": "object", "properties": given.keys().map(|k| (k.clone(), json!({ "type": "string" }))).collect::<Map<_, _>>(), "required": given.keys().collect::<Vec<_>>() });
        let q = format!("These texts stand one after another in a document. Translate each of them into {language}, as a good translator would: natural and complete. Names of people and firms, numbers, phone numbers, email addresses and signs like $ stay exactly as they are. Where words stand between ** and **, the same words stand between ** and ** in the translation.{more} Answer only with JSON that has the same keys and the translations.\n\n{}", json!(given));
        let a = ask(&q, &shape)?;
        let v: Value = a.find('{').and_then(|i| Some(&a[i..=a.rfind('}')?])).and_then(|t| serde_json::from_str(t).ok()).unwrap_or(Value::Null);
        Ok((0..texts.len()).map(|i| v[key(i)].as_str().map(|s| s.replace(['\r', '\n'], " ").trim().to_string()).filter(|s| !s.is_empty())).collect())
    };
    let mut from = 0;
    while from < todo.len() {
        let mut to = from + 1;
        let mut size = todo[from].len();
        while to < todo.len() && to - from < AT_ONCE.0 && size + todo[to].len() < AT_ONCE.1 {
            size += todo[to].len();
            to += 1;
        }
        for (t, new) in todo[from..to].iter().zip(some(&todo[from..to], "")?) {
            if let Some(n) = new {
                done.insert(t, n);
            }
        }
        from = to;
    }
    let mut doubt = Vec::new();
    for t in todo {
        if !done.get(t).is_none_or(|n| wrong(t, n)) {
            continue;
        }
        let what = done.get(t).and_then(|n| lost(t, n)).map(|l| format!(" Keep \u{201c}{l}\u{201d} as it is written.")).unwrap_or_default();
        if let Some(n) = some(&[t], &what)?.remove(0).filter(|n| !done.contains_key(t) || !wrong(t, n)) {
            done.insert(t, n);
        }
        if done.get(t).is_none_or(|n| wrong(t, n)) {
            doubt.push(t.chars().take(80).collect());
        }
    }
    let out = units.iter().map(|u| {
        let t = u.trim();
        let Some(n) = done.get(t) else { return u.clone() };
        let at = u.find(t).unwrap_or(0);
        // Marks the model put in by itself.
        let n = if t.contains("**") { n.clone() } else { n.replace("**", "") };
        format!("{}{n}{}", &u[..at], &u[at + t.len()..])
    }).collect();
    Ok((out, doubt))
}

pub fn tool(ctx: &Ctx, v: &Value) -> Outcome {
    match run(ctx, v) {
        Ok((file, r)) => Outcome { result: r, words: format!("Translated {file}"), file: Some(localai::outputs_dir(ctx.home, ctx.chat_id).join(&file).display().to_string()) },
        Err(e) => Outcome { result: json!({ "error": e }), words: "Couldn't translate the file".into(), file: None },
    }
}

fn run(ctx: &Ctx, v: &Value) -> Result<(String, Value), String> {
    let language = v["language"].as_str().unwrap_or("").trim();
    if language.is_empty() || language.len() > 60 {
        return Err("Say the language, like Spanish.".into());
    }
    let model = ctx.trail.borrow().model.clone().ok_or("There is no model to translate with.")?;
    let (path, bytes) = make::file_bytes(ctx, v["file"].as_str().unwrap_or(""), &|n| kind(n).is_some())?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = name.rsplit_once('.').ok_or("That file has no kind.")?;
    let ext = ext.to_lowercase();
    let mut ask = |q: &str, shape: &Value| {
        if ctx.stop.load(std::sync::atomic::Ordering::Relaxed) {
            return Err("stopped".to_string());
        }
        localai::exact_answer(ctx.home, &model, q, shape, ctx.stop)
    };
    let to = format!("{stem} - {language}.{ext}");
    let plain = || String::from_utf8(bytes.clone()).unwrap_or_else(|_| bytes.iter().map(|b| char::from(*b)).collect());
    let (made, new, doubt) = match ext.as_str() {
        "docx" => {
            let mut w = Word::open(&bytes).ok_or("That document can't be opened.")?;
            let (new, doubt) = all(&w.units(), language, &mut ask)?;
            w.fill(&new)?;
            (make::save_bytes(ctx, &to, &w.bytes())?, new, doubt)
        }
        "csv" | "xlsx" => {
            let (_, t) = make::table_text(ctx, &name)?;
            let rows = crate::localai_slides::read_csv(&t);
            let units: Vec<String> = rows.iter().flatten().cloned().collect();
            let (new, doubt) = all(&units, language, &mut ask)?;
            let mut n = new.iter();
            let out: String = rows.iter().map(|r| r.iter().map(|_| format!("\"{}\"", n.next().unwrap().replace('"', "\"\""))).collect::<Vec<_>>().join(",") + "\n").collect();
            (make::save_table(ctx, &to, &out)?.path, new, doubt)
        }
        e => {
            let text = plain();
            let sub = matches!(e, "srt" | "vtt");
            let (bits, units) = if sub { cues(&text) } else { lines(&text) };
            let (mut new, doubt) = all(&units, language, &mut ask)?;
            if sub {
                new.iter_mut().for_each(|n| *n = two_lines(n));
            }
            (make::save_bytes(ctx, &to, joined(&bits, &new).as_bytes())?, new, doubt)
        }
    };
    let file = made.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut r = json!({ "saved": true, "file": file, "begins": new.iter().filter(|t| !t.trim().is_empty()).take(4).cloned().collect::<Vec<_>>().join(" / ").chars().take(400).collect::<String>(), "note": "The whole file was translated and looks as it did; the old one is as it was. The person sees the new file under your answer with Open and Download buttons. Say so in a sentence; don't write the translation out." });
    if !doubt.is_empty() {
        r["tell_them_to_check"] = json!(doubt.iter().take(8).collect::<Vec<_>>());
    }
    Ok((file, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything in capitals, which will do for another language.
    fn loud(q: &str, _: &Value) -> Result<String, String> {
        let v: Map<String, Value> = serde_json::from_str(&q[q.rfind("\n\n").unwrap()..]).unwrap();
        Ok(json!(v.iter().map(|(k, v)| (k.clone(), json!(v.as_str().unwrap().to_uppercase().replace("$4", if q.contains("Keep \u{201c}$") { "$4" } else { "4 \u{20ac}" })))).collect::<Map<_, _>>()).to_string())
    }

    fn through(f: fn(&str) -> (Vec<Bit>, Vec<String>), t: &str) -> (String, usize) {
        let (bits, units) = f(t);
        assert_eq!(joined(&bits, &units).split_whitespace().collect::<Vec<_>>(), t.split_whitespace().collect::<Vec<_>>());
        (joined(&bits, &all(&units, "Loud", &mut loud).unwrap().0), units.len())
    }

    #[test]
    fn only_the_words_are_translated() {
        let t = "# House rules\n\nWelcome to **Harbor House**, which is\n\n- Quiet from 10 PM\n12. no music\n\n| What | Price |\n|---|---|\n| Laundry | $4 |\n\n```\nlet a = 1;\n```\n**Ask** us\n";
        assert_eq!(through(lines, t).0, "# HOUSE RULES\n\nWELCOME TO **HARBOR HOUSE**, WHICH IS\n\n- QUIET FROM 10 PM\n12. NO MUSIC\n\n| WHAT | PRICE |\n|---|---|\n| LAUNDRY | $4 |\n\n```\nlet a = 1;\n```\n**ASK** US\n");
        // Broken by hand in the middle of a sentence.
        let (s, n) = through(lines, "This is a letter whose lines were broken by hand after about\nseventy letters, as people used to.\n\nBye.\n");
        assert_eq!((s.as_str(), n), ("THIS IS A LETTER WHOSE LINES WERE BROKEN BY HAND AFTER ABOUT SEVENTY LETTERS, AS PEOPLE USED TO.\n\nBYE.\n", 2));
        let (s, n) = through(cues, "1\r\n00:00:01,000 --> 00:00:02,000\r\nWe should\r\ngo home.\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nNo.\r\n");
        assert_eq!((s.as_str(), n), ("1\r\n00:00:01,000 --> 00:00:02,000\r\nWE SHOULD GO HOME.\r\n\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\nNO.\r\n", 2));
        assert_eq!(two_lines("I told you that we should have gone home before the rain"), "I told you that we should have\ngone home before the rain");
    }

    #[test]
    fn money_and_numbers_stay() {
        assert_eq!(lost("Call 555-0144, $12", "Llame al 555-0144, 12 \u{20ac}").as_deref(), Some("$"));
        assert_eq!(lost("Call 555-0144", "Llame al 555-0145").as_deref(), Some("5550144"));
        assert!(lost("1,250 people at 10 PM", "1.250 personas a las 22:00").is_none());
        assert!(wrong("we should all go home now", "we should all go home now") && !wrong("Harbor House", "Harbor House"));
    }

    #[test]
    fn whole_files_only() {
        assert!(hint(&["a.docx"], "Translate this document into Spanish").is_some());
        for (f, q) in [("a.pdf", "Translate this into Spanish"), ("a.docx", "Translate the first paragraph"), ("a.docx", "Make it shorter")] {
            assert!(hint(&[f], q).is_none(), "{q}");
        }
    }
}
