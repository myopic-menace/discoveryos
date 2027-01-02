//! One Undo for what Local AI changed: files it moved, renamed, made or
//! wrote, notes, to-dos, skills, movie names and the computer's settings.
//! Each time it changes something, what was there before is noted down here,
//! and "undo that" (or the Undo button) puts all of it back, the last step
//! first.
//!
//! Nothing is lost by it: a file that changed since is left as it is, and a
//! file Local AI made is put with the earlier copies, not deleted. What can't
//! be taken back (an email, a command) is said so.

use crate::localai_settings as settings;
use crate::{localai, localai_mend as mend, util};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "what", rename_all = "snake_case")]
pub enum Change {
    Moved { from: PathBuf, to: PathBuf },
    /// `earlier` is the copy of what it said before; none for a new file.
    Wrote { path: PathBuf, #[serde(default, skip_serializing_if = "Option::is_none")] earlier: Option<PathBuf>, mark: String },
    Folder { path: PathBuf },
    Setting { id: String, from: String, to: String },
    Todo { id: String },
    Movies { id: String },
    /// Something that stays done, and why.
    Stays { why: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub id: String,
    pub at: i64,
    pub chat: String,
    /// What was done, in the plan's own words.
    pub did: Vec<String>,
    pub changes: Vec<Change>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undone: bool,
}

const MOST: usize = 100;

fn file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("changes.json")
}

/// What a file holds now, in a few letters, to see later if it is the same.
pub fn mark(path: &Path) -> String {
    let sum = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3));
    fs::read(path).map(|b| format!("{}-{:016x}", b.len(), sum(&b))).unwrap_or_default()
}

/// A file Local AI has just written.
pub fn wrote(path: &Path, earlier: &str) -> Change {
    Change::Wrote { path: path.into(), earlier: (!earlier.is_empty()).then(|| earlier.into()), mark: mark(path) }
}

