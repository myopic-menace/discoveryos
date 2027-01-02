//! Forge and its guides (localai_guides.rs): which working example goes with
//! a piece, and the ready files that go into the app.
//!
//! Ready files are kept beside the app's own code, in `ready/`, so an app
//! stays whole when the guide is removed or a newer one looks different. The
//! model is told of them and uses them; it doesn't get to see or write them.

use crate::localai_build::{self as build, Files, Kind, Project};
use crate::localai_guides::{self as guides, Guide, Guides};
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};

/// Most of a guide that goes with one piece.
const EXAMPLES: usize = 6_000;

fn dir(home: &Path, p: &Project) -> PathBuf {
    build::folder(home, &p.id).join("ready")
}

fn of(home: &Path, kind: Kind) -> Option<Guides> {
    guides::ready(home, match kind {
        Kind::Desktop | Kind::Android => Guide::Web,
        Kind::Cosmic => Guide::Cosmic,
        Kind::Native => Guide::Android,
        Kind::Own => return None,
    })
}

/// What goes with every question about an app that isn't planned yet.
pub(crate) fn basics(home: &Path, kind: Kind) -> String {
    of(home, kind).map(|g| g.basics()).unwrap_or_default()
}

/// The same for this app: as the guide was when it was begun, or nothing.
pub(crate) fn basics_of(home: &Path, p: &Project) -> String {
    if p.guided { util::read_opt(&dir(home, p).join("basics.md")).unwrap_or_default() } else { String::new() }
}

fn put(home: &Path, p: &mut Project, files: Vec<(String, PathBuf)>) -> Result<(), String> {
    for (n, from) in files {
        let to = dir(home, p).join("files").join(&n);
        // One that is in the app already stays as the app was made with it.
        if n.split('/').any(|x| x.is_empty() || x.starts_with('.')) || p.ready.contains(&n) && to.is_file() {
            continue;
        }
        let bad = |e: std::io::Error| format!("A file of the guide couldn't be copied: {e}");
        fs::create_dir_all(to.parent().unwrap_or(&to)).map_err(bad)?;
        util::copy_whole(&from, &to).map_err(|e| format!("A file of the guide couldn't be copied: {e}"))?;
        if !p.ready.contains(&n) {
            p.ready.push(n);
        }
    }
    Ok(())
}

/// A new app: does it go by the guide? Then its look goes in.
pub(crate) fn begin(home: &Path, p: &mut Project) -> Result<(), String> {
    let Some(g) = of(home, p.kind) else { return Ok(()) };
    let d = dir(home, p);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    util::write_atomic(&d.join("basics.md"), g.basics().as_bytes(), 0o600).map_err(|e| e.0)?;
    p.guided = true;
    put(home, p, g.files("look"))
}

/// The topics for a piece: what it is called and all it does. Many lines
/// together say a little of everything, so one of them has to ask for a topic
/// by itself. Half of 50 pieces of real plans got an example that had nothing
/// to do with them, and a small model follows it all the same.
fn picked(g: &Guides, kind: Kind, words: &str) -> Vec<guides::Topic> {
    let mut l = g.pick(words, EXAMPLES);
    let asks: Vec<String> = words.lines().flat_map(|w| g.pick(w, EXAMPLES)).map(|t| t.name).collect();
    l.retain(|t| asks.contains(&t.name));
    if kind.web() {
        let low = words.to_lowercase();
        let has = |w: &[&str]| w.iter().any(|w| low.contains(w));
        l.retain(|t| match t.name.as_str() {
            // From before `form` had lines to add and boxes that come and go:
            // 40 lines by hand for what is one line now.
            "many-rows" => false,
            // A box called Note is no journal.
            "notes" => has(&["journal", "diary", "diaries", "writ", "essay", "as they type", "saves itself"]),
            "tables" => has(&["csv", "spreadsheet", "excel", "file"]),
            _ => true,
        });
    }
    l
}

/// The examples for a piece, for the question that asks for it, and their
/// ready files put into the app.
pub(crate) fn examples(home: &Path, p: &mut Project, i: usize) -> Result<String, String> {
    let Some(g) = p.guided.then(|| of(home, p.kind)).flatten() else { return Ok(String::new()) };
    let it = &p.pieces[i];
    let words = format!("{}\n{}", it.title, it.does.join("\n"));
    let topics = picked(&g, p.kind, &words);
    let mut s = String::new();
    for t in &topics {
        put(home, p, g.files(&t.name))?;
        s.push_str(&format!("\n## {}\n{}\n", t.title, t.text));
    }
    if !s.is_empty() {
        s = format!("\nA WORKING EXAMPLE FROM ANOTHER APP that did something alike. Do it the same way, with this app's own names, words and data; nothing from it is in this app{}.\n{s}", if topics.iter().any(|t| !g.files(&t.name).is_empty()) { " but its ready pieces" } else { "" });
    }
    Ok(s)
}

