//! Doing things for you, plan first (build 5.131): when Local AI is asked to
//! change something (write or tidy files in the folders you let it change,
//! send an email, add to your Today list, save a skill, add to an
//! Obsidian note), it doesn't do it straight away.
//! It lays the steps out in plain words, and one press of Do it carries out
//! the whole plan. Not now leaves everything as it was.
//!
//! The plan waits in a small file per chat; each step goes through the same
//! guards as everywhere else (only folders you let it change, earlier
//! contents kept for undo, mail only to the addresses in the plan).

use crate::localai;
use crate::localai_undo::{self as undo, Change};
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    /// write_file, make_folder, move, send_email, add_todo
    pub action: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub to: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subject: String,
    /// A file's contents, an email's text or a to-do.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub summary: String,
    pub steps: Vec<Step>,
    pub made: i64,
}

pub const ACTIONS: [&str; 9] = ["write_file", "make_folder", "move", "send_email", "add_todo", "save_skill", "add_to_note", "add_to_daily_note", "run_command"];

/// Can a spoken "go ahead" carry this out? Not what can't be taken back: a
/// word from the television would be enough.
pub fn by_word(p: &Plan) -> bool {
    p.steps.iter().all(|s| matches!(s.action.as_str(), "write_file" | "make_folder" | "move" | "add_todo" | "save_skill" | "add_to_note" | "add_to_daily_note" | crate::localai_swap::STEP))
}

/// Use a tool the person added. Not in ACTIONS: a model can't put it in a
/// plan itself, only a call to that tool becomes one.
pub const USE_TOOL: &str = "use_tool";

/// Give a movie file its clear name (localai_movies.rs). Not in ACTIONS
/// either: only the movie tidier lays these out.
pub const NAME_MOVIE: &str = "name_movie";

fn short(p: &str) -> String {
    let p = p.trim_end_matches('/');
    let mut parts: Vec<&str> = p.rsplit('/').take(2).collect();
    parts.reverse();
    parts.join("/")
}

/// One step in plain words, for the plan card. Letters that can't be seen,
/// or that turn the ones around them about, show as a mark.
pub fn words(s: &Step) -> String {
    plain_words(s).chars().map(|c| if hidden(c) { '\u{fffd}' } else { c }).collect()
}

/// A character that would make a line look other than it is.
pub fn hidden(c: char) -> bool {
    c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')
}

/// What a step holds that its line only names: shown under it, so that the
/// OK is for all of it.
pub fn inside(s: &Step) -> Option<&str> {
    matches!(s.action.as_str(), "send_email" | "save_skill" | "write_file" | "add_to_note" | "add_to_daily_note").then_some(s.text.trim()).filter(|t| !t.is_empty())
}

