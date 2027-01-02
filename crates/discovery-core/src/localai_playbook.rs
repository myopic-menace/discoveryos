//! The playbook (Everett, Jan 2 2027): a guide for each of the usual jobs,
//! like notes from a meeting, a trip or a complaint, written once by a big
//! model so that any small one does the job in the same good order.
//!
//! A guide is a built-in skill (localai_skills.rs) with two lines more in its
//! SKILL.md: `match:` says which requests it is for and `not:` which only
//! sound like it. The app picks it, no model is asked, and its steps go with
//! the question: told to look something up first, small models go their own
//! way. So guides aren't listed in a chat's instructions and cost nothing in
//! any other chat. The person's own skills come first.
//!
//! The words alone know less than half of what people type. For the rest the
//! small search model (localai_index.rs), when it is on this computer, says
//! which of the asks in localai_playbook_asks.txt a question is closest to;
//! many of those are for no guide at all. What it makes of them comes along
//! ready made, so only the question itself is read, in a few hundredths of a
//! second on the processor.
//!
//! How a line is written: ways are split by " ; ", each way has parts joined
//! by " + " that must all be there, and a part has choices split by "|". A
//! choice is whole words; "summar*" is a beginning. "@file" is an attachment,
//! "@sheet" a table among them, "@long" a pasted text, "@any" always true.

use crate::localai::{self, Chat, Msg, Prefs};
use crate::localai_skills::{self as skills, Skill};
use crate::localai_index;
use crate::util::held;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Everyday asks, each with its guide or "none", and what the search model
/// makes of them: DIMS numbers each, in the same order. The test
/// `write_down_the_asks` makes the second from the first.
const ASKS: &str = include_str!("localai_playbook_asks.txt");
const NUMBERS: &[u8] = include_bytes!("localai_playbook_asks.bin");
/// How alike a question and an ask must be, and how many asks have a say.
const NEAR: f32 = 0.68;
const SAY: usize = 5;
/// The longest a question waits to hear which guide is its own.
const WAIT: Duration = Duration::from_secs(3);

/// From this many letters on, a question carries a text it is about.
const LONG: usize = 420;

/// The words a request is picked by, and what came with it.
struct Said {
    /// The ask itself, in plain words with a space at both ends.
    ask: String,
    long: bool,
    file: bool,
    sheet: bool,
}

fn plain(s: &str) -> String {
    let words: Vec<String> = s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    format!(" {} ", words.join(" "))
}

/// What is asked stands before or after a text that is pasted in, not in it.
fn bare_ask(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() < LONG && text.lines().filter(|l| !l.trim().is_empty()).count() < 4 {
        return text.to_string();
    }
    let parts: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (first, last) = (parts.first().copied().unwrap_or(""), parts.last().copied().unwrap_or(""));
    let head: String = first.chars().take(300).collect();
    // The last line is the ask only when it reads like one: letters end with
    // a name, and notes with one more note.
    let asks = last.ends_with('?') || ["please", "can you", "could you", "make", "write", "sum", "turn", "give me", "tell me", "explain", "what", "help"].iter().any(|w| last.to_lowercase().starts_with(w));
    let tail: String = if parts.len() > 1 && asks && last.chars().count() < 300 { last.to_string() } else { String::new() };
    format!("{head} {tail}").trim().to_string()
}

impl Said {
    fn of(m: &Msg) -> Said {
        let files = || m.attachments.iter().filter(|a| !a.image);
        Said {
            ask: plain(&bare_ask(&m.text)),
            long: m.text.chars().count() >= LONG,
            file: files().next().is_some(),
            sheet: files().any(|a| crate::localai_read::is_table(&a.name) || [".xlsx", ".ods", ".xls"].iter().any(|e| a.name.to_lowercase().ends_with(e))),
        }
    }

    fn has(&self, choice: &str) -> bool {
        match choice {
            "" => false,
            "@any" => true,
            "@long" => self.long,
            "@file" => self.file,
            "@sheet" => self.sheet,
            c => match c.strip_suffix('*') {
                Some(start) => self.ask.contains(&format!(" {start}")),
                None => self.ask.contains(&format!(" {c} ")),
            },
        }
    }

