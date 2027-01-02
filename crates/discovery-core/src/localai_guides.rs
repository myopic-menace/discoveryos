//! Forge's guides: short, tested examples for the model that writes an app,
//! one guide for each kind of app. Each is a small add-on of its own
//! (localai_addons) that the person gets in Settings, and is written in
//! data/forge, where every example is built and used by a checker
//! (tools/try-*-guide.py). docs/FORGE-GUIDES.md says how to add to them.
//!
//! A local model has little room, so it never gets a guide whole: `basics` goes
//! with every question, `pick` finds the one or two topics that fit what is
//! asked, and `for_error` a few lines about what went wrong.

use crate::localai_addons::{self as addons, Addon, Part, Unpack};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// One guide for each kind of app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Guide {
    Web,
    Cosmic,
    Android,
}

pub const KEYS: [&str; 3] = ["guide-web", "guide-cosmic", "guide-android"];

/// The version in data/forge/VERSION, and what tools/pack-forge-guides.py says of it.
const VERSION: &str = "1";
const PACKED: [(&str, u64); 3] = [
    ("7d391f722d94f4d474c4ced8bc90e404a1d7d7bda0b213b3a86d5aabdcaf724d", 153_600),
    ("1463168e38d60ccf81ca760ffb2f920f9a50281dfb5fb095b5f11b14638b6e6d", 61_440),
    ("3d4e95835006dae8cbe0bab5e8cf2fe2ff52b7d32e5bf24ad69aeac62cf458ca", 358_400),
];

impl Guide {
    pub const ALL: [Guide; 3] = [Guide::Web, Guide::Cosmic, Guide::Android];

    /// Its key as an add-on.
    pub fn key(self) -> &'static str {
        KEYS[self as usize]
    }

    /// What it is for, for its card in Settings.
    pub fn about(self) -> &'static str {
        match self {
            Guide::Web => "Examples and ready pieces for web apps, in your Duskfall look: switches, lists you can drag, charts, a calendar, photos, music, notes, games.",
            Guide::Cosmic => "Small working examples for apps on this computer: side menus, questions, notes, a database, folders, spreadsheets, charts, games.",
            Guide::Android => "Working examples for Android apps, in your Duskfall look: pages, reminders, widgets, photos, music, health, backups, games.",
        }
    }
}

/// The guide with this key, for Get in Settings.
pub fn addon(key: &str) -> Option<Addon> {
    let g = Guide::ALL.into_iter().find(|g| g.key() == key)?;
    let (short, name) = match g {
        Guide::Web => ("web", "Guide for web apps"),
        Guide::Cosmic => ("cosmic", "Guide for COSMIC apps"),
        Guide::Android => ("android", "Guide for Android apps"),
    };
    let (sha256, bytes) = PACKED[g as usize];
    let url = format!("https://github.com/myopic-menace/discoveryos/releases/download/forge-guides-{VERSION}/forge-guide-{short}.tar");
    Some(Addon { key: g.key(), name, parts: vec![Part { url, sha256, bytes, unpack: Unpack::Merge { into: "guide", strip: 0, keep: &[], skip: &[] } }], ..Default::default() })
}

/// Is all of it there, in the version this build uses?
pub fn whole(d: &Path, key: &str) -> bool {
    addon(key).is_some_and(|a| addons::left_in(d, &a) == 0) && d.join("guide/basics.md").exists()
}

/// One need and how to do it, with a working example.
#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub name: String,
    pub title: String,
    pub text: String,
}

/// A guide that is on this computer.
#[derive(Debug, Clone)]
pub struct Guides {
    root: PathBuf,
    topics: Vec<(Topic, HashMap<String, f32>)>,
}

/// The guide, or None unless the person got it.
pub fn ready(home: &Path, guide: Guide) -> Option<Guides> {
    addons::ready(home, guide.key()).then(|| Guides::open(&addons::dir(home, guide.key()).join("guide")))
}