fn plain_words(s: &Step) -> String {
    match s.action.as_str() {
        "write_file" => {
            let n = s.text.split_whitespace().count();
            format!("{} {} ({n} word{})", if Path::new(&s.path).exists() { "Change" } else { "Make" }, short(&s.path), if n == 1 { "" } else { "s" })
        },
        "make_folder" => format!("Make the folder {}", short(&s.path)),
        "move" => {
            let same_folder = Path::new(&s.path).parent() == Path::new(&s.to).parent();
            if Path::new(&s.to).is_dir() || names_a_folder(s) {
                format!("Move {} into {}", short(&s.path), short(&s.to))
            } else if same_folder {
                format!("Rename {} to {}", short(&s.path), Path::new(&s.to).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            } else {
                format!("Move {} to {}", short(&s.path), short(&s.to))
            }
        }
        "send_email" => format!("Send an email to {}: \u{201c}{}\u{201d}", crate::localai_today::who(&s.to), s.subject),
        "add_todo" => format!("Add to Today: {}", s.text),
        "save_skill" => format!("{} the skill \u{201c}{}\u{201d}: {}", if s.to == THERE { "Change" } else { "Save" }, crate::localai_skills::title(&crate::localai_skills::tidy_name(&s.path)), s.subject),
        "add_to_note" => format!("Add to the note \u{201c}{}\u{201d}: {}", crate::localai_obsidian::note_name(Path::new(&s.path)), first_words(&s.text)),
        "add_to_daily_note" => format!("Add to today's daily note: {}", first_words(&s.text)),
        "run_command" => format!("Run the command `{}`", s.text.trim()),
        NAME_MOVIE => {
            let name = |p: &str| Path::new(p).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            format!("Name \u{201c}{}\u{201d} what is now \u{201c}{}\u{201d}", name(&s.to), name(&s.path))
        },
        crate::localai_fix::STEP => crate::localai_fix::words(s),
        crate::localai_swap::STEP => format!("Change \u{201c}{}\u{201d} to \u{201c}{}\u{201d} in {}", first_words(&s.subject), first_words(&s.text), short(&s.path)),
        crate::localai_direct::STEP => s.text.clone(),
        USE_TOOL => format!("Use {} with: {}", s.path.replace("__", ": ").replace('_', " "), s.text),
        other => format!("{other} (not something Local AI can do)"),
    }
}

/// "bill.pdf" to "Bills" or to "Bills/": into the folder, whether it's there
/// yet or not.
fn names_a_folder(s: &Step) -> bool {
    s.to.ends_with('/') || Path::new(&s.path).extension().is_some() && Path::new(&s.to).extension().is_none()
}

fn first_words(t: &str) -> String {
    let one = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= 80 { one } else { one.chars().take(78).collect::<String>() + "\u{2026}" }
}

/// A step called as if it were a tool of its own, as small models do
/// ("add_to_daily_note" with a text): the same thing as a plan of one step,
/// so it still waits for the OK (5.143).
pub fn as_plan(name: &str, args: &Value) -> Option<Value> {
    if !ACTIONS.contains(&name) || name == "run_command" {
        return None;
    }
    let mut step = if args.is_object() { args.clone() } else { json!({}) };
    step["action"] = json!(name);
    if step["text"].is_null() && step["content"].is_null() && step["body"].is_null() {
        if let Some(t) = ["line", "todo", "task", "note"].iter().find_map(|k| step[*k].as_str().filter(|_| *k != "note" || name != "add_to_note")) {
            step["text"] = json!(t);
        }
    }
    if step["path"].is_null() {
        if let Some(t) = ["note", "name", "folder", "file"].iter().find_map(|k| step[*k].as_str()) {
            step["path"] = json!(t);
        }
    }
    let mut plan = json!({ "steps": [step] });
    if let Ok(p) = from_args(&plan) {
        plan["summary"] = json!(words(&p.steps[0]));
    }
    Some(plan)
}

/// A list that a model sent as text, as JSON or the way Python writes it
/// (seen with Qwen 4: "[{'action': 'move', …}]").
fn listed(v: &Value) -> Vec<Value> {
    match v {
        Value::Array(l) => l.clone(),
        Value::Object(_) => vec![v.clone()],
        Value::String(t) => match serde_json::from_str::<Value>(t).or_else(|_| serde_json::from_str(&from_python(t))) {
            Ok(v) if !v.is_string() => listed(&v),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn from_python(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let (mut out, mut within, mut i) = (String::new(), None, 0);
    while i < c.len() {
        match (within, c[i]) {
            (None, q @ ('\'' | '"')) => {
                within = Some(q);
                out.push('"');
            }
            (Some(_), '\\') => {
                i += 1;
                match c.get(i) {
                    Some('\'') => out.push('\''),
                    Some(x) => out.extend(['\\', *x]),
                    None => {}
                }
            }
            // An apostrophe in a word ends nothing: 'Dana's list'.
            (Some(q), x) if x == q && c[i + 1..].iter().find(|x| !x.is_whitespace()).is_none_or(|x| matches!(x, ',' | ':' | ']' | '}')) => {
                within = None;
                out.push('"');
            }
            (Some(_), '"') => out.push_str("\\\""),
            (Some(_), '\n') => out.push_str("\\n"),
            (None, 'N') if c[i..].starts_with(&['N', 'o', 'n', 'e']) => {
                out.push_str("null");
                i += 3;
            }
            (_, x) => out.push(x),
        }
        i += 1;
    }
    out
}

#[test]
fn a_plan_sent_as_text_is_read() {
    let steps = json!([{ "action": "move", "path": "/a/Dana's list.txt", "to": "/a/b.txt" }, { "action": "write_file", "path": "/a/c", "text": "x\n\"y\"" }]);
    let python = "[{'action': 'move', 'path': '/a/Dana's list.txt', 'to': '/a/b.txt', 'text': None}, {'action': 'write_file', 'path': \"/a/c\", 'text': 'x\\n\"y\"'}]";
    for sent in [steps.clone(), json!(steps.to_string()), json!(python)] {
        let p = from_args(&json!({ "steps": sent })).unwrap();
        assert_eq!((p.steps.len(), p.steps[0].path.as_str(), p.steps[1].text.as_str()), (2, "/a/Dana's list.txt", "x\n\"y\""), "{sent}");
    }
    assert!(from_args(&json!({ "steps": "move the files" })).is_err() && from_args(&json!({})).is_err());
}

#[test]
fn a_folder_and_a_name_beside_it() {
    let path = |v: Value| from_args(&json!({ "steps": [v] })).unwrap().steps[0].path.clone();
    assert_eq!(path(json!({ "action": "write_file", "path": "Documents", "name": "plan.xlsx", "text": "x" })), "Documents/plan.xlsx");
    assert_eq!(path(json!({ "action": "write_file", "path": "Documents/plan.txt", "name": "plan.txt", "text": "x" })), "Documents/plan.txt");
    assert_eq!(path(json!({ "action": "write_file", "path": "Documents/Makefile", "name": "Makefile", "text": "x" })), "Documents/Makefile");
    assert_eq!(path(json!({ "action": "move", "path": "Documents/a", "name": "b", "to": "c" })), "Documents/a");
    let h = std::env::temp_dir().join(format!("plan-folder-{}", std::process::id()));
    fs::create_dir_all(h.join("Documents")).unwrap();
    let why = |p: &str| check(&h, &from_args(&json!({ "steps": [{ "action": "write_file", "path": h.join(p).display().to_string(), "text": "x" }] })).unwrap(), &|_| true).unwrap_err().0;
    assert!(why("Documents").contains("is a folder"), "{}", why("Documents"));
    assert!(why("Documents/plan.xlsx").contains("Call save_file"));
    fs::remove_dir_all(&h).unwrap();
}

/// Read the model's plan from the tool's arguments, or say what's wrong.
pub fn from_args(args: &Value) -> Result<Plan, String> {
    let summary = args["summary"].as_str().unwrap_or("").trim().to_string();
    let mut steps = Vec::new();
    for v in listed(&args["steps"]) {
        // Models say "content" or "body" as often as "text".
        let mut s = Step {
            action: v["action"].as_str().unwrap_or("").trim().into(),
            path: v["path"].as_str().or(v["from"].as_str()).or(v["to"].as_str().filter(|_| v["action"] == "write_file")).unwrap_or("").trim().into(),
            to: v["to"].as_str().unwrap_or("").trim().into(),
            subject: v["subject"].as_str().unwrap_or("").trim().into(),
            text: v["text"].as_str().or(v["content"].as_str()).or(v["body"].as_str()).unwrap_or("").into(),
        };
        // The folder in path and the file's name beside it.
        if let Some(n) = ["name", "filename", "file_name", "file"].iter().find_map(|k| v[*k].as_str()).map(str::trim).filter(|n| s.action == "write_file" && !n.is_empty() && !n.contains('/') && Path::new(&s.path).extension().is_none() && !s.path.ends_with(n)) {
            s.path = if s.path.is_empty() { n.into() } else { format!("{}/{n}", s.path.trim_end_matches('/')) };
        }
        if ["list_folder", "search_files", "read_file", "search_my_files", "shared_folders"].contains(&s.action.as_str()) {
            return Err(format!("{0} is a tool of its own, not a step. Call {0} now, and when you have what it says, send the plan with every step in it (for files, one move step each).", s.action));
        }
        if !ACTIONS.contains(&s.action.as_str()) {
            return Err(format!("\u{201c}{}\u{201d} isn't a step Local AI can do. It can: {}.", s.action, ACTIONS.join(", ")));
        }
        let need = |x: &str, what: &str| if x.trim().is_empty() { Err(format!("A {} step needs {what}.", s.action)) } else { Ok(()) };
        match s.action.as_str() {
            "write_file" => need(&s.path, "a path")?,
            "make_folder" => need(&s.path, "a path")?,
            "move" => {
                need(&s.path, "the path it moves from")?;
                need(&s.to, "the path it moves to (in to)")?;
            }
            "send_email" => {
                need(&s.to, "an address in to")?;
                need(&s.text, "the email's text")?;
            }
            "add_to_note" => {
                need(&s.path, "the note's name in path")?;
                need(&s.text, "what to add, in text")?;
            }
            "add_to_daily_note" => need(&s.text, "what to add, in text")?,
            "run_command" => need(&s.text, "the command, in text")?,
            "save_skill" => {
                need(&s.path, "a short name in path")?;
                need(&s.subject, "when to use it, in subject")?;
                need(&s.text, "the steps, in text")?;
            }
            _ => need(&s.text, "the to-do")?,
        }
        steps.push(s);
    }
    if steps.is_empty() {
        return Err("The plan has no steps.".into());
    }
    if steps.len() > 50 {
        return Err("That's more than 50 steps: split the job into smaller plans.".into());
    }
    Ok(Plan { summary, steps, made: util::now_unix() })
}

/// Would this plan work, as far as can be told before it is done? A card the
/// person says OK to and that then fails is worse than telling the model now,
/// while it can still put it right. `seen`: the files the model has read (or
/// was warned about) in this answer. Err(why, the file it has yet to see).
pub fn check(home: &Path, p: &Plan, seen: &dyn Fn(&Path) -> bool) -> Result<(), (String, Option<PathBuf>)> {
    let ai = crate::ai::Settings::for_user(home);
    let g = crate::ai::Guard::new(&ai, home);
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut coming: Vec<PathBuf> = Vec::new();
    // The first part of a path that isn't there yet must be one it may make.
    let may = |path: &str| -> Result<(), String> {
        let full = crate::ai::meant(home, path);
        let first = full.ancestors().take_while(|p| !p.exists()).last().unwrap_or(&full).to_path_buf();
        g.writable(&first.to_string_lossy(), home).map(|_| ()).map_err(|e| {
            // "Outside" alone made models drop the step, and the files it was
            // for stayed behind unsaid. So: where it may be instead.
            let from = p.steps.iter().filter(|s| s.action == "move").map(|s| crate::ai::meant(home, &s.path)).filter(|f| f.exists()).filter_map(|f| f.parent().map(Path::to_path_buf)).find(|d| g.writable(&d.join("x").to_string_lossy(), home).is_ok());
            let places: Vec<String> = ai.editable().iter().map(|f| crate::ai::under(home, f).display().to_string()).take(12).collect();
            if !e.contains("outside the folders") || places.is_empty() {
                return e;
            }
            let such = from.map(|d| format!(", for example {}", d.join(name(&first)).display())).unwrap_or_default();
            format!("{e} It has to be inside one of these: {}{such}. Nothing was laid out. Send the whole plan again with that put right, and leave none of the other steps out.", places.join(", "))
        })
    };
    for s in &p.steps {
        let full = crate::ai::meant(home, &s.path);
        match s.action.as_str() {
            "write_file" => {
                let ext = full.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                if ["docx", "doc", "odt", "pdf", "pptx", "ppt", "xlsx", "xls", "ods", "png", "jpg", "jpeg", "apk"].contains(&ext.as_str()) {
                    return Err((format!("write_file only makes plain text files, and {} would be broken. Nothing was laid out. Call save_file with the name {} and the whole text now: that makes a real .{ext} file and gives it to the person.", name(&full), name(&full)), None));
                }
                if full.is_dir() {
                    return Err((format!("{} is a folder, and write_file needs the whole path of a file in it, like {}/plan.txt. Nothing was laid out. Send the whole plan again with that put right.", short(&s.path), full.display()), None));
                }
                may(&s.path).map_err(|e| (e, None))?;
                if full.is_file() && !coming.contains(&full) && !seen(&full) && !keeps_all(&full, &s.text) {
                    return Err((format!("{} is there already, and write_file puts your text in place of everything in it.", name(&full)), Some(full)));
                }
                coming.push(full);
            }
            "make_folder" => {
                may(&s.path).map_err(|e| (e, None))?;
                coming.push(full);
            }
            "move" => {
                if !full.exists() && !coming.iter().any(|c| full.starts_with(c)) {
                    if let [one] = where_is(home, &ai.folders, &g, &name(&full)).as_slice() {
                        return Err((format!("Nothing is at {}, but {} is there. Nothing was laid out. Send the plan again with whole paths: that one in path, and in to the folder it goes into with the new name (for a new name alone, {}/ and the name).", short(&s.path), one.display(), one.parent().unwrap_or(one).display()), None));
                    }
                }
                may(&s.to).map_err(|e| (e, None))?;
                let made = coming.iter().any(|c| full.starts_with(c));
                if !made {
                    if !full.exists() {
                        let near: Vec<String> = full.parent().filter(|d| g.existing(&d.to_string_lossy(), home).is_ok()).and_then(|d| fs::read_dir(d).ok()).map(|l| l.flatten().filter(|e| g.existing(&e.path().to_string_lossy(), home).is_ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).take(40).collect()).unwrap_or_default();
                        return Err((format!("There is no {} there, so the plan can't work.{} Use list_folder to see what is there, then send the plan again.", short(&s.path), if near.is_empty() { String::new() } else { format!(" In that folder: {}.", near.join(", ")) }), None));
                    }
                    g.existing(&s.path, home).and_then(|_| g.writable(&s.path, home)).map_err(|e| (e, None))?;
                }
                coming.push(crate::ai::meant(home, &s.to));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Where in the shared folders a file or folder of this name is.
fn where_is(home: &Path, folders: &[String], g: &crate::ai::Guard, name: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut look: Vec<(PathBuf, u8)> = folders.iter().map(|f| (crate::ai::under(home, f), 0)).collect();
    let mut left = 5_000;
    while let Some((d, deep)) = look.pop() {
        for p in fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()) {
            left -= 1;
            if left == 0 {
                return found;
            }
            if p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name)) && !found.contains(&p) && g.existing(&p.to_string_lossy(), home).is_ok() {
                found.push(p.clone());
            }
            let hidden = p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
            if deep < 5 && !hidden && !p.is_symlink() && p.is_dir() {
                look.push((p, deep + 1));
            }
        }
    }
    found
}

/// The files in the shared folders that a guessed name may stand for (only
/// the text files it may change, for a change):
/// "packing-list.txt", when what is there is packing.txt.
pub fn meant_by(home: &Path, g: &crate::ai::Guard, guess: &Path, to_change: bool) -> Vec<PathBuf> {
    let words = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3 && !["list", "file", "notes", "note", "document", "text", "final", "new"].contains(w)).map(|w| w.trim_end_matches('s').to_string()).collect::<Vec<_>>();
    let want = words(guess);
    let mut look: Vec<(PathBuf, u8)> = g.roots().iter().map(|r| (r.clone(), 0)).collect();
    let (mut found, mut left) = (Vec::new(), 5_000);
    while let Some((d, deep)) = look.pop() {
        for p in fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()) {
            left -= 1;
            if left == 0 {
                return found;
            }
            if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) || p.is_symlink() {
                continue;
            }
            if p.is_dir() {
                if deep < 5 {
                    look.push((p, deep + 1));
                }
            } else if words(&p).iter().any(|w| want.contains(w)) && if to_change { p.extension().is_some_and(|e| ["txt", "md", "csv"].iter().any(|x| e.eq_ignore_ascii_case(x))) && g.writable(&p.to_string_lossy(), home).is_ok() } else { g.existing(&p.to_string_lossy(), home).is_ok() } {
                found.push(p);
            }
        }
    }
    found.sort();
    found
}

/// The one file with this very name but for its spaces, dashes and big
/// letters: "The_Salt_Road.pdf" for "The Salt Road.pdf".
pub fn same_but_written_otherwise(like: &[PathBuf], guess: &Path) -> Option<PathBuf> {
    let plain = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect::<String>()).unwrap_or_default();
    let mut same = like.iter().filter(|p| plain(p) == plain(guess));
    same.next().filter(|_| same.next().is_none()).cloned()
}

/// Is every line that is in a file also in its new text? Then it was known,
/// from earlier in the chat, and nothing of it can be lost.
fn keeps_all(file: &Path, new: &str) -> bool {
    let Some(now) = fs::metadata(file).ok().filter(|m| m.len() <= 200_000).and_then(|_| fs::read_to_string(file).ok()) else { return false };
    let mut left: Vec<&str> = new.lines().map(str::trim).collect();
    left.sort_unstable();
    now.lines().map(str::trim).filter(|l| !l.is_empty()).all(|l| left.binary_search(&l).is_ok())
}

/// How many lines a new text would take out of a file, when that can't be
/// what was asked: any at all when something is only to be added, or more
/// than half of them.
pub fn lines_lost(now: &str, new: &str, asked: &str) -> usize {
    let lines = |t: &str| t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let (old, new) = (lines(now), lines(new));
    let lost = old.iter().filter(|l| !new.contains(l)).count();
    let says = |ws: &[&str]| asked.split(|c: char| !c.is_alphanumeric()).any(|w| ws.contains(&w));
    let only_adds = says(&["add", "append"]) && !says(&["change", "replace", "remove", "delete", "rewrite", "fix", "correct", "take", "cross", "strike", "drop", "instead", "swap", "off", "without"]);
    if (only_adds && lost > 0) || lost * 2 > old.len() { lost } else { 0 }
}

/// Files of the kind asked for that a plan to move all of them leaves
/// behind. Small models put the first file in and stop.
pub fn left_out(home: &Path, p: &Plan, asked: &str, g: &crate::ai::Guard) -> Option<String> {
    let words: Vec<&str> = asked.split(|c: char| !c.is_alphanumeric()).collect();
    if !words.iter().any(|w| ["all", "every", "each"].contains(w)) {
        return None;
    }
    let ext = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let pictures = ["jpg", "jpeg", "png", "heic", "webp"];
    let says = |e: &str| words.iter().any(|w| w.trim_end_matches('s') == e || (pictures.contains(&e) && ["photo", "photos", "picture", "pictures", "image", "images"].contains(w)));
    let moved: Vec<PathBuf> = p.steps.iter().filter(|s| s.action == "move").map(|s| crate::ai::meant(home, &s.path)).collect();
    let one = moved.iter().find(|f| says(&ext(f)))?;
    let left: Vec<String> = fs::read_dir(one.parent()?).ok()?.flatten().map(|e| e.path()).filter(|f| f.is_file() && says(&ext(f)) && !moved.contains(f) && g.existing(&f.to_string_lossy(), home).is_ok()).filter_map(|f| Some(f.file_name()?.to_string_lossy().into_owned())).filter(|n| !n.starts_with('.')).take(40).collect();
    (!left.is_empty()).then(|| left.join(", "))
}

/// "My report", when there are two: the files that fit what was said just
/// as well as the one a plan picked.
pub fn just_as_well(home: &Path, p: &Plan, asked: &str, g: &crate::ai::Guard) -> Option<Vec<String>> {
    let split = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let said = split(asked);
    // These say which one.
    if ["all", "every", "each", "both", "newest", "latest", "last", "recent", "oldest", "first", "biggest", "largest", "smallest", "any", "files"].iter().any(|w| said.iter().any(|s| s == w)) {
        return None;
    }
    let named: Vec<PathBuf> = p.steps.iter().filter(|s| matches!(s.action.as_str(), "move" | "write_file")).map(|s| crate::ai::meant(home, &s.path)).filter(|f| f.is_file()).collect();
    let [one] = named.as_slice() else { return None };
    let stem = |f: &Path| f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let fits: Vec<String> = split(&stem(one)).into_iter().filter(|w| said.contains(w)).collect();
    if fits.is_empty() || fits.len() == split(&stem(one)).len() {
        return None;
    }
    let mut same: Vec<String> = fs::read_dir(one.parent()?).ok()?.flatten().map(|e| e.path()).filter(|f| f.is_file() && f.extension() == one.extension() && fits.iter().all(|w| split(&stem(f)).contains(w)) && g.existing(&f.to_string_lossy(), home).is_ok()).filter_map(|f| Some(f.file_name()?.to_string_lossy().into_owned())).collect();
    same.sort();
    (same.len() > 1 && same.len() <= 12).then_some(same)
}

fn plan_file(home: &Path, chat: &str) -> PathBuf {
    let safe: String = chat.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
    localai::data_dir(home).join("plans").join(format!("{safe}.json"))
}

/// In `to` of a skill to save: the person has one of this name, which changes.
const THERE: &str = "there";

/// A skill saved over one that is there: what it said before is kept where the
/// earlier copies of files are.
fn save_skill(home: &Path, s: &Step) -> Result<Vec<Change>, String> {
    use crate::localai_skills as skills;
    let mut earlier = String::new();
    if let Some(old) = skills::own(home, &s.path) {
        let to = home.join(".local/share/discovery/ai-changes").join(util::fmt_time(util::now_unix(), "%Y-%m-%d_%H-%M-%S", true)).join("skills").join(&old.name).join("SKILL.md");
        let made = to.exists() || to.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()) && util::copy_whole(&old.dir.join("SKILL.md"), &to).is_ok();
        if !made {
            return Err("its earlier steps couldn't be kept safe first, so nothing was changed".into());
        }
        earlier = to.display().to_string();
    }
    let dir = skills::save(home, &s.path, &s.subject, &s.text)?.dir;
    let wrote = undo::wrote(&dir.join("SKILL.md"), &earlier);
    Ok(if earlier.is_empty() { vec![Change::Folder { path: dir }, wrote] } else { vec![wrote] })
}