    /// How well a `match:` line fits: 0 not at all, more for a way that says
    /// more.
    fn fit(&self, line: &str) -> usize {
        line.split(';').filter_map(|way| {
            let mut score = 0;
            for part in way.split('+') {
                let best = part.split('|').map(str::trim).filter(|c| self.has(c)).map(|c| if c.starts_with('@') { 1 } else { 10 + c.len() }).max()?;
                score += best;
            }
            Some(score)
        }).max().unwrap_or(0)
    }
}

fn not_a_job(ask: &str) -> bool {
    [" skill ", " skills ", " remind me ", " set a timer ", " guide for local ai ", " to do list "].iter().any(|w| ask.contains(w)) || [" open ", " where is ", " where s ", " read me "].iter().any(|w| ask.starts_with(w))
}

/// The guide for a request, out of these, by its words.
fn pick<'a>(guides: &'a [Skill], m: &Msg) -> Option<&'a Skill> {
    if m.text.len() < 8 {
        return None;
    }
    let said = Said::of(m);
    // About the playbook, a reminder or the computer, not a job to write up.
    if not_a_job(&said.ask) {
        return None;
    }
    guides.iter().filter(|k| said.fit(&k.not) == 0).map(|k| (said.fit(&k.fits), k)).filter(|(n, _)| *n > 0).max_by(|a, b| a.0.cmp(&b.0).then(b.1.name.cmp(&a.1.name))).map(|(_, k)| k)
}

/// A question as the search model gets it: the ask, and what came with it.
fn in_numbers(ask: &str, long: bool, file: bool, sheet: bool) -> String {
    let with = if sheet { " (with a table)" } else if file { " (with a document)" } else if long { " (with a long text)" } else { "" };
    format!("task: classification | query: {ask}{with}")
}

/// The asks: whose guide each is for, its words, and what comes with it.
fn asks() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    ASKS.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).filter_map(|l| {
        let (name, ask) = l.split_once(": ")?;
        let (ask, with) = ask.split_once(" @").unwrap_or((ask, ""));
        Some((name, ask, with))
    })
}

/// After eight bytes that say which asks they were made from.
fn numbers() -> &'static [u8] {
    NUMBERS.get(8..).unwrap_or(&[])
}

/// Whose asks these numbers are closest to: a few of the nearest have a say,
/// the nearer the more.
fn closest(q: &[f32], skip: Option<usize>) -> Option<&'static str> {
    let mut all: Vec<(f32, &str)> = asks().zip(numbers().chunks_exact(localai_index::DIMS)).enumerate().filter(|(i, _)| Some(*i) != skip).map(|(_, ((name, ..), n))| {
        let (mut dot, mut len) = (0.0, 0.0);
        for (a, b) in q.iter().zip(n) {
            let b = f32::from(*b as i8);
            dot += a * b;
            len += b * b;
        }
        (dot / len.sqrt().max(1.0), name)
    }).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.truncate(SAY);
    let mut say: HashMap<&str, f32> = HashMap::new();
    for (near, name) in &all {
        *say.entry(name).or_default() += near.max(0.0).powi(12);
    }
    let (name, _) = say.into_iter().max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(a.0)))?;
    (name != "none" && all.iter().any(|(near, n)| *n == name && *near >= NEAR)).then_some(name)
}

/// What was said of a question holds for the whole answer, also when it
/// came too late to be of use.
static SAID: Mutex<Vec<(String, Option<&'static str>, Instant)>> = Mutex::new(Vec::new());
/// Not asked again for a while when the search model isn't there.
static MISSING: Mutex<Option<Instant>> = Mutex::new(None);

fn here() -> bool {
    // Ordinary tests never reach for a model that may be on this computer.
    if cfg!(test) && std::env::var_os("DISCOVERY_TEST_MEANING").is_none() {
        return false;
    }
    held(&MISSING).is_none_or(|t| t.elapsed() > Duration::from_secs(600))
}

fn numbers_of(text: String) -> Option<Vec<f32>> {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let got = localai_index::embed(&[text], &AtomicBool::new(false));
        if got.is_err() {
            *held(&MISSING) = Some(Instant::now());
        }
        let _ = tell.send(got.ok().and_then(|mut v| v.pop()));
    });
    told.recv_timeout(WAIT).ok().flatten()
}

