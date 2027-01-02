//! Lesson mode (build 5.163): short lessons with something to do, made from
//! the offline library.
//!
//! Asked for a lesson, Local AI looks the subject up in the person's Kiwix
//! books and plans a few short lessons, each taught from one page there. A
//! lesson is made when it is opened: a few small steps, each followed by a
//! question about it.
//!
//! A small model gets facts wrong, so nothing it writes is taken on its word:
//!
//! * Every step names the sentence of the page it comes from, and that
//!   sentence has to be on the page. So do the numbers in the step.
//! * The model is then asked the questions again without being told its own
//!   answers, with only those sentences to go by, and whether each step says
//!   no more than its sentence. What doesn't come out the same is left out.
//! * Too little left, or no page about the subject: it says so, and there is
//!   no lesson, rather than one made up.
//!
//! What the person answers is judged here, without a model. A question that
//! was missed comes back before the end.

use crate::library::{self, Book};
use crate::localai::{self, Event, Model, Prefs, ToolNote};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// Most lessons on one subject, and the fewest and most parts of one lesson.
const MOST_LESSONS: usize = 6;
const FEWEST_PARTS: usize = 3;
const MOST_PARTS: usize = 6;
/// How much of a page a lesson is made from, in bytes.
const PAGE_BYTES: usize = 14_000;

/// What a question asks for besides an answer. It stays with the question,
/// so Try again and Edit ask for the same.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Learn {
    #[default]
    No,
    /// Lessons on the subject it names.
    Topic,
    /// The same, told from its words ("teach me about ..."): when there is
    /// no library, or nothing in it, this is an ordinary question.
    Maybe,
    /// The lesson at this place in the list.
    Open(usize),
}

impl Learn {
    pub fn is_no(&self) -> bool {
        *self == Learn::No
    }
}

/// One lesson in the list on a subject.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Stop {
    pub title: String,
    /// The question it answers.
    pub question: String,
    /// The library page it is taught from.
    pub page: String,
    pub book: String,
    pub link: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    /// Something to read.
    #[default]
    Say,
    /// One of a few answers.
    Choice,
    /// A word that is missing.
    Fill,
    /// Put these in order (kept in the right order).
    Order,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub kind: Kind,
    /// What it says, or asks.
    pub text: String,
    /// The sentence of the page it comes from.
    pub quote: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// The right one (for Choice, one of the options).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub answer: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
}

/// What was answered to the question that shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Given {
    pub words: String,
    pub right: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Lesson {
    pub topic: String,
    pub stops: Vec<Stop>,
    /// The one being taken (None: the list shows).
    #[serde(default)]
    pub open: Option<usize>,
    #[serde(default)]
    pub steps: Vec<Step>,
    /// The steps still to come and gone by, in turn; a missed question is in
    /// it twice.
    #[serde(default)]
    pub turns: Vec<usize>,
    #[serde(default)]
    pub at: usize,
    #[serde(default)]
    pub given: Option<Given>,
    /// What has been put in order so far (places in `options`, as shown).
    #[serde(default)]
    pub placed: Vec<usize>,
    /// Questions missed the first time.
    #[serde(default)]
    pub missed: Vec<usize>,
}

impl Lesson {
    pub fn stop(&self) -> Option<&Stop> {
        self.stops.get(self.open?)
    }

    /// The step that shows; None at the end of the lesson.
    pub fn step(&self) -> Option<&Step> {
        self.steps.get(*self.turns.get(self.at)?)
    }

    pub fn finished(&self) -> bool {
        self.open.is_some() && self.at >= self.turns.len()
    }

    /// How far along (0 to 1).
    pub fn part(&self) -> f32 {
        self.at as f32 / self.turns.len().max(1) as f32
    }

    /// The first lesson not taken yet, after the one that is open if there is one.
    pub fn next(&self) -> Option<usize> {
        let after = self.open.map_or(0, |i| i + 1);
        (after..self.stops.len()).chain(0..after.min(self.stops.len())).find(|i| !self.stops[*i].done)
    }

    /// (right the first time, questions)
    pub fn score(&self) -> (usize, usize) {
        let all = self.steps.iter().filter(|s| s.kind != Kind::Say).count();
        (all - self.missed.len().min(all), all)
    }

    fn begin(&mut self, i: usize, steps: Vec<Step>) {
        self.open = Some(i);
        self.turns = (0..steps.len()).collect();
        self.steps = steps;
        self.at = 0;
        self.given = None;
        self.placed.clear();
        self.missed.clear();
    }

    /// The options in the order they are shown: for Order they are kept in
    /// the right one, so they are mixed here, the same way every time.
    pub fn shown(&self) -> Vec<usize> {
        let Some(s) = self.step() else { return Vec::new() };
        let mut v: Vec<usize> = (0..s.options.len()).collect();
        if s.kind == Kind::Order {
            mix(&mut v, &s.text);
            if v.windows(2).all(|w| w[0] < w[1]) {
                v.reverse();
            }
        }
        v
    }

    /// Answer the question that shows. Only the first answer counts.
    pub fn answer(&mut self, words: &str) {
        let Some(s) = self.step().filter(|s| s.kind != Kind::Say && self.given.is_none()) else { return };
        let right = match s.kind {
            Kind::Fill => same_answer(words, &s.answer),
            _ => words == s.answer,
        };
        self.judge(words.trim().to_string(), right);
    }

    /// The next one in the order; the last one placed answers the question.
    pub fn place(&mut self, option: usize) {
        let n = match self.step() {
            Some(s) if s.kind == Kind::Order && self.given.is_none() => s.options.len(),
            _ => return,
        };
        if option >= n || self.placed.contains(&option) {
            return;
        }
        self.placed.push(option);
        if self.placed.len() == n {
            let right = self.placed.iter().enumerate().all(|(i, p)| i == *p);
            self.judge(String::new(), right);
        }
    }

    fn judge(&mut self, words: String, right: bool) {
        let step = self.turns[self.at];
        if !right {
            if !self.missed.contains(&step) {
                self.missed.push(step);
            }
            // It comes back at the end, but not for ever.
            if self.turns.iter().filter(|t| **t == step).count() < 3 {
                self.turns.push(step);
            }
        }
        self.given = Some(Given { words, right });
    }

    /// The person says their typed answer was right after all.
    pub fn count_it(&mut self) {
        let Some(step) = self.turns.get(self.at).copied() else { return };
        if self.steps[step].kind != Kind::Fill {
            return;
        }
        if let Some(g) = self.given.as_mut().filter(|g| !g.right) {
            g.right = true;
            if self.turns.len() > self.at + 1 && self.turns.last() == Some(&step) {
                self.turns.pop();
            }
            // Missed earlier in the lesson stays missed.
            if !self.turns[..self.at].contains(&step) {
                self.missed.retain(|m| *m != step);
            }
        }
    }

    /// On to the next step. A question has to be answered first.
    pub fn go_on(&mut self) {
        if self.step().is_some_and(|s| s.kind != Kind::Say && self.given.is_none()) || self.finished() {
            return;
        }
        self.at += 1;
        self.given = None;
        self.placed.clear();
        if self.finished() {
            if let Some(s) = self.open.and_then(|i| self.stops.get_mut(i)) {
                s.done = true;
            }
        }
    }

    /// The lesson that is open, from its start.
    pub fn again(&mut self) {
        if let Some(i) = self.open {
            let steps = std::mem::take(&mut self.steps);
            self.begin(i, steps);
        }
    }
}

// ---------------------------------------------------------------- asking for one

/// The subject, when these words ask for a lesson: "teach me about
/// volcanoes", "a short lesson on fractions please".
pub fn wants(text: &str) -> Option<String> {
    let t = text.trim();
    if t.lines().count() != 1 || t.chars().count() > 160 {
        return None;
    }
    let mut rest = t;
    let strip = |s: &str, p: &str| s.get(..p.len()).filter(|h| h.eq_ignore_ascii_case(p)).map(|_| p.len());
    const POLITE: [&str; 13] = ["please ", "hey ", "hey, ", "hi ", "can you ", "could you ", "would you ", "i want you to ", "i'd like you to ", "i want ", "i'd like ", "i would like ", "let's have "];
    while let Some(n) = POLITE.iter().find_map(|p| strip(rest, p)) {
        rest = rest[n..].trim_start_matches([' ', ',']);
    }
    let n = ["teach me about ", "teach me some ", "teach me the basics of ", "teach me "].iter().find_map(|p| strip(rest, p)).or_else(|| {
        let mut at = 0;
        for lead in ["give me ", "make me ", "make ", "start ", "do "] {
            if let Some(n) = strip(rest, lead) {
                at = n;
                break;
            }
        }
        for a in ["a ", "some "] {
            if let Some(n) = strip(&rest[at..], a) {
                at += n;
                break;
            }
        }
        for a in ["short ", "quick ", "little "] {
            if let Some(n) = strip(&rest[at..], a) {
                at += n;
                break;
            }
        }
        ["lesson on ", "lesson about ", "lesson in ", "lessons on ", "lessons about ", "lessons in "].iter().find_map(|p| strip(&rest[at..], p)).map(|n| at + n)
    })?;
    let subject = rest[n..].trim().trim_end_matches(['.', '!', '?']).trim();
    let subject = ["please", "thanks"].iter().fold(subject, |s, w| s.strip_suffix(w).map(|x| x.trim_end_matches([' ', ','])).unwrap_or(s));
    // How to do a thing, or something of this computer or this chat, isn't a subject.
    let low = format!("{} ", subject.to_lowercase());
    let not = ["how to ", "to ", "this ", "that ", "it ", "my ", "your ", "something ", "how you ", "how i ", "a lesson "];
    (subject.chars().count() >= 2 && !not.iter().any(|w| low.starts_with(w))).then(|| subject.to_string())
}

