//! The Local AI extra: its settings, and the small local service that lets
//! a chat model look at (and, if allowed, change) files in chosen folders.
//!
//! The service speaks plain HTTP on this computer only (127.0.0.1) and
//! describes itself with an OpenAPI document, which is what Open WebUI's
//! "tool servers" understand. Every request must carry a secret token, so a
//! web page open in the browser cannot use it. It runs as the person who is
//! signed in, and can never reach anything they could not open themselves.

use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

pub const FILES_PORT: u16 = 8087;
pub const WEBUI_PORT: u16 = 8080;
/// Is Local AI on this computer? It is Ollama with DiscoveryOS's own chat app
/// (5.83); Open WebUI is only on computers set up before that, so it alone
/// must never be what is looked for.
pub fn installed(root: &Path) -> bool {
    ["usr/bin/ollama", "var/lib/discovery-ai/bin/open-webui"].iter().any(|p| root.join(p).exists())
}

/// Why a folder can't become the models' own, which is handed to the AI
/// service's account: part of the system, or in use for something else (5.147).
pub fn models_folder_refused(dir: &Path) -> Option<String> {
    let d = dir.display();
    // As it really is: a link may lead somewhere else.
    let real = dir.ancestors().find_map(|a| Some(fs::canonicalize(a).ok()?.join(dir.strip_prefix(a).ok()?))).unwrap_or_else(|| dir.to_path_buf());
    if ["/usr", "/etc", "/boot", "/efi", "/proc", "/sys", "/dev", "/bin", "/sbin", "/lib", "/lib64"].iter().any(|s| real.starts_with(s)) {
        return Some(format!("{d} is part of the system; choose a folder of its own, for example /home/AI-models"));
    }
    let files = match fs::read_dir(&real) {
        Ok(rd) => rd.flatten().count(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
        Err(e) => return Some(format!("{d} could not be opened ({e})")),
    };
    if files > 0 && !real.join("blobs").is_dir() && !real.join("manifests").is_dir() && !real.join("manifests-v2").is_dir() {
        return Some(format!("{d} already has other things in it, and it would be handed to the AI service. Choose an empty or new folder, for example {}/AI-models", d.to_string().trim_end_matches('/')));
    }
    None
}

/// Where the installer's choices are kept for every account on the computer.
pub const SYSTEM_SETTINGS: &str = "/var/lib/discovery/ai.json";
/// Longest file content handed to a model in one go.
const MAX_READ: usize = 120_000;
const MAX_BODY: usize = 2 << 20;
/// Longest request line and headers together; real callers send a few hundred bytes.
const MAX_HEAD: u64 = 64 * 1024;
/// Longest a caller may take to send one whole request.
const REQUEST_TIME: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Folders the model may look in, relative to the home folder ("Documents") or absolute.
    #[serde(default)]
    pub folders: Vec<String>,
    /// May the model change and create files in every shared folder? Kept
    /// for builds before 5.69, which read only this: it is true only when
    /// every shared folder may be changed. `editable` is what counts.
    #[serde(default)]
    pub edit: bool,
    /// The shared folders it may also change and create files in (5.69:
    /// a choice per folder). None in a file from an older build, where
    /// `edit` said it for all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editable: Option<Vec<String>>,
    /// Folders inside the allowed ones that stay off limits.
    #[serde(default)]
    pub never: Vec<String>,
    /// Where downloaded models are kept. Empty means the usual place.
    #[serde(default)]
    pub models: String,
    /// Speech in and out, done on this computer.
    #[serde(default = "yes")]
    pub voice: bool,
    /// Whether file access is switched on at all.
    #[serde(default = "yes")]
    pub files: bool,
}

fn yes() -> bool {
    true
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { folders: Vec::new(), edit: false, editable: None, never: Vec::new(), models: String::new(), voice: true, files: true }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Option<Settings> {
        serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut s = self.clone();
        s.tidy();
        util::write_atomic(path, serde_json::to_string_pretty(&s)?.as_bytes(), 0o644)
    }
    /// The shared folders it may change files in.
    pub fn editable(&self) -> Vec<String> {
        match &self.editable {
            Some(e) => self.folders.iter().filter(|f| e.contains(f)).cloned().collect(),
            None if self.edit => self.folders.clone(),
            None => Vec::new(),
        }
    }
    pub fn can_edit(&self, folder: &str) -> bool {
        self.editable().iter().any(|f| f == folder)
    }
    /// Let it change files in one shared folder, or only read there.
    pub fn set_edit(&mut self, folder: &str, on: bool) {
        let mut e = self.editable();
        e.retain(|f| f != folder);
        if on && self.folders.iter().any(|f| f == folder) {
            e.push(folder.to_string());
        }
        self.editable = Some(e);
        self.tidy();
    }
    /// The same choice for every shared folder (`discovery ai edit on|off`).
    pub fn set_edit_all(&mut self, on: bool) {
        self.editable = Some(if on { self.folders.clone() } else { Vec::new() });
        self.tidy();
    }
    /// Only shared folders can be changed; `edit` is true only when all can,
    /// so an older build after Go back never allows more than was chosen.
    fn tidy(&mut self) {
        let e = self.editable();
        self.edit = !self.folders.is_empty() && e.len() == self.folders.len();
        self.editable = Some(e);
    }
    /// The person's own copy if they have one, else what the installer chose.
    /// A damaged copy of their own never counts as none: the installer's
    /// choice could open folders they closed since, or look where it never may.
    pub fn for_user(home: &Path) -> Settings {
        let own = Settings::own(home);
        match crate::localai_mend::read_object::<Settings>(&own) {
            Ok((s, None)) if own.exists() => s,
            Ok((_, None)) => Settings::load(Path::new(SYSTEM_SETTINGS)).unwrap_or_default(),
            // What can be read stays; folders are shared again by hand.
            Ok((s, Some(_))) => Settings { folders: Vec::new(), edit: false, editable: Some(Vec::new()), files: false, ..s },
            Err(_) => Settings { editable: Some(Vec::new()), files: false, ..Default::default() },
        }
    }
    fn own(home: &Path) -> PathBuf {
        home.join(".config/discovery/ai.json")
    }
    /// Change the person's own copy, as it is now: Ground Control, Local AI
    /// and the command each have a copy open, and writing back an old one
    /// shared a folder again that had just been closed in another window.
    pub fn change(home: &Path, edit: impl FnOnce(&mut Settings)) -> Result<Settings> {
        let own = Settings::own(home);
        let _turn = crate::localai_mend::turn(&own.with_extension("lock"))?;
        // Not readable just now isn't the same as empty.
        if own.exists() {
            fs::read(&own)?;
        }
        let mut s = Settings::for_user(home);
        edit(&mut s);
        s.save(&own)?;
        s.tidy();
        Ok(s)
    }
}

/// The folders a model is allowed into, as real paths.
pub struct Guard {
    allowed: Vec<PathBuf>,
    /// The shared folders it may also change files in.
    editable: Vec<PathBuf>,
    never: Vec<PathBuf>,
    /// May it change files anywhere at all (decides whether it is told it can).
    pub edit: bool,
}

/// The usual home folders by the names the settings and Ground Control
/// use for them, and the key the desktop keeps their real place under.
const USUAL_FOLDERS: [(&str, &str); 6] = [("Documents", "DOCUMENTS"), ("Pictures", "PICTURES"), ("Music", "MUSIC"), ("Desktop", "DESKTOP"), ("Downloads", "DOWNLOAD"), ("Videos", "VIDEOS")];

/// Where "Pictures" really is on a computer set up in another language
/// ("Images", "Bilder"): the desktop's own note of it. Only a folder
/// strictly inside the home folder counts (the desktop points a deleted
/// one at the home folder itself, which must never be shared that way).
fn usual_folder(home: &Path, english: &str) -> Option<PathBuf> {
    let key = USUAL_FOLDERS.iter().find(|(n, _)| *n == english)?.1;
    let text = fs::read_to_string(home.join(".config/user-dirs.dirs")).ok()?;
    let value = text.lines().rev().find_map(|l| l.trim().strip_prefix(&format!("XDG_{key}_DIR=")))?.trim().trim_matches('"').to_string();
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path != home && path.starts_with(home) && path.is_dir()).then_some(path)
}

pub(crate) fn under(home: &Path, name: &str) -> PathBuf {
    // Models write ~/Documents as often as the whole path.
    let p = Path::new(name.strip_prefix("~/").unwrap_or(name));
    if p.is_absolute() {
        return p.to_path_buf();
    }
    // "Pictures" chosen in the installer or in Ground Control, on a computer
    // whose folder is called "Images": it shared nothing (5.55).
    let mut parts = p.components();
    if let Some(Component::Normal(first)) = parts.next() {
        if !home.join(first).exists() {
            if let Some(real) = first.to_str().and_then(|f| usual_folder(home, f)) {
                return real.join(parts.as_path());
            }
        }
    }
    home.join(p)
}

