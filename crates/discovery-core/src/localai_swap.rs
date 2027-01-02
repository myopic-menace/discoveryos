//! One word changed in every file of a folder: a club's new name, a new
//! phone number. The app finds the files and changes only those words; a
//! model that wrote each file out anew got lost at the second one.

use crate::ai::{Guard, Settings};
use crate::localai_actions::{self as actions, Plan, Step};
use crate::localai_tools::{Ctx, Outcome};
use crate::localai_word::Word;
use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const TOOL: &str = "change_in_files";
/// A plan's step of this kind. Not in ACTIONS: a model can't put it there.
pub const STEP: &str = "change_words";

const MOST: usize = 60;
const TEXT: [&str; 20] = ["txt", "md", "markdown", "csv", "tsv", "html", "htm", "json", "ics", "vcf", "srt", "tex", "ini", "yaml", "yml", "toml", "conf", "css", "xml", "org"];

fn asks(t: &str) -> bool {
    let q = t.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    has(&["all the files", "all files", "every file", "all my files", "all of the files", "each file", "all the documents", "all documents", "every document", "all my documents", "all the letters", "all my notes", "every note", "all the notes", "everywhere in"])
        && has(&["change", "replace", "instead of", "now called", "swap", "update", "correct", "new name", "new number", "new address"])
        && !has(&["file name", "filename", "rename the files", "rename all", "rename every", "extension"])
}

pub fn offered(ctx: &Ctx) -> bool {
    !ctx.chat_id.is_empty() && ctx.chat.msgs.iter().rev().filter(|m| m.user).take(2).any(|m| asks(&m.text))
}

pub fn hint(ask: &str) -> Option<String> {
    asks(ask).then(|| format!("(From the app, not the person: to change the same words in many files, call {TOOL} once with the folder, the old words in find and the new ones in replace. The app finds the files itself and lays the plan out; don't read or write them one by one.)"))
}

pub fn describe() -> (&'static str, Value) {
    let s = |d: &str| json!({ "type": "string", "description": d });
    ("Change the same words in all files of a folder (text files and Word documents): a new name, number or address. The app finds every place and lays out a plan; the person presses Do it.", json!({
        "type": "object",
        "properties": { "folder": s("The folder, like Documents/Club"), "find": s("The old words, as they stand in the files"), "replace": s("The new words") },
        "required": ["folder", "find", "replace"]
    }))
}

/// Every place where these words stand by themselves, not inside another one.
fn swapped(t: &str, find: &str, new: &str) -> (String, usize) {
    let edge = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
    let (starts, ends) = (find.starts_with(char::is_alphanumeric), find.ends_with(char::is_alphanumeric));
    let (mut out, mut from, mut n) = (String::with_capacity(t.len()), 0, 0);
    while let Some(i) = t[from..].find(find).map(|i| i + from) {
        let to = i + find.len();
        let alone = (!starts || edge(t[..i].chars().next_back())) && (!ends || edge(t[to..].chars().next()));
        out.push_str(&t[from..i]);
        out.push_str(if alone { new } else { find });
        n += usize::from(alone);
        from = to;
    }
    out.push_str(&t[from..]);
    (out, n)
}

/// As it is given, and the same in capitals, as a headline has it.
fn ways(find: &str, new: &str) -> Vec<(String, String)> {
    let mut w = vec![(find.to_string(), new.to_string())];
    if find.to_uppercase() != find && find.chars().filter(|c| c.is_alphabetic()).count() > 3 {
        w.push((find.to_uppercase(), new.to_uppercase()));
    }
    w
}

/// A file with its words changed, and in how many places. None: nothing in
/// it, or a kind that can't be changed this way.
fn changed(name: &str, b: &[u8], find: &str, new: &str) -> Option<(Vec<u8>, usize)> {
    let mut n = 0;
    if name.to_lowercase().ends_with(".docx") {
        let mut w = Word::open(b)?;
        for (f, r) in ways(find, new) {
            let t = w.text();
            let here = swapped(&t, &f, &r).1;
            // Inside other words too: that needs somebody to look.
            if here == 0 || here != t.matches(f.as_str()).count() {
                continue;
            }
            w.change(&f, &r, true).ok()?;
            n += here;
        }
        return (n > 0).then(|| (w.bytes(), n));
    }
    let mut t = std::str::from_utf8(b).ok().filter(|t| !t.contains('\0'))?.to_string();
    for (f, r) in ways(find, new) {
        let (s, k) = swapped(&t, &f, &r);
        t = s;
        n += k;
    }
    (n > 0).then(|| (t.into_bytes(), n))
}

fn files(dir: &Path, out: &mut Vec<PathBuf>, deep: usize) {
    let mut all: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(['.', '~']));
        if hidden || out.len() > 5_000 || p.is_symlink() {
            continue;
        }
        if p.is_dir() {
            if deep < 8 { files(&p, out, deep + 1) }
        } else {
            out.push(p);
        }
    }
}

