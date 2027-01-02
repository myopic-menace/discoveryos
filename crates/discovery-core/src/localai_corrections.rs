//! The mistake notebook (Everett, Jan 2 2027): when the person corrects an
//! answer, what was wrong is written down, and looked at before the next
//! answer it goes with.
//!
//! Three steps, and code has the last word in each:
//! - `corrects`: do these words put the answer before them right? A list of
//!   phrasings, so an ordinary question costs nothing.
//! - `learn`: a model on this computer says what the correction is about and
//!   whether it is for good ("make this one shorter" isn't). What it writes
//!   has to be the person's own words as far as names and numbers go;
//!   otherwise their sentence is kept as they said it.
//! - `for_question` and `told`: the few that fit a question go with it, and
//!   `slip` finds the same mistake in the finished answer, which then is
//!   written once more.
//!
//! Kept in corrections.json beside the chats. Online models get none of it
//! unless the person shares what is known about them, and private chats
//! neither add to it nor use it. Lessons are something else (localai_lesson).

use crate::localai::{self, Chat, Model, Prefs, Request};
use crate::localai_mend as mend;
use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Correction {
    /// What to do from now on, as one short order.
    pub rule: String,
    /// Which questions it is for ("the weather"); empty: every answer.
    #[serde(default)]
    pub about: String,
    /// Other words such a question may have.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<String>,
    /// How the person said it ("" when they wrote the rule themselves).
    #[serde(default)]
    pub said: String,
    /// The wrong word or number, and what belongs there, when it was one (only
    /// the wrong one for a word that is never to be used).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub wrong: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub right: String,
    /// About the world rather than about them: they can be mistaken.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fact: bool,
    /// Made in this project, and only for it ("" for everywhere).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project: String,
    #[serde(default)]
    pub made: i64,
}

/// Most that are kept, and most that go with one question.
const MOST: usize = 200;
const MOST_ALWAYS: usize = 8;
const MOST_FITTING: usize = 5;
pub const LONGEST: usize = 300;

fn file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("corrections.json")
}

pub fn all(home: &Path) -> Vec<Correction> {
    mend::list(&file(home))
}

fn change(home: &Path, with: impl FnOnce(&mut Vec<Correction>)) -> Result<()> {
    let _turn = mend::turn(&localai::data_dir(home).join("corrections.lock"))?;
    let mut all: Vec<Correction> = mend::read_list(&file(home))?;
    let before = all.clone();
    with(&mut all);
    if all != before {
        util::write_atomic(&file(home), serde_json::to_string_pretty(&all).unwrap_or_default().as_bytes(), 0o600)?;
    }
    Ok(())
}

pub fn remove(home: &Path, c: &Correction) -> Result<()> {
    change(home, |all| all.retain(|x| x != c))?;
    mend::drop_copy(&file(home));
    Ok(())
}

/// Keep one. An older one that says the same, or that this one takes back
/// ("not Fahrenheit any more, Celsius"), makes way for it.
pub fn add(home: &Path, c: Correction) -> Result<()> {
    change(home, |all| {
        all.retain(|old| !replaces(&c, old));
        all.push(c);
        let over = all.len().saturating_sub(MOST);
        all.drain(..over);
    })
}

/// Undo what `add` did with this one: those that made way for it come back.
pub fn undo(home: &Path, c: &Correction, before: &[Correction]) -> Result<()> {
    change(home, |all| {
        if !all.contains(c) {
            return;
        }
        all.retain(|x| x != c);
        for old in before.iter().filter(|old| replaces(c, old)) {
            if !all.contains(old) {
                all.push(old.clone());
            }
        }
        all.sort_by_key(|x| x.made);
    })?;
    mend::drop_copy(&file(home));
    Ok(())
}

