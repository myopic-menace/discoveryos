//! The apps on this computer, for Local AI's "Use the computer" (build
//! 5.156): which there are, which one the person means, opening it without
//! hunting for its picture on the screen, and telling whether a message asks
//! for something to be done in an app at all.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct App {
    /// The entry's file name without ".desktop".
    pub id: String,
    pub name: String,
    pub generic: String,
    pub path: PathBuf,
    pub categories: String,
    pub terminal: bool,
    /// It opens web pages.
    pub web: bool,
    /// It opens text files.
    pub text: bool,
    /// The person's own choice for web pages or for text files.
    pub chosen: bool,
    /// What its windows call themselves, where that isn't its id.
    pub class: String,
}

/// Where the entries are, the person's own first.
fn folders(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".local/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
        "/var/lib/flatpak/exports/share/applications".into(),
        "/usr/local/share/applications".into(),
        "/usr/share/applications".into(),
    ]
}

/// One entry, if it is an app a person would open.
pub fn read(path: &Path, text: &str) -> Option<App> {
    let mut a = App { id: path.file_stem()?.to_string_lossy().into_owned(), path: path.to_path_buf(), ..Default::default() };
    let mut inside = false;
    let (mut hidden, mut runs) = (false, false);
    for l in text.lines().map(str::trim) {
        if l.starts_with('[') {
            inside = l == "[Desktop Entry]";
            continue;
        }
        let Some((k, v)) = l.split_once('=').filter(|_| inside) else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "Name" => a.name = v.to_string(),
            "GenericName" => a.generic = v.to_string(),
            "Categories" => a.categories = v.to_string(),
            "Type" if v != "Application" => return None,
            "NoDisplay" | "Hidden" => hidden |= v == "true",
            "OnlyShowIn" => hidden |= !v.split(';').any(|d| d == "COSMIC"),
            "NotShowIn" => hidden |= v.split(';').any(|d| d == "COSMIC"),
            "StartupWMClass" => a.class = v.to_string(),
            "Terminal" => a.terminal = v == "true",
            "Exec" | "DBusActivatable" => runs |= !v.is_empty() && v != "false",
            "MimeType" => {
                a.web = v.split(';').any(|m| m == "x-scheme-handler/https");
                a.text = v.split(';').any(|m| m == "text/plain");
            }
            _ => {}
        }
    }
    (!hidden && runs && !a.name.is_empty()).then_some(a)
}

/// The apps in these folders. An entry in an earlier folder stands for the
/// ones of the same name in later ones (that is how one is hidden, too).
fn apps_in(folders: &[PathBuf]) -> Vec<App> {
    let (mut seen, mut out) = (HashSet::new(), Vec::new());
    for d in folders {
        let mut files: Vec<PathBuf> = fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "desktop")).collect();
        files.sort();
        for p in files {
            if !seen.insert(p.file_name().map(|n| n.to_owned())) {
                continue;
            }
            if let Some(a) = fs::read(&p).ok().and_then(|b| read(&p, &String::from_utf8_lossy(&b))) {
                out.push(a);
            }
        }
    }
    out
}

type Kept = Option<(std::time::Instant, PathBuf, Vec<App>)>;
static KEPT: std::sync::Mutex<Kept> = std::sync::Mutex::new(None);

/// Every app the person could open from the launcher. Looked at anew at most
/// twice a minute, beside what asks for it: a chat does so while somebody
/// types, which stood still for a moment each time.
pub fn apps(home: &Path) -> Vec<App> {
    static LOOKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    use std::sync::atomic::Ordering::SeqCst;
    let mut kept = crate::util::held(&KEPT);
    if let Some((at, _, all)) = kept.as_ref().filter(|k| k.1 == home) {
        if at.elapsed().as_secs() >= 30 && !LOOKING.swap(true, SeqCst) {
            let home = home.to_path_buf();
            std::thread::spawn(move || {
                if let Some(new) = crate::util::caught(|| read_apps(&home)) {
                    *crate::util::held(&KEPT) = Some((std::time::Instant::now(), home, new));
                }
                LOOKING.store(false, SeqCst);
            });
        }
        return all.clone();
    }
    let all = read_apps(home);
    *kept = Some((std::time::Instant::now(), home.to_path_buf(), all.clone()));
    all
}

fn read_apps(home: &Path) -> Vec<App> {
    let mut all = apps_in(&folders(home));
    for kind in ["x-scheme-handler/https", "text/plain"] {
        if let Some(id) = chosen_for(kind) {
            for a in all.iter_mut().filter(|a| a.id == id) {
                a.chosen = true;
            }
        }
    }
    all
}

/// Is this a job for the person's own apps?
pub fn wants(home: &Path, text: &str) -> bool {
    // Long texts are to be worked on, not done.
    text.len() < 2000 && (crate::localai_show::asks_to_repeat(home, text) || asks_for_computer(text, &apps(home)) && (!crate::localai_fix::troubled(text) || text.to_lowercase().contains("use my computer")))
}

/// The person's app for a kind of file.
fn chosen_for(kind: &str) -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let o = Command::new("xdg-mime").args(["query", "default", kind]).stderr(Stdio::null()).output().ok()?;
    let t = String::from_utf8_lossy(&o.stdout).trim().trim_end_matches(".desktop").to_string();
    (!t.is_empty()).then_some(t)
}

fn plain(s: &str) -> String {
    let t: String = s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let skip = ["the", "app", "application", "program", "my", "a", "an", "cosmic", "gnome", "window"];
    let w: Vec<&str> = t.split_whitespace().filter(|w| !skip.contains(w)).collect();
    w.join(" ")
}

/// Names people use for a kind of app, whatever the one here is called.
fn kind(name: &str) -> Option<&'static str> {
    Some(match name {
        "browser" | "web browser" | "internet" | "internet browser" | "web" => "browser",
        "text editor" | "editor" | "notepad" | "text file" => "text",
        "file manager" | "file browser" | "files" | "folder" | "folders" => "files",
        "calculator" | "calc" => "calculator",
        "settings" | "system settings" | "control panel" | "preferences" => "settings",
        "mail" | "email" | "e mail" | "mail program" => "mail",
        "music player" | "music" => "music",
        "software store" | "store" | "app store" => "store",
        "terminal" | "console" | "command line" => "terminal",
        _ => return None,
    })
}

