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
//! How a line is written: ways are split by " ; ", each way has parts joined
//! by " + " that must all be there, and a part has choices split by "|". A
//! choice is whole words; "summar*" is a beginning. "@file" is an attachment,
//! "@sheet" a table among them, "@long" a pasted text, "@any" always true.

use crate::localai::{self, Chat, Msg, Prefs};
use crate::localai_skills::{self as skills, Skill};
use std::path::Path;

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
fn ask_of(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() < LONG && text.lines().filter(|l| !l.trim().is_empty()).count() < 4 {
        return plain(text);
    }
    let parts: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let (first, last) = (parts.first().copied().unwrap_or(""), parts.last().copied().unwrap_or(""));
    let head: String = first.chars().take(300).collect();
    // The last line is the ask only when it reads like one: letters end with
    // a name, and notes with one more note.
    let asks = last.ends_with('?') || ["please", "can you", "could you", "make", "write", "sum", "turn", "give me", "tell me", "explain", "what", "help"].iter().any(|w| last.to_lowercase().starts_with(w));
    let tail: String = if parts.len() > 1 && asks && last.chars().count() < 300 { last.to_string() } else { String::new() };
    plain(&format!("{head} {tail}"))
}

impl Said {
    fn of(m: &Msg) -> Said {
        let files = || m.attachments.iter().filter(|a| !a.image);
        Said {
            ask: ask_of(&m.text),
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

/// The guide for a request, out of these.
fn pick<'a>(guides: &'a [Skill], m: &Msg) -> Option<&'a Skill> {
    if m.text.len() < 8 {
        return None;
    }
    let said = Said::of(m);
    // About the playbook, a reminder or the computer, not a job to write up.
    if [" skill ", " skills ", " remind me ", " set a timer ", " guide for local ai "].iter().any(|w| said.ask.contains(w)) {
        return None;
    }
    guides.iter().filter(|k| said.fit(&k.not) == 0).map(|k| (said.fit(&k.fits), k)).filter(|(n, _)| *n > 0).max_by(|a, b| a.0.cmp(&b.0).then(b.1.name.cmp(&a.1.name))).map(|(_, k)| k)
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
    let (guides, own): (Vec<Skill>, Vec<Skill>) = on.into_iter().partition(|k| !k.fits.is_empty());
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
    let back = chat.msgs[..i].last().filter(|a| !a.user && a.files.is_empty() && a.text.trim_end().ends_with('?') && a.text.len() < 600)?;
    let asked = chat.msgs[..i].iter().rev().find(|q| q.user && !q.not_theirs)?;
    (m.text.len() < 300 && !m.text.trim_end().ends_with('?') && !back.stopped && !other(&asked.text)).then(|| pick(&guides, asked).cloned()).flatten()
}

/// The guide for this request's model: local ones only. The big online ones
/// know how such jobs are done.
pub(crate) fn with(req: &localai::Request) -> Option<Skill> {
    if req.model.online { None } else { guide_for(&req.home, &localai::load_prefs(&req.home), &req.chat) }
}

/// How a guide goes with the question.
pub fn with_question(k: &Skill) -> String {
    format!("\n\n(From the app, not the person: a guide for this kind of job. Follow it where it fits what they ask; what they say themselves always wins over it. Don't mention the guide. In it, \u{201c}I\u{201d} is the person.)\n{}", k.body.trim())
}

/// What the answer's line of steps says.
pub fn note(k: &Skill) -> localai::ToolNote {
    localai::ToolNote { name: "guide".into(), words: format!("Used the guide \u{201c}{}\u{201d}", skills::title(&k.name)), ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai::Attachment;
    use std::collections::BTreeMap;

    fn guides() -> Vec<Skill> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs/usr/share/discovery/skills");
        // The image build compiles from a copy without the image's files.
        if !dir.parent().is_some_and(|p| p.is_dir()) {
            return Vec::new();
        }
        skills::read_dir(&dir, true)
    }

    /// Everyday ways of asking for each job, and asks that only sound like one.
    #[test]
    fn a_request_gets_the_guide_it_is_for() {
        let gs = guides();
        if gs.is_empty() {
            return eprintln!("no image files in this source copy; skipped");
        }
        let list = include_str!("localai_playbook_asks.txt");
        let (mut right, mut all, mut wrong) = (0, 0, Vec::new());
        let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
        for l in list.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let (want, ask) = l.split_once(": ").expect("name: ask");
            let (ask, file) = match ask.split_once(" @") { Some((a, f)) => (a, f), None => (ask, "") };
            let mut m = Msg::ask(ask);
            if file == "long" {
                m.text = format!("{ask}\n\n{}", "The boats run all year and the harbor is open every day. ".repeat(12));
            } else if !file.is_empty() {
                m.attachments.push(Attachment { name: file.into(), ..Default::default() });
            }
            let got = pick(&gs, &m).map_or("none", |k| k.name.as_str());
            *seen.entry(want).or_default() += 1;
            all += 1;
            if got == want { right += 1 } else { wrong.push(format!("{ask}: {got}, not {want}")) }
        }
        println!("{right} of {all}\n{}", wrong.join("\n"));
        for g in &gs {
            assert!(g.fits.is_empty() || seen.contains_key(g.name.as_str()), "no ask for {}", g.name);
        }
        assert!(wrong.is_empty());
    }

    /// Their own skill, a switch, an answer to what was asked back, a spoken
    /// chat: who gets a guide, and whose version of it.
    #[test]
    fn the_person_comes_before_the_playbook() {
        if guides().is_empty() {
            return;
        }
        std::env::set_var("DISCOVERY_SKILLS_DIR", Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs/usr/share/discovery/skills"));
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
        // A skill of their own that is called for comes first.
        skills::save(&h, "our-vacation", "When we go away.", "1. Ask my sister.").unwrap();
        assert_eq!(name(&p, &chat(&[("Plan our vacation in Portugal, our way", true)])), "");
        p.skills_off.push("plan-a-trip".into());
        assert_eq!(name(&p, &c), "");
        let _ = std::fs::remove_dir_all(&h);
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