/// A path as a model writes it: "/Documents/list.txt" is the one in the home
/// folder when the computer has no such folder of its own.
pub(crate) fn meant(home: &Path, name: &str) -> PathBuf {
    let p = under(home, name);
    if let Some(Component::Normal(first)) = p.strip_prefix("/").ok().and_then(|r| r.components().next()) {
        if !Path::new("/").join(first).exists() && home.join(first).is_dir() {
            return home.join(p.strip_prefix("/").unwrap_or(&p));
        }
    }
    p
}

/// The shared folder that still contains `name`, if any (names as the
/// settings hold them: relative to the home folder, or full paths).
pub fn covered_by(folders: &[String], home: &Path, name: &str) -> Option<String> {
    let target = under(home, name);
    let target = fs::canonicalize(&target).unwrap_or(target);
    folders.iter().find(|f| {
        let a = under(home, f);
        let a = fs::canonicalize(&a).unwrap_or(a);
        target != a && target.starts_with(&a)
    }).cloned()
}

/// Whether two names mean one folder, however they were typed: "Documents",
/// "./Documents", its full path, or a link to it. (`discovery ai unshare
/// Documents` after `discovery ai share ~/Documents` compared the letters,
/// found nothing to take back, and still said it had.)
pub fn same_folder(home: &Path, a: &str, b: &str) -> bool {
    let real = |name: &str| {
        let p = under(home, name);
        fs::canonicalize(&p).unwrap_or(p)
    };
    a == b || real(a) == real(b)
}

/// Whether `name` is the home folder itself or a folder around it: "." typed
/// in a terminal counts from the home folder, so it is all of it.
pub fn holds_home(home: &Path, name: &str) -> bool {
    let real = |p: PathBuf| fs::canonicalize(&p).unwrap_or(p);
    real(home.to_path_buf()).starts_with(real(under(home, name)))
}

impl Guard {
    pub fn new(s: &Settings, home: &Path) -> Guard {
        let real = |name: &String| fs::canonicalize(under(home, name)).ok();
        // With file access switched off nothing is allowed, even for a
        // service that was started while it was still on.
        let never: Vec<PathBuf> = s.never.iter().filter_map(real).collect();
        let mut allowed: Vec<PathBuf> = if s.files { s.folders.iter().filter_map(real).collect() } else { Vec::new() };
        // "Never" wins over "shared", also when one folder is on both lists
        // under two spellings: it is not a place to list or search from.
        allowed.retain(|a| !never.iter().any(|n| a.starts_with(n)));
        let editable: Vec<PathBuf> = if s.files { s.editable().iter().filter_map(real).collect() } else { Vec::new() };
        Guard { allowed, edit: !editable.is_empty(), editable, never }
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.allowed
    }

    pub fn never(&self) -> &[PathBuf] {
        &self.never
    }

    fn inside(&self, real: &Path) -> bool {
        self.allowed.iter().any(|a| real.starts_with(a)) && !self.never.iter().any(|n| real.starts_with(n))
    }

    /// Hidden files and folders (names starting with a dot) hold settings and keys.
    fn hidden(&self, real: &Path) -> bool {
        let below = self.allowed.iter().find_map(|a| real.strip_prefix(a).ok());
        below.map(|rest| rest.components().any(|c| matches!(c, Component::Normal(n) if n.to_string_lossy().starts_with('.')))).unwrap_or(true)
    }

    /// Turn what the model asked for into a real path, or say why not.
    /// Links are followed first, so a link cannot lead out of the folders.
    pub fn existing(&self, asked: &str, home: &Path) -> std::result::Result<PathBuf, String> {
        let real = fs::canonicalize(meant(home, asked)).map_err(|_| format!("There is nothing at {asked}."))?;
        if !self.inside(&real) || self.hidden(&real) {
            return Err(format!("{asked} is outside the folders you have shared with the assistant."));
        }
        Ok(real)
    }

    /// A path for a file that may not exist yet: its folder must exist and be allowed.
    pub fn writable(&self, asked: &str, home: &Path) -> std::result::Result<PathBuf, String> {
        if !self.edit {
            return Err("The assistant may only read files. Changing them is switched off.".into());
        }
        let want = meant(home, asked);
        let name = want.file_name().ok_or("That is not a file name.")?.to_owned();
        if name.to_string_lossy().starts_with('.') {
            return Err("Hidden files cannot be changed by the assistant.".into());
        }
        let parent = fs::canonicalize(want.parent().ok_or("That is not a file name.")?).map_err(|_| "The folder for that file does not exist.".to_string())?;
        let real = parent.join(name);
        if !self.inside(&real) || self.hidden(&real) {
            return Err(format!("{asked} is outside the folders you have shared with the assistant."));
        }
        if !self.editable.iter().any(|a| real.starts_with(a)) {
            return Err(format!("{asked} is in a folder the assistant may only read. Changing files is allowed only in: {}.", self.editable.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")));
        }
        // An existing link could point anywhere.
        if fs::symlink_metadata(&real).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
            return Err("That name is a link to somewhere else, so it is left alone.".into());
        }
        Ok(real)
    }
}

fn looks_like_text(bytes: &[u8]) -> bool {
    let sample = &bytes[..bytes.len().min(4096)];
    if sample.contains(&0) {
        return false;
    }
    let broken = String::from_utf8_lossy(sample).chars().filter(|c| *c == '\u{fffd}').count();
    broken * 20 < sample.len().max(1)
}

fn entry(p: &Path) -> Option<Value> {
    let m = fs::metadata(p).ok()?;
    let when = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| util::fmt_time(d.as_secs() as i64, "%Y-%m-%d %H:%M", true)).unwrap_or_default();
    Some(json!({ "path": p.display().to_string(), "kind": if m.is_dir() { "folder" } else { "file" }, "size": m.len(), "changed": when }))
}

fn visible(name: &std::ffi::OsStr) -> bool {
    !name.to_string_lossy().starts_with('.')
}

/// How much one search may read inside files, in all, and for how long: a
/// search over a large shared drive stops early instead of reading for
/// minutes (each file is at most 1 MB, but there may be tens of thousands).
const SEARCH_READ_BYTES: u64 = 256 << 20;
const SEARCH_TIME: std::time::Duration = std::time::Duration::from_secs(15);

/// What is left of one search's reading allowance.
struct ReadBudget {
    bytes: u64,
    until: std::time::Instant,
}

impl ReadBudget {
    fn new(bytes: u64, time: std::time::Duration) -> ReadBudget {
        ReadBudget { bytes, until: std::time::Instant::now() + time }
    }

    /// Out of time, or of bytes to read.
    fn spent(&self) -> bool {
        self.bytes == 0 || std::time::Instant::now() >= self.until
    }

    /// May a file of `len` bytes still be read? Counted when it may.
    fn take(&mut self, len: u64) -> bool {
        if self.spent() || len > self.bytes {
            self.bytes = 0;
            return false;
        }
        self.bytes -= len;
        true
    }
}

/// Walk the allowed folders, calling `each` for every visible file until it says stop.
/// Only plain files count: reading a pipe or a device could wait for ever.
fn walk(dir: &Path, g: &Guard, budget: &mut usize, each: &mut dyn FnMut(&Path) -> bool) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return true };
    // A folder of millions of files is not read whole into memory: no more of
    // it than the budget could look at.
    let mut items: Vec<PathBuf> = rd.flatten().filter(|e| visible(&e.file_name())).map(|e| e.path()).take(budget.saturating_add(1)).collect();
    items.sort();
    for p in items {
        if *budget == 0 {
            return false;
        }
        *budget -= 1;
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if m.file_type().is_symlink() {
            continue;
        }
        if m.is_dir() {
            if !g.never.iter().any(|n| p.starts_with(n)) && !walk(&p, g, budget, each) {
                return false;
            }
        } else if m.is_file() && !each(&p) {
            return false;
        }
    }
    true
}