impl Guides {
    pub(crate) fn open(root: &Path) -> Guides {
        let mut topics: Vec<(Topic, HashMap<String, f32>)> = fs::read_dir(root.join("topics"))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().strip_suffix(".md")?.to_string();
                let file = fs::read_to_string(e.path()).ok()?;
                let (head, text) = file.strip_prefix("---\n")?.split_once("\n---\n")?;
                let line = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim();
                let mut words = HashMap::new();
                // What it is picked by weighs more than what its title happens
                // to say. A word with a * is enough alone.
                let (when, title) = (line("when:"), line("title:"));
                let strong: String = when.split(',').filter(|w| w.trim().ends_with('*')).collect::<Vec<_>>().join(" ");
                for (from, weight) in [(title, 1.0), (when, 2.0), (strong.as_str(), 4.0)] {
                    for w in stems(from) {
                        let had = words.entry(w).or_insert(0.0_f32);
                        *had = had.max(weight);
                    }
                }
                Some((Topic { name, title: line("title:").into(), text: text.trim().into() }, words))
            })
            .collect();
        topics.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        Guides { root: root.into(), topics }
    }

    /// Goes with every question about this kind of app, after the kit's own how-to.
    pub fn basics(&self) -> String {
        fs::read_to_string(self.root.join("basics.md")).unwrap_or_default().trim().into()
    }

    /// One line for each topic, for a model that plans or asks for one itself.
    pub fn index(&self) -> String {
        self.topics.iter().map(|(t, _)| format!("{}: {}\n", t.name, t.title)).collect()
    }

    pub fn topic(&self, name: &str) -> Option<Topic> {
        self.topics.iter().find(|(t, _)| t.name == name.trim()).map(|(t, _)| t.clone())
    }

    /// The topics that fit `words` (what is asked for), the best first, whole,
    /// and no more than `max_chars` together. None when nothing fits well: a
    /// wrong example costs room and leads astray.
    pub fn pick(&self, words: &str, max_chars: usize) -> Vec<Topic> {
        let asked: HashSet<String> = stems(words).collect();
        let all = self.topics.len() as f32;
        let mut found: Vec<(f32, &Topic)> = self
            .topics
            .iter()
            .map(|(t, has)| {
                let points = asked.iter().filter_map(|w| has.get(w).map(|weight| (w, weight))).map(|(w, weight)| {
                    // A word that many topics have says little.
                    let others = self.topics.iter().filter(|(_, h)| h.contains_key(w)).count() as f32;
                    weight * (all / others).ln() / all.ln()
                });
                (points.sum::<f32>(), t)
            })
            .filter(|(p, _)| *p >= ENOUGH)
            .collect();
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        let best = found.first().map_or(0.0, |f| f.0);
        let mut left = max_chars;
        // The second one only when it fits nearly as well.
        found
            .into_iter()
            .filter(|(p, _)| *p >= best * 0.5)
            .filter_map(|(_, t)| {
                let n = t.text.chars().count();
                (n <= left).then(|| {
                    left -= n;
                    t.clone()
                })
            })
            .collect()
    }

    /// A few lines about what a compiler or a test said, or None.
    pub fn for_error(&self, message: &str) -> Option<Topic> {
        let file = fs::read_to_string(self.root.join("errors.md")).ok()?;
        file.split("\n## ").find_map(|part| {
            let (what, text) = part.trim_start_matches("## ").split_once('\n')?;
            what.split('|').any(|w| said(message, w)).then(|| Topic { name: "error".into(), title: "What to do about it".into(), text: text.trim().into() })
        })
    }

    /// Ready files that go into the app with a topic, as (name in the app,
    /// where it is). "look" has those that go into every app.
    pub fn files(&self, name: &str) -> Vec<(String, PathBuf)> {
        fn walk(d: &Path, at: &str, out: &mut Vec<(String, PathBuf)>) {
            for e in fs::read_dir(d).into_iter().flatten().flatten() {
                let n = format!("{at}{}", e.file_name().to_string_lossy());
                if e.path().is_dir() { walk(&e.path(), &format!("{n}/"), out) } else { out.push((n, e.path())) }
            }
        }
        let mut out = Vec::new();
        if !name.contains(['/', '.']) && !name.is_empty() {
            walk(&self.root.join("files").join(name), "", &mut out);
        }
        out.sort();
        out
    }
}