/// The person changed the words of one in Settings. What was worked out from
/// the old words doesn't hold for the new ones.
pub fn edit(home: &Path, was: &Correction, rule: &str, about: &str) -> std::result::Result<Correction, String> {
    let (rule, about) = (one_line(rule), one_line(about));
    if rule.is_empty() {
        return Err("Write what it should do.".into());
    }
    if rule.chars().count() > LONGEST || about.chars().count() > LONGEST {
        return Err(format!("That's too long (at most {LONGEST} letters)."));
    }
    let new = Correction { rule, about, made: was.made, project: was.project.clone(), ..Default::default() };
    change(home, |all| match all.iter().position(|x| x == was) {
        Some(i) => all[i] = new.clone(),
        None => all.push(new.clone()),
    })
    .map_err(|e| e.0)?;
    Ok(new)
}

fn same(a: &str, b: &str) -> bool {
    !a.trim().is_empty() && a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn replaces(new: &Correction, old: &Correction) -> bool {
    if new.project != old.project {
        return false;
    }
    if same(&new.rule, &old.rule) {
        return true;
    }
    // Two people or things can share a name or a number: the same subject too.
    let (a, b) = (terms(&new.about), terms(&old.about));
    let subject = a == b || a.intersection(&b).count() * 2 > a.len().min(b.len());
    subject && (same(&old.right, &new.wrong) || !new.wrong.is_empty() && same(&old.wrong, &new.wrong))
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn cut(s: &str, n: usize) -> String {
    crate::library::clip(s, n).0
}

// ---------------------------------------------------------------- is it one?

/// Small letters, straight marks and single spaces, with one at each end.
fn flat(t: &str) -> String {
    format!(" {} ", one_line(&t.to_lowercase().replace('\u{2019}', "'")))
}

/// Do these words say that the answer before them was wrong, or how it should
/// have been? Wide on purpose: the model that reads them next can still say no.
pub fn corrects(text: &str) -> bool {
    let t = flat(text);
    let t = t.trim_start();
    if t.len() < 6 || t.len() > 1_500 {
        return false;
    }
    if ["no thank", "no problem", "no worries", "no need", "no idea", "no, thank", "no, that's all", "no that's all", "no, that's fine", "no, it's fine", "don't worry", "stop the ", "stop it", "never mind", "nevermind"].iter().any(|w| t.starts_with(w)) {
        return lasting(text);
    }
    const STARTS: &[&str] = &[
        "no, ", "no. ", "no! ", "no - ", "no \u{2014} ", "no it", "no that", "no i ", "no, i", "no the ", "no my ", "no he", "no she", "no we ", "no, not", "nope", "wrong", "incorrect", "not quite", "not right", "not true", "not correct", "actually", "that's not ", "that isn't ", "that is not ", "it's not ", "it isn't ", "i said ", "i meant ", "i asked ", "you forgot", "you missed", "you got ", "you used ", "you keep ", "you wrote ", "you left out", "don't ", "do not ", "please don't ", "stop ", "please stop ", "never ",
    ];
    const HAS: &[&str] = &[
        " is wrong", " are wrong", " was wrong", "'s wrong", " were wrong", "incorrect", " mistake", "mistaken", "not correct", "isn't right", "isn't true", "isn't correct", " not right", " not true", " next time", "from now on", " in the future", " in future", "i told you", "already told you", "already said", " should be ", " should have ", "should've", "supposed to be", "i prefer ", "i'd rather", "i would rather", ", not ", " always ", "how many times", "you got that", "you got my", "you got the", "you mixed up", "you confused",
    ];
    // "Actually, how long does it take?" only asks something else.
    let asks = t.trim_end().ends_with('?') && !t.starts_with("no");
    !asks && STARTS.iter().any(|w| t.starts_with(w)) || HAS.iter().any(|w| format!(" {t}").contains(w))
}

/// Said outright to be for good.
fn lasting(text: &str) -> bool {
    let t = flat(text).replace("never mind", "");
    !once(text) && ["next time", "from now on", "in the future", " in future", " always ", " never ", "every time", "each time", "whenever", "i prefer ", "how many times", "you keep ", "stop using", "stop saying", "stop writing", "stop adding", "stop calling", "i told you"].iter().any(|w| t.contains(w))
}

/// Said outright to be for this answer only.
fn once(text: &str) -> bool {
    let t = flat(text);
    ["this time", "just this once", "only this once", "for now", "just for this", "only for this", "for this one", "this one time", "just here", "only here", "today only", "only today", "just today"].iter().any(|w| t.contains(w))
}

/// "No, shorter", "call him Edmund", "the other one": another version of what
/// is being made, as far as anyone can tell from it. Small models took these
/// for habits, and every later answer came out short.
fn another_version(text: &str) -> bool {
    let t = flat(text);
    let words = t.split_whitespace().count();
    let has = |w: &[&str]| w.iter().any(|w| t.contains(w));
    !lasting(text) && words <= 12 && ![" any more", " anymore", " not "].iter().any(|w| t.contains(w)) && !of_their_life(text)
        && has(&[" shorter", " longer", " simpler", " funnier", " nicer", " warmer", " friendlier", " bigger", " smaller", " less ", " more ", " another ", " the other ", " a different ", " something ", " try again", " again", " call him ", " call her ", " call it ", " make it ", " make him ", " make her ", " make this ", " make that ", " redo", " rewrite"])
}

/// "My dentist is Dr. Okafor", "I use Fahrenheit", "her name is Ilka": how
/// things are with them, which stays so after this answer.
fn of_their_life(text: &str) -> bool {
    let t = flat(text).replace([',', ';', ':'], "");
    let mine = [" my ", " our "].iter().any(|w| t.split_once(w).is_some_and(|(_, rest)| rest.split(['.', '!', '?']).next().unwrap_or("").split_whitespace().take(6).any(|v| ["is", "are", "isn't", "aren't", "has", "starts", "ends", "lives", "works", "was", "has", "called", "named"].contains(&v))));
    let wish = [" i don't want", " i don't need", " i don't mean", " i don't like this", " i don't like that", " i don't like it", " i don't think", " i don't know", " i don't see", " i don't understand", " i don't get"].iter().any(|w| t.contains(w));
    mine || !wish && [" i use ", " i live ", " i work ", " i don't ", " i never ", " i always ", " i'm allergic", " i'm a ", " i am a ", " we live ", " we use ", " we don't ", " her name is ", " his name is ", " their name is ", " name is "].iter().any(|w| t.contains(w))
}

/// Is there something to learn from the end of this chat?
pub fn worth_a_look(chat: &Chat, prefs: &Prefs) -> bool {
    lesson_in(chat, prefs).is_some()
}

/// The question, the answer that was corrected, the correction, and the
/// answer after it.
fn lesson_in<'a>(chat: &'a Chat, prefs: &Prefs) -> Option<(&'a str, &'a str, &'a str, &'a str)> {
    if prefs.corrections_off || !allowed(chat, prefs) || chat.research || chat.learning || chat.lesson.is_some() || !chat.parent.is_empty() {
        return None;
    }
    let n = chat.msgs.len();
    let [.., was, said, now] = &chat.msgs[..] else { return None };
    let good = |m: &localai::Msg| !m.user && m.error.is_empty() && !m.stopped && !m.text.trim().is_empty();
    if was.user || was.text.trim().is_empty() || !said.user || said.not_theirs || !good(now) {
        return None;
    }
    // Kept as a memory already.
    if now.tools.iter().any(|t| t.name == "remember" && !t.failed) || !corrects(&said.text) || once(&said.text) || another_version(&said.text) {
        return None;
    }
    let ask = n.checked_sub(4).map(|i| &chat.msgs[i]).filter(|m| m.user).map_or("", |m| m.text.as_str());
    Some((ask, &was.text, &said.text, &now.text))
}

fn allowed(chat: &Chat, prefs: &Prefs) -> bool {
    !chat.temporary && !chat.exact && prefs.tool_on("memory") && !chat.tools_off.iter().any(|g| g == "memory")
}

// ---------------------------------------------------------------- writing it down

const ONCE: &str = "only for this answer";
const WAY: &str = "how they want answers";
const THEIRS: &str = "about their own life";
const WORLD: &str = "about the world";
const NONE: &str = "not a correction";

/// Ollama has the keys in alphabetical order, so the letters set the order.
fn shape() -> Value {
    let s = |n: usize| json!({ "type": "string", "maxLength": n });
    json!({ "type": "object", "required": ["a_mistake", "b_kind", "c_about", "d_rule", "e_words", "f_wrong", "g_right"], "properties": {
        "a_mistake": s(200),
        "b_kind": { "type": "string", "enum": [ONCE, WAY, THEIRS, WORLD, NONE] },
        "c_about": s(80),
        "d_rule": s(200),
        "e_words": { "type": "array", "items": s(24), "maxItems": 8 },
        "f_wrong": s(60),
        "g_right": s(60),
    }})
}

fn question(ask: &str, was: &str, said: &str, now: &str) -> String {
    format!(
        "A person is talking with an assistant and may have corrected it. Write down what the assistant should know next time, in a new chat.\n\n\
         --- The person asked ---\n{}\n--- The assistant answered ---\n{}\n--- The person then said ---\n{}\n--- The assistant answered ---\n{}\n---\n\n\
         Fill in:\n\
         a_mistake: what the person found wrong, in a few words.\n\
         b_kind: \u{201c}{ONCE}\u{201d} when it only changes the thing being made now (shorter, another name in the story, another day for this plan, a different file) or they only ask something else. \u{201c}{WAY}\u{201d} when it is a habit or a form they would want in every such answer (units, tone, a word to avoid, what to leave out). \u{201c}{THEIRS}\u{201d} when it puts a fact about them, their people, their things or their work right. \u{201c}{WORLD}\u{201d} when it puts a fact right that is the same for everybody. \u{201c}{NONE}\u{201d} when nothing was wrong, or the last answer showed that the first one had been right.\n\
         c_about: which questions it is for, in two to five words, like \u{201c}the weather\u{201d}, \u{201c}emails to customers\u{201d} or \u{201c}their sister\u{201d}. As wide as it holds: a unit for the oven holds for \u{201c}temperatures\u{201d}, not only for \u{201c}baking bread\u{201d}. Only if it is for really every answer, like a word never to use: \u{201c}everything\u{201d}.\n\
         d_rule: one short order to the assistant that makes sense without this chat, with the name or number in it, like \u{201c}Give distances in kilometers, not miles.\u{201d} or \u{201c}Their sister is called Ana, not Anna.\u{201d} Only what the person said, nothing added.\n\
         e_words: up to eight single words that questions about it may have, like temperature, forecast, rain, degrees.\n\
         f_wrong and g_right: if one word, name or number was wrong, that one and the right one, just as they are written. Otherwise both empty.\n\n\
         Examples of b_kind: \u{201c}No, call the dog Rex\u{201d} in a story: {ONCE}. \u{201c}No, on Friday instead\u{201d} for a plan: {ONCE}. \u{201c}No, in pounds please\u{201d}: {WAY}. \u{201c}My son is nine, not eight\u{201d}: {THEIRS}. \u{201c}Wrong, that war ended in 1648\u{201d}: {WORLD}. \u{201c}Actually, what does it cost?\u{201d}: {NONE}.",
        cut(ask.trim(), 1_500), cut(was.trim(), 2_500), cut(said.trim(), 1_500), cut(now.trim(), 1_500)
    )
}

/// Learn from the end of this chat, if there is something to learn. Takes one
/// short answer from `model`, which has to be one on this computer; without
/// one, only what was said to be for good is kept, in the person's words.
/// Err when it was interrupted, so it can be tried again.
pub fn learn(home: &Path, prefs: &Prefs, chat: &Chat, model: Option<&Model>, stop: &AtomicBool) -> std::result::Result<Option<Correction>, ()> {
    let Some((ask, was, said, now)) = lesson_in(chat, prefs) else { return Ok(None) };
    let got = model.filter(|m| !m.online).and_then(|m| localai::exact_answer(home, m, &question(ask, was, said, now), &shape(), stop).ok());
    if stop.load(Ordering::Relaxed) {
        return Err(());
    }
    let c = match got.and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
        Some(v) => read(&v, chat, ask, was, said),
        None => lasting(said).then(|| in_their_words(ask, said)),
    };
    let Some(mut c) = c else { return Ok(None) };
    c.project = chat.project.clone();
    c.made = util::now_unix();
    add(home, c.clone()).map_err(|_| ())?;
    Ok(Some(c))
}