/// Are there pages to make lessons from? Else why not, in plain words.
pub fn books(prefs: &Prefs) -> Result<Vec<Book>, String> {
    if !Path::new(library::KIWIX_SERVE).exists() {
        return Err("Lessons are made from your offline library, and this computer doesn't have one yet. Put a Kiwix book (a .zim file, like Wikipedia) in your Kiwix or Downloads folder, then ask again.".into());
    }
    if !prefs.tool_on("library") {
        return Err("Lessons are made from your offline library, which is switched off. Turn it on in Settings \u{203a} Tools, then ask again.".into());
    }
    let all = library::books();
    if all.is_empty() {
        return Err("Lessons are made from your offline library, and none of its books can be read right now. If they are on another drive, check that it's connected. New books take a few minutes to show up.".into());
    }
    let on: Vec<Book> = all.into_iter().filter(|b| !prefs.books_off.contains(&b.name)).collect();
    if on.is_empty() {
        return Err("Lessons are made from your offline library, and every book in it is switched off in Settings \u{203a} Tools \u{203a} Offline library.".into());
    }
    Ok(to_teach_from(on))
}

/// Encyclopedias first. Question sites and whole novels are left out as long
/// as there is anything else: their pages aren't written to learn from.
fn to_teach_from(mut books: Vec<Book>) -> Vec<Book> {
    let unfit = |b: &Book| ["stackexchange", "stackoverflow", "askubuntu", "superuser", "serverfault", "gutenberg"].iter().any(|w| b.name.to_lowercase().contains(w));
    if books.iter().any(|b| !unfit(b)) {
        books.retain(|b| !unfit(b));
    }
    books.sort_by_key(|b| !b.name.to_lowercase().starts_with("wikipedia"));
    books
}

// ---------------------------------------------------------------- the library

#[derive(Debug, Clone, PartialEq)]
struct Page {
    title: String,
    book: String,
    link: String,
    text: String,
}

/// Where pages come from: the library, or a stand-in in tests.
trait Shelf {
    /// The page of this name.
    fn named(&self, title: &str) -> Option<Page>;
    /// Titles and links found for some words, the best first.
    fn found(&self, words: &str) -> Vec<(String, String, String)>;
    fn read(&self, title: &str, book: &str, link: &str) -> Option<Page>;
    /// The names of the pages this one points to.
    fn linked(&self, page: &Page) -> Vec<String>;
}

struct Kiwix(Vec<Book>);

impl Shelf for Kiwix {
    fn named(&self, title: &str) -> Option<Page> {
        self.0.iter().take(12).find_map(|b| {
            let link = library::link_of(b, title);
            self.read(title, &b.title, &link)
        })
    }
    fn found(&self, words: &str) -> Vec<(String, String, String)> {
        library::search(&self.0, words, 6).into_iter().map(|(b, h)| (h.title, b.title, h.link)).collect()
    }
    fn linked(&self, page: &Page) -> Vec<String> {
        library::pages_linked(&page.link, 40)
    }
    fn read(&self, title: &str, book: &str, link: &str) -> Option<Page> {
        let text = library::page_text(link).ok()?;
        // A list of what a word can mean teaches nothing.
        let start: String = text.chars().take(400).collect::<String>().to_lowercase();
        let list = start.contains("may refer to:") || start.contains("may also refer to:") || start.contains("can refer to:");
        // By the name it has itself: "chemistry" is asked for, "Chemistry" is there.
        let own = text.lines().next().and_then(|l| l.strip_prefix("# ")).map(str::trim).filter(|t| !t.is_empty() && t.chars().count() < 120).unwrap_or(title).to_string();
        (text.len() > 600 && !list).then(|| Page { title: own, book: book.to_string(), link: link.to_string(), text })
    }
}

/// Words that say something about a subject, without their endings.
fn telling(s: &str) -> Vec<String> {
    const SMALL: [&str; 40] = ["form", "happen", "make", "made", "start", "mean", "the", "and", "for", "are", "was", "how", "why", "what", "when", "who", "does", "did", "about", "with", "from", "into", "its", "basics", "basic", "introduction", "beginners", "beginner", "work", "works", "simple", "short", "some", "history", "science", "theory", "kinds", "types", "all", "way"];
    let all: Vec<String> = s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(stem).collect();
    let few: Vec<String> = all.iter().filter(|w| !SMALL.iter().any(|x| stem(x) == **w)).cloned().collect();
    if few.is_empty() { all } else { few }
}

fn stem(w: &str) -> String {
    let w = w.to_lowercase();
    for (end, put) in [("ies", "y"), ("oes", "o"), ("es", "e"), ("s", "")] {
        if let Some(b) = w.strip_suffix(end) {
            if b.chars().count() > 2 && !(end == "s" && (b.ends_with('s') || b.ends_with('i') || b.ends_with('u'))) {
                return format!("{b}{put}");
            }
        }
    }
    w
}

/// Is this page about the subject? Its name says so, or it says all of the
/// subject's words more than in passing.
fn is_about(topic: &str, page: &Page) -> bool {
    let want = telling(topic);
    let title = telling(&page.title);
    if want.is_empty() || want.iter().all(|w| title.contains(w)) {
        return !want.is_empty();
    }
    // Its opening says what a page is about; further on it may only mention it.
    let opening = Page { text: page.text.chars().take(1500).collect(), ..page.clone() };
    said(&want, page, 8.min(24 / want.len()).max(3)) == want.len() && said(&want, &opening, 1) == want.len()
}

/// "Chemical compound" for "Compound" in lessons on chemistry, but not
/// "Aromatic compound": a word more has to belong to the subject.
fn same_page(asked: &str, found: &str, topic: &str, question: &str) -> bool {
    let (a, f) = (telling(asked), telling(found));
    let near: Vec<String> = telling(topic).into_iter().chain(telling(question)).collect();
    let alike = |x: &str| near.iter().any(|n| x.chars().zip(n.chars()).take_while(|(p, q)| p == q).count() >= 4.min(x.chars().count()));
    !a.is_empty() && !f.is_empty() && (f.iter().all(|x| a.contains(x)) || a.iter().all(|x| f.contains(x)) && f.iter().all(|x| a.contains(x) || alike(x)))
}

/// Does it say most of the question's words more than once?
fn goes_into(question: &str, page: &Page) -> bool {
    let want = telling(question);
    said(&want, page, 2) * 3 >= want.len() * 2
}

/// How many of these words the page says at least `times` times.
fn said(want: &[String], page: &Page, times: usize) -> usize {
    let mut count = std::collections::HashMap::new();
    for w in page.text.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2) {
        *count.entry(stem(w)).or_insert(0usize) += 1;
    }
    want.iter().filter(|w| count.get(*w).copied().unwrap_or(0) >= times).count()
}

// ---------------------------------------------------------------- the list of lessons

fn plan_prompt(topic: &str, titles: &[String], main: &Page) -> String {
    let heads: Vec<&str> = main.text.lines().filter_map(|l| l.strip_prefix("## ").or_else(|| l.strip_prefix("### "))).take(24).collect();
    format!(
        "Someone who has never studied it wants to learn about: {topic}\n\n\
         Plan short lessons for them, each about 5 minutes and taught from one page of an encyclopedia. Start with what everything else needs; each lesson builds on the ones before. For a wide subject plan 4 to {MOST_LESSONS}. For one narrow question plan 1 or 2.\n\
         - \"title\": under 7 words, plain\n\
         - \"question\": the one question the lesson answers, that a curious grown-up would really ask\n\
         - \"page\": the name of the encyclopedia page that answers it. Use these pages where they fit: {}. Otherwise name one that any encyclopedia has. A different page for each lesson.\n\
         Keep to the subject, in its ordinary sense. American spelling. If none of the pages are about the subject, answer {{\"lessons\":[]}}.\n\n\
         The page \u{201c}{}\u{201d} begins: {}\nIts parts: {}\n\n\
         Answer with JSON only: {{\"lessons\":[{{\"title\":\"\",\"question\":\"\",\"page\":\"\"}}]}}",
        titles.iter().map(|t| format!("\u{201c}{t}\u{201d}")).collect::<Vec<_>>().join(", "),
        main.title,
        library::clip(&main.text, 1500).0,
        heads.join(", ")
    )
}

fn plan_shape() -> Value {
    let s = json!({ "type": "string" });
    json!({ "type": "object", "properties": { "lessons": { "type": "array", "maxItems": MOST_LESSONS, "items": { "type": "object", "properties": { "title": s, "question": s, "page": s }, "required": ["title", "question", "page"] } } }, "required": ["lessons"] })
}

/// The objects in the list called `key`. When the answer broke off or one of
/// them is badly written, those that can be read.
fn read_list(answer: &str, key: &str) -> Vec<Value> {
    if let (Some(a), Some(b)) = (answer.find('{'), answer.rfind('}')) {
        if let Some(v) = answer.get(a..=b).and_then(|s| serde_json::from_str::<Value>(s).ok()) {
            return v[key].as_array().cloned().unwrap_or_default();
        }
    }
    let Some(from) = answer.find(&format!("\"{key}\"")) else { return Vec::new() };
    let mut out = Vec::new();
    let (mut depth, mut start, mut quoted, mut skip) = (0, 0, false, false);
    for (i, c) in answer[from..].char_indices().map(|(i, c)| (i + from, c)) {
        if skip {
            skip = false;
            continue;
        }
        match c {
            '\\' if quoted => skip = true,
            '"' => quoted = !quoted,
            '{' if !quoted => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' if !quoted && depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    out.extend(serde_json::from_str::<Value>(&answer[start..=i]).ok());
                }
            }
            _ => {}
        }
    }
    out
}