fn is_kind(a: &App, k: &str) -> bool {
    let cat = |c: &str| a.categories.split(';').any(|x| x.eq_ignore_ascii_case(c));
    match k {
        "browser" => a.web && cat("WebBrowser") || a.web && a.chosen,
        "text" => a.text && (a.chosen || cat("TextEditor") || a.id.contains("CosmicEdit")),
        "files" => cat("FileManager") || a.id == "com.system76.CosmicFiles",
        "calculator" => cat("Calculator") || a.name.to_lowercase().contains("calculator"),
        "settings" => a.id == "com.system76.CosmicSettings",
        "mail" => cat("Email"),
        "music" => cat("Player") && !cat("Video") && !cat("AudioVideo") || cat("Music"),
        "store" => a.id == "com.system76.CosmicStore" || cat("PackageManager"),
        "terminal" => is_terminal(a),
        _ => false,
    }
}

/// Never opened by Local AI: a terminal could change anything, and its own
/// window holds the OK button.
pub fn is_terminal(a: &App) -> bool {
    a.terminal || a.categories.split(';').any(|x| x == "TerminalEmulator") || a.id == "com.system76.CosmicTerm"
}

pub fn is_browser(a: &App) -> bool {
    is_kind(a, "browser")
}

pub fn is_own(a: &App) -> bool {
    a.id == "org.discoveryos.LocalAI"
}

fn best<'a>(all: &'a [App], f: &dyn Fn(&App) -> bool) -> Option<&'a App> {
    all.iter().filter(|a| f(a)).max_by_key(|a| (a.chosen, std::cmp::Reverse(a.name.len())))
}

/// The app that is called just this, or the one for what it says ("the
/// calculator"). Nothing that is only like it.
pub fn called<'a>(all: &'a [App], name: &str) -> Option<&'a App> {
    let n = plain(name);
    if n.is_empty() {
        return None;
    }
    best(all, &|a| plain(&a.name) == n || a.id.eq_ignore_ascii_case(name.trim()))
        .or_else(|| kind(&n).and_then(|k| best(all, &|a| is_kind(a, k))))
        .or_else(|| best(all, &|a| !a.generic.is_empty() && plain(&a.generic) == n))
}

/// Which app does this name mean?
pub fn find<'a>(all: &'a [App], name: &str) -> Option<&'a App> {
    let n = plain(name);
    if n.is_empty() {
        // Nothing left of "the app": there is none by that name.
        return None;
    }
    let by = |f: &dyn Fn(&App) -> bool| best(all, f);
    called(all, name)
        .or_else(|| {
            // Whole words only: "Files" isn't "ProFiles".
            let has = |hay: &str, x: &str| format!(" {hay} ").contains(&format!(" {x} "));
            (n.len() >= 3).then(|| by(&|a| has(&plain(&a.name), &n) || plain(&a.name).len() >= 3 && has(&n, &plain(&a.name)))).flatten()
        })
}

/// The names to tell the looking model, short enough for a small one.
pub fn names(all: &[App]) -> String {
    let mut n: Vec<&str> = all.iter().filter(|a| !is_terminal(a) && !is_own(a) && !a.id.starts_with("com.system76.CosmicSettings.")).map(|a| a.name.as_str()).collect();
    n.sort_by_key(|x| x.to_lowercase());
    n.dedup();
    n.truncate(80);
    n.join(", ")
}

/// The app a window belongs to, by what the window calls its app.
pub fn of_window<'a>(all: &'a [App], app_id: &str) -> Option<&'a App> {
    if app_id.is_empty() {
        return None;
    }
    let by = |f: &dyn Fn(&App) -> bool| all.iter().find(|a| f(a));
    by(&|a| a.id.eq_ignore_ascii_case(app_id) || a.class.eq_ignore_ascii_case(app_id)).or_else(|| {
        // "firefox" for org.mozilla.firefox, "Brave-browser" for brave-browser.
        let last = |t: &str| t.rsplit('.').next().unwrap_or(t).to_lowercase();
        by(&|a| last(&a.id) == last(app_id) || a.name.eq_ignore_ascii_case(app_id))
    })
}

/// Start an app the way the launcher does. It keeps running by itself.
pub fn open(a: &App) -> Result<(), String> {
    start(Command::new("gio").arg("launch").arg(telling(a).as_deref().unwrap_or(&a.path)), &a.name)
}

/// Open a web page in the person's browser.
pub fn open_address(url: &str) -> Result<(), String> {
    start(Command::new("xdg-open").arg(url), url)
}

/// Brave, Chrome and the others made from Chromium tell what is on a page
/// only when they were started with this. One that runs already doesn't
/// mind: it opens the page as it is.
const TELLS: &str = "--force-renderer-accessibility";

/// The app's own launcher with that added, for browsers that need it.
fn telling(a: &App) -> Option<PathBuf> {
    if cfg!(test) || !crate::localai_names::can() || !is_kind(a, "browser") {
        return None;
    }
    let with = with_telling(&fs::read_to_string(&a.path).ok()?)?;
    let f = crate::util::runtime_dir().join(format!("discovery-local-ai-{}", a.path.file_name()?.to_string_lossy()));
    crate::util::write_atomic(&f, with.as_bytes(), 0o600).ok()?;
    Some(f)
}

fn with_telling(launcher: &str) -> Option<String> {
    let mut main = false;
    let mut done = false;
    let mut out = String::new();
    for l in launcher.lines() {
        if l.starts_with('[') {
            main = l.trim() == "[Desktop Entry]";
        }
        match l.strip_prefix("Exec=").filter(|_| main && !done) {
            Some(e) if ["brave", "chrom", "vivaldi", "edge", "opera"].iter().any(|n| e.to_lowercase().contains(n)) => {
                // Before the page's address, which Flatpak puts between @@.
                let at = [" @@", " %"].iter().filter_map(|m| e.find(m)).min().unwrap_or(e.trim_end().len());
                out.push_str(&format!("Exec={} {TELLS}{}", &e[..at], &e[at..]));
                done = true;
            }
            _ => out.push_str(l),
        }
        out.push('\n');
    }
    done.then_some(out)
}

/// The kinds of file with this name's ending, as launchers name them. Only
/// plain documents and pictures: nothing that runs.
pub fn kinds_of(name: &str) -> Option<&'static [&'static str]> {
    Some(match name.rsplit_once('.')?.1.to_lowercase().as_str() {
        "txt" | "log" | "ini" | "conf" => &["text/plain"],
        "md" => &["text/markdown", "text/plain"],
        "csv" => &["text/csv", "text/plain"],
        "pdf" => &["application/pdf"],
        "png" => &["image/png"],
        "jpg" | "jpeg" => &["image/jpeg"],
        "webp" => &["image/webp"],
        "odt" => &["application/vnd.oasis.opendocument.text"],
        "ods" => &["application/vnd.oasis.opendocument.spreadsheet"],
        "odp" => &["application/vnd.oasis.opendocument.presentation"],
        "docx" => &["application/vnd.openxmlformats-officedocument.wordprocessingml.document"],
        "xlsx" => &["application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"],
        "pptx" => &["application/vnd.openxmlformats-officedocument.presentationml.presentation"],
        _ => return None,
    })
}

