//! A bigger model on this computer reads an answer over (Everett, Jan 2 2027:
//! "Qwen4 drafts and Muse Glimmer only checks, so you wait less").
//!
//! The quick model writes as always, and its words show as they come. Then the
//! bigger one reads the question and the draft, and says what is wrong as a
//! short list: the words that are wrong, why, and what belongs there. It
//! writes little, which is what costs time on a big model. The app puts those
//! words in itself, so the quick model needn't be loaded and read the chat a
//! second time; only what can't be put in that way goes back to it.
//!
//! What the reviewer finds is checked before it counts: the words have to
//! stand in the draft exactly once, and the new text may not bring a wrong
//! sum or break code that ran.

use crate::localai::{self, Event, Model, Prefs};
use crate::localai_check as check;
use crate::localai_tools as tools;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Kept in the settings for "nobody reads answers over".
pub const NOBODY: &str = "off";

/// Good enough to find a mistake in another one's answer (localai::capable),
/// and how much better it has to be than the writer: reviews by one that is
/// no better spoil about as many right answers as they mend (arXiv 2607.21656).
const GOOD: u32 = 27;
const CLEARLY: u32 = 5;

fn good(m: &Model) -> bool {
    let id = m.id.to_lowercase();
    // The first Muse Glimmer is a good deal weaker than 1.5.
    !m.online && localai::capable(m) >= GOOD && (!id.contains("muse-glimmer") || id.contains("1.5"))
}

/// Who reads over what `writer` wrote: the person's pick, else the quickest
/// of the better models that are on this computer. None when there is none,
/// or the writer is as good itself.
pub fn reader(models: &[Model], writer: &Model, prefs: &Prefs) -> Option<Model> {
    if prefs.reviewer == NOBODY || writer.online {
        return None;
    }
    let mine = localai::capable(writer);
    let mut fit: Vec<&Model> = models.iter().filter(|m| good(m) && m.id != writer.id && localai::capable(m) >= mine + CLEARLY).collect();
    if let Some(m) = fit.iter().find(|m| m.id == prefs.reviewer) {
        return Some((*m).clone());
    }
    // The smaller file is the sooner loaded, and the more of it is on the card.
    fit.sort_by_key(|m| m.bytes);
    fit.first().map(|m| (*m).clone())
}

/// One thing that is wrong in a draft.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    /// The words in the draft, letter for letter.
    pub quote: String,
    /// Where a whole part is written anew: its last line. `quote` is its first.
    pub until: String,
    /// Why, in a sentence.
    pub why: String,
    /// What belongs there.
    pub put: String,
}

/// What is to be read over.
pub struct Draft<'a> {
    /// What was asked, with the files and pages it is about.
    pub asked: &'a str,
    pub text: &'a str,
}

/// What the review came to.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Came {
    pub found: Vec<Found>,
    /// Seconds to load the model, and to read and write.
    pub load: f64,
    pub work: f64,
}

const MOST_FOUND: usize = 8;

fn words_for(d: &Draft) -> String {
    format!("A quicker model wrote a draft for the person below. Find what is really wrong in it, before they rely on it.\n\n<request>\n{}\n</request>\n\n<draft>\n{}\n</draft>\n\n{}", d.asked.trim(), d.text, ASK)
}

/// The same words as in tests/local-ai-review/review.py, where they were measured.
const ASK: &str = "First work out for yourself what a right answer has to hold: every number, date, condition and wish in the request. Then hold the draft against that, line by line.\n\
Report only what is wrong for certain: a number, date or fact that doesn't follow from the request, a condition that is broken, something asked for that isn't there, code that would do the wrong thing. Not style, not taste, not what could be added, and nothing you only suspect. Many drafts are right: then the list is empty.\n\
For each one give \"quote\": the shortest piece of the draft that has to change, copied letter for letter, long enough to stand there only once; \"until\": empty; \"why\": one short sentence; \"put\": the words that take the place of the quote, complete, in the draft's own style and language. Where something is missing, quote the line it belongs after and put that line with the missing part behind it. When one mistake shows in several places, give each place.\n\
When a mistake moves other lines too, such as the later times of a plan, its order, or sums further down, changing one line isn't enough. Work out the right version of that whole part first. Then give it once: \"quote\" is its first line, \"until\" its last line, and \"put\" is the whole part written anew. What you put in has to be right and has to fit the rest of the draft.\n\
Answer with JSON only: {\"problems\": [{\"quote\": \"\", \"until\": \"\", \"why\": \"\", \"put\": \"\"}]}";