/// Carry out one request. Returns (HTTP status, JSON answer).
pub fn handle(g: &Guard, home: &Path, path: &str, body: &Value) -> (u16, Value) {
    let text = |k: &str| body.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let fail = |status: u16, why: String| (status, json!({ "error": why }));
    match path {
        "/folders" => {
            let shown = |l: &[PathBuf]| l.iter().map(|p| p.display().to_string()).collect::<Vec<_>>();
            (200, json!({ "folders": shown(g.roots()), "can_change_files": g.edit, "can_change_files_in": shown(&g.editable) }))
        }
        "/list" => {
            let asked = text("folder");
            if asked.is_empty() {
                return (200, json!({ "entries": g.roots().iter().filter_map(|p| entry(p)).collect::<Vec<_>>() }));
            }
            let dir = match g.existing(&asked, home) {
                Ok(d) => d,
                Err(e) => return fail(403, e),
            };
            let Ok(rd) = fs::read_dir(&dir) else { return fail(400, format!("{asked} is not a folder.")) };
            let mut names: Vec<PathBuf> = rd.flatten().filter(|e| visible(&e.file_name())).map(|e| e.path()).collect();
            names.sort();
            // Left out before counting: folders never shared, and links that
            // lead outside the shared folders (their size and date are not
            // the assistant's to see).
            names.retain(|p| {
                let link = fs::symlink_metadata(p).map(|m| m.file_type().is_symlink()).unwrap_or(true);
                !g.never.iter().any(|n| p.starts_with(n)) && (!link || fs::canonicalize(p).map_or(false, |r| g.inside(&r) && !g.hidden(&r)))
            });
            let total = names.len();
            let entries: Vec<Value> = names.iter().take(500).filter_map(|p| entry(p)).collect();
            (200, json!({ "folder": dir.display().to_string(), "entries": entries, "more": total.saturating_sub(500) }))
        }
        "/search" => {
            let words: Vec<String> = text("query").to_lowercase().split_whitespace().map(|w| w.to_string()).collect();
            if words.is_empty() {
                return fail(400, "Give some words to look for.".into());
            }
            let inside = body.get("inside_files").and_then(|v| v.as_bool()).unwrap_or(false);
            let roots: Vec<PathBuf> = match text("folder").as_str() {
                "" => g.roots().to_vec(),
                f => match g.existing(f, home) {
                    Ok(d) => vec![d],
                    Err(e) => return fail(403, e),
                },
            };
            let mut hits: Vec<Value> = Vec::new();
            // Files with only some of the words in their name: better than
            // nothing when no file has them all ("Q3 sales region" for Q3.csv).
            let mut near: Vec<(usize, Value)> = Vec::new();
            // "Files mentioning Marisol Vega": what it is about are the last
            // two words, and no file has the first two inside.
            const ASKING: [&str; 14] = ["mention", "mentioning", "contain", "containing", "folder", "detail", "information", "info", "regarding", "related", "search", "look", "including", "whose"];
            let telling: Vec<String> = if inside { crate::localai_read::telling(&text("query")).into_iter().filter(|w| !ASKING.contains(&w.as_str())).collect() } else { Vec::new() };
            let mut budget = 60_000usize;
            let mut reading = ReadBudget::new(SEARCH_READ_BYTES, SEARCH_TIME);
            let mut stopped_early = false;
            for root in roots {
                let complete = walk(&root, g, &mut budget, &mut |p| {
                    if reading.spent() {
                        return false;
                    }
                    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                    let mut hit = words.iter().all(|w| name.contains(w));
                    let mut line = String::new();
                    let mut told = 0;
                    if !hit && inside {
                        if let Ok(m) = fs::metadata(p) {
                            if m.len() <= 1_000_000 && reading.take(m.len()) {
                                if let Ok(bytes) = fs::read(p) {
                                    if looks_like_text(&bytes) {
                                        let t = String::from_utf8_lossy(&bytes);
                                        // A line with all of the words, else a file that has them all.
                                        let found = t.lines().find(|l| {
                                            let low = l.to_lowercase();
                                            words.iter().all(|w| low.contains(w))
                                        });
                                        let low = if found.is_none() { t.to_lowercase() } else { String::new() };
                                        if let Some(l) = found.or_else(|| words.iter().all(|w| low.contains(w)).then(|| t.lines().find(|l| l.to_lowercase().contains(&words[0])).unwrap_or(""))) {
                                            hit = true;
                                            line = l.trim().chars().take(200).collect();
                                        } else if hits.is_empty() && !telling.is_empty() {
                                            let low = crate::localai_read::plain(&format!("{name}\n{t}"));
                                            told = telling.iter().filter(|w| low.contains(w.as_str())).count();
                                            if told * 2 < telling.len() {
                                                told = 0;
                                            } else if let Some(l) = t.lines().max_by_key(|l| { let l = crate::localai_read::plain(l); (telling.iter().filter(|w| l.contains(w.as_str())).count(), std::cmp::Reverse(l.len())) }) {
                                                line = l.trim().chars().take(200).collect();
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if hit {
                        // Deleted or moved while the search ran: nothing to offer.
                        let Some(mut e) = entry(p) else { return true };
                        if !line.is_empty() {
                            e["line"] = json!(line);
                        }
                        hits.push(e);
                    } else if hits.is_empty() {
                        let some = words.iter().filter(|w| w.chars().count() > 1 && name.contains(w.as_str())).count();
                        if some.max(told) > 0 && near.len() < 500 {
                            near.extend(entry(p).map(|mut e| {
                                if told > 0 {
                                    e["line"] = json!(line);
                                }
                                (some.max(told), e)
                            }));
                        }
                    }
                    hits.len() < 50
                });
                if !complete || budget == 0 {
                    stopped_early = true;
                    break;
                }
            }
            if hits.is_empty() && !near.is_empty() {
                near.sort_by(|a, b| b.0.cmp(&a.0));
                let near: Vec<Value> = near.into_iter().take(10).map(|n| n.1).collect();
                return (200, json!({ "matches": near, "note": if inside { "No file has all of those words. These have some of them, in their name or inside: the best come first." } else { "No file has all of those words. These have some of them in their name." }, "stopped_early": stopped_early }));
            }
            (200, json!({ "matches": hits, "stopped_early": stopped_early }))
        }
        "/read" => {
            let p = match g.existing(&text("path"), home) {
                Ok(p) => p,
                Err(e) => return fail(403, e),
            };
            // Read only as much as can be shown (4 bytes per character at most),
            // so a huge log file does not fill the memory.
            // Looked at before opening: opening a pipe would wait for ever.
            if !fs::metadata(&p).map_or(false, |m| m.is_file()) {
                return fail(400, "That is a folder, or it cannot be opened.".into());
            }
            let Ok(file) = fs::File::open(&p) else { return fail(400, "That is a folder, or it cannot be opened.".into()) };
            let size = file.metadata().map(|m| m.len()).unwrap_or(0);
            let mut bytes = Vec::new();
            if file.take(MAX_READ as u64 * 4).read_to_end(&mut bytes).is_err() {
                return fail(400, "That is a folder, or it cannot be opened.".into());
            }
            if !looks_like_text(&bytes) {
                return (200, json!({ "path": p.display().to_string(), "size": size, "note": "This is not a text file (a picture, music, or a document in a packed format), so its contents cannot be shown as text." }));
            }
            let all = String::from_utf8_lossy(&bytes);
            let shown: String = all.chars().take(MAX_READ).collect();
            let cut = shown.len() < all.len() || (bytes.len() as u64) < size;
            (200, json!({ "path": p.display().to_string(), "text": shown, "cut_short": cut }))
        }
        "/write" => {
            let p = match g.writable(&text("path"), home) {
                Ok(p) => p,
                Err(e) => return fail(403, e),
            };
            // Contents that are missing, or are not text, must not empty the file.
            let Some(content) = body.get("content").and_then(|v| v.as_str()) else {
                return fail(400, "Give the complete new contents as text.".into());
            };
            if p.is_dir() {
                return fail(400, "That is a folder, not a file.".into());
            }
            match write_over(home, &p, content.as_bytes()) {
                Ok(kept) => (200, json!({ "path": p.display().to_string(), "saved": true, "earlier_copy": kept })),
                Err(e) => fail(500, e),
            }
        }
        _ => fail(404, "No such action.".into()),
    }
}

/// New contents for a file they may change, with the earlier ones kept so
/// that any change can be taken back: where that copy is, or nothing for a
/// new file.
pub(crate) fn write_over(home: &Path, p: &Path, content: &[u8]) -> std::result::Result<String, String> {
    // A file that was private, or could be run, stays so.
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(p).ok().filter(|m| m.is_file()).map_or(0o644, |m| m.permissions().mode() & 0o777)
    };
    let mut kept = String::new();
    if p.is_file() {
        let stamp = util::fmt_time(util::now_unix(), "%Y-%m-%d_%H-%M-%S", true);
        let rel = p.strip_prefix("/").unwrap_or(p);
        let copy = home.join(".local/share/discovery/ai-changes").join(stamp).join(rel);
        // A second change in the same second keeps the first copy:
        // that one holds the contents from before both. It is there
        // whole or not at all, and settled before the file changes:
        // cut off, half a copy passed for the earlier contents.
        if !copy.exists() {
            let made = copy.parent().is_some_and(|parent| fs::create_dir_all(parent).is_ok()) && util::copy_whole(p, &copy).is_ok();
            if !made {
                return Err("The file's earlier contents could not be kept safe first, so nothing was changed.".into());
            }
        }
        kept = copy.display().to_string();
    }
    util::write_atomic(p, content, mode).map(|_| kept).map_err(|e| format!("The file could not be saved: {e}"))
}

/// The description Open WebUI reads to learn what this service can do.
pub fn openapi(edit: bool) -> Value {
    let op = |id: &str, summary: &str, props: Value, required: Vec<&str>| {
        json!({ "post": {
            "operationId": id, "summary": summary,
            "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "properties": props, "required": required } } } },
            "responses": { "200": { "description": "Result", "content": { "application/json": { "schema": { "type": "object" } } } } }
        }})
    };
    let s = |d: &str| json!({ "type": "string", "description": d });
    let mut paths = serde_json::Map::new();
    paths.insert("/folders".into(), op("shared_folders", "List the folders on this computer the person has shared with you, and the ones among them whose files you may change.", json!({}), vec![]));
    paths.insert("/list".into(), op("list_folder", "List the files and folders inside a shared folder.", json!({ "folder": s("Full path of the folder. Leave empty for the shared folders themselves.") }), vec![]));
    paths.insert(
        "/search".into(),
        op(
            "search_files",
            "Find files by name, and optionally by words inside text files.",
            json!({ "query": s("Words to look for"), "folder": s("Only look in this folder (optional)"), "inside_files": { "type": "boolean", "description": "Also look inside text files" } }),
            vec!["query"],
        ),
    );
    paths.insert("/read".into(), op("read_file", "Read a text file from a shared folder.", json!({ "path": s("Full path of the file") }), vec!["path"]));
    if edit {
        paths.insert(
            "/write".into(),
            op("write_file", "Create a text file or replace its contents, only in the folders shared_folders lists under can_change_files_in. The earlier contents are kept so the change can be undone.", json!({ "path": s("Full path of the file"), "content": s("The complete new contents") }), vec!["path", "content"]),
        );
    }
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Your files", "version": "1", "description": "Files in the folders the person chose to share on this computer." },
        "servers": [{ "url": format!("http://127.0.0.1:{FILES_PORT}") }],
        "paths": paths,
        "components": { "securitySchemes": { "token": { "type": "http", "scheme": "bearer" } } },
        "security": [{ "token": [] }]
    })
}

fn respond(mut s: &TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Error",
    };
    let _ = write!(s, "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nX-Content-Type-Options: nosniff\r\n\r\n{text}", text.len());
}

/// Constant-time comparison, so the token cannot be guessed a letter at a time.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// The caller's side of a connection, read only until a set moment: a
/// caller that sends a byte now and then cannot keep its thread for ever.
struct Until<'a>(&'a TcpStream, Instant);

impl Read for Until<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.1.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.0.set_read_timeout(Some(left.min(Duration::from_secs(15))))?;
        let mut stream = self.0;
        stream.read(buf)
    }
}