fn words_of(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) => s.split_whitespace().collect::<Vec<_>>().join(" "),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// What can be asked of a model: words in, words out. The shape is JSON
/// schema, which a model on this computer is held to.
type Ask<'a> = dyn FnMut(&str, &Value) -> Result<String, String> + 'a;

/// Why there are no lessons.
#[derive(Debug, PartialEq)]
enum No {
    /// The library has nothing about it.
    NotThere,
    /// Something else went wrong, in plain words.
    Other(String),
}

/// Letters a page has at least to make five or six parts of a lesson from.
const THIN: usize = 1_300;

fn plan(topic: &str, shelf: &dyn Shelf, ask: &mut Ask, say: &mut dyn FnMut(String)) -> Result<Lesson, No> {
    let hits = shelf.found(topic);
    // "Volcanoes" is on the page "Volcano".
    let one = topic.rsplit_once(' ').map_or_else(|| stem(topic), |(a, b)| format!("{a} {}", stem(b)));
    // “How volcanoes work” is there too, under the words that tell.
    let told = telling(topic);
    let asks = ["how ", "why ", "what ", "who ", "where ", "when "].iter().any(|w| topic.to_lowercase().starts_with(w));
    let core: Vec<&str> = topic.split(|c: char| !c.is_alphanumeric()).filter(|w| asks && told.contains(&stem(w))).collect();
    let (core, core_one) = (core.join(" "), core.split_last().map(|(z, a)| [a, &[stem(z).as_str()]].concat().join(" ")).unwrap_or_default());
    // “World war 2” is on the page “World War II”.
    let roman = topic.rsplit_once(' ').and_then(|(a, n)| Some(format!("{a} {}", ["I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X"].get(n.parse::<usize>().ok()?.checked_sub(1)?)?))).unwrap_or_default();
    // And names have their capitals: “French Revolution”.
    let each = |s: &str| s.split(' ').map(capital).collect::<Vec<_>>().join(" ");
    let main = [topic.to_string(), one, roman.clone(), each(topic), each(&roman), core_one.clone(), core.clone(), each(&core_one), each(&core)].iter().filter(|t| !t.is_empty()).find_map(|t| shelf.named(t).filter(|p| is_about(topic, p))).or_else(|| hits.iter().take(5).find_map(|(t, b, l)| shelf.read(t, b, l).filter(|p| is_about(topic, p)))).or_else(|| told.iter().take(4).find_map(|w| shelf.named(w).filter(|p| is_about(topic, p)))).ok_or(No::NotThere)?;
    say(format!("Looked in the offline library: {}", main.title));
    let mut titles = vec![main.title.clone()];
    titles.extend(shelf.linked(&main));
    titles.extend(hits.iter().map(|h| h.0.clone()).filter(|t| !t.eq_ignore_ascii_case(&main.title)).take(10).collect::<Vec<_>>());
    let mut seen = BTreeSet::new();
    titles.retain(|t| seen.insert(t.to_lowercase()));
    let answer = ask(&plan_prompt(topic, &titles, &main), &plan_shape()).map_err(No::Other)?;
    let mut stops: Vec<Stop> = Vec::new();
    for v in read_list(&answer, "lessons") {
        let (title, question, page) = (words_of(&v, "title"), words_of(&v, "question"), words_of(&v, "page"));
        if title.is_empty() || question.is_empty() || page.is_empty() || stops.len() == MOST_LESSONS {
            continue;
        }
        let twice = |p: &str| stops.iter().any(|s| s.page.eq_ignore_ascii_case(p));
        // The page has to be there, under this name or a near one, and has to
        // go into the question: “Pressure” says nothing of volcanoes.
        let fits = |p: &Page| goes_into(&question, p) || goes_into(&title, p);
        let found = if page.eq_ignore_ascii_case(&main.title) { Some(main.clone()) } else {
            shelf
                .named(&page)
                .filter(|p| fits(p))
                .or_else(|| shelf.found(&page).into_iter().take(3).find_map(|(t, b, l)| same_page(&page, &t, topic, &question).then(|| shelf.read(&t, &b, &l)).flatten().filter(|p| fits(p))))
        };
        // A page of a few lines can't carry a lesson: it was offered, pressed,
        // and then "doesn't say enough". The subject's own page does.
        let found = found.map(|p| if p.text.len() < THIN && main.text.len() > 2 * THIN && !twice(&main.title) { main.clone() } else { p });
        let Some(p) = found.filter(|p| !twice(&p.title) && (p.text.len() >= THIN || main.text.len() <= 2 * THIN)) else { continue };
        stops.push(Stop { title, question, page: p.title, book: p.book, link: p.link, done: false });
    }
    // Lessons on magma and lava, and none on the volcano itself.
    if main.text.len() > 2 * THIN && stops.len() < MOST_LESSONS && !stops.iter().any(|s| s.page.eq_ignore_ascii_case(&main.title)) {
        stops.insert(0, Stop { title: capital(topic), question: format!("{}?", capital(topic)), page: main.title.clone(), book: main.book.clone(), link: main.link.clone(), done: false });
    }
    // "Acids and bases": the atom, hydrogen, the proton, the ion and bases,
    // and no acids. Each half of the subject gets its page.
    let halves: Vec<&str> = [" and ", " & ", " vs ", " versus "].iter().find_map(|w| topic.split_once(*w)).map(|(a, b)| vec![a.trim(), b.trim()]).unwrap_or_default();
    if !stops.is_empty() && halves.iter().all(|h| (1..=2).contains(&h.split_whitespace().count())) {
        let of = |h: &str, s: &Stop| telling(h).iter().all(|w| telling(&format!("{} {}", s.page, s.title)).contains(w));
        for h in &halves {
            if stops.iter().any(|s| of(h, s)) {
                continue;
            }
            let Some(p) = [h.to_string(), stem(h)].iter().flat_map(|t| [capital(t), t.clone()]).find_map(|t| shelf.named(&t).filter(|p| is_about(h, p) && p.text.len() >= THIN && !stops.iter().any(|s| s.page.eq_ignore_ascii_case(&p.title)))) else { continue };
            // With the other half, after what both of them need.
            let mut at = stops.iter().position(|s| halves.iter().any(|x| x != h && of(x, s))).unwrap_or(stops.len());
            if stops.len() >= MOST_LESSONS {
                let Some(i) = stops.iter().position(|s| !halves.iter().any(|x| of(x, s))) else { continue };
                stops.remove(i);
                at -= usize::from(i < at);
            }
            stops.insert(at, Stop { title: capital(h), question: format!("{}?", capital(h)), page: p.title, book: p.book, link: p.link, done: false });
        }
    }
    if stops.is_empty() {
        return Err(No::NotThere);
    }
    Ok(Lesson { topic: capital(topic), stops, ..Default::default() })
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

// ---------------------------------------------------------------- one lesson

fn write_prompt(stop: &Stop, before: &[Stop], page: &str) -> String {
    let known = if before.is_empty() { "This is the first lesson.".to_string() } else { format!("They have done: {}.", before.iter().map(|s| s.title.clone()).collect::<Vec<_>>().join("; ")) };
    format!(
        "Make a short lesson for a grown-up who is new to this. It answers one question: {}\n{known}\n\
         Use only the page below. Never add a fact, number or name that isn't on it.\n\n\
         Write 5 or 6 parts, in the order they are best understood. Each part teaches one small idea and then asks about that same idea:\n\
         - \"a_quote\": the one sentence of the page that this part rests on, copied word for word. The answer to the question must be in it.\n\
         - \"b_say\": that idea in one or two short, plain sentences, under 40 words. Say what a hard word means the first time you use it. Say no more than the quote does.\n\
         - \"c_kind\": \"choice\", \"fill\" or \"order\". Use \"choice\" for most, \"fill\" for one or two, and \"order\" only where the page tells steps that follow one another.\n\
         - \"d_ask\": the question. It has to make sense by itself, and must not give its answer away.\n\
         - \"e_options\": for choice, 3 or 4 short answers of which exactly one is right, the wrong ones clearly wrong by the quote; for order, 3 to 5 short steps in the right order; for fill, an empty list.\n\
         - \"f_answer\": for choice, the right option copied exactly; for fill, the missing word (a key word, not a figure; one or two words that stand in the quote; \"d_ask\" is then a sentence with ___ in its place); for order, empty.\n\
         - \"g_why\": one short sentence that explains why it is so, as you would to a friend.\n\
         Never mention the page, the text or the quote in what they read. Ask about what matters for the question the lesson answers, not about names and dates. American spelling. If the page doesn't answer that question, answer {{\"parts\":[]}}.\n\n\
         The page, \u{201c}{}\u{201d}:\n{page}\n\n\
         Answer with JSON only: {{\"parts\":[{{\"a_quote\":\"\",\"b_say\":\"\",\"c_kind\":\"\",\"d_ask\":\"\",\"e_options\":[],\"f_answer\":\"\",\"g_why\":\"\"}}]}}",
        stop.question, stop.page
    )
}

/// The names begin with letters because a model on this computer writes them
/// in the order of the alphabet, and has to think of the question before the
/// answer.
fn write_shape() -> Value {
    let s = json!({ "type": "string" });
    let p = json!({ "a_quote": s, "b_say": s, "c_kind": { "type": "string", "enum": ["choice", "fill", "order"] }, "d_ask": s, "e_options": { "type": "array", "items": s, "maxItems": 5 }, "f_answer": s, "g_why": s });
    json!({ "type": "object", "properties": { "parts": { "type": "array", "maxItems": MOST_PARTS, "items": { "type": "object", "properties": p, "required": ["a_quote", "b_say", "c_kind", "d_ask", "e_options", "f_answer", "g_why"] } } }, "required": ["parts"] })
}

/// Letters and digits only, small, one space between words: how two pieces of
/// text are compared.
fn bare(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if matches!(c, '\'' | '\u{2019}' | ',') {
            // "don't", "1,000"
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out.trim().to_string()
}

/// Does `text` hold these words, whole and in this order?
fn holds(text: &str, words: &str) -> bool {
    !words.is_empty() && format!(" {text} ").contains(&format!(" {words} "))
}

fn numbers(s: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut n = String::new();
    let cs: Vec<char> = s.chars().collect();
    for (i, c) in cs.iter().enumerate() {
        let inside = matches!(c, '.' | ',') && !n.is_empty() && cs.get(i + 1).is_some_and(|d| d.is_ascii_digit());
        // The 2 in H2O is part of a name.
        if c.is_ascii_digit() && (!n.is_empty() || i == 0 || !cs[i - 1].is_alphanumeric()) || inside && *c == '.' {
            n.push(*c);
        } else if !inside && !n.is_empty() {
            out.insert(std::mem::take(&mut n));
        }
    }
    if !n.is_empty() {
        out.insert(n);
    }
    out
}

/// "Three" on one side and "3" on the other are the same number.
fn spelled(n: &str) -> Option<&'static str> {
    const WORDS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    n.parse::<usize>().ok().and_then(|i| WORDS.get(i).copied())
}

/// The sentence as it stands on the page, for the sentence the model gave:
/// it may have changed a comma or a capital, no more.
fn on_page(page: &str, quote: &str) -> bool {
    let q = bare(quote);
    q.split(' ').count() >= 4 && holds(page, &q)
}

/// One part the model wrote as a step to read and a question, or why not.
/// How much of what `words` say is in the quote, and in it or right beside it
/// on the page: (in it, near it, words looked for). `page` is bare. Small models put a
/// true sentence under something it doesn't say (5.163).
fn resting_on(words: &str, quote: &str, page: &str) -> (usize, usize, usize) {
    const BESIDE: usize = 160;
    let q = bare(quote);
    // Not there to the letter: there is nothing around it either.
    let Some(at) = page.find(&q) else { return (0, 0, words.split(' ').count()) };
    let from = page[..at].char_indices().rev().nth(BESIDE).map_or(0, |(i, _)| i);
    let end = (at + q.len()).min(page.len());
    let to = page[end..].char_indices().nth(BESIDE).map_or(page.len(), |(i, _)| end + i);
    let stems = |t: &str| t.split(' ').map(stem).collect::<Vec<String>>();
    let (inside, near) = (stems(&q), stems(&page[from..to]));
    // "Erupts" rests on "eruption".
    let alike = |a: &str, b: &str| a == b || a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count() >= 5;
    // Numbers have a check of their own, in figures and in words.
    let want: BTreeSet<String> = telling(words).into_iter().filter(|w| !w.chars().any(|c| c.is_ascii_digit()) && !(0..=20).any(|n| spelled(&n.to_string()) == Some(w))).collect();
    let of = |there: &[String]| want.iter().filter(|w| there.iter().any(|n| alike(w, n))).count();
    (of(&inside), of(&near), want.len())
}

fn part(v: &Value, page: &str) -> Result<(Step, Step), &'static str> {
    let (quote, say, mut ask, why) = (words_of(v, "a_quote"), words_of(v, "b_say"), words_of(v, "d_ask"), words_of(v, "g_why"));
    for tail in [" according to the text", " according to the page", " according to the passage"] {
        ask = ask.replace(tail, "");
    }
    if quote.is_empty() || say.is_empty() || ask.is_empty() {
        return Err("empty");
    }
    if !on_page(page, &quote) {
        return Err("its sentence isn't on the page");
    }
    if speaks_of_it(&say) || speaks_of_it(&ask) {
        return Err("speaks of the text");
    }
    if say.split_whitespace().count() > 70 {
        return Err("too long");
    }
    let mut answer = words_of(v, "f_answer");
    let mut options: Vec<String> = v["e_options"].as_array().map(|a| a.iter().filter_map(|o| o.as_str()).map(|o| o.split_whitespace().collect::<Vec<_>>().join(" ")).collect()).unwrap_or_default();
    // Every number it says has to be in the sentence it rests on.
    let q = bare(&quote);
    let here = numbers(&quote);
    let backed = |t: &str| numbers(t).iter().all(|n| here.contains(n) || spelled(n).is_some_and(|w| holds(&q, w)));
    if !backed(&say) {
        return Err("a number that isn't in its sentence");
    }
    let bares: Vec<String> = options.iter().map(|o| bare(o)).collect();
    let differ = bares.iter().all(|b| !b.is_empty()) && bares.iter().collect::<BTreeSet<_>>().len() == bares.len();
    let kind = match words_of(v, "c_kind").as_str() {
        "choice" => {
            if !(2..=5).contains(&options.len()) || !differ {
                return Err("options that don't differ");
            }
            // "B) Oxygen", or the letter alone.
            let at = bares.iter().position(|b| *b == bare(&answer)).or_else(|| match answer.trim().as_bytes() {
                [c @ b'A'..=b'E'] => Some((c - b'A') as usize),
                _ => None,
            }).or_else(|| {
                // "Protons" for "the number of protons".
                let near: Vec<usize> = (0..bares.len()).filter(|i| holds(&bares[*i], &bare(&answer))).collect();
                (near.len() == 1).then(|| near[0])
            });
            answer = at.and_then(|i| options.get(i)).cloned().ok_or("its answer isn't among the options")?;
            if options.iter().any(|o| ["all of the above", "none of the above", "both of"].iter().any(|w| o.to_lowercase().starts_with(w))) {
                return Err("an option about the others");
            }
            // “No, by mantle plumes” was one sentence's answer and another's mistake.
            if bare(&answer).split(' ').next().is_some_and(|w| w == "yes" || w == "no") {
                return Err("a yes or no question");
            }
            mix(&mut options, &ask);
            Kind::Choice
        }
        "fill" => {
            options.clear();
            if !ask.contains("__") {
                // Asked in words: the sentence itself, without the answer.
                ask = gap_in(&quote, &answer).ok_or("nothing to fill in")?;
            }
            if !ask.contains("__") || ask.split_whitespace().count() < 4 {
                return Err("nothing to fill in");
            }
            if answer.split_whitespace().count() > 3 || !holds(&q, &bare(&answer)) {
                return Err("its answer isn't in its sentence");
            }
            if numbers(&answer).iter().any(|n| n.len() > 2) {
                return Err("a figure to remember");
            }
            if holds(&bare(&ask), &bare(&answer)) {
                return Err("gives its answer away");
            }
            Kind::Fill
        }
        "order" => {
            if !(3..=5).contains(&options.len()) || !differ {
                return Err("options that don't differ");
            }
            answer.clear();
            Kind::Order
        }
        _ => return Err("no kind"),
    };
    if !backed(&answer) || !backed(&ask) {
        return Err("a number that isn't in its sentence");
    }
    // It is put in plainer words, so a few of the same ones are enough.
    let (_, near, all) = resting_on(&say, &quote, page);
    if near < 2 && near * 3 < all {
        return Err("says something else than its sentence");
    }
    for a in if kind == Kind::Order { options.iter() } else { std::slice::from_ref(&answer).iter() } {
        let (inside, near, all) = resting_on(a, &quote, page);
        if all > 0 && (inside == 0 || near * 2 < all) {
            return Err("its answer isn't what its sentence says");
        }
    }
    let why = if backed(&why) && !speaks_of_it(&why) { why } else { String::new() };
    let ask = if kind == Kind::Fill { one_gap(&ask) } else { ask };
    Ok((Step { kind: Kind::Say, text: say, quote: quote.clone(), ..Default::default() }, Step { kind, text: ask, quote, options, answer, why }))
}