fn shape() -> Value {
    let s = json!({ "type": "string" });
    json!({ "type": "object", "required": ["problems"], "properties": { "problems": { "type": "array", "maxItems": MOST_FOUND, "items": { "type": "object", "required": ["quote", "until", "why", "put"], "properties": { "quote": s, "until": s, "why": s, "put": s } } } } })
}

/// Have a model on this computer read a draft over.
pub fn look(reader: &Model, d: &Draft, stop: &AtomicBool) -> Result<Came, String> {
    if reader.online {
        return Err("only a model on this computer reads answers over".into());
    }
    let ask = words_for(d);
    #[cfg(test)]
    if let Some(said) = tests::stand_in(&ask) {
        return Ok(Came { found: read_found(&said).ok_or("its list couldn't be read")?, load: 4.0, work: 20.0 });
    }
    // What doesn't fit would look as if it weren't in the request.
    let room = localai::room_for(reader);
    if localai::tokens_of(&ask) + THINKS + 1_500 > room {
        return Err("too long to read over".into());
    }
    let mut options = localai::run_options(&reader.id);
    localai::careful(&mut options);
    options["num_predict"] = json!(THINKS + 1_500);
    // Taken out of memory at once: the quick model is wanted next.
    let mut body = json!({ "model": reader.id, "messages": [{ "role": "user", "content": ask }], "stream": true, "options": options, "format": shape(), "keep_alive": 0 });
    if reader.think {
        body["think"] = if reader.id.to_lowercase().contains("muse-glimmer") { json!("low") } else { json!(true) };
    }
    let (mut out, mut came, mut wrong, mut cut) = (String::new(), Came::default(), None, false);
    localai::stream_lines(&format!("{}/api/chat", localai::OLLAMA), &[], &body, stop, &mut |l| {
        let Ok(v) = serde_json::from_str::<Value>(l) else { return };
        out.push_str(v["message"]["content"].as_str().unwrap_or(""));
        if let Some(e) = v["error"].as_str() {
            wrong = Some(e.to_string());
        }
        cut |= v["done_reason"] == "length";
        let secs = |k: &str| v[k].as_f64().unwrap_or(0.0) / 1e9;
        if v["done"] == true {
            came.load = secs("load_duration");
            came.work = secs("prompt_eval_duration") + secs("eval_duration");
        }
    })?;
    if let Some(e) = wrong {
        return Err(e);
    }
    if stop.load(Ordering::Relaxed) || cut {
        return Err("it didn't get to the end".into());
    }
    came.found = read_found(&out).ok_or("its list couldn't be read")?;
    Ok(came)
}

/// Room for what the reviewer thinks before it writes its list.
const THINKS: usize = 4_000;

/// The list in what a model wrote, also with words or a frame around it.
fn read_found(out: &str) -> Option<Vec<Found>> {
    let t = out.rfind("</think>").map_or(out, |i| &out[i + 8..]);
    let v: Value = serde_json::from_str(t.get(t.find('{')?..=t.rfind('}')?)?).ok()?;
    let all: Vec<Found> = serde_json::from_value(v["problems"].clone()).ok()?;
    Some(all.into_iter().filter(|f| f.quote != f.put && !(f.quote.trim().is_empty() && f.put.trim().is_empty())).take(MOST_FOUND).collect())
}

/// Where the quote stands in the text, if that is one place. Models copy
/// quotes with other spaces or line breaks.
fn place(text: &str, quote: &str) -> Option<(usize, usize)> {
    let q = quote.trim();
    if q.is_empty() {
        return None;
    }
    let mut at = text.match_indices(q);
    if let Some((i, _)) = at.next() {
        return at.next().is_none().then_some((i, i + q.len()));
    }
    let want: Vec<char> = q.chars().filter(|c| !c.is_whitespace()).collect();
    let have: Vec<(usize, char)> = text.char_indices().filter(|c| !c.1.is_whitespace()).collect();
    // Short ones would be found inside other words.
    if want.len() < 8 {
        return None;
    }
    let mut hits = have.windows(want.len()).filter(|w| w.iter().map(|c| &c.1).eq(want.iter()));
    let first = hits.next()?;
    let last = first[want.len() - 1];
    hits.next().is_none().then_some((first[0].0, last.0 + last.1.len_utf8()))
}