/// Is this an app for such a file, by its own account? Not a browser or a file
/// manager, which are opened for something else.
pub fn is_for(a: &App, file: &str) -> bool {
    let Some(kinds) = kinds_of(file) else { return false };
    let launcher = fs::read_to_string(&a.path).unwrap_or_default();
    let opens: Vec<&str> = launcher.lines().find_map(|l| l.strip_prefix("MimeType=")).unwrap_or_default().split(';').collect();
    !a.web && !opens.contains(&"inode/directory") && opens.iter().any(|m| kinds.contains(m))
}

/// Browsers from Flathub that read a file of switches when they start, and
/// that file's name.
const SWITCHED: [(&str, &str); 3] = [("com.brave.Browser", "brave-flags.conf"), ("com.vivaldi.Vivaldi", "vivaldi-flags.conf"), ("com.opera.Opera", "opera-flags.conf")];
/// Tells the page's names, leaving out what only screen readers need.
const TELLS_ALWAYS: &str = "--force-renderer-accessibility=basic";
const LISTENED: &str = "ACCESSIBILITY_ENABLED=1";

/// While Use the computer is on, these browsers tell what is on a page
/// however they are started, also by the person: a browser that was open
/// already told nothing, and then every button had to be found in a picture.
/// Counts from the browser's next start. With it off, only what was added
/// here is taken away again.
pub fn keep_telling(home: &Path, on: bool) {
    let noted = crate::localai::data_dir(home).join("telling.json");
    let ours: Vec<String> = crate::localai_mend::list(&noted);
    if !on && ours.is_empty() {
        return;
    }
    let all = if on { apps(home) } else { Vec::new() };
    let mut now = Vec::new();
    for (app, file) in SWITCHED {
        let had = ours.iter().any(|o| o == app);
        let want = on && all.iter().any(|a| a.id == app && a.path.to_string_lossy().contains("/flatpak/"));
        if want && !had && on_its_own(home, app, file) {
            continue;
        }
        if had || want {
            let _ = line_in(&home.join(".var/app").join(app).join("config").join(file), None, TELLS_ALWAYS, want);
            let _ = line_in(&home.join(".local/share/flatpak/overrides").join(app), Some("[Environment]"), LISTENED, want);
        }
        if want {
            now.push(app);
        }
    }
    if ours != now {
        let _ = fs::create_dir_all(crate::localai::data_dir(home)).map(|()| crate::util::write_atomic(&noted, serde_json::to_string(&now).unwrap_or_default().as_bytes(), 0o600));
    }
}

/// Did the person set one of these up themselves? Then it stays theirs.
fn on_its_own(home: &Path, app: &str, file: &str) -> bool {
    let has = |p: PathBuf, w: &str| fs::read_to_string(p).is_ok_and(|t| t.lines().any(|l| l.trim_start().starts_with(w)));
    has(home.join(".var/app").join(app).join("config").join(file), TELLS) || has(home.join(".local/share/flatpak/overrides").join(app), "ACCESSIBILITY_ENABLED")
}

/// Put a line into a file (under this heading, if it has them), or take it
/// out again. Everything else in it stays as it is.
fn line_in(path: &Path, heading: Option<&str>, line: &str, there: bool) -> crate::util::Result<()> {
    let old = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let mut lines: Vec<&str> = old.lines().collect();
    if lines.iter().any(|l| l.trim() == line) == there {
        return Ok(());
    }
    if there {
        match heading {
            None => lines.push(line),
            Some(h) => match lines.iter().position(|l| l.trim() == h) {
                Some(i) => lines.insert(i + 1, line),
                None => lines.extend([h, line]),
            },
        }
    } else {
        lines.retain(|l| l.trim() != line);
        // A heading with nothing under it was put there with the line.
        if let Some(i) = heading.and_then(|h| lines.iter().position(|l| l.trim() == h)).filter(|i| lines[i + 1..].iter().find(|l| !l.trim().is_empty()).is_none_or(|l| l.starts_with('['))) {
            lines.remove(i);
        }
    }
    if lines.iter().all(|l| l.trim().is_empty()) {
        return fs::remove_file(path).map_err(Into::into);
    }
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    crate::util::write_atomic(path, (lines.join("\n") + "\n").as_bytes(), 0o644)
}

/// Open a web page in this browser.
pub fn open_with(a: &App, url: &str) -> Result<(), String> {
    start(Command::new("gio").arg("launch").arg(telling(a).as_deref().unwrap_or(&a.path)).arg(url), &a.name)
}

/// The browser these words name ("YouTube in Brave"), if they name one here.
/// The one named last wins: that is where it is now, or what was said since.
pub fn browser_in<'a>(all: &'a [App], words: &str) -> Option<&'a App> {
    let w: Vec<String> = words.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    all.iter()
        .filter(|a| is_kind(a, "browser"))
        .filter_map(|a| {
            // "Brave" for Brave Browser, "Chrome" for Google Chrome.
            let own = plain(&a.name);
            let at = own.split_whitespace().filter(|n| n.len() >= 3 && !["web", "browser", "google", "private"].contains(n)).filter_map(|n| w.iter().rposition(|x| x == n)).max()?;
            Some((at, a))
        })
        .max_by_key(|(at, _)| *at)
        .map(|(_, a)| a)
}

pub(crate) fn start(c: &mut Command, what: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map_err(|_| format!("{what} couldn't be opened."))?;
    // It hands the app over and ends; one that doesn't is left to itself.
    let began = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) | Err(_) => return Err(format!("{what} couldn't be opened.")),
            Ok(None) if began.elapsed().as_millis() > 1500 => {
                std::thread::spawn(move || child.wait());
                return Ok(());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(30)),
        }
    }
}

// ------------------------------------------------------------ what was asked

/// Said before what is really asked for.
pub(crate) const POLITE: [&str; 25] = [
    "help me ", "please ", "hey ", "ok ", "okay ", "now ", "then ", "and ", "also ", "next ", "first ", "just ", "can you ", "could you ", "would you ", "will you ", "local ai ", "i want you to ", "i need you to ", "i'd like you to ", "id like you to ", "go ahead and ", "try to ", "use my computer to ", "use the computer to ",
];

/// What one does in an app that is named after it.
const DOES: [&str; 39] = ["make ", "create ", "add ", "delete ", "remove ", "rename ", "move ", "copy ", "paste ", "save ", "select ", "choose ", "pick ", "check ", "tick ", "untick ", "play ", "pause ", "stop ", "find ", "look up ", "show me ", "sort ", "open ", "go to ", "visit ", "turn on ", "turn off ", "change ", "set ", "put ", "install ", "uninstall ", "send ", "start ", "watch ", "search ", "google ", "listen "];