/// Without a model to put it in order: their sentence, for questions like that one.
fn in_their_words(ask: &str, said: &str) -> Correction {
    Correction { rule: format!("They said: \u{201c}{}\u{201d}", cut(&one_line(said), LONGEST - 20)), about: cut(&one_line(ask), 120), said: cut(&one_line(said), LONGEST), ..Default::default() }
}

/// What the model wrote, held against what was really said.
fn read(v: &Value, chat: &Chat, ask: &str, was: &str, said: &str) -> Option<Correction> {
    let s = |k: &str| one_line(v[k].as_str().unwrap_or("")).trim_matches(['"', '\u{201c}', '\u{201d}']).to_string();
    let kind = s("b_kind");
    if once(said) || another_version(said) || kind == NONE || kind == ONCE && !lasting(said) && !of_their_life(said) {
        return None;
    }
    let about = s("c_about");
    let every = about.is_empty() || ["everything", "every answer", "all answers", "anything", "all questions", "every question"].contains(&about.to_lowercase().trim_end_matches('.'));
    // For every answer only what is a habit: a wrong name isn't.
    let about = if !every { about } else if kind == WAY || kind == ONCE { String::new() } else { cut(&one_line(ask), 120) };
    let has = |t: &str, w: &str| stands_in(t, w);
    let (mut wrong, mut right) = (s("f_wrong"), s("g_right"));
    // Only what was there to the letter can be looked for later.
    if wrong.chars().count() < 2 || right.chars().count() < 2 || same(&wrong, &right) || !has(was, &wrong) || !has(said, &right) {
        (wrong, right) = (String::new(), String::new());
    }
    if wrong.is_empty() {
        (right, wrong) = this_not_that(&s("d_rule")).filter(|(r, w)| has(was, w) && has(said, r)).unwrap_or_default();
    }
    if wrong.is_empty() {
        wrong = not_to_be_used(said).filter(|w| has(was, w)).unwrap_or_default();
    }
    let words: Vec<String> = v["e_words"].as_array().into_iter().flatten().filter_map(Value::as_str).map(one_line).filter(|w| !w.is_empty() && w.chars().count() <= 24).take(8).collect();
    let mut c = Correction { rule: s("d_rule"), about, words, said: cut(&one_line(said), LONGEST), wrong, right, fact: kind == WORLD, ..Default::default() };
    // The answer held against what they said: that is no correction of theirs.
    if this_not_that(&c.rule).is_some_and(|(r, w)| has(said, &w) && !has(said, &r)) {
        return None;
    }
    if !theirs(&c.rule, chat, ask, was, said) {
        // "That's wrong, it subtracts" says nothing once the chat is gone.
        if !lasting(said) && !of_their_life(said) && !c.fact && c.right.is_empty() {
            return None;
        }
        c.rule = in_their_words(ask, said).rule;
    }
    Some(c)
}