/// From where to where a change reaches.
fn span(text: &str, f: &Found) -> Option<(usize, usize)> {
    let (a, b) = place(text, &f.quote)?;
    if f.until.trim().is_empty() {
        return Some((a, b));
    }
    let end = place(text, &f.until)?.1;
    (end >= b).then_some((a, end))
}

/// The draft with what was found put right, and what couldn't be put in.
pub fn mended(text: &str, found: &[Found]) -> (String, Vec<Found>) {
    let (mut spots, mut left) = (Vec::<(usize, usize, &Found)>::new(), Vec::new());
    for f in found {
        match span(text, f) {
            // Two that overlap: the first one stands.
            Some((a, b)) if spots.iter().all(|s| b <= s.0 || a >= s.1) => spots.push((a, b, f)),
            Some(_) => {}
            None => left.push(f.clone()),
        }
    }
    spots.sort_by_key(|s| std::cmp::Reverse(s.0));
    let mut out = text.to_string();
    for (a, b, f) in spots {
        out.replace_range(a..b, f.put.trim());
    }
    (out, left)
}

/// Is this a question where reading the answer over pays off? Not quick ones,
/// made-up stories, or what is said out loud and can't be taken back.
fn fits(req: &localai::Request) -> bool {
    let c = &req.chat;
    let Some(q) = c.msgs.iter().rev().find(|m| m.user) else { return false };
    if c.effort == 0 || c.spoken || c.exact || req.carry_on || req.model.online || q.attachments.iter().any(|a| a.image) {
        return false;
    }
    let low = q.text.to_lowercase();
    if ["poem", "story", "joke", "song", "lyrics", "limerick", "haiku", "brainstorm", "ideas for", "roleplay"].iter().any(|w| low.contains(w)) {
        return false;
    }
    c.effort == 2 || localai::looks_hard(&q.text, c.effort)
}

/// On Normal: will a better model read this answer over? Then the writer
/// needn't think long first, which is most of the waiting: Qwen4 thought for
/// 800 to 6,000 tokens about questions it then answered in 400.
pub fn will(req: &localai::Request, prefs: &Prefs) -> bool {
    req.chat.effort == 1 && fits(req) && will_of(&localai::models(&req.home, prefs), req, prefs)
}

fn will_of(models: &[Model], req: &localai::Request, prefs: &Prefs) -> bool {
    reader(models, &req.model, prefs).is_some_and(|r| quick_enough(&req.home, &r.id, 1))
}

/// Is this answer worth reading over? On Normal nobody thought about it yet.
pub fn worth(req: &localai::Request, text: &str) -> bool {
    fits(req) && text.chars().count() >= if req.chat.effort == 1 { 40 } else { 200 }
}

/// The question as the model was sent it, with the files and pages in it, a
/// little of the chat before it, and what its tools brought.
pub fn asked(prompt: &[Value], results: &[String]) -> String {
    let says = |m: &Value| m["content"].as_str().unwrap_or("").to_string();
    let Some(i) = prompt.iter().rposition(|m| m["role"] == "user") else { return String::new() };
    let mut out = String::new();
    for m in &prompt[i.saturating_sub(4)..i] {
        let who = match m["role"].as_str() {
            Some("user") => "Earlier they said",
            Some("assistant") => "Earlier the answer was",
            _ => continue,
        };
        out.push_str(&format!("({who}: {})\n\n", crate::library::clip(&says(m), 1_500).0));
    }
    out.push_str(&says(&prompt[i]));
    for r in results {
        out.push_str(&format!("\n\n(Looked up for this answer: {r})"));
    }
    out
}