fn serve_one(stream: TcpStream, g: &Guard, home: &Path, token: &str) {
    serve_request(stream, token, &|| openapi(g.edit), &|path, body| handle(g, home, path, body));
}

/// One request to a local tool service: only from this computer, with the
/// token, as JSON. Shared by "Your files" and the offline library (5.63).
pub fn serve_request(stream: TcpStream, token: &str, spec: &dyn Fn() -> Value, answer: &dyn Fn(&str, &Value) -> (u16, Value)) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
    let mut reader = BufReader::new(Until(&stream, Instant::now() + REQUEST_TIME));
    let (mut first, mut length, mut auth, mut host, mut origin) = (String::new(), 0usize, String::new(), String::new(), String::new());
    {
        // The request line and headers, as bytes and up to a fixed size: a
        // line that is not valid text must not hide the lines after it (the
        // Origin check reads one of them), and an endless one must not fill
        // the memory.
        let mut head = (&mut reader).take(MAX_HEAD);
        let mut line = Vec::new();
        loop {
            line.clear();
            // Headers end with an empty line. A caller that goes away, stalls
            // or sends too much before that gets no answer.
            if head.read_until(b'\n', &mut line).is_err() || !line.ends_with(b"\n") {
                return;
            }
            let text = String::from_utf8_lossy(&line);
            if first.is_empty() {
                first = text.trim().to_string();
                if first.is_empty() {
                    return;
                }
                continue;
            }
            if text.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = text.split_once(':') {
                let v = v.trim();
                match k.trim().to_ascii_lowercase().as_str() {
                    "content-length" => length = v.parse().unwrap_or(0),
                    "authorization" => auth = v.to_string(),
                    "host" => host = v.to_string(),
                    "origin" => origin = v.to_string(),
                    _ => {}
                }
            }
        }
    }
    let mut parts = first.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = target.split('?').next().unwrap_or("").to_string();
    // Read the body before answering anything: closing the connection with
    // unread data makes the caller's side lose the answer (a reset).
    if length > MAX_BODY {
        respond(&stream, 413, &json!({ "error": "That is too much to save in one go." }));
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = std::io::copy(&mut reader.take(length as u64), &mut std::io::sink());
        return;
    }
    let mut raw = vec![0u8; length];
    if reader.read_exact(&mut raw).is_err() {
        return;
    }
    // Only this computer, by its own name: a web page that tricks the browser
    // into calling here arrives with another site's name and is turned away.
    let host_only = host.split(':').next().unwrap_or("");
    if !matches!(host_only, "127.0.0.1" | "localhost") || !(origin.is_empty() || origin.starts_with("http://127.0.0.1:") || origin.starts_with("http://localhost:")) {
        return respond(&stream, 403, &json!({ "error": "Only this computer may ask." }));
    }
    if method == "GET" && path == "/openapi.json" {
        return respond(&stream, 200, &spec());
    }
    if !same(auth.strip_prefix("Bearer ").unwrap_or(""), token) {
        return respond(&stream, 401, &json!({ "error": "The secret token is missing or wrong." }));
    }
    if method != "POST" {
        return respond(&stream, 404, &json!({ "error": "No such action." }));
    }
    let body: Value = if raw.is_empty() { json!({}) } else { serde_json::from_slice(&raw).unwrap_or(json!({})) };
    let (status, reply) = answer(&path, &body);
    respond(&stream, status, &reply);
}

/// Run the service until stopped.
pub fn serve(home: &Path, port: u16, token: &str) -> Result<()> {
    // Nothing to offer yet: wait quietly (so the service does not restart in
    // a loop) until file access is switched on, then start answering.
    while !Settings::for_user(home).files {
        std::thread::sleep(Duration::from_secs(5));
    }
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    for stream in listener.incoming() {
        // Too many callers at once: wait a moment rather than spin.
        let Ok(stream) = stream else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        // The guard is rebuilt per request so that changed settings apply without a restart.
        let g = Guard::new(&Settings::for_user(home), home);
        let (home, token) = (home.to_path_buf(), token.to_string());
        spawn_limited(stream, move |stream| serve_one(stream, &g, &home, &token));
    }
    Ok(())
}