/// "According to the text": there is no text to be seen.
fn speaks_of_it(s: &str) -> bool {
    let b = bare(s);
    ["the text", "the quote", "the passage", "the sentence", "the page", "the article", "the statement"].iter().any(|w| holds(&b, w))
}

/// A sentence with these words left out, when they stand in it once.
fn gap_in(sentence: &str, words: &str) -> Option<String> {
    let (low, w) = (sentence.to_ascii_lowercase(), words.trim().to_ascii_lowercase());
    if w.is_empty() || sentence.split_whitespace().count() > 35 {
        return None;
    }
    let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let mut at = low.match_indices(&w).filter(|(i, _)| edge(low[..*i].chars().next_back()) && edge(low[i + w.len()..].chars().next()));
    let (i, _) = at.next()?;
    at.next().is_none().then(|| format!("{}____{}", &sentence[..i], &sentence[i + w.len()..]))
}

/// "the ____ of" and "the __ of" look the same.
fn one_gap(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c != '_' {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push_str("____");
        }
    }
    out
}

/// Mixed by what the words are, so the same question always looks the same
/// (models tend to put the right answer first).
fn mix<T>(v: &mut [T], seed: &str) {
    let mut n = seed.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3)) | 1;
    for i in (1..v.len()).rev() {
        n ^= n << 13;
        n ^= n >> 7;
        n ^= n << 17;
        v.swap(i, (n % (i as u64 + 1)) as usize);
    }
}