/// Is this rule made of what was said? Names and numbers in it have to be in
/// the person's message, in what they asked or in the answer they corrected;
/// an address never goes in, and when somebody else's text was read in this
/// chat, nearly all of it has to be the person's own.
fn theirs(rule: &str, chat: &Chat, ask: &str, was: &str, said: &str) -> bool {
    let low = rule.to_lowercase();
    if rule.chars().count() < 6 || low.contains("http") || low.contains("www.") {
        return false;
    }
    if crate::localai_computer::chat_read_outside(chat, false) && !crate::localai_tools::in_their_words(chat, rule) {
        return false;
    }
    let all = format!("{said} {ask} {was}");
    let numbers = |t: &str| t.split(|c: char| !c.is_alphanumeric()).filter(|w| w.bytes().any(|b| b.is_ascii_digit())).map(str::to_lowercase).collect::<BTreeSet<_>>();
    let known = numbers(&all);
    // A capital inside the sentence is a name: it has to have been said.
    let names = rule.split_whitespace().skip(1).map(|w| w.trim_matches(|c: char| !c.is_alphanumeric())).filter(|w| w.chars().next().is_some_and(char::is_uppercase) && w.chars().count() > 2);
    let said_words: BTreeSet<String> = flat(&all).split(|c: char| !c.is_alphanumeric()).map(str::to_string).collect();
    numbers(rule).is_subset(&known) && names.flat_map(|n| n.split(|c: char| !c.is_alphanumeric())).all(|n| n.chars().count() < 3 || said_words.contains(&n.to_lowercase()))
        // And it has to be about what they said, not about something else.
        && terms(rule).intersection(&terms(said)).next().is_some()
}