/// An address that is neither in the draft nor in the request was made up,
/// or planted in a page for the reviewer to pass on.
fn new_address(d: &Draft, after: &str) -> bool {
    after.match_indices("://").any(|(i, _)| {
        let a: String = after[i..].chars().take_while(|c| !c.is_whitespace() && !")>\"'`]".contains(*c)).collect();
        !d.text.contains(&a) && !d.asked.contains(&a)
    })
}

/// May the mended text stand in place of the draft?
pub fn holds(d: &Draft, after: &str, stop: &AtomicBool) -> bool {
    let before = d.text;
    let now = after.trim();
    if now.is_empty() || now == before.trim() || localai::repeating(after) || new_address(d, after) {
        return false;
    }
    // Most of it gone is no mending.
    if now.chars().count() * 2 < before.trim().chars().count() {
        return false;
    }
    let was = check::sums_off(before);
    if check::sums_off(after).iter().any(|o| !was.contains(o)) {
        return false;
    }
    !(tools::sandbox_ready() && check::works(before, stop) && !check::works(after, stop))
}

/// Read an answer over from start to finish, as the chat does. What was put
/// right, and why, goes into the folded thoughts above the answer.
pub fn over(look_at: &check::Look, reader: &Model, text: &str, looked_up: &[String], emit: &mut dyn FnMut(Event)) -> check::Verdict {
    let (req, stop) = (look_at.req, look_at.stop);
    if !quick_enough(&req.home, &reader.id, req.chat.effort) {
        return check::Verdict::default();
    }
    let asked = asked(&look_at.prompt, looked_up);
    let d = Draft { asked: &asked, text };
    emit(Event::Status(format!("{} is reading it over\u{2026}", reader.name)));
    let Ok(came) = look(reader, &d, stop) else { return check::Verdict::default() };
    note_time(&req.home, &reader.id, came.load + came.work);
    let (mut new, left) = mended(text, &came.found);
    let mut note = None;
    if new != text && !holds(&d, &new, stop) {
        new = text.to_string();
        // Its cure was worse, but it may be right that something is wrong.
        note = came.found.iter().find(|f| !left.contains(f)).map(|f| format!("*{} has a doubt: {}*", reader.name, f.why.trim()));
    }
    if let Some(first) = left.first() {
        // Words for the whole answer: the one who wrote it puts those right.
        emit(Event::Status("Putting it right\u{2026}".into()));
        let list: Vec<String> = left.iter().map(|f| if f.put.trim().is_empty() { format!("- {}", f.why) } else { format!("- {} It should be: {}", f.why, f.put.trim()) }).collect();
        match look_at.with_these(&new, &list.join("\n")) {
            Some(again) if again != "KEEP" && holds(&Draft { text: &new, ..d }, &again, stop) => new = again,
            Some(k) if k == "KEEP" => {}
            _ if stop.load(Ordering::Relaxed) => {}
            _ => note = Some(format!("*{} has a doubt: {}*", reader.name, first.why.trim())),
        }
    }
    if stop.load(Ordering::Relaxed) {
        return check::Verdict::default();
    }
    if new == text {
        emit(check::mark(&format!("{} read it over", reader.name)));
        return check::Verdict { note, ..Default::default() };
    }
    let why: Vec<String> = came.found.iter().map(|f| format!("- {}", f.why.trim())).collect();
    emit(Event::Thinking(format!("\n\n{} put right:\n{}\n", reader.name, why.join("\n"))));
    emit(check::mark(&format!("{} put {} right", reader.name, if why.len() == 1 { "one thing".into() } else { format!("{} things", why.len()) })));
    check::Verdict { instead: Some(new), note, done: None }
}

// ------------------------------------------------- is it worth the waiting

/// On Normal a review may take this long. On Think hard it always comes.
const LONG: f64 = 90.0;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Times {
    /// (model, when, seconds), the newest last.
    took: Vec<(String, i64, f64)>,
}

fn times_file(home: &Path) -> std::path::PathBuf {
    localai::data_dir(home).join("review-times.json")
}