/// The plan with whole paths. Models write "~/Documents/list.txt" and
/// "Documents/list.txt" too: looked for as it stands, that is never there,
/// and the card said "Make" over a file it was about to change.
pub fn whole(home: &Path, p: &Plan) -> Plan {
    let full = |t: &str| {
        let mut f = crate::ai::meant(home, t).display().to_string();
        if t.ends_with('/') && !f.ends_with('/') {
            f.push('/');
        }
        f
    };
    let mut p = p.clone();
    for s in p.steps.iter_mut().filter(|s| matches!(s.action.as_str(), "write_file" | "make_folder" | "move")) {
        s.path = full(&s.path);
        if s.action == "move" {
            s.to = full(&s.to);
        }
    }
    for s in p.steps.iter_mut().filter(|s| s.action == "save_skill") {
        s.to = if crate::localai_skills::own(home, &s.path).is_some() { THERE.into() } else { String::new() };
    }
    p
}

pub fn propose(home: &Path, chat: &str, p: &Plan) -> util::Result<()> {
    let p = &whole(home, p);
    let f = plan_file(home, chat);
    // No two plans of a chat carry the same time: an OK is for one of them.
    let last = pending(home, chat).map_or(0, |old| old.made);
    let p = &Plan { made: p.made.max(last + 1), ..p.clone() };
    fs::create_dir_all(f.parent().expect("plans folder"))?;
    util::write_atomic(&f, serde_json::to_string_pretty(p).unwrap_or_default().as_bytes(), 0o600)
}