/// Does this message ask for something to be done in the person's own apps
/// ("Open the calculator and...", "click Save", "in Firefox, go to...")?
/// Only when it clearly does: the person is told in so many words when such
/// a job wasn't done.
pub fn asks_for_computer(text: &str, all: &[App]) -> bool {
    let t = text.to_lowercase().replace('\u{2019}', "'");
    // Asked to be told, not to have it done.
    if [" how to ", " how do ", " how can i ", " how i can "].iter().any(|w| format!(" {t}").contains(w)) {
        return false;
    }
    if ["use my computer", "use the computer", "on my screen", "on the screen", "with the mouse", "with my mouse", "control my computer", "control the computer"].iter().any(|p| t.contains(p)) && !t.trim_start().starts_with("how ") {
        return true;
    }
    if asks_for_a_site(&t) {
        return true;
    }
    if asks_for_a_known_site(&t) || asks_for_windows(&t, all) || asks_for_whats_up(&t, all) || opens_a_name(text) {
        return true;
    }
    let (mut opens, mut did) = (false, false);
    // The dots and colons in an address or a file's name don't end a sentence.
    let whole: String = t.char_indices().map(|(i, c)| if matches!(c, '.' | ':' | ',' | '?') && t[i + c.len_utf8()..].starts_with(|n: char| !n.is_whitespace() && !matches!(n, '"' | '\'' | '\u{201d}')) { '\u{b7}' } else { c }).collect();
    for part in whole.split(['.', ',', ';', ':', '!', '?', '\n']).flat_map(|p| p.split(" and then ")).flat_map(|p| p.split(" and ")).flat_map(|p| p.split(" then ")) {
        let mut p = part.trim();
        while let Some(rest) = POLITE.iter().find_map(|w| p.strip_prefix(w)) {
            p = rest.trim_start();
        }
        let p = p.trim_matches(['"', '\'', '\u{201c}', '\u{201d}']);
        let after = |verbs: &[&str]| verbs.iter().find_map(|v| p.strip_prefix(v)).map(str::trim);
        // "open the calculator", "start Steam", "close Firefox"
        if let Some(what) = after(&["open up ", "open ", "launch ", "start up ", "start ", "close ", "quit ", "switch to ", "go to the ", "bring up ", "minimize ", "maximize "]) {
            if names_app(what, all) {
                return true;
            }
        }
        // "use Brave to find tickets", and "in Brave, find me tickets".
        if after(&["use ", "using ", "in ", "with "]).and_then(|w| w.split_once(" to ")).is_some_and(|(w, _)| p.starts_with("use ") && names_one_app(w, all)) {
            return true;
        }
        if opens && after(&["find ", "look ", "play ", "check ", "get ", "buy ", "order ", "book ", "show ", "watch ", "make ", "change ", "put ", "add ", "delete ", "save ", "copy ", "paste "]).is_some() {
            return true;
        }
        // "in Firefox go to...", "in the text editor type..."
        if let Some(what) = after(&["in ", "using ", "with "]) {
            // "Make a folder called Trips, with the Files app"
            if did && names_one_app(what, all) {
                return true;
            }
            opens |= names_app(what, all);
        }
        // "Write a list with milk, eggs and bread in the text editor": the
        // commas of a list don't end the wish.
        if did && !words_of(&t).any(|w| matches!(w, "script" | "code" | "function" | "essay" | "story" | "poem" | "report")) && p.split_whitespace().count() <= 8 && [" in ", " into ", " using "].iter().filter_map(|w| p.rsplit_once(w)).any(|(_, w)| names_one_app(w, all)) {
            return true;
        }
        did |= after(&DOES).is_some() || after(&["write ", "type ", "note down ", "jot down "]).is_some();
        if asks_for_a_setting(p, &t) {
            return true;
        }
        // "make a folder in the file manager", "pause the song in Spotify"
        if after(&DOES).is_some()
            && [" in ", " into ", " on ", " with ", " using ", " from ", " to "].iter().filter_map(|w| p.rsplit_once(w)).any(|(_, w)| names_one_app(w, all))
            || p.split_once(" on ").and_then(|(_, w)| w.split_once(" to ")).is_some_and(|(w, _)| p.starts_with("send ") && names_one_app(w, all))
        {
            return true;
        }
        if after(&["click ", "double-click ", "double click ", "right-click ", "right click ", "scroll up", "scroll down", "scroll to ", "scroll a ", "scroll back", "scroll the ", "fill in this ", "fill out this ", "fill in the form", "fill out the form"]).is_some()
            || after(&["press ", "push ", "hit "]).is_some_and(|w| w.ends_with(" button"))
        {
            return true;
        }
        // "type hello in the text editor": only with an app to type in.
        if after(&["type ", "press ", "go to ", "fill in ", "fill out ", "search for ", "write "]).is_some() && !p.contains("my files") && !p.contains("my mail") && !p.contains("my email") && (opens || p.rsplit_once(" in ").or_else(|| p.rsplit_once(" into ")).is_some_and(|(_, w)| names_app(w, all))) {
            return true;
        }
    }
    false
}

/// "Turn on light mode", "mute the sound", "change my wallpaper": a setting of
/// the computer, whether or not the settings are named.
fn asks_for_a_setting(part: &str, all: &str) -> bool {
    // Settings of something else: a page, a program being written, a picture.
    let wallpaper = ["my wallpaper", "the wallpaper", "my desktop background"].iter().any(|w| part.contains(w)) && !part.contains("make ");
    if !wallpaper && words_of(all).any(|w| matches!(w, "website" | "webpage" | "page" | "css" | "html" | "code" | "script" | "function" | "button" | "picture" | "image" | "photo" | "drawing" | "slide" | "slides" | "logo" | "essay" | "story" | "reminder" | "timer" | "alarm")) {
        return false;
    }
    let Some(what) = ["turn on ", "turn off ", "turn up ", "turn down ", "turn ", "switch on ", "switch off ", "switch to ", "switch ", "enable ", "disable ", "change ", "set ", "make ", "increase ", "decrease ", "raise ", "lower ", "mute ", "unmute ", "put on ", "go to "].iter().find_map(|v| part.strip_prefix(v)) else {
        return matches!(part, "mute" | "unmute" | "mute it" | "unmute it");
    };
    let near = words_of(what).filter(|w| !matches!(*w, "the" | "my" | "to" | "on" | "off" | "up" | "down" | "computer's" | "computer" | "desktop" | "screen's" | "system" | "cosmic")).take(3).collect::<Vec<_>>().join(" ");
    ["dark mode", "light mode", "dark theme", "light theme", "night light", "do not disturb", "wallpaper", "background", "volume", "sound", "sounds", "microphone", "brightness", "bluetooth", "wifi", "wi-fi", "airplane mode", "theme", "accent color", "accent colour", "resolution", "screen resolution", "screen brightness", "vpn", "refresh rate", "scaling", "screen scale", "notifications", "keyboard", "keyboard layout", "keyboard shortcut", "mouse speed", "touchpad", "power mode", "default browser", "time zone", "settings"]
        .iter()
        .any(|s| near == *s || *s != "settings" && near.starts_with(&format!("{s} ")))
}