/// The second look: the same model, without its own answers, and only the
/// sentences to go by.
fn check_prompt(parts: &[(Step, Step)]) -> String {
    let mut s = String::from(
        "Check these questions for a lesson. For each number you get a sentence, a statement, a question and the reason for its answer. Go by the sentence alone, not by what you know.\n\
         - \"supported\": true only if the sentence says everything the statement says. A plain explanation of a word is fine; an extra fact is not.\n\
         - \"reason_ok\": true only if the reason is true by the sentence, or plain common sense.\n\
         - \"the_answer\": for a question with letters, the letter of the one right answer, or \"none\" if the sentence doesn't settle it or more than one is right. For a sentence with ____, the missing word. For a question with steps, their letters in the right order.\n\n",
    );
    for (i, (say, q)) in parts.iter().enumerate() {
        s.push_str(&format!("{}. Sentence: {}\nStatement: {}\nReason: {}\nQuestion: {}\n", i + 1, say.quote, say.text, if q.why.is_empty() { "none" } else { &q.why }, q.text));
        for (n, o) in check_order(q).into_iter().enumerate() {
            s.push_str(&format!("{}) {}\n", (b'A' + n as u8) as char, q.options[o]));
        }
        s.push('\n');
    }
    s.push_str("Answer with JSON only: {\"checks\":[{\"number\":1,\"reason_ok\":true,\"supported\":true,\"the_answer\":\"\"}]}");
    s
}

/// The options as the second look sees them: in another order than before.
fn check_order(q: &Step) -> Vec<usize> {
    let mut v: Vec<usize> = (0..q.options.len()).collect();
    mix(&mut v, &format!("again {}", q.text));
    v
}

fn check_shape() -> Value {
    json!({ "type": "object", "properties": { "checks": { "type": "array", "maxItems": MOST_PARTS, "items": { "type": "object", "properties": { "number": { "type": "integer" }, "reason_ok": { "type": "boolean" }, "supported": { "type": "boolean" }, "the_answer": { "type": "string" } }, "required": ["number", "reason_ok", "supported", "the_answer"] } } }, "required": ["checks"] })
}

/// Did the second look come out the same for this part?
fn agrees(q: &Step, check: &Value) -> bool {
    if check["supported"].as_bool() != Some(true) {
        return false;
    }
    let a = words_of(check, "the_answer");
    let order = check_order(q);
    let letters: Vec<usize> = a.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.len() == 1).filter_map(|w| order.get((w.as_bytes()[0].to_ascii_uppercase()).wrapping_sub(b'A') as usize).copied()).collect();
    match q.kind {
        Kind::Say => true,
        // "A plant" is no letter A.
        Kind::Choice => match letters.as_slice() {
            _ if q.options.iter().any(|o| bare(o) == bare(&a)) => bare(&a) == bare(&q.answer),
            // "C) a plant".
            [one, ..] if bare(&a).split_once(' ').is_some_and(|(l, words)| l.len() == 1 && words == bare(&q.options[*one])) => q.options[*one] == q.answer,
            [one] => q.options[*one] == q.answer,
            _ => bare(&a) == bare(&q.answer),
        },
        Kind::Fill => same_answer(&a, &q.answer),
        Kind::Order => {
            // "BAC" without anything between.
            let run: Vec<usize> = if letters.is_empty() && a.len() == q.options.len() { a.bytes().filter_map(|b| order.get(b.to_ascii_uppercase().wrapping_sub(b'A') as usize).copied()).collect() } else { letters };
            run.len() == q.options.len() && run.iter().enumerate().all(|(i, o)| i == *o)
        }
    }
}

struct Made {
    steps: Vec<Step>,
    parts: usize,
    left_out: usize,
}

fn write(stop: &Stop, before: &[Stop], page: &Page, most: usize, ask: &mut Ask, status: &mut dyn FnMut(&str)) -> Result<Made, No> {
    let text = piece(&page.text, stop, most);
    let whole = bare(&page.text);
    let mut kept: Vec<(Step, Step)> = Vec::new();
    let mut written = 0;
    // A second go when too little of the first held up.
    for _ in 0..2 {
        status("Writing the lesson\u{2026}");
        let list = read_list(&ask(&write_prompt(stop, before, &text), &write_shape()).map_err(No::Other)?, "parts");
        written += list.len();
        let mut parts: Vec<(Step, Step)> = Vec::new();
        for v in list.iter().take(MOST_PARTS) {
            if let Ok(p) = part(v, &whole) {
                let again = |x: &(Step, Step)| bare(&x.1.text) == bare(&p.1.text) || bare(&x.0.text) == bare(&p.0.text);
                if !parts.iter().any(again) && !kept.iter().any(again) {
                    parts.push(p);
                }
            }
        }
        if !parts.is_empty() {
            status("Checking it against the page\u{2026}");
            let checks = read_list(&ask(&check_prompt(&parts), &check_shape()).map_err(No::Other)?, "checks");
            for (i, mut p) in parts.into_iter().enumerate() {
                let Some(c) = checks.iter().find(|c| c["number"].as_u64() == Some(i as u64 + 1)) else { continue };
                if agrees(&p.1, c) {
                    // A reason it can't back up is only left off.
                    if c["reason_ok"].as_bool() != Some(true) {
                        p.1.why.clear();
                    }
                    kept.push(p);
                }
            }
        }
        if kept.len() >= FEWEST_PARTS || list.is_empty() {
            break;
        }
    }
    kept.truncate(MOST_PARTS);
    if kept.len() < FEWEST_PARTS {
        return Err(No::NotThere);
    }
    let parts = kept.len();
    Ok(Made { steps: kept.into_iter().flat_map(|(a, b)| [a, b]).collect(), parts, left_out: written.saturating_sub(parts) })
}

/// The page that says most of what a lesson asks, among those of the other
/// lessons and what the library finds for it.
fn better_page(shelf: &dyn Shelf, l: &Lesson, open: usize, tried: &Page) -> Option<Page> {
    let s = l.stops.get(open)?;
    let about = telling(&format!("{} {} {}", s.question, s.title, l.topic));
    let others = l.stops.iter().filter_map(|x| shelf.read(&x.page, &x.book, &x.link));
    let found = shelf.found(&s.question).into_iter().take(4).filter_map(|(t, b, k)| shelf.read(&t, &b, &k));
    let score = |p: &Page| said(&about, p, 2) * 4 + 3 * usize::from(telling(&p.title).iter().any(|w| about.contains(w)));
    others.chain(shelf.named(&l.topic)).chain(found).filter(|p| !p.title.eq_ignore_ascii_case(&tried.title) && p.text.len() >= THIN.min(tried.text.len())).map(|p| (score(&p), p)).filter(|x| x.0 > 0).fold(None, |best: Option<(usize, Page)>, x| if best.as_ref().is_some_and(|b| b.0 >= x.0) { best } else { Some(x) }).map(|x| x.1)
}

/// The start of a page, which says what a thing is, and the passages about
/// the lesson's question.
fn piece(text: &str, stop: &Stop, most: usize) -> String {
    // The start is counted from the first letter on.
    let text = text.trim();
    if text.len() <= most {
        return text.to_string();
    }
    let start = library::clip(text, most / 3).0;
    let rest = &text[start.len().min(text.len())..];
    let about = crate::localai_read::about(rest, &format!("{} {}", stop.question, stop.title), most - start.len());
    if about.is_empty() { library::clip(text, most).0 } else { format!("{start}\n[\u{2026}]\n{about}") }
}

/// Is a typed answer right? Capitals, "the" and one slip in a longer word
/// don't matter; a number has to be the number.
pub fn same_answer(given: &str, right: &str) -> bool {
    let tidy = |s: &str| {
        let b = bare(s);
        let w: Vec<String> = b.split(' ').filter(|w| !matches!(*w, "the" | "a" | "an")).map(|w| spelled(w).map(str::to_string).unwrap_or_else(|| stem(w))).collect();
        w.join(" ")
    };
    // Numbers as they are written: 3.5 is not 35.
    if numbers(given) != numbers(right) && !(numbers(given).iter().chain(&numbers(right)).all(|n| spelled(n).is_some())) {
        return false;
    }
    let (g, r) = (tidy(given), tidy(right));
    if g.is_empty() || r.is_empty() {
        return false;
    }
    let near = |g: &str, r: &str| r.chars().count() >= 5 && !r.chars().any(|c| c.is_ascii_digit()) && spelled_alike(g, r);
    // As it was typed too: the slip may be in the ending.
    g == r || near(&g, &r) || near(&bare(given), &bare(right))
}

/// At most one letter wrong, missing, too many, or two swapped.
fn spelled_alike(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    x.len() <= 1 && y.len() <= 1 || x.len() == 2 && y.len() == 2 && x[0] == y[1] && x[1] == y[0]
}

// ---------------------------------------------------------------- in a chat

/// What came of asking for a lesson.
#[derive(Debug, PartialEq)]
pub enum Came {
    /// Said and done: the lesson and a few words are in the chat.
    Done,
    /// Nothing to teach from: answer the question as any other.
    Ordinary,
    Failed(String),
}