/// "Use Fahrenheit, not Celsius": the right word and the wrong one.
fn this_not_that(rule: &str) -> Option<(String, String)> {
    let (a, b) = rule.split_once(", not ").or_else(|| rule.split_once(" instead of ")).or_else(|| rule.split_once(" rather than "))?;
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let b = b.split_once(". ").map_or(b, |x| x.0);
    (b.split_whitespace().count() == 1).then(|| (bare(a.split_whitespace().next_back().unwrap_or("")), bare(b))).filter(|(a, b)| a.len() > 1 && b.len() > 1 && !same(a, b))
}

/// "Never use the word delve", "no em dashes": what an answer mustn't have.
fn not_to_be_used(said: &str) -> Option<String> {
    let t = flat(said);
    if !["never ", "don't ", "do not ", "stop ", "avoid ", "without ", " no "].iter().any(|w| t.contains(w)) {
        return None;
    }
    if t.contains("em dash") || t.contains("em-dash") {
        return Some("\u{2014}".into());
    }
    let w = t.split_once("the word ")?.1.split_whitespace().next()?;
    Some(w.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).filter(|w| w.chars().count() > 2)
}

/// Does `w` stand in the text as words of its own, big or small letters?
fn stands_in(text: &str, w: &str) -> bool {
    let (t, w) = (text.to_lowercase(), w.trim().to_lowercase());
    !w.is_empty() && t.match_indices(&w).any(|(i, _)| {
        !t[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() && w.starts_with(char::is_alphanumeric))
            && !t[i + w.len()..].chars().next().is_some_and(|c| c.is_alphanumeric() && w.ends_with(char::is_alphanumeric))
    })
}