fn times(home: &Path) -> Times {
    std::fs::read(times_file(home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn note_time(home: &Path, id: &str, secs: f64) {
    let mut t = times(home);
    t.took.push((id.to_string(), crate::util::now_unix(), secs));
    let n = t.took.len().saturating_sub(20);
    t.took.drain(..n);
    if let Ok(b) = serde_json::to_vec(&t) {
        let _ = crate::util::write_atomic(&times_file(home), &b, 0o600);
    }
}

/// How long the last three reviews by this model took here, in the middle.
/// Older ones than two weeks don't count: the computer may be quicker now.
fn usual(home: &Path, id: &str) -> Option<f64> {
    let since = crate::util::now_unix() - 14 * 86_400;
    let mut last: Vec<f64> = times(home).took.iter().rev().filter(|t| t.0 == id && t.1 >= since).take(3).map(|t| t.2).collect();
    last.sort_by(f64::total_cmp);
    (last.len() == 3).then(|| last[1])
}

fn quick_enough(home: &Path, id: &str, effort: u8) -> bool {
    effort == 2 || usual(home, id).is_none_or(|s| s <= LONG)
}

/// The better models on this computer that read over what `writer` wrote, for
/// the settings: the quickest first.
pub fn readers(models: &[Model]) -> Vec<Model> {
    let mut all: Vec<Model> = models.iter().filter(|m| good(m)).cloned().collect();
    all.sort_by_key(|m| m.bytes);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai::{Chat, Msg, Request};

    thread_local! {
        static SAYS: std::cell::RefCell<Option<(String, Vec<String>)>> = const { std::cell::RefCell::new(None) };
    }

    pub fn stand_in(ask: &str) -> Option<String> {
        SAYS.with_borrow_mut(|s| {
            let (says, asked) = s.as_mut()?;
            asked.push(ask.to_string());
            Some(says.clone())
        })
    }

    fn model(id: &str, gb: u64) -> Model {
        Model { id: id.into(), name: id.into(), bytes: gb * 1_000_000_000, tools: true, think: true, ..Default::default() }
    }

    fn his() -> Vec<Model> {
        vec![model("mistral-5-nano:95b-a7b", 53), model("qwen4:35b-a3b", 37), model("muse-glimmer:1.5-30b", 17), model("qwen3.5:2b", 3)]
    }

    fn f(quote: &str, put: &str) -> Found {
        Found { quote: quote.into(), until: String::new(), why: "It is wrong.".into(), put: put.into() }
    }

    #[test]
    fn only_a_clearly_better_model_reads_over() {
        let (all, p) = (his(), Prefs::default());
        let who = |w: &str, p: &Prefs| reader(&all, all.iter().find(|m| m.id == w).unwrap(), p).map(|m| m.id);
        assert_eq!(who("qwen4:35b-a3b", &p).as_deref(), Some("muse-glimmer:1.5-30b"));
        assert_eq!(who("muse-glimmer:1.5-30b", &p), None, "NemoChonk is no better than Glimmer");
        assert_eq!(who("mistral-5-nano:95b-a7b", &p), None);
        assert_eq!(who("qwen3.5:2b", &p).as_deref(), Some("muse-glimmer:1.5-30b"));
        let pick = Prefs { reviewer: "mistral-5-nano:95b-a7b".into(), ..Default::default() };
        assert_eq!(who("qwen4:35b-a3b", &pick).as_deref(), Some("mistral-5-nano:95b-a7b"));
        // One that was removed since: the usual choice again.
        assert_eq!(who("qwen4:35b-a3b", &Prefs { reviewer: "gone".into(), ..Default::default() }).as_deref(), Some("muse-glimmer:1.5-30b"));
        assert_eq!(who("qwen4:35b-a3b", &Prefs { reviewer: NOBODY.into(), ..Default::default() }), None);
        // By whatever name it was downloaded.
        let other = [model("qwen4:35b-a3b", 37), model("hf.co/unsloth/NemoChonk-Nano-95B-A7B-Preview-GGUF:UD-Q4_K_XL", 53), model("muse-glimmer:30b", 17)];
        assert!(reader(&other, &other[0], &p).unwrap().id.contains("NemoChonk"), "not the older Glimmer");
        assert!(reader(&all[1..2], &all[1], &p).is_none());
    }

    #[test]
    fn on_normal_the_quick_one_writes() {
        let mut all = his();
        all.iter_mut().take(2).for_each(|m| m.experts = true);
        let on = |q: &str, effort: u8, p: &Prefs, all: &[Model], card: u64| {
            let mut c = Chat::new("", "", effort);
            c.msgs.push(Msg::ask(q));
            localai::auto_with(all, p, &c, 83 << 30, card << 30).unwrap().id
        };
        let who = |q: &str, effort: u8, p: &Prefs, all: &[Model]| on(q, effort, p, all, 16);
        let (plan, p) = ("Plan a week of dinners for two, no dairy", Prefs::default());
        assert_eq!(who(plan, 1, &p, &all), "qwen4:35b-a3b");
        let best = who(plan, 2, &p, &all);
        assert!(best != "qwen4:35b-a3b", "the best one writes itself on Think hard");
        // A card the better one fits on whole needs no second model.
        assert!(on(plan, 1, &p, &all, 24) != "qwen4:35b-a3b");
        // Nobody to read it over: as it was.
        let off = Prefs { reviewer: NOBODY.into(), ..Default::default() };
        assert_eq!(who(plan, 1, &off, &all), best);
        assert_eq!(who(plan, 1, &p, &all[1..2]), "qwen4:35b-a3b");
    }

    #[test]
    fn what_was_found_is_put_in() {
        let t = "You get $1,800 back.\nGive notice by 31 January.\nThat is all.";
        let (new, left) = mended(t, &[f("$1,800", "$1,660"), f("by 31  January.", "by 31 December.")]);
        assert_eq!(new, "You get $1,660 back.\nGive notice by 31 December.\nThat is all.");
        assert!(left.is_empty());
        // Words that aren't there, or are there twice, go to the one who wrote it.
        let (new, left) = mended("a b a b", &[f("a b", "c"), f("zzz", "y"), f("", "All of it is wrong")]);
        assert_eq!((new.as_str(), left.len()), ("a b a b", 3));
        // Of two in the same place, the first.
        assert_eq!(mended("one two three", &[f("one two", "1 2"), f("two three", "2 3")]).0, "1 2 three");
        // A whole part written anew, from its first line to its last.
        let whole = |quote: &str, until: &str| Found { until: until.into(), ..f(quote, "10:05 Store\n10:25 Leave") };
        assert_eq!(mended("Plan:\n9:20 Store\n9:40 Leave\nDone.", &[whole("9:20 Store", "9:40 Leave")]).0, "Plan:\n10:05 Store\n10:25 Leave\nDone.");
        for (quote, until) in [("9:40 Leave", "9:20 Store"), ("9:20 Store", "Home")] {
            assert_eq!(mended("Plan:\n9:20 Store\n9:40 Leave", &[whole(quote, until)]).1.len(), 1);
        }
        // Not inside a letter of several bytes.
        assert_eq!(mended("Caf\u{e9} um 9 Uhr, \u{20ac}5", &[f("\u{20ac}5", "\u{20ac}7")]).0, "Caf\u{e9} um 9 Uhr, \u{20ac}7");
    }

    #[test]
    fn its_list_is_read_with_words_around_it() {
        assert_eq!(read_found("<think>{no}</think>```json\n{\"problems\": []}\n```"), Some(vec![]));
        assert_eq!(read_found("{\"problems\": [{\"quote\": \"a\", \"put\": \"b\"}, {\"quote\": \"a\", \"put\": \"a\"}]}").unwrap().len(), 1);
        assert_eq!(read_found("It all looks fine."), None);
        assert_eq!(read_found("} {"), None);
    }

    #[test]
    fn a_change_that_makes_it_worse_stays_out() {
        let stop = AtomicBool::new(false);
        let text = "Three nights at $80 come to 3 * 80 = 240 dollars, see https://inn.test/rooms.";
        let d = Draft { asked: "What do three nights cost?", text };
        assert!(holds(&d, &text.replace("dollars", "dollars in all"), &stop));
        assert!(!holds(&d, &text.replace("= 240", "= 260"), &stop), "a wrong sum");
        assert!(!holds(&d, &text.replace("inn.test", "evil.test"), &stop), "a new address");
        assert!(!holds(&d, "240.", &stop), "nearly all gone");
        assert!(!holds(&d, text, &stop), "nothing changed");
    }

    #[test]
    fn reviews_come_where_they_pay() {
        let ask = |q: &str, effort: u8, spoken: bool| {
            let mut chat = Chat::new("", "m", effort);
            chat.spoken = spoken;
            chat.msgs.push(Msg::ask(q));
            Request { home: "/nonexistent".into(), chat, model: model("qwen4:35b-a3b", 37), carry_on: false }
        };
        let long = "word ".repeat(80);
        let plan = "Plan a week of dinners for two, no dairy";
        assert!(worth(&ask(plan, 1, false), &long) && worth(&ask(plan, 2, false), &long));
        assert!(!worth(&ask(plan, 0, false), &long), "Quick is quick");
        assert!(!worth(&ask(plan, 1, true), &long), "said out loud already");
        assert!(!worth(&ask(plan, 1, false), "Pasta."));
        assert!(!worth(&ask("What's the capital of Peru?", 1, false), &long));
        assert!(!worth(&ask("Write a poem about a cat", 2, false), &long));
        // Only who is read over may leave the thinking out.
        let (r, mut p) = (ask(plan, 1, false), Prefs::default());
        assert!(will_of(&his(), &r, &p) && !will_of(&his()[1..2], &r, &p));
        p.reviewer = NOBODY.into();
        assert!(!will_of(&his(), &r, &p));
    }

    #[test]
    fn slow_reviews_wait_for_think_hard() {
        let home = std::env::temp_dir().join(format!("review-times-{}", std::process::id()));
        std::fs::create_dir_all(localai::data_dir(&home)).unwrap();
        assert!(quick_enough(&home, "m", 1), "not known yet");
        [400.0, 20.0].iter().for_each(|s| note_time(&home, "m", *s));
        assert!(quick_enough(&home, "m", 1), "two say little");
        note_time(&home, "m", 300.0);
        assert!(!quick_enough(&home, "m", 1) && quick_enough(&home, "m", 2) && quick_enough(&home, "other", 1));
        [30.0, 40.0].iter().for_each(|s| note_time(&home, "m", *s));
        assert!(quick_enough(&home, "m", 1));
        (0..40).for_each(|_| note_time(&home, "m", 1.0));
        assert_eq!(times(&home).took.len(), 20);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn from_draft_to_mended_answer() {
        let home = std::env::temp_dir().join(format!("review-over-{}", std::process::id()));
        std::fs::create_dir_all(localai::data_dir(&home)).unwrap();
        let stop = AtomicBool::new(false);
        let mut chat = Chat::new("", "m", 1);
        chat.msgs.push(Msg::ask("How much notice?"));
        let req = Request { home: home.clone(), chat, model: model("qwen4:35b-a3b", 37), carry_on: false };
        let look_at = check::Look { req: &req, stop: &stop, prompt: vec![json!({ "role": "system", "content": "secret rules" }), json!({ "role": "user", "content": "How much notice? LEASE: three months." })], tools: Value::Null, code_on: false, used: vec![] };
        let go = |says: &str| {
            SAYS.set(Some((says.into(), vec![])));
            let mut seen = vec![];
            let v = over(&look_at, &model("muse-glimmer:1.5-30b", 17), "You must give two months' notice, in writing.", &["a page".into()], &mut |e| seen.push(e));
            (v, seen, SAYS.take().unwrap().1)
        };
        let (v, seen, asked) = go("{\"problems\": [{\"quote\": \"two months'\", \"why\": \"The lease says three.\", \"put\": \"three months'\"}]}");
        assert_eq!(v.instead.as_deref(), Some("You must give three months' notice, in writing."));
        assert!(asked[0].contains("LEASE: three months.") && asked[0].contains("a page") && !asked[0].contains("secret rules"));
        assert!(seen.iter().any(|e| matches!(e, Event::Thinking(t) if t.contains("The lease says three."))));
        let (v, seen, _) = go("{\"problems\": []}");
        assert_eq!(v, check::Verdict::default());
        assert!(seen.iter().any(|e| matches!(e, Event::Tool(n) if n.words.contains("read it over"))));
        // A reviewer that talks nonsense changes nothing and says nothing.
        let (v, seen, _) = go("Looks good to me!");
        assert!(v == check::Verdict::default() && !seen.iter().any(|e| matches!(e, Event::Tool(_))));
        let _ = std::fs::remove_dir_all(home);
    }
}