/// Make what the question asks for: lessons on a subject, or the one that was
/// opened. The lesson goes to the window as an event.
#[allow(clippy::too_many_arguments)]
pub fn make(home: &Path, prefs: &Prefs, model: &Model, learn: Learn, words: &str, now: Option<&Lesson>, stop: &AtomicBool, emit: &mut dyn FnMut(Event)) -> Came {
    let maybe = learn == Learn::Maybe;
    let shelf = match books(prefs) {
        Ok(b) => Kiwix(b),
        Err(_) if maybe => return Came::Ordinary,
        Err(e) => return Came::Failed(e),
    };
    let mut ask = |p: &str, shape: &Value| localai::exact_answer(home, model, p, shape, stop).map_err(|e| if e == "empty" { "The model didn't answer. Press Try again, or pick another model.".to_string() } else { e });
    // A third of what the model can keep in mind is the page.
    let most = (localai::room_for(model) * 4 / 3).clamp(3_000, PAGE_BYTES);
    make_from(&shelf, &mut ask, most, learn, words, now, stop, emit)
}

#[allow(clippy::too_many_arguments)]
fn make_from(shelf: &dyn Shelf, ask: &mut Ask, most: usize, learn: Learn, words: &str, now: Option<&Lesson>, stop: &AtomicBool, emit: &mut dyn FnMut(Event)) -> Came {
    let tool = |w: String| Event::Tool(ToolNote { name: "lesson".into(), words: w, ..Default::default() });
    let over = || stop.load(Ordering::Relaxed);
    let (mut lesson, open) = match (learn, now) {
        (Learn::Open(i), Some(l)) if i < l.stops.len() => (l.clone(), i),
        _ => {
            let topic = wants(words).unwrap_or_else(|| words.split_whitespace().collect::<Vec<_>>().join(" "));
            let topic = library::clip(topic.trim_end_matches(['.', '!', '?']), 160).0;
            emit(Event::Status("Looking in your offline library\u{2026}".into()));
            let mut notes = Vec::new();
            let r = plan(&topic, shelf, &mut |p, s| { emit(Event::Status("Planning the lessons\u{2026}".into())); ask(p, s) }, &mut |w| notes.push(w));
            notes.into_iter().for_each(|w| emit(tool(w)));
            if over() {
                return Came::Done;
            }
            match r {
                Ok(l) if l.stops.len() == 1 => (l, 0),
                Ok(l) => {
                    let mut from: Vec<&str> = Vec::new();
                    l.stops.iter().for_each(|s| if !from.contains(&s.book.as_str()) { from.push(&s.book) });
                    emit(Event::Text(format!("Here are {} short lessons, made from {} in your offline library.", l.stops.len(), from.join(" and "))));
                    emit(Event::Lesson(Box::new(l)));
                    return Came::Done;
                }
                Err(No::NotThere) if learn == Learn::Maybe => {
                    emit(tool("Your offline library has no page about this, so this is an ordinary answer".into()));
                    return Came::Ordinary;
                }
                Err(No::NotThere) => {
                    emit(Event::Text(format!("Your offline library doesn't cover \u{201c}{topic}\u{201d}, so I won't make up a lesson about it. Try other words, or a wider subject. Asked as an ordinary question, I can still tell you what I know, without the library to check it against.")));
                    return Came::Done;
                }
                Err(No::Other(e)) => return Came::Failed(e),
            }
        }
    };
    let s = lesson.stops[open].clone();
    let Some(page) = shelf.read(&s.page, &s.book, &s.link).or_else(|| shelf.named(&s.page)) else {
        return Came::Failed(format!("The page \u{201c}{}\u{201d} can't be read right now. If your library is on another drive, check that it's connected, then press Try again.", s.page));
    };
    emit(tool(format!("Read {} in {}", page.title, page.book)));
    let done: Vec<Stop> = lesson.stops.iter().filter(|x| x.done && x.title != s.title).cloned().collect();
    let (mut page, mut r) = (page.clone(), write(&s, &done, &page, most, ask, &mut |w| emit(Event::Status(w.into()))));
    if over() {
        return Came::Done;
    }
    // "What do acids give away?", planned for the page on hydrogen: another
    // page of these lessons may well say it.
    if matches!(r, Err(No::NotThere)) {
        if let Some(p) = better_page(shelf, &lesson, open, &page) {
            emit(tool(format!("That page didn't say enough, so read {} in {}", p.title, p.book)));
            let s = Stop { page: p.title.clone(), book: p.book.clone(), link: p.link.clone(), ..s.clone() };
            let again = write(&s, &done, &p, most, ask, &mut |w| emit(Event::Status(w.into())));
            if over() {
                return Came::Done;
            }
            if again.is_ok() {
                (lesson.stops[open].page, lesson.stops[open].book) = (p.title.clone(), p.book.clone());
                (page, r) = (p, again);
            }
        }
    }
    match r {
        Ok(m) => {
            emit(tool(match m.left_out {
                0 => format!("Checked {} parts against the page", m.parts),
                n => format!("Checked against the page: kept {} parts, left out {n} it didn't back up", m.parts),
            }));
            emit(Event::Text(format!("\u{201c}{}\u{201d} is ready. It's made from [{}]({}) in {}.", s.title, page.title, library::page_url(&page.link), page.book)));
            // It may have moved to a newer edition since.
            lesson.stops[open].link = page.link;
            lesson.begin(open, m.steps);
            emit(Event::Lesson(Box::new(lesson)));
        }
        Err(No::NotThere) => {
            let other = if lesson.stops.len() > 1 { " Pick another lesson, or press Try again." } else { " Try asking about something nearby." };
            emit(Event::Text(format!("The page [{}]({}) doesn't say enough about \u{201c}{}\u{201d} for a lesson I could check, so I left it out rather than fill it in myself.{other}", page.title, library::page_url(&page.link), s.question)));
        }
        Err(No::Other(e)) => return Came::Failed(e),
    }
    Came::Done
}

/// A question asked during a lesson, with what it is about: the step that
/// shows and the page behind it.
pub fn with_page(lesson: &Lesson, question: &str, most: usize) -> String {
    let Some(s) = lesson.stop() else { return question.to_string() };
    let page = library::page_text(&s.link).unwrap_or_default();
    with_text(lesson, question, &page, most)
}