/// Sites people call by their name alone, and whether one goes there to
/// watch, listen or shop. What the others know, a web search finds as well.
const SITES: [(&str, bool); 30] = [("whatsapp", false), ("telegram", false), ("signal", false), ("messenger", false), ("youtube music", true), ("youtube", true), ("netflix", true), ("twitch", true), ("hulu", true), ("disney plus", true), ("disney+", true), ("prime video", true), ("spotify", true), ("soundcloud", true), ("bandcamp", true), ("tiktok", true), ("amazon", true), ("ebay", true), ("etsy", true), ("reddit", false), ("facebook", false), ("instagram", false), ("twitter", false), ("gmail", false), ("google maps", false), ("google", false), ("wikipedia", false), ("github", false), ("discord", false), ("pinterest", false)];

/// "Go to YouTube", "play lofi beats on YouTube", "search YouTube for knots",
/// "order dog food on Amazon": something to do on a site, on the screen.
fn asks_for_a_known_site(t: &str) -> bool {
    if words_of(t).any(|w| matches!(w, "summarize" | "summarise" | "summary" | "tell" | "explain" | "what" | "what's" | "how" | "why" | "compare" | "should" | "is" | "script" | "channel" | "title" | "description")) {
        return false;
    }
    let flat = words_of(t).collect::<Vec<_>>().join(" ");
    flat.split(" and then ").flat_map(|p| p.split(" and ")).flat_map(|p| p.split(" then ")).any(|part| {
        let mut p = part.trim();
        while let Some(rest) = POLITE.iter().find_map(|w| p.strip_prefix(w.trim_end_matches([',', ' '])).and_then(|r| r.strip_prefix(' '))) {
            p = rest.trim_start();
        }
        let site = |w: &str, visit: bool| SITES.iter().find(|(n, _)| w.strip_prefix(n).is_some_and(|r| r.is_empty() || visit && [" in ", " on ", " for ", " with ", " please"].iter().any(|k| r.starts_with(k)) || r == " please")).map(|(_, fun)| *fun);
        if let Some(w) = ["go to ", "open up ", "open ", "pull up ", "bring up ", "show me ", "take me to ", "put on ", "visit ", "launch ", "start "].iter().find_map(|v| p.strip_prefix(v)) {
            if site(w, true).is_some() {
                return true;
            }
        }
        // "search YouTube for cat videos"
        if ["search ", "check ", "browse "].iter().find_map(|v| p.strip_prefix(v)).is_some_and(|w| site(w, true) == Some(true)) {
            return true;
        }
        let does = ["play ", "watch ", "put on ", "listen to ", "search for ", "look up ", "find ", "search ", "order ", "buy ", "show me ", "open ", "pull up ", "add "].iter().any(|v| p.starts_with(v));
        does && [" on ", " in ", " from "].iter().any(|k| p.match_indices(k).any(|(i, _)| site(&p[i + k.len()..], true) == Some(true)))
    })
}

/// "Minimize everything", "put Firefox next to Files", "open my Downloads
/// folder", "empty the trash": the windows and the folders on the screen.
fn asks_for_windows(t: &str, all: &[App]) -> bool {
    let flat = words_of(t).collect::<Vec<_>>().join(" ");
    let mut p = flat.as_str();
    while let Some(rest) = POLITE.iter().find_map(|w| p.strip_prefix(w.trim_end_matches([',', ' '])).and_then(|r| r.strip_prefix(' '))) {
        p = rest.trim_start();
    }
    let p = p.trim_end_matches(" please");
    if matches!(p, "minimize everything" | "minimize all windows" | "minimize all my windows" | "close everything" | "close all windows" | "empty the trash" | "empty my trash" | "make it louder" | "make it quieter" | "turn it up" | "turn it down") {
        return true;
    }
    if ["make the window ", "make this window ", "minimize the ", "minimize this ", "maximize the ", "maximize this ", "connect my headphones", "connect my headset", "connect my speaker", "connect my earbuds"].iter().any(|v| p.starts_with(v)) {
        return true;
    }
    if let Some((a, b)) = p.strip_prefix("put ").and_then(|w| w.split_once(" next to ")).or_else(|| p.strip_prefix("open ").or_else(|| p.strip_prefix("put ")).and_then(|w| w.strip_suffix(" side by side")).and_then(|w| w.split_once(" and "))) {
        return names_app(a, all) && names_app(b, all);
    }
    // The whole wish is to have the folder on the screen.
    ["open ", "open up ", "show me ", "go to ", "bring up "].iter().find_map(|v| p.strip_prefix(v)).is_some_and(|w| {
        let w = w.trim_start_matches("my ").trim_start_matches("the ");
        let named = w.ends_with(" folder") || p.contains(" my ");
        named && matches!(w.trim_end_matches(" folder"), "downloads" | "documents" | "pictures" | "photos" | "music" | "videos" | "desktop" | "home")
    })
}