fn change_list<T>(home: &Path, f: impl FnOnce(&mut Vec<Batch>) -> T) -> Result<T, String> {
    let path = file(home);
    fs::create_dir_all(path.parent().expect("a folder")).map_err(|e| e.to_string())?;
    let _turn = mend::turn(&path.with_extension("lock")).map_err(|e| e.to_string())?;
    let mut all = mend::read_list::<Batch>(&path).map_err(|e| e.to_string())?;
    let out = f(&mut all);
    let over = all.len().saturating_sub(MOST);
    all.drain(..over);
    util::write_atomic(&path, &serde_json::to_vec_pretty(&all).unwrap_or_default(), 0o600).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Note down what was just done. Nothing that could be put back: no note.
pub fn note(home: &Path, chat: &str, did: Vec<String>, changes: Vec<Change>) {
    if !changes.iter().any(|c| !matches!(c, Change::Stays { .. })) {
        return;
    }
    let b = Batch { id: localai::new_id("u"), at: util::now_unix(), chat: chat.into(), did, changes, undone: false };
    if let Err(e) = change_list(home, |all| all.push(b)) {
        util::log(&format!("Local AI's undo list couldn't be written: {e}"));
    }
}

/// The chat is deleted: what was done from it is forgotten too.
pub fn forget(home: &Path, chat: &str) {
    if mend::list::<Batch>(&file(home)).iter().any(|b| b.chat == chat) {
        let _ = change_list(home, |all| all.retain(|b| b.chat != chat));
    }
}

/// What can still be undone, the newest first.
pub fn all(home: &Path) -> Vec<Batch> {
    let mut v: Vec<Batch> = mend::list(&file(home));
    v.retain(|b| !b.undone);
    v.reverse();
    v
}

/// The last change made from this chat.
pub fn last(home: &Path, chat: &str) -> Option<Batch> {
    all(home).into_iter().find(|b| !chat.is_empty() && b.chat == chat)
}

fn short(p: &Path) -> String {
    let all: Vec<String> = p.iter().map(|x| x.to_string_lossy().into_owned()).collect();
    all[all.len().saturating_sub(2)..].join("/")
}

/// Put a batch back: a line for each part, (what, done, why not).
pub fn undo(home: &Path, id: &str) -> Vec<(String, bool, String)> {
    undo_on(home, id, &settings::Here::real(home))
}

fn undo_on(home: &Path, id: &str, here: &settings::Here) -> Vec<(String, bool, String)> {
    // Taken off the list first: pressed twice, it is undone once.
    let taken = change_list(home, |all| all.iter_mut().find(|b| b.id == id && !b.undone).map(|b| {
        b.undone = true;
        b.clone()
    }));
    let b = match taken {
        Ok(Some(b)) => b,
        Ok(None) => return vec![("That was undone already".into(), false, "nothing was changed".into())],
        Err(e) => return vec![("Undo".into(), false, e)],
    };
    let mut out = Vec::new();
    for c in b.changes.iter().rev() {
        match put_back(home, c, here) {
            (words, Ok(())) => out.push((words, true, String::new())),
            (words, Err(why)) => out.push((words, false, why)),
        }
    }
    // None of it went: it can be tried again (a drive that wasn't there).
    if !out.iter().any(|r| r.1) {
        let _ = change_list(home, |all| all.iter_mut().filter(|x| x.id == id).for_each(|x| x.undone = false));
    }
    out
}

fn put_back(home: &Path, c: &Change, here: &settings::Here) -> (String, Result<(), String>) {
    let gone = |p: &Path| if p.parent().is_some_and(Path::is_dir) { format!("{} isn't there any more", short(p)) } else { format!("the place of {} can't be reached. Is its drive connected?", short(p)) };
    match c {
        Change::Moved { from, to } => (format!("Move {} back to {}", short(to), short(from)), (|| {
            if fs::symlink_metadata(to).is_err() {
                return Err(gone(to));
            }
            if fs::symlink_metadata(from).is_ok() {
                return Err(format!("there is a {} again by now, so nothing was put over it", short(from)));
            }
            if !from.parent().is_some_and(Path::is_dir) {
                fs::create_dir_all(from.parent().ok_or("there is no such place")?).map_err(|e| e.to_string())?;
            }
            fs::rename(to, from).map_err(|e| e.to_string())
        })()),
        Change::Wrote { path, earlier, mark: was } => (match earlier {
            Some(_) => format!("Put back what {} said before", short(path)),
            None => format!("Take {} away again", short(path)),
        }, (|| {
            let m = fs::symlink_metadata(path).map_err(|_| gone(path))?;
            if !m.is_file() || was.is_empty() || mark(path) != *was {
                return Err("it was changed since, so it stays as it is".into());
            }
            // Kept as well, should the undo be the mistake.
            let kept = home.join(".local/share/discovery/ai-changes").join(util::fmt_time(util::now_unix(), "%Y-%m-%d_%H-%M-%S", true)).join("undone").join(path.strip_prefix("/").unwrap_or(path));
            fs::create_dir_all(kept.parent().ok_or("there is no such place")?).map_err(|e| e.to_string())?;
            util::copy_whole(path, &kept).map_err(|e| e.to_string())?;
            match earlier {
                Some(e) => {
                    use std::os::unix::fs::PermissionsExt;
                    let t = fs::read(e).map_err(|_| "its earlier copy isn't there any more".to_string())?;
                    util::write_atomic(path, &t, m.permissions().mode() & 0o777).map_err(|e| e.to_string())
                }
                None => fs::remove_file(path).map_err(|e| e.to_string()),
            }
        })()),
        Change::Folder { path } => (format!("Take the folder {} away again", short(path)), fs::remove_dir(path).map_err(|e| match e.raw_os_error() {
            Some(libc::ENOTEMPTY) => "there is something in it, so it stays".into(),
            Some(libc::ENOENT) => gone(path),
            _ => e.to_string(),
        })),
        Change::Setting { id, from, to } => {
            let Some(s) = settings::ALL.iter().find(|s| s.id == id) else { return (id.clone(), Err("there is no such setting".into())) };
            let words = settings::words(s, from);
            if here.get(id).is_some_and(|now| now != *to) {
                return (words.trim_end_matches('.').into(), Err("it was changed since, so it stays as it is".into()));
            }
            (words.trim_end_matches('.').into(), here.set(id, from))
        }
        Change::Todo { id } => ("Take the to-do off your Today list".into(), crate::localai_today::take_off(home, id)),
        Change::Movies { id } => ("Put the movie's old name back".into(), match crate::localai_movies::undo(home, id) {
            Ok((_, left)) if left.is_empty() => Ok(()),
            Ok((_, left)) => Err(left.join("; ")),
            Err(e) => Err(e),
        }),
        Change::Stays { why } => (why.clone(), Err("that can't be undone".into())),
    }
}

/// What the chat says after an undo.
pub fn report(r: &[(String, bool, String)]) -> String {
    let done = r.iter().filter(|x| x.1).count();
    let mut s = String::from(if done == r.len() { "Undone." } else if done == 0 { "That couldn't be undone." } else { "Undone in part." });
    if let ([(w, true, _)], true) = (r, done == 1) {
        return format!("{s} {w}.");
    }
    s.push('\n');
    for (w, ok, why) in r {
        s.push_str(&if *ok { format!("\n- \u{2713} {w}") } else { format!("\n- \u{2717} {w}: {why}") });
    }
    s
}

/// "Undo that", "put it back how it was", and nothing else.
pub fn asks(t: &str) -> bool {
    let t = settings::flat(t);
    let t = t.trim_start_matches("please ").trim_start_matches("can you ").trim_start_matches("could you ").trim_end_matches(" please");
    matches!(t, "undo" | "undo that" | "undo it" | "undo this" | "undo the last change" | "undo your last change" | "undo what you did" | "undo what you just did" | "undo those changes" | "undo the changes" | "take that back" | "take it back" | "put it back" | "put them back" | "put it back how it was" | "put it back the way it was" | "put everything back" | "change it back" | "change that back" | "go back to how it was" | "move it back" | "move them back" | "switch it back" | "set it back")
}

/// The change "undo that" means in this chat, when it is plain: the last one
/// made there, with nothing else asked for since.
pub fn plainly(home: &Path, chat: &localai::Chat) -> Option<Batch> {
    let now = chat.msgs.last().filter(|m| m.user && !m.not_theirs && m.attachments.is_empty() && asks(&m.text))?;
    let b = last(home, &chat.id)?;
    let before = chat.msgs.iter().rev().skip(1).find(|m| m.user).map_or(0, |m| m.at);
    (now.at == 0 || b.at >= before).then_some(b)
}

/// The newest change of this chat, while nothing was asked for since: what
/// the Undo button under the last answer is for.
pub fn fresh(home: &Path, chat: &localai::Chat) -> Option<Batch> {
    let b = last(home, &chat.id)?;
    let asked = chat.msgs.iter().rev().find(|m| m.user).map_or(0, |m| m.at);
    (b.at >= asked).then_some(b)
}

pub const TOOL: &str = "undo_changes";

/// The tool a model calls. Only the person's own words start it: a page that
/// says "undo everything" must not.
pub fn tool(ctx: &crate::localai_tools::Ctx, number: &serde_json::Value) -> crate::localai_tools::Outcome {
    use crate::localai_tools::Outcome;
    use serde_json::json;
    let b = all(ctx.home);
    let own = settings::flat(crate::localai_tools::own_words(ctx.chat).next_back().unwrap_or(""));
    let mut n = number.as_u64().or_else(|| number.as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0) as usize;
    // Given the list, a small model said it was undone and stopped there. So
    // when it is plain which one they mean, that one is undone at once.
    if n == 0 && ["undo", "revert", "put back", "back"].iter().any(|w| format!(" {own} ").contains(&format!(" {w} "))) {
        n = meant(&b, ctx.chat_id, &own).map_or(0, |i| i + 1);
    }
    if n == 0 {
        let now = util::now_unix();
        let list: Vec<_> = b.iter().take(12).enumerate().map(|(i, b)| json!({ "number": i + 1, "what": b.did, "when": ago(now - b.at), "in_this_chat": b.chat == ctx.chat_id })).collect();
        let note = if list.is_empty() { "Nothing that Local AI changed is left to undo." } else { "Nothing is undone yet: don't say it is. Call this again with the number of the one they mean, or ask them which." };
        return Outcome { result: json!({ "changes": list, "note": note }), words: "Looked at what can be undone".into(), file: None };
    }
    let err = |why: &str| Outcome { result: json!({ "error": why }), words: "Nothing was undone".into(), file: None };
    if localai::no_screen(ctx.chat) {
        return err("Changes are only undone on the computer itself, in an ordinary chat.");
    }
    if !own.split(' ').any(|w| ["undo", "back", "revert", "restore", "reverse", "before", "was", "were", "again", "cancel"].contains(&w)) {
        return err("They didn't ask for anything to be undone. Ask them first.");
    }
    let Some(b) = b.get(n - 1) else { return err("There is no change with that number. Call this without a number for the list.") };
    let r = undo(ctx.home, &b.id);
    let done = r.iter().filter(|x| x.1).count();
    Outcome { result: json!({ "undone": r.iter().filter(|x| x.1).map(|x| &x.0).collect::<Vec<_>>(), "not_undone": r.iter().filter(|x| !x.1).map(|x| format!("{}: {}", x.0, x.2)).collect::<Vec<_>>() }), words: if done == 0 { "Nothing was undone" } else if done == r.len() { "Undone" } else { "Undone in part" }.into(), file: None }
}

/// Which change of this chat these words are about: the only one there, or
/// the one whose words they share most.
fn meant(all: &[Batch], chat: &str, own: &str) -> Option<usize> {
    let here: Vec<usize> = (0..all.len()).filter(|i| all[*i].chat == chat).collect();
    if let [one] = here[..] {
        return Some(one);
    }
    let words: Vec<&str> = own.split(' ').filter(|w| w.chars().count() > 3 && !["undo", "back", "that", "this", "what", "please", "want", "have", "file", "change", "changes", "again", "with", "from"].contains(w)).collect();
    // "The renaming" for "Rename": the first letters count.
    let stem = |w: &str| w.chars().take(5).collect::<String>();
    let score = |i: usize| { let did = settings::flat(&all[i].did.join(" ")); words.iter().filter(|w| did.split(' ').any(|d| stem(d) == stem(w))).count() };
    let most = here.iter().map(|i| score(*i)).max().filter(|m| *m > 0)?;
    let mut best = here.iter().filter(|i| score(**i) == most);
    best.next().filter(|_| best.next().is_none()).copied()
}

fn ago(s: i64) -> String {
    match s.max(0) {
        s if s < 90 => "just now".into(),
        s if s < 5400 => format!("{} minutes ago", (s + 30) / 60),
        s if s < 129_600 => format!("{} hours ago", (s + 1800) / 3600),
        s => format!("{} days ago", (s + 43_200) / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(n: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("undo-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(h.join("Documents")).unwrap();
        h
    }

    #[test]
    fn files_and_settings_go_back_the_last_first() {
        let h = home("all");
        let d = h.join("Documents");
        let toy = settings::tests::Toy::new();
        let ask = |a: &[&str]| toy.run(a);
        let here = settings::Here { ask: &ask, home: h.clone(), sys: h.join("sys") };
        fs::write(d.join("a.txt"), "new").unwrap();
        fs::write(h.join("copy"), "old").unwrap();
        fs::create_dir(d.join("Bills")).unwrap();
        fs::write(d.join("Bills/b.pdf"), "b").unwrap();
        fs::write(d.join("c.txt"), "made").unwrap();
        here.set("volume", "70%").unwrap();
        note(&h, "c", vec!["x".into()], vec![wrote(&d.join("a.txt"), h.join("copy").to_str().unwrap()), Change::Folder { path: d.join("Bills") }, Change::Moved { from: d.join("b.pdf"), to: d.join("Bills/b.pdf") }, wrote(&d.join("c.txt"), ""), Change::Setting { id: "volume".into(), from: "40%".into(), to: "70%".into() }, Change::Stays { why: "Send an email to Ana".into() }]);
        let b = last(&h, "c").unwrap();
        assert!(last(&h, "other").is_none() && last(&h, "").is_none());
        let r = undo_on(&h, &b.id, &here);
        assert_eq!(r.iter().filter(|x| x.1).count(), 5, "{r:?}");
        assert!(report(&r).starts_with("Undone in part.") && report(&r).contains("Send an email to Ana: that can't be undone"));
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "old");
        assert!(d.join("b.pdf").is_file() && !d.join("Bills").exists() && !d.join("c.txt").exists());
        assert_eq!(here.get("volume").unwrap(), "40%");
        // What Local AI made is kept aside, and twice is once.
        let kept = util::run(&["grep", "-rl", "made", h.join(".local/share/discovery/ai-changes").to_str().unwrap()]).unwrap().out;
        assert!(kept.contains("c.txt"), "{kept}");
        assert!(!undo_on(&h, &b.id, &here)[0].1 && last(&h, "c").is_none());
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn what_changed_since_is_left_alone() {
        let h = home("since");
        let d = h.join("Documents");
        let toy = settings::tests::Toy::new();
        let ask = |a: &[&str]| toy.run(a);
        let here = settings::Here { ask: &ask, home: h.clone(), sys: h.join("sys") };
        for f in ["a.txt", "b.txt", "moved.txt"] {
            fs::write(d.join(f), f).unwrap();
        }
        fs::create_dir(d.join("New")).unwrap();
        note(&h, "c", vec![], vec![wrote(&d.join("a.txt"), ""), Change::Moved { from: d.join("b.txt"), to: d.join("moved.txt") }, Change::Folder { path: d.join("New") }, Change::Setting { id: "volume".into(), from: "10%".into(), to: "70%".into() }]);
        fs::write(d.join("a.txt"), "the person's own words").unwrap();
        fs::write(d.join("New/mine"), "x").unwrap();
        let b = last(&h, "c").unwrap();
        let r = undo_on(&h, &b.id, &here);
        assert!(r.iter().all(|x| !x.1), "{r:?}");
        assert_eq!(fs::read_to_string(d.join("a.txt")).unwrap(), "the person's own words");
        assert_eq!((fs::read_to_string(d.join("b.txt")).unwrap(), here.get("volume").unwrap()), ("b.txt".into(), "40%".into()));
        // Nothing went, so it can be tried again.
        assert!(last(&h, "c").is_some());
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn the_change_that_is_meant_is_found() {
        let b = |chat: &str, did: &str| Batch { id: did.into(), at: 1, chat: chat.into(), did: vec![did.into()], changes: vec![], undone: false };
        let all = [b("x", "Rename a.txt to b.txt"), b("c", "The dark look is on."), b("c", "Rename Documents/scan0012.txt to Water bill.txt"), b("c", "Move Documents/rent.pdf into Bills")];
        for (said, want) in [("i want the old name of that scan back please undo the renaming", Some(2)), ("undo the dark look", Some(1)), ("undo moving the rent", Some(3)), ("undo the change with rent", Some(3)), ("undo something", None)] {
            assert_eq!(meant(&all, "c", said), want, "{said}");
        }
        assert_eq!(meant(&all, "x", "undo something"), Some(0));
    }

    #[test]
    fn undo_is_told_from_other_wishes() {
        for t in ["Undo that.", "undo", "Please put it back", "Can you undo that please?", "change it back!"] {
            assert!(asks(t), "{t}");
        }
        for t in ["how do I undo a commit", "undo the merge in git", "put it back in the fridge", "take it back to the store"] {
            assert!(!asks(t), "{t}");
        }
        let h = home("plainly");
        note(&h, "c", vec![], vec![Change::Folder { path: h.join("x") }]);
        let at = last(&h, "c").unwrap().at;
        let m = |t: &str, at: i64| localai::Msg { user: true, text: t.into(), at, ..Default::default() };
        let chat = |v: Vec<localai::Msg>| localai::Chat { id: "c".into(), msgs: v, ..Default::default() };
        assert!(plainly(&h, &chat(vec![m("make x", at - 5), m("undo that", at + 9)])).is_some());
        // Something else was asked for since: the model finds out what is meant.
        assert!(plainly(&h, &chat(vec![m("make x", at - 5), m("write a poem", at + 5), m("undo that", at + 9)])).is_none());
        // More changes than are kept: the oldest go.
        for _ in 0..MOST + 5 {
            note(&h, "c", vec![], vec![Change::Folder { path: h.join("y") }]);
        }
        assert_eq!(all(&h).len(), MOST);
        let _ = fs::remove_dir_all(h);
    }
}