/// The search model is brought into memory while a question is being typed,
/// so that the question needn't wait for it.
pub fn get_ready() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = held(&LAST);
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(200)) || !here() {
        return;
    }
    *last = Some(Instant::now());
    std::thread::spawn(|| numbers_of("task: classification | query: hello".into()));
}

/// The guide's name by what the question means.
fn by_meaning(m: &Msg) -> Option<&'static str> {
    let ask = bare_ask(&m.text);
    let words: Vec<String> = ask.to_lowercase().split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string()).collect();
    // A word or two, and plain orders for a tool, aren't worth the wait.
    if words.len() < 4 || ["open", "delete", "rename", "play", "cancel", "add", "stop", "undo", "move"].contains(&words[0].as_str()) || !here() {
        return None;
    }
    let said = Said::of(m);
    let text = in_numbers(&ask, said.long, said.file, said.sheet);
    if let Some(s) = held(&SAID).iter().find(|s| s.0 == text && s.2.elapsed() < Duration::from_secs(1800)) {
        return s.1;
    }
    let got = numbers_of(text.clone()).and_then(|q| closest(&q, None));
    let mut all = held(&SAID);
    all.retain(|s| s.0 != text);
    if all.len() >= 32 {
        all.remove(0);
    }
    all.push((text, got, Instant::now()));
    got
}

/// Does this chat go by guides at all? Spoken answers have a form of their
/// own, and lessons, research and notes from a recording have theirs.
fn open(prefs: &Prefs, chat: &Chat) -> bool {
    !chat.exact && !chat.spoken && !chat.research && prefs.tool_on("skills") && !chat.tools_off.iter().any(|t| t == "skills")
}

/// The guide that goes with the newest question of a chat, or none. Also
/// when the question only answers what was asked back ("5 days, in May").
pub fn guide_for(home: &Path, prefs: &Prefs, chat: &Chat) -> Option<Skill> {
    if !open(prefs, chat) {
        return None;
    }
    let i = chat.msgs.iter().rposition(|m| m.user)?;
    let m = &chat.msgs[i];
    if m.not_theirs || m.learn != Default::default() {
        return None;
    }
    let on = skills::on(home, prefs);
    let (own, guides): (Vec<Skill>, Vec<Skill>) = (on.iter().filter(|k| !k.guide()).cloned().collect(), on.into_iter().filter(|k| !k.fits.is_empty()).collect());
    if skills::called_for(&own, &m.text).is_some() {
        return None;
    }
    // A job for the screen, and a fault of the computer, have a way of
    // their own.
    let other = |t: &str| crate::localai_build::nudge(home, &chat.id, t).is_some() || crate::localai_apps::wants(home, t) || crate::localai_fix::troubled(t);
    if other(&m.text) {
        return None;
    }
    if let Some(k) = pick(&guides, m) {
        return Some(k.clone());
    }
    let meant = (!not_a_job(&plain(&m.text))).then(|| by_meaning(m)).flatten();
    let by_name = |n: &str| guides.iter().find(|k| k.name == n).cloned();
    let answers = m.text.len() < 300 && !m.text.trim_end().ends_with('?') && chat.msgs[..i].last().is_some_and(|a| !a.user && !a.stopped && a.files.is_empty() && a.text.trim_end().ends_with('?') && a.text.len() < 600);
    if let Some(asked) = chat.msgs[..i].iter().rev().find(|q| q.user && !q.not_theirs).filter(|q| answers && !other(&q.text)) {
        if let Some(k) = pick(&guides, asked).cloned().or_else(|| by_name(by_meaning(asked)?)) {
            return Some(k);
        }
    }
    by_name(meant?)
}

/// The guide for this request's model: local ones only. The big online ones
/// know how such jobs are done.
pub(crate) fn with(req: &localai::Request) -> Option<Skill> {
    if req.model.online { None } else { guide_for(&req.home, &localai::load_prefs(&req.home), &req.chat) }
}