/// "Close this tab", "next song", "message Sam on Discord": what is on the
/// screen or playing now, and words for someone in an app of theirs.
fn asks_for_whats_up(t: &str, all: &[App]) -> bool {
    let flat = words_of(t).collect::<Vec<_>>().join(" ");
    flat.split(" and then ").flat_map(|p| p.split(" then ")).any(|part| {
        let mut p = part.trim();
        // ("Next" is also a word to begin with.)
        if matches!(p.trim_end_matches(" please"), "next song" | "next track" | "next video") {
            return true;
        }
        while let Some(rest) = POLITE.iter().find_map(|w| p.strip_prefix(w.trim_end_matches([',', ' '])).and_then(|r| r.strip_prefix(' '))) {
            p = rest.trim_start();
        }
        let p = p.trim_end_matches(" please");
        let plays = |w: &str| w.split(' ').any(|x| matches!(x, "song" | "songs" | "music" | "track" | "playlist" | "album" | "video" | "movie" | "podcast" | "mix"));
        let starts = |l: &[&str]| l.iter().any(|v| p.strip_prefix(v).is_some_and(|r| r.is_empty() || r.starts_with(' ')));
        if starts(&["close this tab", "close the tab", "close that tab", "close this window", "close the window", "open a new tab", "new tab", "open the last tab", "reopen the last tab", "go back a page", "go back to the last page", "go back one page", "reload the page", "reload this page", "refresh the page", "refresh this page", "print this page", "move this window", "move the window", "put this window", "put the window", "show my desktop", "show the desktop", "switch to workspace", "go to workspace", "make the text bigger on", "make the text smaller on", "fill in this", "fill out this", "fill in the form", "fill out the form", "log me in", "sign me in", "log me into", "sign me into", "log me out of", "sign me out of", "take a screenshot", "lock my screen", "lock the screen", "make the screen dimmer", "make the screen brighter", "make the screen darker", "zoom in on the map", "zoom out on the map", "zoom in on this page", "bookmark this page", "bookmark this site", "connect to my headphones", "connect to my headset", "connect to my speaker", "connect to my earbuds"]) {
            return true;
        }
        if p.split(' ').count() <= 6 && (starts(&["previous song", "previous track", "play the next", "play the previous"]) || starts(&["skip this", "skip the", "pause the", "pause this", "pause my", "resume the", "resume my", "unpause the", "stop the", "stop this", "play my"]) && plays(p)) {
            return true;
        }
        if p.starts_with("install ") && p.ends_with(" store") || p.starts_with("add ") && p.ends_with(" cart") {
            return true;
        }
        // Words for someone, in an app they have or on a site.
        ["message ", "dm ", "text ", "tell ", "ask ", "reply ", "answer ", "ping ", "call ", "invite "].iter().find_map(|v| p.strip_prefix(v)).is_some_and(|w| {
            !w.starts_with("me ") && [" on ", " in "].iter().flat_map(|k| w.match_indices(k).map(|(i, k)| &w[i + k.len()..])).any(|x| {
                let end = |r: &str| r.is_empty() || [" that ", " saying ", " about ", " to ", " if ", " and ", " whether "].iter().any(|k| r.starts_with(k));
                SITES.iter().any(|(n, _)| x.strip_prefix(n).is_some_and(end)) || all.iter().map(|a| plain(&a.name)).any(|n| !n.is_empty() && kind(&n).is_none() && x.strip_prefix(n.as_str()).is_some_and(end))
            })
        })
    })
}

/// "Open Proton Mail": a name that isn't among the apps here is still a name,
/// as its capitals show. It may be a site, or an app under another name.
fn opens_a_name(text: &str) -> bool {
    let w: Vec<&str> = text.trim().trim_end_matches(['.', '!']).split_whitespace().collect();
    let w = w.strip_prefix(&["Please"]).or_else(|| w.strip_prefix(&["please"])).unwrap_or(&w);
    (2..=4).contains(&w.len()) && matches!(w[0].to_lowercase().as_str(), "open" | "launch") && w[1..].iter().all(|x| x.starts_with(|c: char| c.is_uppercase()) && x.chars().all(|c| c.is_alphanumeric() || "-+'".contains(c))) && !matches!(w[1], "Source" | "Question" | "Letter" | "Access" | "Season" | "House")
}

/// "Open youtube.com", "go to https://...": a site to put on the screen, not
/// one to read and tell about, which needs no screen.
pub(crate) fn asks_for_a_site(t: &str) -> bool {
    if words_of(t).any(|w| matches!(w, "summarize" | "summarise" | "summary" | "tell" | "explain" | "what" | "what's" | "read" | "how" | "why" | "compare")) {
        return false;
    }
    let mut p = t.trim();
    while let Some(rest) = POLITE.iter().find_map(|w| p.strip_prefix(w)) {
        p = rest.trim_start();
    }
    let Some(what) = ["open up ", "open ", "go to ", "take me to ", "pull up ", "visit ", "browse to ", "bring up "].iter().find_map(|v| p.strip_prefix(v)) else { return false };
    let first = what.split_whitespace().next().unwrap_or("").trim_end_matches([',', '.', '!', '?']);
    let site = first.strip_prefix("https://").or_else(|| first.strip_prefix("http://"));
    let host = site.unwrap_or(first).split(['/', ':']).next().unwrap_or("");
    let ends = host.rsplit_once('.').map(|(_, e)| e);
    // "notes.md" and "report.pdf" are files.
    // The router's page, or something running at home.
    let home = host == "localhost" || host.parse::<std::net::Ipv4Addr>().is_ok();
    site.is_some() && !host.is_empty() || home || ends.is_some_and(|e| matches!(e, "local" | "com" | "org" | "net" | "io" | "gov" | "edu" | "tv" | "dev" | "app" | "co" | "uk" | "de" | "ca" | "us" | "me" | "ai" | "gg" | "fm" | "info"))
}

fn words_of(t: &str) -> impl Iterator<Item = &str> {
    t.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '-')).filter(|w| !w.is_empty())
}

/// An app by name at the end of a wish. The person's files and mail are read
/// without the screen, so "find it in my files" is not about an app.
fn names_one_app(what: &str, all: &[App]) -> bool {
    let w = plain(what);
    // "The Files app" and "the store" are not "my files" and "a store".
    let an_app = what.split_whitespace().any(|x| matches!(x.trim_end_matches(['.', '!']), "app" | "program" | "application"));
    if !an_app && matches!(w.as_str(), "files" | "folder" | "folders" | "mail" | "email" | "e mail" | "music" | "web" | "internet" | "editor" | "text file" | "store") {
        return false;
    }
    !w.is_empty() && (kind(&w).is_some() || all.iter().any(|a| plain(&a.name) == w || plain(&a.name).starts_with(&format!("{w} "))))
}