/// The plan waiting for the person's OK in this chat, if any.
pub fn pending(home: &Path, chat: &str) -> Option<Plan> {
    if chat.is_empty() {
        return None;
    }
    fs::read(plan_file(home, chat)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// Not now: the plan goes, nothing is done.
pub fn drop_plan(home: &Path, chat: &str) {
    let _ = fs::remove_file(plan_file(home, chat));
}

/// Make the folders a path needs that aren't there yet, each one only where
/// it may change things.
fn folders_to(g: &crate::ai::Guard, home: &Path, path: &str) -> Result<(), String> {
    let full = crate::ai::meant(home, path);
    let mut missing: Vec<&Path> = full.ancestors().skip(1).take_while(|p| !p.exists()).collect();
    missing.reverse();
    for m in missing {
        let p = g.writable(&m.to_string_lossy(), home)?;
        fs::create_dir(&p).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The folders on the way to this path that aren't there yet, the highest first.
fn not_there(path: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = path.ancestors().take_while(|p| !p.exists()).map(Path::to_path_buf).collect();
    v.reverse();
    v
}

/// Do it: every step in order. Each comes back as (words, done, why not).
/// `shown` is the plan the person said OK to: when a job in the background
/// has put another in its place since, nothing is done.
pub fn carry_out(home: &Path, chat: &str, shown: &Plan) -> Vec<(String, bool, String)> {
    let Some(p) = pending(home, chat) else { return Vec::new() };
    if p != *shown {
        return vec![(if shown.summary.is_empty() { "The plan".into() } else { shown.summary.clone() }, false, "another plan took its place in the meantime, so nothing was done. Look at the new one first.".into())];
    }
    drop_plan(home, chat);
    let ai = crate::ai::Settings::for_user(home);
    let g = crate::ai::Guard::new(&ai, home);
    let mut out = Vec::new();
    // What commands printed, shown under their step.
    let mut outputs: Vec<String> = Vec::new();
    // What to put back on "undo that" (localai_undo.rs).
    let (mut did, mut changes): (Vec<String>, Vec<Change>) = Default::default();
    for s in &p.steps {
        let w = words(s);
        let on_the_way = match s.action.as_str() {
            "write_file" | "make_folder" => not_there(&crate::ai::meant(home, &s.path)),
            "move" => not_there(&crate::ai::meant(home, &s.to)),
            _ => Vec::new(),
        };
        let mut new: Vec<Change> = Vec::new();
        let r: Result<(), String> = match s.action.as_str() {
            "write_file" => {
                let _ = folders_to(&g, home, &s.path);
                let (code, v) = crate::ai::handle(&g, home, "/write", &json!({ "path": s.path, "content": s.text }));
                if code == 200 {
                    new.push(undo::wrote(Path::new(v["path"].as_str().unwrap_or(&s.path)), v["earlier_copy"].as_str().unwrap_or("")));
                    Ok(())
                } else {
                    Err(v["error"].as_str().unwrap_or("it couldn't be saved").to_string())
                }
            }
            "make_folder" => folders_to(&g, home, &s.path).and_then(|_| g.writable(&s.path, home)).and_then(|p| fs::create_dir_all(&p).map_err(|e| e.to_string())),
            "move" => (|| {
                let from = g.existing(&s.path, home)?;
                // Moving takes something out of where it was: that place must be one it may change too.
                g.writable(&s.path, home)?;
                // A folder set to Never inside it would not be protected in its new place.
                if g.never().iter().any(|n| n.starts_with(&from)) {
                    return Err(format!("there is a folder inside {} that is kept from Local AI", short(&s.path)));
                }
                folders_to(&g, home, &s.to)?;
                let mut to = g.writable(&s.to, home)?;
                // "Move it to Bills" means into that folder, which is made when
                // it isn't there yet: the plan said "into Bills" (5.147).
                if names_a_folder(s) && !to.exists() {
                    fs::create_dir(&to).map_err(|e| e.to_string())?;
                }
                if to.is_dir() && to != from {
                    to = g.writable(&to.join(from.file_name().ok_or("that can't be moved")?).to_string_lossy(), home)?;
                }
                if to.exists() {
                    return Err(format!("{} is already there, so nothing was moved over it.", short(&s.to)));
                }
                fs::rename(&from, &to).map_err(|e| if e.raw_os_error() == Some(libc::EXDEV) { "the two places are on different drives; Local AI only moves within one drive".to_string() } else { e.to_string() })?;
                new.push(Change::Moved { from, to });
                Ok(())
            })(),
            "send_email" => {
                let acc = crate::localai_today::account(home);
                let subject = if s.subject.trim().is_empty() { "(no subject)".to_string() } else { s.subject.clone() };
                crate::localai_today::send(&acc, &crate::localai_today::Draft { to: s.to.clone(), subject, body: s.text.clone(), ..Default::default() })
            }
            "add_todo" => crate::localai_today::add_todo(home, &s.text).map(|i| new.push(Change::Todo { id: i.id })).map_err(|e| e.to_string()),
            "save_skill" => save_skill(home, s).map(|c| new.extend(c)),
            // "Copy it, then delete the first one": never the second without the first.
            "run_command" if out.iter().any(|r: &(String, bool, String)| !r.1) => Err("not run, because a step before it didn't work".into()),
            "run_command" => {
                if !localai::load_prefs(home).terminal {
                    Err("Run commands is switched off (Settings \u{203a} Tools)".to_string())
                } else if let Some(why) = crate::localai_shell::refused(&s.text) {
                    Err(why)
                } else {
                    let (ok, out) = crate::localai_computer::run_command(home, &s.text, crate::localai_computer::APPROVED_SECONDS, &std::sync::atomic::AtomicBool::new(false));
                    outputs.push(out.clone());
                    if ok { Ok(()) } else { Err(if out.trim().is_empty() { "the command failed".into() } else { format!("it failed:\n```\n{}\n```", out.trim()) }) }
                }
            }
            NAME_MOVIE => (|| {
                let from = g.existing(&s.path, home)?;
                g.writable(&s.path, home)?;
                g.writable(&s.to, home)?;
                let m = crate::localai_movies::look_at(&from).ok_or("it isn't a movie file any more")?;
                let to = Path::new(&s.to).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let id = format!("plan-{chat}-{}", p.made);
                crate::localai_movies::name_it(home, &id, &m, &to)?;
                // One undo takes back all the names of a plan.
                let c = Change::Movies { id };
                if !changes.contains(&c) {
                    new.push(c);
                }
                Ok(())
            })(),
            crate::localai_direct::STEP => crate::localai_direct::do_step(home, s).map(|c| new.extend(c)),
            crate::localai_swap::STEP => crate::localai_swap::carry_out(&g, home, s).map(|(p, kept)| new.push(undo::wrote(&p, &kept))),
            crate::localai_fix::STEP => crate::localai_fix::repair(home, s).map(|said| outputs.push(said)),
            USE_TOOL => match crate::localai_tools::extra_call(home, &s.path, &serde_json::from_str(&s.text).unwrap_or(json!({})), &std::sync::atomic::AtomicBool::new(false)) {
                Some(o) => o.result["error"].as_str().map_or(Ok(()), |e| Err(e.to_string())),
                None => Err("that tool isn't there any more".into()),
            },
            "add_to_note" => {
                let vs = crate::localai_obsidian::shared(home);
                crate::localai_obsidian::target(&vs, &s.path).and_then(|p| crate::localai_obsidian::add_to(home, &p, &s.text, None)).map(|c| new.extend(c))
            }
            "add_to_daily_note" => match crate::localai_obsidian::shared(home).first() {
                Some(v) => {
                    let (p, tpl) = crate::localai_obsidian::daily_path(v, util::now_unix());
                    crate::localai_obsidian::add_to(home, &p, &s.text, tpl.as_deref()).map(|c| new.extend(c))
                }
                None => Err("no Obsidian vault is shared with Local AI".into()),
            },
            _ => Err("not something Local AI can do".into()),
        };
        // Folders made for a step that failed are noted as well.
        changes.extend(on_the_way.into_iter().filter(|p| p.is_dir()).map(|path| Change::Folder { path }));
        if r.is_ok() {
            if matches!(s.action.as_str(), "send_email" | "run_command" | USE_TOOL | crate::localai_fix::STEP) {
                new.push(Change::Stays { why: w.clone() });
            }
            did.push(w.clone());
        }
        changes.append(&mut new);
        match r {
            Ok(()) if s.action == crate::localai_fix::STEP => {
                let said = outputs.pop().unwrap_or_default();
                out.push((if said.is_empty() { w } else { format!("{w}\n\n  {said}") }, true, String::new()))
            }
            Ok(()) if s.action == "run_command" => {
                let o = outputs.pop().unwrap_or_default();
                out.push((if o.trim().is_empty() { w } else { format!("{w}\n\n```\n{}\n```", o.trim()) }, true, String::new()))
            }
            Ok(()) => out.push((w, true, String::new())),
            Err(e) => out.push((w, false, e)),
        }
    }
    undo::note(home, chat, did, changes);
    out
}

/// The one file a carried out plan has just changed or made, with what is in
/// it now. "And put the raincoat first": models answered from memory that it
/// was done, or that the plan was waiting, and laid out none.
pub fn just_changed(home: &Path, said: &str) -> Option<(String, String)> {
    let mut all = said.lines().filter_map(|l| l.strip_prefix("- \u{2713} ").and_then(|l| l.strip_prefix("Change ").or_else(|| l.strip_prefix("Make "))).filter(|l| !l.starts_with("the folder ")).and_then(|l| l.rsplit_once(" (")).map(|(f, _)| f));
    let file = all.next().filter(|_| all.next().is_none())?;
    let g = crate::ai::Guard::new(&crate::ai::Settings::for_user(home), home);
    let there = g.writable(file, home).ok()?;
    let text = fs::read_to_string(there).ok().filter(|t| t.len() <= 4_000)?;
    Some((file.to_string(), text))
}

/// The report of a plan that was carried out, as the chat shows it.
pub fn report(results: &[(String, bool, String)]) -> String {
    let done = results.iter().filter(|r| r.1).count();
    let mut s = if done == results.len() { if done == 1 { "Done.\n".into() } else { format!("Done: all {done} steps.\n") } } else if results.len() == 1 { "That didn't work.\n".into() } else { format!("Done {done} of {} steps.\n", results.len()) };
    for (w, ok, why) in results {
        s.push_str(&if *ok { format!("\n- \u{2713} {w}") } else { format!("\n- \u{2717} {w}: {why}") });
    }
    if results.iter().any(|r| r.1 && r.0.starts_with("Name ")) {
        s.push_str("\n\nTo have the old names back: the + under the question box, Tidy movies, Undo.");
    }
    if results.iter().any(|r| r.1 && r.0.starts_with("Change")) {
        s.push_str("\n\nThe earlier copies of files that were changed are kept in `~/.local/share/discovery/ai-changes`, by day and time.");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_keeps_every_line_needs_no_second_look() {
        let f = std::env::temp_dir().join(format!("keeps-all-{}.txt", std::process::id()));
        fs::write(&f, "Tent\n  Raincoat\n\nMatches\n").unwrap();
        assert!(keeps_all(&f, "Raincoat\nTent\nMatches\nHeadlamp"));
        assert!(!keeps_all(&f, "Raincoat\nTent") && !keeps_all(&f, "") && !keeps_all(Path::new("/nonexistent"), "x"));
        let _ = fs::remove_file(&f);
    }

    fn do_it(h: &Path, chat: &str) -> Vec<(String, bool, String)> {
        carry_out(h, chat, &pending(h, chat).unwrap())
    }

    #[test]
    fn a_skill_that_is_there_is_changed_openly_and_kept() {
        let h = std::env::temp_dir().join(format!("actions-skill-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        let plan = |t: &str| Plan { steps: vec![Step { action: "save_skill".into(), path: "My letters".into(), subject: "When I write a letter.".into(), text: t.into(), ..Default::default() }], ..Default::default() };
        propose(&h, "c", &plan("1. Be short.")).unwrap();
        let first = report(&do_it(&h, "c"));
        assert!(first.contains("Save the skill") && !first.contains("ai-changes"), "{first}");
        propose(&h, "c", &plan("1. Be long.")).unwrap();
        assert!(words(&pending(&h, "c").unwrap().steps[0]).starts_with("Change the skill"));
        let then = report(&do_it(&h, "c"));
        assert!(then.contains("ai-changes"), "{then}");
        assert_eq!(crate::localai_skills::own(&h, "my-letters").unwrap().body, "1. Be long.");
        let kept = fs::read_dir(h.join(".local/share/discovery/ai-changes")).unwrap().flatten().next().unwrap().path().join("skills/my-letters/SKILL.md");
        assert!(fs::read_to_string(kept).unwrap().contains("Be short."));
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn the_report_says_where_the_earlier_copy_is() {
        let h = std::env::temp_dir().join(format!("actions-earlier-{}", std::process::id()));
        fs::create_dir_all(h.join("Documents")).unwrap();
        crate::ai::Settings { folders: vec!["Documents".into()], editable: Some(vec!["Documents".into()]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        fs::write(h.join("Documents/a.txt"), "old").unwrap();
        propose(&h, "c", &Plan { steps: vec![Step { action: "write_file".into(), path: "~/Documents/a.txt".into(), text: "new".into(), ..Default::default() }], ..Default::default() }).unwrap();
        // And the card said that there is a file already.
        assert_eq!(words(&pending(&h, "c").unwrap().steps[0]), "Change Documents/a.txt (1 word)");
        let r = report(&do_it(&h, "c"));
        let said = r.split('`').nth(1).and_then(|p| p.strip_prefix("~/")).unwrap_or_else(|| panic!("{r}"));
        let day = fs::read_dir(h.join(said)).unwrap().next().unwrap().unwrap().path();
        assert_eq!(fs::read_to_string(day.join(h.join("Documents/a.txt").strip_prefix("/").unwrap())).unwrap(), "old");
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn a_step_called_as_a_tool_becomes_a_plan() {
        let one = |name: &str, args: Value| from_args(&as_plan(name, &args).unwrap());
        let p = one("add_to_daily_note", json!({ "text": "called the plumber" })).unwrap();
        assert_eq!((p.steps.len(), p.steps[0].action.as_str(), p.steps[0].text.as_str()), (1, "add_to_daily_note", "called the plumber"));
        assert_eq!(p.summary, "Add to today's daily note: called the plumber");
        let p = one("add_to_note", json!({ "note": "Ferry", "text": "Bring snacks" })).unwrap();
        assert_eq!((p.steps[0].path.as_str(), p.steps[0].text.as_str()), ("Ferry", "Bring snacks"));
        assert!(one("add_todo", json!({ "task": "Buy tape" })).is_ok());
        assert!(one("move", json!({ "path": "/a" })).is_err());
        assert!(as_plan("run_command", &json!({ "text": "ls" })).is_none() && as_plan("save_file", &json!({})).is_none());
    }

    #[test]
    fn a_plan_that_cant_work_is_sent_back() {
        let h = std::env::temp_dir().join(format!("actions-check-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(h.join("Documents")).unwrap();
        fs::create_dir_all(h.join(".config/discovery")).unwrap();
        fs::write(h.join("Documents/list.txt"), "one\n").unwrap();
        crate::ai::Settings { folders: vec!["Documents".into()], editable: Some(vec!["Documents".into()]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        let check = |steps: Value, seen: bool| check(&h, &from_args(&json!({ "steps": steps })).unwrap(), &|_| seen);
        assert!(check(json!([{ "action": "write_file", "path": "~/Documents/a.docx", "text": "x" }]), true).unwrap_err().0.contains("save_file"));
        let e = check(json!([{ "action": "move", "path": "~/Documents/lst.txt", "to": "~/Documents/Old/" }]), true).unwrap_err().0;
        assert!(e.contains("no Documents/lst.txt") && e.contains("list.txt."), "{e}");
        fs::create_dir_all(h.join("Documents/Cabin photos")).unwrap();
        fs::write(h.join("Documents/Cabin photos/IMG_42.jpg"), "x").unwrap();
        let e = check(json!([{ "action": "move", "path": "IMG_42.jpg", "to": "porch.jpg" }]), true).unwrap_err().0;
        assert!(e.contains("Documents/Cabin photos/IMG_42.jpg is there"), "{e}");
        let add = json!([{ "action": "write_file", "path": "~/Documents/list.txt", "text": "two" }]);
        assert_eq!(check(add.clone(), false).unwrap_err().1, Some(h.join("Documents/list.txt")));
        assert!(check(add, true).is_ok());
        assert!(check(json!([{ "action": "write_file", "path": "/etc/x.txt", "text": "x" }]), true).is_err());
        // What a plan would lose or leave behind.
        assert_eq!(lines_lost("a\nb\nc\n", "d", "add d"), 3);
        assert_eq!(lines_lost("a\nb\nc\n", "a\nb\nc\nd", "add d"), 0);
        assert_eq!(lines_lost("a\nb\nc\n", "a\nb\n", "add d"), 1);
        assert_eq!(lines_lost("a\nb\nc\n", "a\nb\n", "take c out"), 0);
        for n in ["a.pdf", "b.pdf", "c.jpg"] {
            fs::write(h.join("Documents").join(n), "x").unwrap();
        }
        let g = crate::ai::Guard::new(&crate::ai::Settings::for_user(&h), &h);
        let one = from_args(&json!({ "steps": [{ "action": "move", "path": "/Documents/a.pdf", "to": "/Documents/P/" }] })).unwrap();
        assert_eq!(left_out(&h, &one, "move all the pdfs", &g).as_deref(), Some("b.pdf"));
        assert!(left_out(&h, &one, "move a.pdf", &g).is_none() && left_out(&h, &one, "move all the photos", &g).is_none());
        for n in ["report-spring.txt", "report-autumn.txt"] {
            fs::write(h.join("Documents").join(n), "x").unwrap();
        }
        let one = from_args(&json!({ "steps": [{ "action": "move", "path": "~/Documents/report-spring.txt", "to": "~/Documents/final-report.txt" }] })).unwrap();
        assert_eq!(just_as_well(&h, &one, "rename my report to final-report.txt", &g).unwrap(), ["report-autumn.txt", "report-spring.txt"]);
        assert!(just_as_well(&h, &one, "rename my spring report", &g).is_none() && just_as_well(&h, &one, "rename the newest report", &g).is_none());
        // Later steps may use what earlier ones make.
        assert_eq!(check(json!([{ "action": "make_folder", "path": "~/Documents/A/B" }, { "action": "write_file", "path": "~/Documents/A/n.txt", "text": "n" }, { "action": "move", "path": "~/Documents/A/n.txt", "to": "~/Documents/A/B" }, { "action": "add_todo", "text": "t" }]), false), Ok(()));
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn plans_are_checked_described_and_carried_out() {
        let h = std::env::temp_dir().join(format!("actions-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        let docs = h.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        fs::write(docs.join("old.txt"), "hi").unwrap();
        // Documents shared, and changes allowed.
        let s = crate::ai::Settings { folders: vec!["Documents".into()], editable: Some(vec!["Documents".into()]), ..Default::default() };
        fs::create_dir_all(h.join(".config/discovery")).unwrap();
        s.save(&h.join(".config/discovery/ai.json")).unwrap();
        let d = |p: &str| docs.join(p).display().to_string();
        assert!(from_args(&json!({ "steps": [{ "action": "delete", "path": "x" }] })).unwrap_err().contains("isn't a step"));
        assert!(from_args(&json!({ "steps": [] })).is_err());
        let p = from_args(&json!({ "summary": "Tidy", "steps": [
            { "action": "make_folder", "path": d("2026") },
            { "action": "move", "path": d("old.txt"), "to": d("2026") },
            { "action": "write_file", "path": d("2026/a/b/notes.md"), "content": "# Notes" },
            { "action": "move", "path": "/etc/hostname", "to": d("h") },
            { "action": "add_todo", "text": "Look at the 2026 folder" },
            { "action": "save_skill", "path": "Tidy Year", "subject": "When asked to tidy a year's files.", "text": "1. Make a folder for the year." }
        ] })).unwrap();
        assert_eq!(words(&p.steps[0]), "Make the folder Documents/2026");
        assert_eq!(words(&p.steps[1]), "Move Documents/old.txt into Documents/2026");
        propose(&h, "c1", &p).unwrap();
        assert_eq!(pending(&h, "c1").unwrap().steps.len(), 6);
        let r = do_it(&h, "c1");
        assert!(pending(&h, "c1").is_none());
        assert_eq!(r.iter().map(|x| x.1).collect::<Vec<_>>(), vec![true, true, true, false, true, true], "{r:?}");
        assert_eq!(crate::localai_skills::find(&h, "tidy-year").unwrap().body, "1. Make a folder for the year.");
        assert_eq!(fs::read_to_string(docs.join("2026/old.txt")).unwrap(), "hi");
        assert_eq!(fs::read_to_string(docs.join("2026/a/b/notes.md")).unwrap(), "# Notes");
        assert!(report(&r).starts_with("Done 5 of 6 steps."));
        assert_eq!(crate::localai_today::load(&h).waiting(), 1);
        // Into a folder that isn't there yet, as the plan says, never a file of that name.
        for (n, to) in [("bill.pdf", "Bills"), ("bill2.pdf", "Paid/2026/")] {
            fs::write(docs.join(n), "pdf").unwrap();
            let p = from_args(&json!({ "steps": [{ "action": "move", "path": d(n), "to": d(to) }] })).unwrap();
            assert!(words(&p.steps[0]).contains(" into "));
            propose(&h, "c3", &p).unwrap();
            let r = do_it(&h, "c3");
            assert!(r[0].1, "{r:?}");
            assert_eq!(fs::read_to_string(docs.join(to).join(n)).unwrap(), "pdf");
        }
        // An OK is for the plan that was on the screen, not for one that a
        // job in the background put in its place.
        let one = |t: &str| Plan { summary: t.into(), steps: vec![Step { action: "add_todo".into(), text: t.into(), ..Default::default() }], made: 7 };
        propose(&h, "c4", &one("mine")).unwrap();
        let shown = pending(&h, "c4").unwrap();
        propose(&h, "c4", &one("mine")).unwrap();
        let r = carry_out(&h, "c4", &shown);
        assert!(!r[0].1 && r[0].2.contains("another plan") && pending(&h, "c4").is_some_and(|p| p.made > shown.made));
        assert_eq!(words(&Step { action: "make_folder".into(), path: "/a/b\u{202e}c".into(), ..Default::default() }), "Make the folder a/b\u{fffd}c");
        // A command never runs after a step that didn't work.
        let p = from_args(&json!({ "steps": [{ "action": "move", "path": d("gone.txt"), "to": d("2026") }, { "action": "run_command", "text": "touch ran" }] })).unwrap();
        propose(&h, "c2", &p).unwrap();
        assert!(do_it(&h, "c2")[1].2.contains("step before") && !h.join("ran").exists());
        // "~/" is the home folder. A folder that holds a private one stays put.
        fs::create_dir_all(docs.join("Work/Private")).unwrap();
        crate::ai::Settings { never: vec!["Documents/Work/Private".into()], ..s }.save(&h.join(".config/discovery/ai.json")).unwrap();
        let p = from_args(&json!({ "steps": [{ "action": "write_file", "path": "~/Documents/New/a.md", "content": "a" }, { "action": "move", "path": "~/Documents/Work", "to": "~/Documents/Old" }] })).unwrap();
        propose(&h, "c3", &p).unwrap();
        let r = do_it(&h, "c3");
        assert!(r[0].1 && docs.join("New/a.md").is_file(), "{r:?}");
        assert!(!r[1].1 && r[1].2.contains("kept from Local AI") && docs.join("Work/Private").is_dir(), "{r:?}");
        let _ = fs::remove_dir_all(&h);
    }
}