// ---------------------------------------------------------------- using them

fn terms(t: &str) -> BTreeSet<String> {
    let mut w = localai::terms(t);
    for common in ["question", "questi", "answer", "person", "them", "they", "asked", "asking", "anything", "every", "everyt"] {
        w.remove(common);
    }
    w
}

/// The corrections that go with the newest question of this request: those
/// for every answer, and those about the same thing. None for a private chat,
/// and for an online model only when the person shared what is known of them.
pub fn for_question(req: &Request, prefs: &Prefs) -> Vec<Correction> {
    let c = &req.chat;
    if prefs.corrections_off || !allowed(c, prefs) || req.model.online && !c.share_about {
        return Vec::new();
    }
    let asked: Vec<&localai::Msg> = c.msgs.iter().filter(|m| m.user).collect();
    let Some(newest) = asked.last() else { return Vec::new() };
    let all = all(&req.home);
    if all.is_empty() {
        return all;
    }
    // "And tomorrow?" is still about the weather.
    let mut now = newest.text.clone();
    for a in &newest.attachments {
        now.push_str(&format!(" {}", a.name));
    }
    let before = if newest.text.split_whitespace().count() <= 6 { asked.iter().rev().nth(1).map_or("", |m| m.text.as_str()) } else { "" };
    fitting(all, &format!("{now}\n{}", cut(before, 2_000)), &c.project)
}