/// How a guide goes with the question.
pub fn with_question(k: &Skill, text: &str) -> String {
    // With the letter in front of it, a small model still went to look for
    // one in the files, or for more tools, and lost the question on the way.
    // Told to write in the chat, it wrote a file nobody asked for less often;
    // but then it wrote slides in the chat too.
    let said = plain(&bare_ask(text));
    let file = if k.name == "make-slides" {
        " Make the slides with save_file, as a .pptx: the file is the answer."
    } else if ["file", "files", "pdf", "docx", "word", "document", "spreadsheet", "excel", "csv", "xlsx", "slides", "deck", "powerpoint", "pptx"].iter().any(|w| said.contains(&format!(" {w} "))) {
        ""
    } else {
        " Answer here in the chat, without making a file."
    };
    let text = if text.chars().count() >= LONG { " The text it is about is in their message: work from that, don't look for it with a tool." } else { "" };
    format!("\n\n(From the app, not the person: a guide for this kind of job. Follow it where it fits what they ask; what they say themselves always wins over it.{text}{file} Don't mention the guide. In it, \u{201c}I\u{201d} is the person.)\n{}", k.body.trim())
}

/// What the answer's line of steps says.
pub fn note(k: &Skill) -> localai::ToolNote {
    localai::ToolNote { name: "guide".into(), words: format!("Used the guide \u{201c}{}\u{201d}", skills::title(&k.name)), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai::Attachment;

    fn guides() -> Vec<Skill> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs/usr/share/discovery/skills");
        // The image build compiles from a copy without the image's files.
        if !dir.parent().is_some_and(|p| p.is_dir()) {
            return Vec::new();
        }
        skills::read_dir(&dir, true)
    }

    fn msg(ask: &str, with: &str) -> Msg {
        let mut m = Msg::ask(ask);
        if with == "long" {
            m.text = format!("{ask}\n\n{}", "The boats run all year and the harbor is open every day. ".repeat(12));
        } else if !with.is_empty() {
            m.attachments.push(Attachment { name: with.into(), ..Default::default() });
        }
        m
    }

    /// By the words alone a request gets its own guide or none, hardly ever
    /// another one. Each ask against all the others, by what they mean: most
    /// get theirs. Shows what went wrong with --nocapture.
    #[test]
    fn a_request_gets_the_guide_it_is_for() {
        let gs = guides();
        if gs.is_empty() {
            return eprintln!("no image files in this source copy; skipped");
        }
        let (mut words, mut wrong, mut both, mut jobs, mut all) = (0, 0, 0, 0, 0);
        let mut seen: Vec<&str> = Vec::new();
        for (i, (want, ask, with)) in asks().enumerate() {
            assert!(want == "none" || gs.iter().any(|g| g.name == want), "no guide called {want}");
            let m = msg(ask, with);
            let by_words = pick(&gs, &m).map_or("none", |k| k.name.as_str());
            let n: Vec<f32> = numbers()[i * localai_index::DIMS..][..localai_index::DIMS].iter().map(|b| f32::from(*b as i8)).collect();
            let n = localai_index::shorten(&n);
            let got = if by_words != "none" { by_words } else if not_a_job(&plain(ask)) { "none" } else { closest(&n, Some(i)).unwrap_or("none") };
            seen.push(want);
            (all, jobs) = (all + 1, jobs + usize::from(want != "none"));
            words += usize::from(want != "none" && by_words == want);
            if by_words != "none" && by_words != want {
                wrong += 1;
                println!("words: {ask}: {by_words}, not {want}");
            }
            if got == want { both += 1 } else { println!("{ask}: {got}, not {want}") }
        }
        println!("by words {words} of {jobs} ({wrong} wrong), with the meaning {both} of {all}");
        assert!(gs.iter().all(|g| seen.contains(&g.name.as_str())));
        assert!(wrong <= 4 && words * 2 > jobs && both * 100 > all * 85, "{wrong} {words} {both}");
    }

    /// Makes localai_playbook_asks.bin: run it after changing the asks.
    /// cargo test -p discovery-core write_down_the_asks -- --ignored
    #[test]
    #[ignore = "needs the search model"]
    fn write_down_the_asks() {
        let all: Vec<String> = asks().map(|(_, ask, with)| {
            let s = Said::of(&msg(ask, with));
            in_numbers(ask, s.long, s.file, s.sheet)
        }).collect();
        let mut out: Vec<u8> = print_of(ASKS).to_vec();
        for some in all.chunks(48) {
            for n in localai_index::embed(some, &AtomicBool::new(false)).unwrap() {
                let most = n.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                out.extend(n.iter().map(|x| (x / most * 127.0).round() as i8 as u8));
            }
        }
        std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/localai_playbook_asks.bin"), out).unwrap();
    }

    /// The numbers belong to these asks: a line put in the middle would give
    /// every ask after it the numbers of its neighbor.
    #[test]
    fn every_ask_has_its_numbers() {
        assert!(NUMBERS.len() == 8 + asks().count() * localai_index::DIMS && NUMBERS[..8] == print_of(ASKS), "the asks were changed: run write_down_the_asks");
    }

    fn print_of(t: &str) -> [u8; 8] {
        t.bytes().filter(|b| *b != b'\r').fold(14_695_981_039_346_656_037u64, |h, b| (h ^ u64::from(b)).wrapping_mul(1_099_511_628_211)).to_le_bytes()
    }

    /// Their own skill, a switch, an answer to what was asked back, a spoken
    /// chat: who gets a guide, and whose version of it.
    #[test]
    fn the_person_comes_before_the_playbook() {
        if guides().is_empty() {
            return;
        }
        skills::TRY.set(Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs/usr/share/discovery/skills")));
        let h = std::env::temp_dir().join(format!("playbook-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        let mut p = Prefs::default();
        let chat = |ms: &[(&str, bool)]| Chat { msgs: ms.iter().map(|(t, user)| Msg { user: *user, text: (*t).into(), ..Default::default() }).collect(), ..Default::default() };
        let name = |p: &Prefs, c: &Chat| guide_for(&h, p, c).map(|k| k.name).unwrap_or_default();
        let c = chat(&[("Help me plan our vacation in Portugal", true)]);
        assert_eq!(name(&p, &c), "plan-a-trip");
        // It goes on when they answer what was asked back, and not after that.
        let back = [("Help me plan our vacation in Portugal", true), ("How many days, and when?", false), ("10 days in May, two of us", true)];
        assert_eq!(name(&p, &chat(&back)), "plan-a-trip");
        assert_eq!(name(&p, &chat(&[back[0], ("Here is the plan.", false), ("10 days in May, two of us", true)])), "");
        assert_eq!(name(&p, &chat(&[back[0], back[1], ("What's the weather there now?", true)])), "");
        assert_eq!(name(&p, &Chat { spoken: true, ..c.clone() }), "");
        assert_eq!(name(&p, &Chat { tools_off: vec!["skills".into()], ..c.clone() }), "");
        // Not in the instructions, and not offered as a tool's choice.
        let all = skills::on(&h, &p);
        assert!(all.len() >= 30 && skills::prompt_lines(&all).is_empty());
        // Changed by them, it is still picked for the same requests.
        skills::save(&h, "plan-a-trip", "When I want a trip planned.", "1. Trains only.").unwrap();
        assert_eq!(guide_for(&h, &p, &c).unwrap().body, "1. Trains only.");
        assert!(skills::prompt_lines(&skills::on(&h, &p)).contains("plan-a-trip"));
        // A skill of their own that is called for comes first.
        skills::save(&h, "our-vacation", "When we go away.", "1. Ask my sister.").unwrap();
        assert_eq!(name(&p, &chat(&[("Plan our vacation in Portugal, our way", true)])), "");
        p.skills_off.push("plan-a-trip".into());
        assert_eq!(name(&p, &c), "");
        let _ = std::fs::remove_dir_all(&h);
    }

    #[test]
    fn a_file_is_made_when_it_is_what_they_want() {
        let k = |name: &str| Skill { name: name.into(), body: "1. Do it.".into(), ..Default::default() };
        assert!(with_question(&k("write-message"), "Write to Kim that I'm late").contains("without making a file"));
        assert!(!with_question(&k("packing-list"), "Make a one-page PDF packing list for skiing").contains("without making a file"));
        assert!(with_question(&k("make-slides"), "Make a deck about our club").contains("save_file"));
    }

    /// Short enough to go with every question of its kind.
    #[test]
    fn guides_are_short_and_say_when_they_are_for() {
        for g in guides() {
            assert!(!g.fits.is_empty() && !g.not.is_empty(), "{}", g.name);
            assert!(g.body.len() < 1_800, "{}: {}", g.name, g.body.len());
            let (fits, not) = (Said { ask: " ".into(), long: true, file: true, sheet: true }.fit(&g.fits), Said { ask: " ".into(), long: true, file: true, sheet: true }.fit(&g.not));
            assert!((fits, not) == (0, 0), "{} is picked by a file alone", g.name);
        }
    }
}