/// What to do about what a compiler or a test said.
pub(crate) fn help(home: &Path, p: &Project, said: &str) -> String {
    p.guided.then(|| of(home, p.kind)).flatten().and_then(|g| g.for_error(said)).map(|t| format!("What helps with that: {}\n", t.text)).unwrap_or_default()
}

/// The ready files the app's own code can call, for the prompts.
pub(crate) fn named(p: &Project) -> String {
    let l: Vec<&str> = p.ready.iter().map(|s| s.as_str()).filter(|n| (n.ends_with(".js") || n.ends_with(".java")) && !n.ends_with("Parts.java")).collect();
    let pictures: Vec<&str> = p.ready.iter().filter_map(|n| n.strip_prefix("res/drawable/")?.strip_suffix(".xml")).collect();
    let mut s = if l.is_empty() { String::new() } else { format!("Ready pieces that are in the app already; use them, never write them again: {}.\n", l.join(", ")) };
    if !pictures.is_empty() {
        s.push_str(&format!("Also there, in res/drawable: {}.\n", pictures.join(", ")));
    }
    s
}

/// A ready file's text.
pub(crate) fn text(home: &Path, p: &Project, n: &str) -> Option<String> {
    if !p.ready.iter().any(|r| r == n) { return None }
    util::read_opt(&dir(home, p).join("files").join(n))
}

/// Into a folder that holds the app's own files, which win.
pub(crate) fn lay(home: &Path, p: &Project, f: &Files, to: &Path) -> Result<(), String> {
    for n in p.ready.iter().filter(|n| !f.contains_key(*n)) {
        let at = to.join(n);
        let bad = |e: std::io::Error| format!("The app's ready files couldn't be put in: {e}");
        fs::create_dir_all(at.parent().unwrap_or(to)).map_err(bad)?;
        fs::copy(dir(home, p).join("files").join(n), &at).map_err(bad)?;
        // Colors of the look that the app has written for itself as well:
        // Android builds nothing then, and the look is the one to hold.
        if let Some(place) = super::values_of(n) {
            let has = super::values(&fs::read_to_string(&at).map_err(bad)?);
            for (o, t) in f.iter().filter(|(o, _)| super::values_of(o) == Some(place)) {
                if let Some(t) = super::without_values(t, &has) {
                    util::write_atomic(&to.join(o), t.as_bytes(), 0o600).map_err(|e| e.0)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The packing list: "items" in every sentence, and nothing with lines
    /// to add in it.
    #[test]
    fn a_plain_list_gets_no_form_by_hand() {
        let web = Guides::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/forge/web"));
        let piece = "Core List\nOpens with the main list of items.\nShows items sorted by newest first.\nButton 'Add' opens a form to add a new item.\nButton 'Delete' removes an item.";
        assert!(web.pick(piece, EXAMPLES).iter().any(|t| t.name == "many-rows"), "then the filter can go");
        let left = picked(&web, Kind::Desktop, piece);
        assert!(!left.iter().any(|t| t.name == "many-rows"), "{:?}", left.iter().map(|t| &t.name).collect::<Vec<_>>());
        let names = |t: &str| picked(&web, Kind::Desktop, t).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert!(names("Save recipes\nA recipe has a name, a time to cook and a note.\nNot saved without a name.").iter().all(|n| n != "notes" && n != "timer"));
        assert_eq!(names("Journal\nWrites an entry for today that saves itself.\nShows older entries."), ["notes"]);
        assert_eq!(names("Knitting timer\nButton Start begins a stopwatch.\nButton Pause stops it."), ["timer"]);
    }

    #[test]
    fn ready_files_are_whole_after_a_power_cut() {
        let mut p = Project { id: "app-1".into(), ..Default::default() };
        util::power::cut(
            "guide",
            |m| fs::write(m.join("look.css"), vec![b'a'; 9000]).unwrap(),
            |m| put(m, &mut p, vec![("look.css".into(), m.join("look.css"))]).unwrap(),
            // One that is there is never copied again.
            |m| {
                let to = build::folder(m, "app-1").join("ready/files/look.css");
                assert!(!to.exists() || fs::metadata(to).unwrap().len() == 9000);
            },
        );
    }
}