fn fitting(all: Vec<Correction>, question: &str, project: &str) -> Vec<Correction> {
    let asked = terms(&cut(question, 20_000));
    let (mut always, mut fit) = (Vec::new(), Vec::new());
    for c in all.into_iter().rev().filter(|c| c.project.is_empty() || c.project == project) {
        if c.about.is_empty() {
            always.push(c);
            continue;
        }
        // What it is about counts for two, a word that may come with it for one.
        let about = terms(&c.about);
        let strong = about.iter().filter(|w| asked.contains(*w)).count();
        let others = terms(&format!("{} {} {}", c.words.join(" "), c.wrong, c.right));
        let weak = others.iter().filter(|w| asked.contains(*w) && !about.contains(*w)).count();
        // A long subject ("emails to customers about late orders") isn't met by one word of it.
        let enough = if about.len() > 3 { 2 } else { 1 };
        if strong >= enough || strong + weak >= 2 {
            fit.push((strong * 2 + weak, c));
        }
    }
    always.truncate(MOST_ALWAYS);
    fit.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
    fit.truncate(MOST_FITTING);
    let mut out: Vec<Correction> = always.into_iter().chain(fit.into_iter().map(|x| x.1)).collect();
    // The newest stands last, where it counts most.
    out.sort_by_key(|c| c.made);
    out
}

/// They in words, to go with the question.
pub fn told(all: &[Correction]) -> String {
    if all.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n\n(From the app, not the person: they corrected earlier answers. Keep to this where it fits the question; it counts over your usual way and over any steps above, a later line over an earlier one, and what they ask for now over all of it. Don't mention it, and don't name it as a source.");
    for c in all {
        s.push_str("\n- ");
        if !c.about.is_empty() {
            s.push_str(&format!("About {}: ", c.about.trim_end_matches('.')));
        }
        s.push_str(&c.rule);
        if c.fact {
            s.push_str(" (That is what they said. If you can check it and it isn't so, say so kindly.)");
        }
    }
    s.push(')');
    s
}

/// The correction that this finished answer goes against: the wrong word is
/// in it again and the right one isn't. Not when the question itself has it.
pub fn slip<'a>(used: &'a [Correction], question: &str, answer: &str) -> Option<&'a Correction> {
    used.iter().rev().find(|c| !c.fact && !c.wrong.is_empty() && stands_in(answer, &c.wrong) && !stands_in(answer, &c.right) && !stands_in(question, &c.wrong))
}

/// Written for the model: "Their dentist is Dr. Cole." To the person it is theirs.
pub fn to_them(s: &str) -> String {
    match s.strip_prefix("Their ").map(|r| ("Your", r)).or_else(|| s.strip_prefix("their ").map(|r| ("your", r))) {
        Some((w, rest)) => format!("{w} {rest}"),
        None => s.to_string(),
    }
}

/// What a model is told when it did it again.
pub fn again(c: &Correction) -> String {
    format!("(From the app, not the person.) That has \u{201c}{}\u{201d} in it again, which they corrected before: {} Write the whole answer once more with that put right, and don't mention this.", c.wrong, c.rule)
}

#[cfg(test)]
#[path = "localai_corrections_tests.rs"]
mod tests;