/// Does this begin with an app's name ("the calculator to work out...")?
fn names_app(what: &str, all: &[App]) -> bool {
    let w: Vec<&str> = what.split_whitespace().collect();
    if w.iter().take(4).any(|x| matches!(*x, "app" | "window" | "windows" | "program")) {
        return true;
    }
    (1..=w.len().min(4)).any(|n| {
        let said = plain(&w[..n].join(" "));
        !said.is_empty() && (kind(&said).is_some_and(|k| k != "music" && k != "internet") || all.iter().any(|a| plain(&a.name) == said || n == w.len() && plain(&a.name).starts_with(&format!("{said} "))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_for_a_file_says_so_itself() {
        let dir = std::env::temp_dir().join(format!("isfor-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let app = |id: &str, mime: &str| {
            let p = dir.join(format!("{id}.desktop"));
            let text = format!("[Desktop Entry]\nType=Application\nName={id}\nExec={id} %F\nMimeType={mime}\n");
            fs::write(&p, &text).unwrap();
            read(&p, &text).unwrap()
        };
        let (edit, files, web) = (app("edit", "text/plain;application/json;"), app("files", "inode/directory;text/plain;"), app("web", "text/plain;application/pdf;x-scheme-handler/https;"));
        assert!(is_for(&edit, "Documents/a.TXT") && is_for(&edit, "a.md") && !is_for(&edit, "a.pdf") && !is_for(&edit, "a.sh") && !is_for(&edit, "notes"));
        assert!(!is_for(&files, "a.txt") && !is_for(&web, "a.pdf"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn brave_is_started_so_that_it_tells_its_names() {
        let l = "[Desktop Entry]\nName=Brave\nExec=/usr/bin/brave %U\n[Desktop Action new]\nExec=/usr/bin/brave\n";
        assert_eq!(with_telling(l).unwrap(), "[Desktop Entry]\nName=Brave\nExec=/usr/bin/brave --force-renderer-accessibility %U\n[Desktop Action new]\nExec=/usr/bin/brave\n");
        let f = "[Desktop Entry]\nExec=/usr/bin/flatpak run --branch=stable --command=brave --file-forwarding com.brave.Browser @@u %U @@\n";
        assert!(with_telling(f).unwrap().contains("com.brave.Browser --force-renderer-accessibility @@u %U @@\n"));
        assert!(with_telling("[Desktop Entry]\nExec=/usr/lib/firefox/firefox %u\n").is_none());
    }

    #[test]
    fn browsers_tell_while_the_computer_is_used_and_no_longer() {
        let h = std::env::temp_dir().join(format!("telling-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        let entries = h.join(".local/share/flatpak/exports/share/applications");
        fs::create_dir_all(&entries).unwrap();
        for a in ["com.brave.Browser", "com.vivaldi.Vivaldi"] {
            fs::write(entries.join(format!("{a}.desktop")), "[Desktop Entry]\nType=Application\nName=B\nExec=b\n").unwrap();
        }
        let flags = h.join(".var/app/com.brave.Browser/config/brave-flags.conf");
        let over = h.join(".local/share/flatpak/overrides/com.brave.Browser");
        // Vivaldi was set up by the person: theirs, on and off.
        let theirs = h.join(".local/share/flatpak/overrides/com.vivaldi.Vivaldi");
        fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        fs::create_dir_all(flags.parent().unwrap()).unwrap();
        fs::write(&theirs, "[Environment]\nACCESSIBILITY_ENABLED=1\n").unwrap();
        fs::write(&flags, "--ozone-platform=wayland\n").unwrap();
        fs::write(&over, "[Context]\nfilesystems=home;\n").unwrap();
        for _ in 0..2 {
            keep_telling(&h, true);
            assert_eq!(fs::read_to_string(&flags).unwrap(), "--ozone-platform=wayland\n--force-renderer-accessibility=basic\n");
            assert_eq!(fs::read_to_string(&over).unwrap(), "[Context]\nfilesystems=home;\n[Environment]\nACCESSIBILITY_ENABLED=1\n");
        }
        for _ in 0..2 {
            keep_telling(&h, false);
            assert_eq!(fs::read_to_string(&flags).unwrap(), "--ozone-platform=wayland\n");
            assert_eq!(fs::read_to_string(&over).unwrap(), "[Context]\nfilesystems=home;\n");
            assert_eq!(fs::read_to_string(&theirs).unwrap(), "[Environment]\nACCESSIBILITY_ENABLED=1\n");
        }
        assert!(!h.join(".var/app/com.vivaldi.Vivaldi").exists() && !h.join(".var/app/com.opera.Opera").exists());
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn a_page_at_home_is_a_site_too() {
        assert!(asks_for_computer("open 192.168.1.1 and press the login button", &[]) && asks_for_computer("go to localhost:8080", &[]) && asks_for_computer("open jellyfin.local", &[]));
        assert!(!asks_for_computer("open 3.14", &[]) && !asks_for_computer("what is 192.168.1.1", &[]));
    }

    fn some() -> Vec<App> {
        let e = |id: &str, body: &str| read(Path::new(&format!("/usr/share/applications/{id}.desktop")), &format!("[Desktop Entry]\nType=Application\nExec=x\n{body}")).unwrap();
        vec![
            e("com.system76.CosmicEdit", "Name=COSMIC Text Editor\nCategories=COSMIC;Utility;TextEditor;\nMimeType=text/plain;\n"),
            e("com.system76.CosmicFiles", "Name=COSMIC Files\nCategories=COSMIC;Utility;FileManager;\n"),
            e("com.system76.CosmicTerm", "Name=COSMIC Terminal\nCategories=COSMIC;System;TerminalEmulator;\n"),
            e("com.system76.CosmicSettings", "Name=COSMIC Settings\nCategories=COSMIC\n"),
            e("com.system76.CosmicSettings.Sound", "Name=Sound\n"),
            e("dev.edfloreshz.Calculator", "Name=Calculator\nCategories=COSMIC;Utility;\n"),
            e("app.zen_browser.zen", "Name=Zen Browser\nCategories=Network;WebBrowser;\nMimeType=text/html;x-scheme-handler/https;\n"),
            e("org.libreoffice.LibreOffice.writer", "Name=LibreOffice Writer\nGenericName=Word Processor\nMimeType=text/plain;\n"),
            e("brave-browser", "Name=Brave Web Browser\nCategories=Network;WebBrowser;\nMimeType=text/html;x-scheme-handler/https;\n"),
            e("discord", "Name=Discord\n"),
            e("steam", "Name=Steam\n[Desktop Action Big]\nName=Big Picture\nNoDisplay=true\n"),
            e("org.discoveryos.LocalAI", "Name=Local AI\n"),
        ]
    }

    #[test]
    fn a_page_opens_in_the_browser_that_was_named() {
        let b = |name: &str, chosen| App { id: name.into(), name: name.into(), categories: "Network;WebBrowser;".into(), web: true, chosen, ..Default::default() };
        let all = [b("Zen Browser", true), b("Brave", false), b("Google Chrome", false)];
        let named = |t: &str| browser_in(&all, t).map(|a| a.name.as_str());
        assert_eq!(named("go to YouTube in Brave"), Some("Brave"));
        assert_eq!(named("open example.com in Chrome\nno, in zen"), Some("Zen Browser"));
        assert_eq!(named("go to YouTube in my browser"), None);
        assert_eq!(named("google the weather"), None);
    }

    #[test]
    fn apps_are_found_by_what_people_call_them() {
        let all = some();
        for (said, id) in [
            ("Calculator", "dev.edfloreshz.Calculator"),
            ("the calculator app", "dev.edfloreshz.Calculator"),
            ("text editor", "com.system76.CosmicEdit"),
            ("the browser", "app.zen_browser.zen"),
            ("Zen", "app.zen_browser.zen"),
            ("Files", "com.system76.CosmicFiles"),
            ("file manager", "com.system76.CosmicFiles"),
            ("Settings", "com.system76.CosmicSettings"),
            ("COSMIC Settings", "com.system76.CosmicSettings"),
            ("LibreOffice", "org.libreoffice.LibreOffice.writer"),
            ("word processor", "org.libreoffice.LibreOffice.writer"),
            ("steam", "steam"),
        ] {
            assert_eq!(find(&all, said).map(|a| a.id.as_str()), Some(id), "{said}");
        }
        for said in ["Photoshop", "the app", "", "re"] {
            assert_eq!(find(&all, said), None, "{said}");
        }
        assert!(is_terminal(find(&all, "terminal").unwrap()));
        let told = names(&all);
        assert!(told.contains("Calculator") && !told.contains("Terminal") && !told.contains("Local AI") && !told.contains("Sound"), "{told}");
        // Not apps to open: hidden ones, links, and ones for other desktops.
        for body in ["Type=Link\nName=x\nExec=x", "Type=Application\nName=x\nExec=x\nNoDisplay=true", "Type=Application\nName=x\nExec=x\nOnlyShowIn=GNOME;", "Type=Application\nName=x"] {
            assert_eq!(read(Path::new("/a/x.desktop"), &format!("[Desktop Entry]\n{body}\n")), None, "{body}");
        }
    }

    #[test]
    fn an_entry_of_ones_own_stands_for_the_systems() {
        let h = std::env::temp_dir().join(crate::localai::new_id("apps"));
        let (own, sys) = (h.join("own"), h.join("sys"));
        for (d, f, t) in [(&own, "a", "NoDisplay=true"), (&sys, "a", ""), (&sys, "b", "")] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join(format!("{f}.desktop")), format!("[Desktop Entry]\nType=Application\nName={f}\nExec=x\n{t}\n")).unwrap();
        }
        assert_eq!(apps_in(&[own, sys]).iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["b"]);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn jobs_for_the_computer_are_told_from_questions() {
        let all = some();
        for t in [
            "Open the calculator and work out 48 comics at 3.99 each, then open the text editor and type the answer in it.",
            "open steam",
            "Can you please open up the settings app?",
            "Hey, launch Zen",
            "close the window I have open",
            "Click the blue button",
            "scroll down a bit",
            "In the text editor, type a shopping list",
            "Type hello in the text editor",
            "Write a shopping list with milk, eggs and bread in the text editor and save it as market.txt in my Documents",
            "Type hello, how are you in the text editor",
            "Work it out, then open the calculator and check",
            "Use my computer to turn on dark mode",
            "Could you go to the settings and turn off sounds",
            "Turn on light mode in the settings",
            "turn on dark mode",
            "Can you turn the volume down a bit?",
            "Mute the sound please",
            "Change my wallpaper to something green",
            "Please switch Bluetooth off",
            "Open youtube.com and play some jazz",
            "Open example.com/comics in Zen, search for Saga and tell me what volume 2 costs",
            "go to https://example.org/shop",
            "Make a new folder called Comics in the file manager",
            "Make a new folder called Recipes in my Documents with the Files app",
            "Play the next song in Steam",
            "go to youtube",
            "Go to YouTube in Brave",
            "Pull up YouTube please",
            "Can you play lofi beats on YouTube?",
            "Search YouTube for cat videos",
            "Search for cat videos on YouTube in Brave",
            "Open a new tab and go to reddit",
            "Take me to github.com",
            "Order more dog food on Amazon",
            "Use Brave to find tickets to Denver",
            "In Brave, find me the cheapest flight",
            "Send a message on Discord to Sam",
            "Put on some music in Spotify",
            "Copy the text from the browser to the text editor",
            "Put hello in the text editor",
            "Put Brave next to Files",
            "Open Brave and Files side by side",
            "Open my Downloads folder",
            "Empty the trash",
            "Minimize everything",
            "Take a screenshot",
            "Lock the screen",
            "Log me out of Netflix",
            "Reply to Ana on WhatsApp saying yes",
            "Bookmark this page",
            "Now make a folder called Trips there too, with the Files app",
            "Close this tab",
            "Can you skip this song please",
            "Pause the music",
            "Next song",
            "Open the last tab I closed",
            "Go back a page",
            "Message Sam on Discord",
            "Tell Sam on Discord that I'm late",
            "Reply to the newest message in Discord",
            "Open Proton Mail",
            "Help me fill in this form",
            "Move this window to the left",
            "Set my wallpaper to the mountain picture",
            "Change my screen resolution to 1440p",
            "Add milk to my Amazon cart",
            "Fill in this form for me",
            "Press the play button",
            "Switch the keyboard to Colemak",
        ] {
            assert!(asks_for_computer(t, &all), "{t}");
        }
        for t in [
            "What is 48 times 3.99?",
            "Open source alternatives to Photoshop?",
            "How do I open the calculator?",
            "How do I use the computer to print?",
            "Start a story about a dragon",
            "Write a letter to my landlord and make it polite",
            "What type of bread is this, and which is best in winter?",
            "Close reading of the poem, please",
            "Type up my notes",
            "Start with the basics and explain steam engines",
            "Press releases: write one about our bake sale",
            "Open question: is water wet?",
            "Make a dark mode for my website",
            "Change the background of this picture to blue",
            "Set a timer for ten minutes",
            "Find the electric bill in my files",
            "Search for the invoice in my email",
            "Go to example.com and tell me what they sell",
            "Open notes.md",
            "How do I turn on dark mode?",
            "Make a sound argument for buying a house",
            "Set the scene for a ghost story",
            "Change the settings of the novel to Boston",
            "Turn this into a table",
            "Write a YouTube script about knots",
            "What is the best channel on YouTube?",
            "Look up knots on Wikipedia",
            "Find out how Netflix makes money",
            "Use Python to find the average",
            "Use the steam engine to explain pressure",
            "Send my regards to Sam",
            "Start from the beginning and add more to it",
            "Search the documents in my music folder",
            "Find the contract in my Documents folder",
            "Put the kettle on, he said. Go on from there",
            "Watch out for typos in this",
            "Make it shorter",
            "Show me how to open a tab in Firefox",
            "Scroll saw or jigsaw, which one?",
            "What does the signal on my router mean?",
            "Tell me about the time he lived in Discord, Maine",
            "Ask me questions about steam",
            "Pause the story here and describe the music",
            "Next, write the conclusion",
            "Open Source vs Closed Source",
            "Tell Sam in a kind way that I'm late",
            "Answer in two lines",
            "Stop the story there",
            "Move this paragraph up",
            "Order these from big to small",
            "Play a guessing game with me",
        ] {
            assert!(!asks_for_computer(t, &all), "{t}");
        }
    }
}