pub fn tool(ctx: &Ctx, v: &Value) -> Outcome {
    let err = |e: String| Outcome { result: json!({ "error": e }), words: "Couldn't lay that out".into(), file: None };
    let t = |k: &str| v[k].as_str().unwrap_or("").trim().to_string();
    let (folder, find, new) = (t("folder"), t("find"), t("replace"));
    if find.chars().count() < 2 || find == new || find.contains('\n') || new.contains('\n') {
        return err("find is what stands in the files now and replace what should, each on one line.".into());
    }
    let g = Guard::new(&Settings::for_user(ctx.home), ctx.home);
    let dir = match g.existing(&folder, ctx.home) {
        Ok(d) => d,
        Err(e) => return err(e),
    };
    let mut all = Vec::new();
    if dir.is_dir() { files(&dir, &mut all, 0) } else { all.push(dir.clone()) }
    let (mut steps, mut told, mut closed, mut others) = (Vec::new(), Vec::new(), None, Vec::new());
    for p in all {
        if ctx.stop.load(std::sync::atomic::Ordering::Relaxed) {
            return err("stopped".into());
        }
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
        if ext != "docx" && !TEXT.contains(&ext.as_str()) {
            if ["pdf", "xlsx", "odt", "pptx", "doc", "ods"].contains(&ext.as_str()) && others.len() < 12 {
                others.push(name);
            }
            continue;
        }
        let path = p.display().to_string();
        if g.existing(&path, ctx.home).is_err() || fs::metadata(&p).map_or(true, |m| m.len() > 20_000_000) {
            continue;
        }
        let Some((_, n)) = fs::read(&p).ok().and_then(|b| changed(&name, &b, &find, &new)) else { continue };
        if let Err(e) = g.writable(&path, ctx.home) {
            closed.get_or_insert(e);
            continue;
        }
        told.push(json!({ "file": name, "places": n }));
        steps.push(Step { action: STEP.into(), path, subject: find.clone(), text: new.clone(), ..Default::default() });
    }
    if steps.is_empty() {
        return err(closed.unwrap_or_else(|| format!("\u{201c}{find}\u{201d} isn't in any text file or Word document of {folder}. Look at how it is written there.{}", if others.is_empty() { String::new() } else { format!(" These can't be changed this way: {}.", others.join(", ")) })));
    }
    if steps.len() > MOST {
        return err(format!("It is in {} files, and {MOST} is the most for one plan. Take one folder in it at a time.", steps.len()));
    }
    let n = steps.len();
    let plan = Plan { summary: format!("Change \u{201c}{find}\u{201d} to \u{201c}{new}\u{201d}"), steps, made: util::now_unix() };
    match actions::propose(ctx.home, ctx.chat_id, &plan) {
        Ok(()) => Outcome {
            result: json!({ "waiting_for_ok": true, "files": told, "not_looked_in": others, "note": "The plan shows under your answer with Do it and Not now. Nothing has been done yet: say so in one sentence, name the files that were not looked in if there are any, and stop." }),
            words: format!("Laid out a plan of {n} step{} for your OK", if n == 1 { "" } else { "s" }),
            file: None,
        },
        Err(e) => err(e.to_string()),
    }
}

/// Do it was pressed. The file as it is now, not as it was then.
pub fn carry_out(g: &Guard, home: &Path, s: &Step) -> Result<(PathBuf, String), String> {
    let p = g.writable(&s.path, home)?;
    let b = fs::read(&p).map_err(|e| e.to_string())?;
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (b, _) = changed(&name, &b, &s.subject, &s.text).ok_or("the words aren't in it any more")?;
    let kept = crate::ai::write_over(home, &p, &b)?;
    Ok((p, kept))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_words_themselves() {
        let (b, n) = changed("a.txt", "Ann came. Annual fee: ask Ann, or ANN.".as_bytes(), "Ann", "Eva").unwrap();
        assert_eq!((String::from_utf8(b).unwrap().as_str(), n), ("Eva came. Annual fee: ask Eva, or ANN.", 2));
        let (b, n) = changed("a.md", "# ELM STREET CLUB\nThe Elm Street Club.".as_bytes(), "Elm Street Club", "Riverside Club").unwrap();
        assert_eq!((String::from_utf8(b).unwrap().as_str(), n), ("# RIVERSIDE CLUB\nThe Riverside Club.", 2));
        assert!(changed("a.txt", b"nothing", "Ann", "Eva").is_none() && changed("a.txt", b"Ann\0", "Ann", "Eva").is_none());
    }

    #[test]
    fn asked_for_many_files_only() {
        for yes in ["Our club is now called Riverside. Change that in all the files in Documents/Club.", "Replace 555-0101 with 555-0202 in every file in Letters"] {
            assert!(asks(yes), "{yes}");
        }
        for no in ["Change the title of this file", "Rename all files in Photos to Lake 1, Lake 2", "List all the files in Documents"] {
            assert!(!asks(no), "{no}");
        }
    }
}