/// Callers answered at once by the local tool services, all together.
const MAX_AT_ONCE: usize = 32;
static AT_ONCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Answer one caller on a thread of its own, unless MAX_AT_ONCE callers are
/// being answered already (5.84): then this one is dropped, so a program
/// that opens connections without end can't use up the memory before any
/// token is checked. If no thread can be had, the caller is dropped too.
pub fn spawn_limited(stream: TcpStream, f: impl FnOnce(TcpStream) + Send + 'static) {
    use std::sync::atomic::Ordering;
    if AT_ONCE.fetch_add(1, Ordering::SeqCst) >= MAX_AT_ONCE {
        AT_ONCE.fetch_sub(1, Ordering::SeqCst);
        return;
    }
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            AT_ONCE.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
        }
    }
    let r = std::thread::Builder::new().spawn(move || {
        let _done = Done;
        f(stream)
    });
    if r.is_err() {
        AT_ONCE.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A long random token, from the kernel.
pub fn new_token() -> String {
    let mut bytes = [0u8; 32];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut bytes);
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Make sure this account has its token and the settings file Open WebUI
/// starts with. Returns the token. Run before either service starts.
pub fn prepare(home: &Path) -> Result<String> {
    let dir = home.join(".config/discovery");
    fs::create_dir_all(&dir)?;
    let token_file = dir.join("ai-files.token");
    let token = match fs::read_to_string(&token_file) {
        Ok(t) if t.trim().len() >= 32 => t.trim().to_string(),
        _ => {
            let t = new_token();
            util::write_atomic(&token_file, t.as_bytes(), 0o600)?;
            t
        }
    };
    let s = Settings::for_user(home);
    util::write_atomic(&dir.join("ai-webui.env"), webui_env(&s, home, &token).as_bytes(), 0o600)?;
    if let Err(e) = light_chat_once(home) {
        util::log(&format!("local AI: the chat page's built-in tools were left as they are: {e}"));
    }
    Ok(token)
}

/// Open WebUI's starting choice for every model: without its built-in tools
/// (notes, calendar, automations, memory and more). Their descriptions alone
/// are about 7,000 tokens in front of every question, which fills a local
/// model's memory so replies stop mid-sentence, and a small model then offers
/// tools it cannot really use (5.58, a 16 GB card). "Your files" is not one of
/// them and stays. One model at a time, Workspace > Models > Builtin Tools in
/// the chat page turns them back on.
pub const WEBUI_MODEL_DEFAULTS: &str = r#"{"capabilities":{"builtin_tools":false}}"#;

const LIGHT_CHAT_PY: &str = r#"
import json, sqlite3, sys, time
db = sqlite3.connect(sys.argv[1], timeout=10)
cols = [r[1] for r in db.execute("pragma table_info(config)")]
if "key" not in cols or "value" not in cols:
    sys.exit(3)
row = db.execute("select value from config where key = 'models.default_metadata'").fetchone()
meta = json.loads(row[0]) if row and row[0] else {}
if not isinstance(meta, dict):
    sys.exit(0)
caps = meta.get("capabilities")
if not isinstance(caps, dict):
    caps = {}
if "builtin_tools" not in caps:
    caps["builtin_tools"] = False
    meta["capabilities"] = caps
    db.execute(
        "insert into config (key, value, updated_at) values ('models.default_metadata', ?, ?) "
        "on conflict(key) do update set value = excluded.value, updated_at = excluded.updated_at",
        (json.dumps(meta), int(time.time())),
    )
    db.commit()
"#;

/// A chat page set up before 5.62 keeps its settings in its own store and no
/// longer reads the starting options, so the same choice is noted there, once,
/// before the page starts (nothing else has the store open then). A choice
/// somebody already made for built-in tools is kept. A store laid out in a way
/// this does not know is left alone and looked at again next time.
pub fn light_chat_once(home: &Path) -> Result<()> {
    let marker = home.join(".local/state/discovery/chat-built-in-tools-off");
    if marker.exists() {
        return Ok(());
    }
    let db = home.join(".local/share/open-webui/webui.db");
    if db.exists() {
        // The system's Python, or else the chat page's own, which is always there with it.
        const OWN_PYTHON: &str = "/var/lib/discovery-ai/tools/open-webui/bin/python";
        let python = if Path::new("/usr/bin/python3").exists() || !Path::new(OWN_PYTHON).exists() { "python3" } else { OWN_PYTHON };
        let o = util::run(&[python, "-I", "-c", LIGHT_CHAT_PY, &db.to_string_lossy()])?;
        if o.code == 3 {
            return Ok(());
        }
        if o.code != 0 {
            crate::bail!("{}", o.err.lines().last().unwrap_or("python3 stopped").trim());
        }
        util::log("local AI: chat page's built-in tools are off unless a model asks for them");
    }
    if let Some(d) = marker.parent() {
        fs::create_dir_all(d)?;
    }
    util::write_atomic(&marker, b"", 0o644)?;
    Ok(())
}

/// The environment Open WebUI starts with. It reads these the first time it
/// runs; after that its own settings pages take over.
pub fn webui_env(s: &Settings, home: &Path, token: &str) -> String {
    let mut out = format!(
        "DATA_DIR={}/.local/share/open-webui\nOLLAMA_BASE_URL=http://127.0.0.1:11434\nENABLE_OPENAI_API=False\nPORT={WEBUI_PORT}\nSCARF_NO_ANALYTICS=true\nDO_NOT_TRACK=true\nANONYMIZED_TELEMETRY=false\n",
        home.display()
    );
    // Single quotes keep the double quotes inside for systemd's settings-file reader.
    out.push_str(&format!("DEFAULT_MODEL_METADATA='{WEBUI_MODEL_DEFAULTS}'\n"));
    if s.voice {
        // Speech to text with Whisper and spoken replies, both on this computer.
        out.push_str("WHISPER_MODEL=base\nAUDIO_TTS_ENGINE=transformers\n");
    }
    if s.files {
        let conn = json!([{
            "url": format!("http://127.0.0.1:{FILES_PORT}"), "path": "openapi.json", "auth_type": "bearer", "key": token,
            "config": { "enable": true, "access_control": null },
            "info": { "name": "Your files", "description": "Files in the folders you chose to share" }
        }]);
        // Single quotes keep the double quotes inside for systemd's settings-file reader.
        out.push_str(&format!("TOOL_SERVER_CONNECTIONS='{conn}'\n"));
    }
    out
}

/// What the graphics memory found is good for, in plain words.
pub fn vram_words(mb: u64) -> &'static str {
    match mb {
        0 => "It will show which models fit when you pick one.",
        1..=5_000 => "This computer's graphics memory suits small models.",
        5_001..=13_000 => "This computer's graphics memory is enough for mid-size models.",
        _ => "This computer's graphics memory is enough for large models.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    #[test]
    fn a_folder_closed_in_another_window_stays_closed() {
        let h = std::env::temp_dir().join(format!("discovery-ai-change-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        Settings::change(&h, |s| s.folders = vec!["Documents".into(), "Work".into()]).unwrap();
        // One window has this copy open while the other takes Work away.
        let old = Settings::for_user(&h);
        Settings::change(&h, |s| {
            s.folders.retain(|f| f != "Work");
            s.never.push("Documents/Private".into());
        })
        .unwrap();
        let now = Settings::change(&h, |s| s.set_edit("Documents", true)).unwrap();
        assert_ne!(old, now);
        assert_eq!((now.folders.clone(), now.never.clone()), (vec!["Documents".to_string()], vec!["Documents/Private".to_string()]));
        assert!(now.can_edit("Documents"));
        assert_eq!(Settings::for_user(&h), now);
        // Many at once: each is there.
        std::thread::scope(|t| {
            for i in 0..20 {
                let h = &h;
                t.spawn(move || Settings::change(h, |s| s.never.push(format!("n{i}"))).unwrap());
            }
        });
        assert_eq!(Settings::for_user(&h).never.len(), 21);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_damaged_copy_shares_nothing_by_itself() {
        let h = std::env::temp_dir().join(format!("discovery-ai-damaged-{}", std::process::id()));
        let own = Settings::own(&h);
        fs::create_dir_all(own.parent().unwrap()).unwrap();
        for bad in ["", "{\"folders\": [\"Documents\"], \"never\": [\"Documents/Private\"], \"edit\": tr", "{\"folders\": [\"Documents\"], \"edit\": true, \"never\": 5, \"models\": \"/home/AI\"}"] {
            fs::write(&own, bad).unwrap();
            let s = Settings::for_user(&h);
            assert!(!s.files && s.editable().is_empty() && s.folders.is_empty(), "{bad}: {s:?}");
        }
        fs::write(&own, "{\"never\": [\"Documents/Private\"], \"folders\": 1}").unwrap();
        assert_eq!(Settings::for_user(&h).never, ["Documents/Private"]);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn models_get_a_folder_of_their_own() {
        let t = scratch("models-folder");
        assert!(models_folder_refused(&t.join("Documents")).unwrap().contains("Documents/AI-models"));
        assert!(models_folder_refused(Path::new("/usr/bin")).is_some() && models_folder_refused(Path::new("/etc/new/x")).is_some());
        symlink("/usr/share", t.join("sly")).unwrap();
        assert!(models_folder_refused(&t.join("sly/new")).is_some());
        // New, empty, or the models' folder already.
        assert_eq!(models_folder_refused(&t.join("AI Models/new")), None);
        fs::create_dir_all(t.join("AI Models")).unwrap();
        assert_eq!(models_folder_refused(&t.join("AI Models")), None);
        fs::create_dir_all(t.join("AI Models/blobs")).unwrap();
        fs::write(t.join("AI Models/readme"), "").unwrap();
        assert_eq!(models_folder_refused(&t.join("AI Models")), None);
        let _ = fs::remove_dir_all(&t);
    }

    fn scratch(name: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("discovery-ai-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        for d in ["Documents/Taxes", "Documents/Private", "Pictures", "Downloads", ".ssh", "Documents/.hidden"] {
            fs::create_dir_all(t.join(d)).unwrap();
        }
        fs::write(t.join("Documents/notes.txt"), "Buy cat food\nCall the vet about Juniper\n").unwrap();
        fs::write(t.join("Documents/Taxes/2025.txt"), "refund expected").unwrap();
        fs::write(t.join("Documents/Private/diary.txt"), "secret").unwrap();
        fs::write(t.join("Documents/.hidden/key"), "secret").unwrap();
        fs::write(t.join("Downloads/installer.txt"), "not shared").unwrap();
        fs::write(t.join(".ssh/id_ed25519"), "PRIVATE KEY").unwrap();
        fs::write(t.join("Pictures/cat.jpg"), [0xFFu8, 0xD8, 0, 0, 1, 2, 3]).unwrap();
        symlink(t.join(".ssh/id_ed25519"), t.join("Documents/link-to-key")).unwrap();
        symlink(t.join("Downloads"), t.join("Documents/link-to-downloads")).unwrap();
        t
    }

    fn settings(edit: bool) -> Settings {
        Settings { folders: vec!["Documents".into(), "Pictures".into()], edit, never: vec!["Documents/Private".into()], ..Default::default() }
    }

    #[test]
    fn usual_folders_are_found_under_their_translated_names() {
        let home = std::env::temp_dir().join(format!("discovery-ai-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        for d in ["Images", ".config", "Musik"] {
            fs::create_dir_all(home.join(d)).unwrap();
        }
        fs::write(home.join("Images/chat.jpg"), [0xFFu8, 0xD8, 0, 0]).unwrap();
        fs::write(home.join("notes.txt"), "not shared").unwrap();
        // Documents was deleted: the desktop then points it at the home folder.
        fs::write(home.join(".config/user-dirs.dirs"), "# made by xdg-user-dirs-update\nXDG_PICTURES_DIR=\"$HOME/Images\"\nXDG_DOCUMENTS_DIR=\"$HOME/\"\nXDG_MUSIC_DIR=\"/somewhere/else\"\n").unwrap();
        let s = Settings { folders: vec!["Pictures".into(), "Documents".into(), "Music".into()], ..Default::default() };
        let g = Guard::new(&s, &home);
        let images = fs::canonicalize(home.join("Images")).unwrap();
        // Only the pictures folder: not the home folder, not a place outside it.
        assert_eq!(g.roots(), &[images.clone()]);
        assert_eq!(g.existing("Pictures/chat.jpg", &home).unwrap(), images.join("chat.jpg"));
        assert!(g.existing("notes.txt", &home).is_err());
        assert!(g.existing("Documents/notes.txt", &home).is_err());
        // A folder really called Pictures wins over the note.
        fs::create_dir_all(home.join("Pictures")).unwrap();
        assert_eq!(Guard::new(&s, &home).roots(), &[fs::canonicalize(home.join("Pictures")).unwrap()]);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn only_shared_folders_can_be_read() {
        let home = scratch("read");
        let g = Guard::new(&settings(false), &home);
        let ask = |path: &str, body: Value| handle(&g, &home, path, &body);
        let docs = home.join("Documents").display().to_string();
        let (st, v) = ask("/read", json!({ "path": format!("{docs}/notes.txt") }));
        assert_eq!(st, 200);
        assert!(v["text"].as_str().unwrap().contains("Juniper"));
        // Relative to the home folder works too.
        assert_eq!(ask("/read", json!({ "path": "Documents/Taxes/2025.txt" })).0, 200);
        // Everything else is refused: other folders, hidden things, the off-limits folder,
        // links that lead out, and climbing out with "..".
        for bad in [
            format!("{}/Downloads/installer.txt", home.display()),
            format!("{}/.ssh/id_ed25519", home.display()),
            format!("{docs}/Private/diary.txt"),
            format!("{docs}/.hidden/key"),
            format!("{docs}/link-to-key"),
            format!("{docs}/link-to-downloads/installer.txt"),
            format!("{docs}/../.ssh/id_ed25519"),
            "/etc/passwd".to_string(),
        ] {
            let (st, v) = ask("/read", json!({ "path": bad }));
            assert_eq!(st, 403, "{bad}: {v}");
        }
        // A picture is recognised as not being text.
        let (st, v) = ask("/read", json!({ "path": "Pictures/cat.jpg" }));
        assert_eq!(st, 200);
        assert!(v.get("text").is_none() && v["note"].as_str().unwrap().contains("not a text file"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn listing_and_searching_stay_inside() {
        let home = scratch("list");
        let g = Guard::new(&settings(false), &home);
        let ask = |path: &str, body: Value| handle(&g, &home, path, &body);
        let (_, v) = ask("/list", json!({}));
        assert_eq!(v["entries"].as_array().unwrap().len(), 2);
        let (_, v) = ask("/list", json!({ "folder": "Documents" }));
        let names: Vec<String> = v["entries"].as_array().unwrap().iter().map(|e| e["path"].as_str().unwrap().rsplit('/').next().unwrap().to_string()).collect();
        assert!(names.contains(&"notes.txt".to_string()) && names.contains(&"Taxes".to_string()));
        assert!(!names.contains(&"Private".to_string()) && !names.contains(&".hidden".to_string()), "{names:?}");
        assert_eq!(ask("/list", json!({ "folder": "Downloads" })).0, 403);
        let (_, v) = ask("/search", json!({ "query": "2025" }));
        assert_eq!(v["matches"].as_array().unwrap().len(), 1);
        let (_, v) = ask("/search", json!({ "query": "vet juniper", "inside_files": true }));
        assert_eq!(v["matches"][0]["line"], "Call the vet about Juniper");
        // Nothing from the off-limits folder, hidden folders, or through links.
        for q in ["diary", "key", "installer", "secret"] {
            let (_, v) = ask("/search", json!({ "query": q, "inside_files": true }));
            assert!(v["matches"].as_array().unwrap().is_empty(), "{q}: {v}");
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_search_reads_only_so_much_and_only_so_long() {
        let mut b = ReadBudget::new(100, std::time::Duration::from_secs(60));
        assert!(b.take(60) && !b.spent());
        assert!(!b.take(41), "more than is left");
        assert!(b.spent() && !b.take(1), "and nothing more after that");
        let late = ReadBudget::new(100, std::time::Duration::ZERO);
        assert!(late.spent());
    }

    #[test]
    fn a_search_with_a_word_too_many_still_finds_the_file() {
        let home = scratch("search-near");
        fs::write(home.join("Documents/Q3.csv"), "region,month,sales\nNorth,July,12400\n").unwrap();
        let g = Guard::new(&settings(false), &home);
        let find = |q: &str, inside: bool| handle(&g, &home, "/search", &json!({ "query": q, "inside_files": inside })).1;
        let v = find("Q3 sales region", false);
        assert!(v["matches"][0]["path"].as_str().unwrap().ends_with("Q3.csv") && v["note"].is_string(), "{v}");
        // A question and not only what it is about.
        fs::write(home.join("Documents/club.txt"), "Chess club\nPaulo Reyes, chair\nMarisol Vega, treasurer\n").unwrap();
        fs::write(home.join("Documents/fence.txt"), "14 posts, 40 boards, quote from Delgado\n").unwrap();
        for q in ["files mentioning Marisol Vega", "Which files mention Marisol Vega?", "\"Marisol Vega\""] {
            let v = find(q, true);
            assert!(v["matches"].as_array().unwrap().len() == 1 && v["matches"][0]["line"] == "Marisol Vega, treasurer", "{q}: {v}");
        }
        assert!(find("files mentioning Oswald Pratt", true)["matches"].as_array().unwrap().is_empty());
        // Its words on different lines are still its words.
        let v = find("july sales", true);
        assert!(v["matches"][0]["path"].as_str().unwrap().ends_with("Q3.csv") && v["note"].is_null(), "{v}");
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn search_limit_applies_across_all_shared_roots() {
        let home = scratch("search-limit");
        for folder in ["Documents", "Pictures"] {
            for i in 0..40 {
                fs::write(home.join(folder).join(format!("match-{i:02}.txt")), "test").unwrap();
            }
        }
        let g = Guard::new(&settings(false), &home);
        let (_, v) = handle(&g, &home, "/search", &json!({"query":"match-"}));
        assert_eq!(v["matches"].as_array().unwrap().len(), 50);
        assert_eq!(v["stopped_early"], true);
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn changing_files_needs_permission_and_keeps_a_copy() {
        let home = scratch("write");
        let read_only = Guard::new(&settings(false), &home);
        let (st, _) = handle(&read_only, &home, "/write", &json!({ "path": "Documents/notes.txt", "content": "x" }));
        assert_eq!(st, 403);
        assert!(fs::read_to_string(home.join("Documents/notes.txt")).unwrap().contains("Juniper"));
        assert!(openapi(false)["paths"].get("/write").is_none() && openapi(true)["paths"].get("/write").is_some());

        let g = Guard::new(&settings(true), &home);
        let (st, v) = handle(&g, &home, "/write", &json!({ "path": "Documents/notes.txt", "content": "New list" }));
        assert_eq!(st, 200, "{v}");
        assert_eq!(fs::read_to_string(home.join("Documents/notes.txt")).unwrap(), "New list");
        let kept = v["earlier_copy"].as_str().unwrap();
        assert!(fs::read_to_string(kept).unwrap().contains("Juniper"), "the earlier contents are kept");
        assert_eq!(handle(&g, &home, "/write", &json!({ "path": "Documents/new.txt", "content": "hello" })).0, 200);
        for bad in ["Downloads/x.txt", ".bashrc", "Documents/.hidden/x", "Documents/Private/x.txt", "Documents/link-to-key", "Documents/link-to-downloads/x.txt", "Documents/../.bashrc", "Documents/nowhere/x.txt"] {
            let (st, v) = handle(&g, &home, "/write", &json!({ "path": bad, "content": "x" }));
            assert_eq!(st, 403, "{bad}: {v}");
        }
        assert_eq!(fs::read_to_string(home.join(".ssh/id_ed25519")).unwrap(), "PRIVATE KEY");
        assert!(!home.join("Downloads/x.txt").exists() && !home.join(".bashrc").exists());
        let _ = fs::remove_dir_all(&home);
    }

    /// Cut off while the earlier contents are copied: a copy may only move so
    /// many bytes in the program this test starts, then the system ends it.
    #[test]
    fn half_an_earlier_copy_never_passes_for_all_of_it() {
        if let Some(home) = std::env::var_os("DISCOVERY_TEST_CUT_COPY").map(PathBuf::from) {
            let most = libc::rlimit { rlim_cur: 100_000, rlim_max: 100_000 };
            // SAFETY: a limit of this program alone.
            unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &most) };
            handle(&Guard::new(&settings(true), &home), &home, "/write", &json!({ "path": "Documents/notes.txt", "content": "new" }));
            return;
        }
        let home = scratch("cut-copy");
        let old = "Juniper\n".repeat(50_000);
        fs::write(home.join("Documents/notes.txt"), &old).unwrap();
        let s = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "ai::tests::half_an_earlier_copy_never_passes_for_all_of_it"]).env("DISCOVERY_TEST_CUT_COPY", &home).stdout(std::process::Stdio::null()).status().unwrap();
        assert!(!s.success(), "it was cut off");
        assert_eq!(fs::read_to_string(home.join("Documents/notes.txt")).unwrap(), old);
        let kept = home.join(".local/share/discovery/ai-changes");
        fn all(d: &Path) -> Vec<PathBuf> {
            fs::read_dir(d).into_iter().flatten().flatten().flat_map(|e| if e.path().is_dir() { all(&e.path()) } else { vec![e.path()] }).collect()
        }
        assert!(!all(&kept).iter().any(|f| f.ends_with("notes.txt")), "{:?}", all(&kept));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn each_folder_has_its_own_choice() {
        let home = scratch("per-folder");
        fs::create_dir_all(home.join("Documents/Notes")).unwrap();
        let mut s = settings(false);
        s.folders.push("Documents/Notes".into());
        s.set_edit("Pictures", true);
        s.set_edit("Downloads", true); // not shared: no effect
        assert_eq!(s.editable(), vec!["Pictures".to_string()]);
        assert!(!s.edit, "older builds read edit: only true when every folder may be changed");
        let g = Guard::new(&s, &home);
        assert!(g.edit);
        assert_eq!(handle(&g, &home, "/write", &json!({ "path": "Pictures/list.txt", "content": "x" })).0, 200);
        let (st, v) = handle(&g, &home, "/write", &json!({ "path": "Documents/notes.txt", "content": "x" }));
        assert_eq!(st, 403, "{v}");
        assert!(v["error"].as_str().unwrap().contains("may only read"));
        assert!(fs::read_to_string(home.join("Documents/notes.txt")).unwrap().contains("Juniper"));
        // A folder inside a read-only one can be changed when it is shared on its own as editable.
        s.set_edit("Documents/Notes", true);
        let g = Guard::new(&s, &home);
        assert_eq!(handle(&g, &home, "/write", &json!({ "path": "Documents/Notes/a.txt", "content": "x" })).0, 200);
        assert_eq!(handle(&g, &home, "/write", &json!({ "path": "Documents/b.txt", "content": "x" })).0, 403);
        let (_, f) = handle(&g, &home, "/folders", &json!({}));
        assert_eq!(f["can_change_files_in"].as_array().unwrap().len(), 2, "{f}");
        // Saved and read back; a folder no longer shared is no longer editable.
        let file = home.join("ai.json");
        s.folders.retain(|f| f != "Pictures");
        s.save(&file).unwrap();
        let back = Settings::load(&file).unwrap();
        assert_eq!(back.editable(), vec!["Documents/Notes".to_string()]);
        // A file from an older build: edit on meant every folder.
        fs::write(&file, r#"{"folders":["Documents","Pictures"],"edit":true}"#).unwrap();
        let old = Settings::load(&file).unwrap();
        assert!(old.can_edit("Documents") && old.can_edit("Pictures"));
        fs::write(&file, r#"{"folders":["Documents"],"edit":false}"#).unwrap();
        assert!(Settings::load(&file).unwrap().editable().is_empty());
        let mut all = old.clone();
        all.set_edit_all(true);
        all.save(&file).unwrap();
        assert!(Settings::load(&file).unwrap().edit);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn pipes_never_hold_a_request() {
        let home = scratch("pipe");
        let pipe = std::ffi::CString::new(home.join("Documents/feed").display().to_string()).unwrap();
        // SAFETY: a valid path; mkfifo only makes the pipe.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o644) }, 0);
        let g = Guard::new(&settings(false), &home);
        // Nobody writes to the pipe: reading or searching it would wait for ever.
        let (st, v) = handle(&g, &home, "/read", &json!({ "path": "Documents/feed" }));
        assert_eq!(st, 400, "{v}");
        let (st, v) = handle(&g, &home, "/search", &json!({ "query": "vet", "inside_files": true }));
        assert_eq!(st, 200);
        assert_eq!(v["matches"].as_array().unwrap().len(), 1, "{v}");
        assert!(handle(&g, &home, "/search", &json!({ "query": "feed" })).1["matches"].as_array().unwrap().is_empty());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn never_wins_over_shared() {
        let home = scratch("never");
        // The same folder on both lists, once by its short name and once in full.
        let s = Settings { folders: vec!["Documents".into(), "Documents/Private".into()], never: vec![home.join("Documents/Private").display().to_string()], ..Default::default() };
        let g = Guard::new(&s, &home);
        assert_eq!(g.roots().len(), 1);
        for q in ["diary", "secret"] {
            let (_, v) = handle(&g, &home, "/search", &json!({ "query": q, "inside_files": true }));
            assert!(v["matches"].as_array().unwrap().is_empty(), "{q}: {v}");
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_folder_is_the_same_however_it_is_typed() {
        let home = scratch("same");
        let full = home.join("Documents").display().to_string();
        symlink(home.join("Documents"), home.join("Papers")).unwrap();
        for typed in ["Documents", "./Documents", "Documents/.", full.as_str(), "Papers"] {
            assert!(same_folder(&home, "Documents", typed), "{typed}");
            assert!(same_folder(&home, typed, "Documents"), "{typed}");
        }
        for other in ["Documents/Taxes", "Pictures", "documents", "Documents2", "/Documents"] {
            assert!(!same_folder(&home, "Documents", other), "{other}");
        }
        // A folder that is not there (yet) is still told apart by its name.
        assert!(same_folder(&home, "Projects", "./Projects"));
        assert!(!same_folder(&home, "Projects", "Projects/a"));
        // What `discovery ai unshare Documents` does after `share /full/path/Documents`.
        let mut s = Settings { folders: vec![full.clone(), "Pictures".into()], ..Default::default() };
        s.folders.retain(|x| !same_folder(&home, x, "Documents"));
        assert_eq!(s.folders, ["Pictures"]);
        assert!(Guard::new(&s, &home).existing("Documents/notes.txt", &home).is_err());

        // The whole home folder, or a folder around it, under any name.
        let around = home.parent().unwrap().display().to_string();
        let whole = home.display().to_string();
        for typed in [".", "./", "", whole.as_str(), around.as_str(), "/", "Documents/.."] {
            assert!(holds_home(&home, typed), "{typed}");
        }
        for typed in ["Documents", "./Documents", full.as_str(), "Projects", "/mnt/big"] {
            assert!(!holds_home(&home, typed), "{typed}");
        }
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_change_keeps_the_file_as_it_was_in_every_other_way() {
        let home = scratch("keep");
        let g = Guard::new(&settings(true), &home);
        let notes = home.join("Documents/notes.txt");
        // A private file stays private (and a script stays runnable).
        fs::set_permissions(&notes, fs::Permissions::from_mode(0o700)).unwrap();
        // No contents, or contents that are not text, change nothing.
        for body in [json!({ "path": "Documents/notes.txt" }), json!({ "path": "Documents/notes.txt", "content": { "list": ["a"] } })] {
            let (st, v) = handle(&g, &home, "/write", &body);
            assert_eq!(st, 400, "{v}");
        }
        assert!(fs::read_to_string(&notes).unwrap().contains("cat food"));
        // Two changes straight after each other: the first copy kept still
        // holds what the person wrote, not the assistant's first version.
        let (st, first) = handle(&g, &home, "/write", &json!({ "path": "Documents/notes.txt", "content": "one" }));
        assert_eq!(st, 200, "{first}");
        let (st, second) = handle(&g, &home, "/write", &json!({ "path": "Documents/notes.txt", "content": "" }));
        assert_eq!(st, 200, "{second}");
        assert_eq!(fs::read_to_string(&notes).unwrap(), "");
        assert!(fs::read_to_string(first["earlier_copy"].as_str().unwrap()).unwrap().contains("cat food"));
        assert_eq!(fs::metadata(&notes).unwrap().permissions().mode() & 0o777, 0o700);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn odd_requests_are_dropped() {
        let home = scratch("odd");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = home.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let g = Guard::new(&settings(false), &h);
                serve_one(stream, &g, &h, "sesame-sesame-sesame-sesame-sesame");
            }
        });
        let ask = |request: &[u8], then_stop: bool| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            // The service may hang up while this is still being sent.
            let _ = s.write_all(request);
            if then_stop {
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
            let mut out = Vec::new();
            let _ = s.read_to_end(&mut out);
            String::from_utf8_lossy(&out).into_owned()
        };
        // A header that is not valid text does not hide the ones after it:
        // another site's page is still turned away, token or not.
        let mut odd = b"POST /read HTTP/1.1\r\nHost: 127.0.0.1:8087\r\nAccept: \xff\xfe\r\nOrigin: https://evil.example\r\n".to_vec();
        odd.extend_from_slice(b"Authorization: Bearer sesame-sesame-sesame-sesame-sesame\r\nContent-Length: 0\r\n\r\n");
        assert!(ask(&odd, false).starts_with("HTTP/1.1 403"));
        // Headers without end get no answer, and at once (the caller stays
        // connected here, as one trying to hold the service up would).
        let mut long = b"POST /read HTTP/1.1\r\nHost: 127.0.0.1:8087\r\nX-Fill: ".to_vec();
        long.resize(long.len() + 2 * MAX_HEAD as usize, b'a');
        let started = Instant::now();
        assert!(!ask(&long, false).starts_with("HTTP/"));
        assert!(started.elapsed() < Duration::from_secs(10));
        // A request cut off before its headers end is not carried out.
        assert!(!ask(b"GET /openapi.json HTTP/1.1\r\nHost: localhost:8087\r\n", true).starts_with("HTTP/"));
        // And the service still answers the next caller.
        assert!(ask(b"GET /openapi.json HTTP/1.1\r\nHost: localhost:8087\r\n\r\n", false).starts_with("HTTP/1.1 200"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn the_service_needs_the_token_and_a_local_caller() {
        let home = scratch("serve");
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = home.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let g = Guard::new(&settings(false), &h);
                serve_one(stream, &g, &h, "sesame-sesame-sesame-sesame-sesame");
            }
        });
        let ask = |head: &str, body: &str| {
            let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(s, "{head}\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out
        };
        let body = r#"{"path":"Documents/notes.txt"}"#;
        let good = ask("POST /read HTTP/1.1\r\nHost: 127.0.0.1:8087\r\nAuthorization: Bearer sesame-sesame-sesame-sesame-sesame", body);
        assert!(good.starts_with("HTTP/1.1 200") && good.contains("Juniper"), "{good}");
        assert!(ask("POST /read HTTP/1.1\r\nHost: 127.0.0.1:8087", body).starts_with("HTTP/1.1 401"));
        assert!(ask("POST /read HTTP/1.1\r\nHost: 127.0.0.1:8087\r\nAuthorization: Bearer wrong", body).starts_with("HTTP/1.1 401"));
        // A web page elsewhere that reaches this port through the browser is refused even with the token.
        assert!(ask("POST /read HTTP/1.1\r\nHost: evil.example\r\nAuthorization: Bearer sesame-sesame-sesame-sesame-sesame", body).starts_with("HTTP/1.1 403"));
        assert!(ask("POST /read HTTP/1.1\r\nHost: 127.0.0.1:8087\r\nOrigin: https://evil.example\r\nAuthorization: Bearer sesame-sesame-sesame-sesame-sesame", body).starts_with("HTTP/1.1 403"));
        let api = ask("GET /openapi.json HTTP/1.1\r\nHost: localhost:8087", "");
        assert!(api.contains("read_file") && !api.contains("write_file"));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn an_older_chat_page_drops_its_built_in_tools_once() {
        let home = scratch("light-chat");
        let dir = home.join(".local/share/open-webui");
        fs::create_dir_all(&dir).unwrap();
        let db = dir.join("webui.db");
        let py = |code: &str| {
            let o = util::run(&["python3", "-I", "-c", code, &db.to_string_lossy()]).unwrap();
            assert_eq!(o.code, 0, "{}", o.err);
            o.out.trim().to_string()
        };
        const READ: &str = "import sqlite3,sys\nprint(sqlite3.connect(sys.argv[1]).execute(\"select value from config where key='models.default_metadata'\").fetchone()[0])";
        // As Open WebUI 0.14 leaves it after its first start.
        py("import sqlite3,sys\nd=sqlite3.connect(sys.argv[1])\nd.execute('create table config (key text primary key, value json not null, updated_at bigint)')\nd.execute(\"insert into config values ('models.default_metadata','{}',1)\")\nd.execute(\"insert into config values ('notes.enable','true',1)\")\nd.commit()");
        light_chat_once(&home).unwrap();
        assert_eq!(py(READ), r#"{"capabilities": {"builtin_tools": false}}"#);
        assert!(home.join(".local/state/discovery/chat-built-in-tools-off").exists());
        // Turned back on in the chat page later: not touched a second time.
        py("import sqlite3,sys\nd=sqlite3.connect(sys.argv[1])\nd.execute(\"update config set value='{}' where key='models.default_metadata'\")\nd.commit()");
        light_chat_once(&home).unwrap();
        assert_eq!(py(READ), "{}");
        // Somebody's own choice, and their other defaults, are kept.
        fs::remove_file(home.join(".local/state/discovery/chat-built-in-tools-off")).unwrap();
        py("import sqlite3,sys\nd=sqlite3.connect(sys.argv[1])\nd.execute(\"update config set value='{\\\"capabilities\\\": {\\\"builtin_tools\\\": true, \\\"vision\\\": false}}' where key='models.default_metadata'\")\nd.commit()");
        light_chat_once(&home).unwrap();
        assert_eq!(py(READ), r#"{"capabilities": {"builtin_tools": true, "vision": false}}"#);
        // A store laid out differently (before 0.14) is left alone, and looked at again later.
        fs::remove_file(home.join(".local/state/discovery/chat-built-in-tools-off")).unwrap();
        fs::remove_file(&db).unwrap();
        py("import sqlite3,sys\nd=sqlite3.connect(sys.argv[1])\nd.execute('create table config (id integer primary key, data json, version integer)')\nd.commit()");
        light_chat_once(&home).unwrap();
        assert!(!home.join(".local/state/discovery/chat-built-in-tools-off").exists());
        // No chat page yet: the starting options do it, nothing to note later.
        fs::remove_file(&db).unwrap();
        light_chat_once(&home).unwrap();
        assert!(home.join(".local/state/discovery/chat-built-in-tools-off").exists());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn first_run_settings() {
        let home = scratch("prepare");
        let token = prepare(&home).unwrap();
        assert_eq!(token.len(), 64);
        assert_eq!(prepare(&home).unwrap(), token, "the token is made once");
        assert_eq!(fs::metadata(home.join(".config/discovery/ai-files.token")).unwrap().permissions().mode() & 0o777, 0o600);
        let env = fs::read_to_string(home.join(".config/discovery/ai-webui.env")).unwrap();
        assert!(env.contains("OLLAMA_BASE_URL=http://127.0.0.1:11434") && env.contains(&token) && env.contains("AUDIO_TTS_ENGINE=transformers"));
        let quiet = Settings { voice: false, files: false, ..Default::default() };
        let env = webui_env(&quiet, &home, &token);
        assert!(!env.contains("TOOL_SERVER") && !env.contains("AUDIO_TTS"));
        assert!(env.contains(r#"DEFAULT_MODEL_METADATA='{"capabilities":{"builtin_tools":false}}'"#), "{env}");
        assert_eq!(vram_words(8_000), "This computer's graphics memory is enough for mid-size models.");
        let _ = fs::remove_dir_all(&home);
    }
}