fn with_text(lesson: &Lesson, question: &str, page: &str, most: usize) -> String {
    let Some(s) = lesson.stop() else { return question.to_string() };
    let mut out = format!("{}\n\n---\n(Asked during a short lesson, \u{201c}{}\u{201d}, made from the page \u{201c}{}\u{201d} in {}.", question.trim(), s.title, s.page, s.book);
    if let Some(step) = lesson.step() {
        out.push_str(&format!(" On screen: {}", step.text));
        if step.kind != Kind::Say && lesson.given.is_none() {
            out.push_str(" They haven't answered it yet: help them get there, and don't give the answer unless they ask for it.");
        } else if !step.answer.is_empty() {
            out.push_str(&format!(" The right answer: {}.", step.answer));
        }
    }
    let about = piece(page, &Stop { question: question.into(), title: s.title.clone(), ..Default::default() }, most);
    out.push_str(" Answer in a few plain sentences, from the page below. If it isn't there, look it up in the offline library if you can. If that doesn't say either, say that the library doesn't, before anything from memory.)\n\n");
    out.push_str(if about.is_empty() { "(The page can't be read right now.)" } else { &about });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const ATOM: &str = "# Atom\nThe atom is the basic particle of the chemical elements, and the elements are told apart by the number of protons in their atoms. An atom consists of a nucleus of protons and generally neutrons, surrounded by a cloud of electrons. Each proton has a positive electric charge, while each electron has a negative charge. The word atom comes from the Greek word for uncuttable. An atom has 3 kinds of particles in it.";

    struct Books(Vec<(&'static str, &'static str)>);
    impl Shelf for Books {
        fn named(&self, t: &str) -> Option<Page> {
            self.0.iter().find(|p| p.0.eq_ignore_ascii_case(t)).map(|p| Page { title: p.0.into(), book: "Wikipedia".into(), link: format!("/content/w/{}", p.0), text: p.1.into() })
        }
        fn found(&self, words: &str) -> Vec<(String, String, String)> {
            self.0.iter().filter(|p| telling(words).iter().any(|w| bare(p.1).contains(w))).map(|p| (p.0.into(), "Wikipedia".into(), format!("/content/w/{}", p.0))).collect()
        }
        fn read(&self, t: &str, _: &str, _: &str) -> Option<Page> {
            self.named(t)
        }
        fn linked(&self, _: &Page) -> Vec<String> {
            Vec::new()
        }
    }

    fn one(quote: &str, say: &str, kind: &str, ask: &str, options: &[&str], answer: &str) -> Value {
        json!({ "a_quote": quote, "b_say": say, "c_kind": kind, "d_ask": ask, "e_options": options, "f_answer": answer, "g_why": "It just is." })
    }

    const CLOUD: &str = "An atom consists of a nucleus of protons and generally neutrons, surrounded by a cloud of electrons.";
    const CHARGE: &str = "Each proton has a positive electric charge, while each electron has a negative charge.";
    const APART: &str = "the elements are told apart by the number of protons in their atoms";

    fn good() -> Vec<Value> {
        vec![
            one(CLOUD, "An atom has a nucleus with electrons around it.", "choice", "What is around the nucleus?", &["Electrons", "Neutrons", "Air"], "Electrons"),
            one(CHARGE, "Protons are positive and electrons are negative.", "fill", "A proton has a ____ charge.", &[], "positive"),
            one(APART, "Count the protons and you know the element.", "choice", "What tells elements apart?", &["Protons", "Color"], "protons"),
        ]
    }

    #[test]
    fn a_quote_that_is_not_on_the_page_rests_on_nothing() {
        let page = "\u{e9}\u{20ac}".repeat(300);
        assert_eq!(resting_on("The sun is hot", "a quote from elsewhere that is long enough", &page), (0, 0, 4));
    }

    #[test]
    fn asking_for_a_lesson_is_told_from_the_words() {
        for (t, topic) in [("Teach me about volcanoes", "volcanoes"), ("please teach me chemistry.", "chemistry"), ("Can you give me a short lesson on the French Revolution, please?", "the French Revolution"), ("a lesson about black holes", "black holes"), ("I'd like some lessons on fractions", "fractions"), ("Hey, teach me the basics of music theory", "music theory")] {
            assert_eq!(wants(t).as_deref(), Some(topic), "{t}");
        }
        for t in ["Teach me how to tie a tie", "teach me to cook", "Teach me this", "Write a lesson plan on volcanoes for my class", "What did the lesson on fractions say?", "Teach me about my files", "I learned a lesson about trust", "teach me", "\u{e9}\u{e9}\u{e9}\u{e9}", "Teach me about\nthese notes"] {
            assert_eq!(wants(t), None, "{t}");
        }
    }

    #[test]
    fn both_halves_of_a_subject_get_a_lesson() {
        let long = |t: &str| -> &'static str { Box::leak(t.repeat(80).into_boxed_str()) };
        let shelf = Books(vec![("Base (chemistry)", long("A base takes protons from acids, and bases are bitter. ")), ("Acid", long("An acid gives away protons to a base. ")), ("Atom", long("An atom is a small piece of matter with acids and bases made of it. "))]);
        let answer = json!({ "lessons": [{ "title": "The atom", "question": "What is an atom?", "page": "Atom" }, { "title": "Bases", "question": "What makes something a base?", "page": "Base (chemistry)" }] });
        let l = plan("acids and bases", &shelf, &mut |_, _| Ok(answer.to_string()), &mut |_| {}).unwrap();
        assert_eq!(l.stops.iter().map(|s| s.page.as_str()).collect::<Vec<_>>(), ["Atom", "Acid", "Base (chemistry)"]);
        // A name with "and" in it has no halves to look up.
        let l = plan("atom", &shelf, &mut |_, _| Ok(answer.to_string()), &mut |_| {}).unwrap();
        assert_eq!(l.stops.len(), 2);
    }

    #[test]
    fn only_what_the_page_says_gets_in() {
        let page = bare(ATOM);
        for v in good() {
            assert!(part(&v, &page).is_ok(), "{v} {:?}", part(&v, &page));
        }
        // An invented sentence, a number that isn't in it, an answer that isn't there.
        for (v, why) in [
            (one("Atoms were discovered in a bakery in France.", "An atom has electrons.", "fill", "Found in a ____ in France.", &[], "bakery"), "its sentence isn't on the page"),
            (one(CLOUD, "An atom has 118 electrons.", "choice", "What is around it?", &["Electrons", "Air"], "Electrons"), "a number that isn't in its sentence"),
            (one(CHARGE, "Protons are positive.", "fill", "Neutrons have ____ charge at all.", &[], "zero"), "its answer isn't in its sentence"),
            (one(CLOUD, "An atom has electrons.", "choice", "What is around it?", &["Electrons", "electrons"], "Electrons"), "options that don't differ"),
            (one(CLOUD, "An atom has electrons.", "choice", "What is around it?", &["Neutrons", "Air"], "Electrons"), "its answer isn't among the options"),
            (one(CHARGE, "An atom has electrons.", "fill", "A positive proton has a ____ charge.", &[], "positive"), "gives its answer away"),
            (one(CLOUD, "The text says so.", "choice", "What is around it?", &["Electrons", "Air"], "Electrons"), "speaks of the text"),
            (one(CLOUD, "An atom has a nucleus.", "choice", "Are there electrons?", &["Yes, a cloud of electrons", "No"], "Yes, a cloud of electrons"), "a yes or no question"),
            // As a 2B model did: a true sentence under something it doesn't say.
            (one(CLOUD, "Bakers in Paris discovered bread long ago.", "choice", "What is around it?", &["Electrons", "Air"], "Electrons"), "says something else than its sentence"),
            (one(CLOUD, "An atom has a nucleus.", "choice", "What is around it?", &["Australia", "Air"], "Australia"), "its answer isn't what its sentence says"),
        ] {
            assert_eq!(part(&v, &page).err(), Some(why), "{v}");
        }
        // Asked in words instead of with a gap: the sentence gets one.
        let (_, q) = part(&one(CHARGE, "An atom has electrons.", "fill", "What charge does an electron have?", &[], "negative"), &page).unwrap();
        assert_eq!(q.text, "Each proton has a positive electric charge, while each electron has a ____ charge.");
        // A letter, or the heart of an option, for the option.
        let (_, q) = part(&one(CLOUD, "An atom has electrons.", "choice", "What is around it?", &["Air", "a cloud of electrons"], "electrons"), &page).unwrap();
        assert_eq!(q.answer, "a cloud of electrons");
        let (_, q) = part(&one("An atom has 3 kinds of particles in it.", "It has three kinds.", "choice", "How many?", &["three", "3 or so"], "A"), &page).unwrap();
        assert_eq!(q.answer, "three");
    }

    /// The model as it is asked: writes, then checks (as an honest one would).
    fn model<'a>(plan: Value, parts: Vec<Value>, wrong: &'a [&'a str]) -> impl FnMut(&str, &Value) -> Result<String, String> + 'a {
        move |p, _| {
            if p.starts_with("Someone who") {
                return Ok(plan.to_string());
            }
            if p.starts_with("Make a short") {
                return Ok(json!({ "parts": parts }).to_string());
            }
            let page = bare(ATOM);
            let list: Vec<(Step, Step)> = parts.iter().filter_map(|v| part(v, &page).ok()).collect();
            Ok(json!({ "checks": list.iter().enumerate().map(|(i, (_, q))| {
                let a = if q.kind == Kind::Choice { let o = check_order(q); ((b'A' + o.iter().position(|x| q.options[*x] == q.answer).unwrap() as u8) as char).to_string() } else { q.answer.clone() };
                json!({ "number": i + 1, "supported": true, "the_answer": if wrong.contains(&q.answer.as_str()) { "none".into() } else { a } })
            }).collect::<Vec<_>>() }).to_string())
        }
    }

    fn run(books: &Books, ask: &mut Ask, learn: Learn, words: &str, now: Option<&Lesson>) -> (Came, Option<Lesson>, String) {
        let (mut l, mut text) = (None, String::new());
        let came = make_from(books, ask, 8000, learn, words, now, &AtomicBool::new(false), &mut |e| match e {
            Event::Lesson(x) => l = Some(*x),
            Event::Text(t) => text.push_str(&t),
            _ => {}
        });
        (came, l, text)
    }

    fn atoms() -> Value {
        json!({ "lessons": [
            { "title": "Inside an atom", "question": "What is an atom made of?", "page": "Atom" },
            { "title": "Made up", "question": "What is phlogiston?", "page": "Phlogiston" },
            { "title": "Volcanoes", "question": "Why do volcanoes erupt?", "page": "Volcano" },
        ] })
    }

    fn library() -> Books {
        Books(vec![("Atom", ATOM), ("Volcano", "A volcano is a rupture in the crust. Volcanoes erupt.")])
    }

    #[test]
    fn a_lesson_planned_for_the_wrong_page_finds_the_right_one() {
        let shelf = Books(vec![("Hydrogen", "Hydrogen is the lightest gas. Hydrogen burns. Stars are made of hydrogen gas."), ("Atom", ATOM)]);
        let l = Lesson { topic: "Atoms".into(), stops: [("What an atom is made of", "What is an atom made of?", "Hydrogen"), ("Atoms", "What is an atom?", "Atom")].iter().map(|(t, q, p)| Stop { title: t.to_string(), question: q.to_string(), page: p.to_string(), book: "w".into(), link: format!("/content/w/{p}"), done: false }).collect(), ..Default::default() };
        let (_, l, text) = run(&shelf, &mut model(atoms(), good(), &[]), Learn::Open(0), "x", Some(&l));
        let l = l.expect(&text);
        assert!(l.steps.len() == 6 && l.stops[0].page == "Atom" && text.contains("/Atom"), "{text}");
    }

    #[test]
    fn a_page_of_a_few_lines_gives_way_to_the_subjects_own() {
        let long: &'static str = Box::leak("A volcano is a rupture in the crust. Volcanoes erupt with lava, and magma is under them. ".repeat(60).into_boxed_str());
        let lava: &'static str = Box::leak("Lava is melted rock that has come out of a volcano. ".repeat(50).into_boxed_str());
        let shelf = Books(vec![("Volcano", long), ("Magma", "Magma is melted rock under a volcano."), ("Lava", lava)]);
        let plan_of = |pages: &[&str]| json!({ "lessons": pages.iter().map(|p| json!({ "title": p, "question": format!("What is {p}?"), "page": p })).collect::<Vec<_>>() });
        for (pages, want) in [(&["Magma", "Lava"][..], &["Volcano", "Lava"][..]), (&["Lava"], &["Volcano", "Lava"]), (&["Volcano", "Magma", "Lava"], &["Volcano", "Lava"])] {
            let (_, l, _) = run(&shelf, &mut model(plan_of(pages), good(), &[]), Learn::Topic, "how volcanoes work", None);
            assert_eq!(l.unwrap().stops.iter().map(|s| s.page.clone()).collect::<Vec<_>>(), want, "{pages:?}");
        }
    }

    #[test]
    fn a_page_that_says_nothing_of_the_question_is_left_out() {
        let shelf = Books(vec![("World War II", "World War II was a war. The war ended in 1945."), ("Pressure", "Pressure is force over an area. Pressure is measured in pascals."), ("Tank", "A tank is a heavy vehicle. A tank has tracks.")]);
        let plan = json!({ "lessons": [{ "title": "The war", "question": "What was the war?", "page": "World War II" }, { "title": "Pressure at sea", "question": "Why did submarines need a pressure hull?", "page": "Pressure" }, { "title": "Tanks", "question": "What is a tank?", "page": "Tank" }] });
        let (_, l, _) = run(&shelf, &mut model(plan, good(), &[]), Learn::Topic, "world war 2", None);
        assert_eq!(l.unwrap().stops.iter().map(|s| s.page.clone()).collect::<Vec<_>>(), ["World War II", "Tank"]);
    }

    #[test]
    fn lessons_are_planned_from_pages_that_are_there_and_made_from_one() {
        let mut m = model(atoms(), good(), &[]);
        let (came, l, text) = run(&library(), &mut m, Learn::Topic, "teach me about atoms", None);
        let l = l.unwrap();
        assert_eq!(came, Came::Done);
        // The page that isn't there is not in the list.
        assert_eq!(l.stops.iter().map(|s| s.page.as_str()).collect::<Vec<_>>(), ["Atom", "Volcano"]);
        assert!(text.contains("2 short lessons") && l.topic == "Atoms", "{text}");
        let (_, l, text) = run(&library(), &mut m, Learn::Open(0), "x", Some(&l));
        let l = l.unwrap();
        assert_eq!((l.steps.len(), l.turns.len(), l.open), (6, 6, Some(0)));
        assert!(text.contains("8089/content/w/Atom"), "{text}");
    }

    #[test]
    fn a_question_leads_to_the_page_on_its_subject() {
        let page: &'static str = Box::leak("A volcano is a rupture in the crust. Volcanoes erupt. ".repeat(9).into_boxed_str());
        let shelf = Books(vec![("Volcanoes of South America", "Volcanoes. Volcanoes erupt."), ("Volcano", page), ("Atom", ATOM)]);
        for t in ["How volcanoes work", "How do volcanoes form?", "Why do volcanoes erupt?", "volcanoes"] {
            let mut m = model(atoms(), good(), &[]);
            let mut said = Vec::new();
            let _ = plan(t, &shelf, &mut m, &mut |s| said.push(s));
            assert_eq!(said, ["Looked in the offline library: Volcano"], "{t}");
        }
    }

    #[test]
    fn what_the_library_does_not_cover_is_said_and_not_made_up() {
        let mut never = |_: &str, _: &Value| -> Result<String, String> { panic!("no model is asked") };
        let (came, l, text) = run(&library(), &mut never, Learn::Topic, "zorblax flimflam", None);
        assert!(came == Came::Done && l.is_none() && text.contains("doesn't cover"), "{text}");
        let (came, l, text) = run(&library(), &mut never, Learn::Maybe, "teach me about zorblax flimflam", None);
        assert!(came == Came::Ordinary && l.is_none() && text.is_empty());
        // Too little of it holds up: the second look disagrees with one of three.
        let now = Lesson { stops: vec![Stop { page: "Atom".into(), title: "Atoms".into(), ..Default::default() }], ..Default::default() };
        let mut m = model(atoms(), good(), &["positive"]);
        let (came, l, text) = run(&library(), &mut m, Learn::Open(0), "x", Some(&now));
        assert!(came == Came::Done && l.is_none() && text.contains("doesn't say enough"), "{text}");
        // The model gone away is not the library's fault.
        let (came, _, _) = run(&library(), &mut |_, _| Err("gone".into()), Learn::Open(0), "x", Some(&now));
        assert_eq!(came, Came::Failed("gone".into()));
    }

    #[test]
    fn a_near_name_is_not_another_page() {
        assert!(same_page("Compound", "Chemical compound", "chemistry", "What is a compound?"));
        assert!(!same_page("Compound", "Aromatic compound", "chemistry", "What is a compound?"));
        assert!(!same_page("Matter", "Condensed matter physics", "chemistry", "What is matter?"));
        assert!(same_page("Properties of water", "Water", "chemistry", "What is water like?"));
        let p = |title: &str, text: String| Page { title: title.into(), book: String::new(), link: String::new(), text };
        assert!(is_about("volcanoes", &p("Volcano", "x".into())));
        let far = format!("Antarctica is cold. {}{}", "Ice. ".repeat(500), "A volcano. ".repeat(20));
        assert!(!is_about("volcanoes", &p("Geography of Antarctica", far)));
    }

    #[test]
    fn typed_answers_are_judged_kindly_but_not_blindly() {
        for (a, b) in [("Electrons", "electron"), ("the nucleus", "nucleus"), ("nuclues", "nucleus"), ("three", "3"), ("co\u{2082}", "CO\u{2082}"), ("covalent bond", "Covalent bonds"), ("1,000", "1000")] {
            assert!(same_answer(a, b), "{a} {b}");
        }
        for (a, b) in [("proton", "photon neutron"), ("", "x"), ("the", "nucleus"), ("35", "3.5"), ("4", "3"), ("ion", "iron"), ("acid", "base"), ("negative", "positive")] {
            assert!(!same_answer(a, b), "{a} {b}");
        }
    }

    #[test]
    fn a_missed_question_comes_back_and_the_lesson_ends() {
        let q = |a: &str| Step { kind: Kind::Choice, text: a.into(), options: vec!["yes".into(), "no".into()], answer: "yes".into(), ..Default::default() };
        let mut l = Lesson { stops: vec![Stop::default()], ..Default::default() };
        l.begin(0, vec![Step { text: "read".into(), ..Default::default() }, q("a"), q("b")]);
        l.go_on();
        l.go_on();
        assert_eq!(l.at, 1, "a question has to be answered");
        for _ in 0..20 {
            l.answer("no");
            l.go_on();
        }
        // Always wrong, it still ends.
        assert!(l.finished() && l.stops[0].done);
        assert_eq!((l.turns.len(), l.score()), (7, (0, 2)));
        l.again();
        assert_eq!((l.at, l.turns.len(), l.missed.len()), (0, 3, 0));
        // Put in order.
        let o = Step { kind: Kind::Order, text: "order".into(), options: vec!["1".into(), "2".into(), "3".into()], ..Default::default() };
        l.begin(0, vec![o.clone()]);
        assert_ne!(l.shown(), [0, 1, 2]);
        [0, 0, 1, 2].iter().for_each(|i| l.place(*i));
        assert!(l.given.as_ref().unwrap().right);
        l.begin(0, vec![o]);
        [2, 1, 0].iter().for_each(|i| l.place(*i));
        assert!(!l.given.as_ref().unwrap().right && l.turns.len() == 2);
        // "Mine was right too."
        l.begin(0, vec![Step { kind: Kind::Fill, answer: "warmth".into(), ..Default::default() }]);
        l.answer("heat");
        l.count_it();
        assert!(l.given.as_ref().unwrap().right && l.turns.len() == 1 && l.missed.is_empty());
    }

    #[test]
    fn a_broken_off_answer_keeps_its_whole_parts() {
        let t = "```json\n{\"parts\":[{\"d_ask\":\"a } b\"},{\"d_ask\":\"c\"},{\"d_as";
        assert_eq!(read_list(t, "parts").len(), 2);
        assert!(read_list("no", "parts").is_empty());
    }

    #[test]
    fn a_question_during_a_lesson_gets_the_page() {
        let mut l = Lesson { stops: vec![Stop { title: "Atoms".into(), page: "Atom".into(), book: "Wikipedia".into(), ..Default::default() }], ..Default::default() };
        l.begin(0, vec![Step { kind: Kind::Fill, text: "It has a ____.".into(), answer: "nucleus".into(), ..Default::default() }]);
        let t = with_text(&l, "What is in it?", ATOM, 4000);
        assert!(t.starts_with("What is in it?") && t.contains("cloud of electrons") && !t.contains("The right answer"), "{t}");
        l.answer("shell");
        assert!(with_text(&l, "Why?", ATOM, 4000).contains("The right answer: nucleus"));
    }

    #[test]
    fn a_worded_answer_with_a_small_word_in_it_is_no_letter() {
        let s = |options: &[&str], answer: &str| Step { kind: Kind::Choice, options: options.iter().map(|o| o.to_string()).collect(), answer: answer.into(), ..Default::default() };
        let q = s(&["a rock", "a cloud", "a plant"], "a plant");
        let yes = |a: &str| json!({ "supported": true, "the_answer": a });
        assert!(agrees(&q, &yes("a plant")) && !agrees(&q, &yes("a rock")));
        let at = check_order(&q).iter().position(|o| *o == 2).unwrap() as u8;
        let l = (b'A' + at) as char;
        for a in [format!("{l}"), format!("{l}) a plant"), format!("({l})"), format!("{l}. a plant")] {
            assert!(agrees(&q, &yes(&a)), "{a}");
        }
    }

    #[test]
    fn a_page_that_begins_with_space_is_cut_between_letters() {
        for lead in 0..4 {
            let t = format!("{}{}", "\n".repeat(lead), "\u{539f}\u{5b50}\u{3068}\u{306f}\u{4f55}\u{304b}\u{3002} ".repeat(900));
            for most in 1000..1012 {
                let _ = piece(&t, &Stop { title: "\u{539f}\u{5b50}".into(), question: "\u{4f55}".into(), ..Default::default() }, most);
            }
        }
    }
}