/// Does the message say this? `...` stands for anything between.
fn said(message: &str, what: &str) -> bool {
    let mut rest = message;
    what.split(" ... ").all(|w| rest.find(w).map(|i| rest = &rest[i + w.len()..]).is_some())
}

/// How well a topic has to fit: one word that is enough alone, or two others that few topics have.
const ENOUGH: f32 = 3.0;

/// The words of a text without their endings ("reminders", "remind" are one),
/// leaving out those that say nothing.
fn stems(text: &str) -> impl Iterator<Item = String> {
    const EMPTY: &[&str] = &["app", "the", "and", "for", "with", "that", "this", "from", "are", "can", "all", "one", "into", "make", "show", "add", "new", "have", "its", "their", "them", "person", "page", "button", "press", "when", "each", "how", "you", "your", "get", "big", "change", "screen", "title", "first", "word", "words", "own", "only", "use", "not", "time"];
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 2 && !EMPTY.contains(w))
        .map(|w| {
            let end = |w: &str| ["ings", "ing", "ers", "er", "ies", "es", "ed", "s", "y", "e"].iter().find_map(|e| w.strip_suffix(e).filter(|s| s.chars().count() > 2).map(String::from));
            end(w).unwrap_or_else(|| w.into())
        })
        .collect::<Vec<_>>()
        .into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guides as they are packed, or None without Python or the tools.
    fn packed(guide: Guide) -> Option<(tempdir::Dir, Guides)> {
        let d = tempdir::Dir::new();
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        // The ISO build has no tools folder.
        if !repo.join("tools/pack-forge-guides.py").exists() {
            return None;
        }
        let ok = std::process::Command::new("python3").arg(repo.join("tools/pack-forge-guides.py")).arg(d.path()).output().is_ok_and(|o| o.status.success());
        let name = guide.key().strip_prefix("guide-").unwrap();
        let to = d.path().join("guide");
        fs::create_dir_all(&to).unwrap();
        let ok = ok && std::process::Command::new("tar").arg("-xf").arg(d.path().join(format!("forge-guide-{name}.tar"))).arg("-C").arg(&to).status().is_ok_and(|s| s.success());
        if !ok {
            assert!(std::env::var_os("CI").is_none(), "the guides couldn't be packed");
            return None;
        }
        let g = Guides::open(&to);
        Some((d, g))
    }

    mod tempdir {
        pub struct Dir(std::path::PathBuf);
        impl Dir {
            pub fn new() -> Dir {
                static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
                let d = std::env::temp_dir().join(format!("guides-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
                std::fs::create_dir_all(&d).unwrap();
                Dir(d)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
        }
        impl Drop for Dir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    /// Asks in a person's words, and the topic that must come first ("" = none).
    fn finds(guide: Guide, asks: &[(&str, &str)]) {
        let Some((_d, g)) = packed(guide) else { return };
        let mut wrong = Vec::new();
        for (ask, want) in asks {
            let got = g.pick(ask, 6_000);
            assert!(got.iter().map(|t| t.text.chars().count()).sum::<usize>() <= 6_000);
            if got.first().map_or("", |t| t.name.as_str()) != *want {
                wrong.push(format!("{ask}: {:?}, not {want}", got.iter().map(|t| &t.name).collect::<Vec<_>>()));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn web_asks_find_their_topic() {
        finds(
            Guide::Web,
            &[
                ("Drag the books into another order", "reorder"),
                ("Search box above the recipes, sorted by name or the quickest first", "search"),
                ("A countdown with pause that goes on when the window is closed", "timer"),
                ("Shows how many days in a row the habit was done, with a calendar of the month", "streaks"),
                ("Add photos to a diary and see them large", "photos"),
                ("A setting for the glass size with a slider and a switch for ounces", "settings"),
                ("Bring in the bank's CSV file", "tables"),
                ("A list of 8000 birds that scrolls smoothly", "long-lists"),
                ("Write a journal entry that saves itself", "notes"),
                ("What was spent this month and the budget", "money"),
                ("Flashcards for learning Spanish words", "cards"),
                ("A game where you dodge falling rocks with the arrow keys", "game"),
                ("Change the title of the first screen to Hello", ""),
                ("Make the buttons bigger and the text easier to read", ""),
                ("Plants: a list of plants with a name and how many days between watering. A button Water marks it as watered today.", ""),
                ("The books are kept with title, writer and rating. A form adds one and changes it, a book can be deleted.", ""),
            ],
        );
    }

    #[test]
    fn cosmic_asks_find_their_topic() {
        finds(
            Guide::Cosmic,
            &[
                ("A side menu with three pages and a settings page", "side-menu"),
                ("Find the biggest files in a folder, with progress and a way to stop", "folder"),
                ("Write notes with many lines", "notes"),
                ("A chess board to play on", "board"),
                ("Import a spreadsheet", "tables"),
                ("A line chart of my weight over the last weeks", "chart"),
                ("A countdown timer with pause", "timer"),
                ("A library catalog with thousands of records", "database"),
                ("Undo after something is deleted, and a search", "search"),
                ("Make the letters larger", ""),
                ("A form with name and price, and a total under the list", ""),
            ],
        );
    }

    #[test]
    fn android_asks_find_their_topic() {
        finds(
            Guide::Android,
            &[
                ("Remind me every evening to read", "reminders"),
                ("A widget for the home screen with today's number", "widget"),
                ("Take a picture with the camera and keep it", "photos"),
                ("Play my songs with the screen off", "music"),
                ("Read my sleep and heart rate from my watch", "health"),
                ("Save a backup file and restore it", "files"),
                ("Three tabs at the bottom", "pages"),
                ("A bar chart of the week", "chart"),
                ("Get the weather from the internet", "internet"),
                ("A countdown that rings when the eggs are done", "timer"),
                ("Search a long list and sort it", "list"),
                ("Turn my HTML page into an app", "web"),
                ("Where am I, with GPS", "sensors"),
                ("Say good morning in the title", ""),
                ("Keep a note of each plant with its name, and delete it after asking", ""),
            ],
        );
    }

    #[test]
    fn errors_get_a_few_lines() {
        for (guide, said, part) in [
            (Guide::Web, "Uncaught SyntaxError: Identifier 'money' has already been declared", "one scope"),
            (Guide::Cosmic, "error[E0373]: closure may outlive the current function", "move"),
            (Guide::Android, "src/forge/app/MainActivity.java:3: package androidx.appcompat.app does not exist", "no libraries"),
        ] {
            let Some((_d, g)) = packed(guide) else { return };
            let t = g.for_error(said).unwrap();
            assert!(t.text.contains(part) && t.text.len() <= 2_000, "{said}: {}", t.text);
            assert!(g.for_error("all is well").is_none());
            assert!(!g.basics().is_empty() && g.index().lines().count() == g.topics.len() && g.topics.len() > 8);
        }
    }

    #[test]
    fn ready_files_come_with_their_topic() {
        let Some((_d, g)) = packed(Guide::Android) else { return };
        let names = |n: &str| g.files(n).into_iter().map(|f| f.0).collect::<Vec<_>>();
        assert_eq!(names("music"), ["src/forge/app/Player.java"]);
        assert!(names("look").contains(&"res/values/styles.xml".to_string()) && names("../topics").is_empty() && names("pages").is_empty());
    }

    #[test]
    fn each_guide_is_an_addon() {
        for k in KEYS {
            let a = addon(k).unwrap();
            assert!(a.key == k && a.parts[0].sha256.len() == 64 && a.bytes() < 2_000_000);
        }
        assert!(addon("rust").is_none());
    }
}
