//! Doing at once what needs no clicking: opening an app, a site, a folder, a
//! file or a page of Settings, and changing a setting. Two ways lead here:
//!
//! - the person says just that ("open Firefox and turn on dark mode"): done
//!   before any model is asked, in every kind of model's chat (`at_once`);
//! - a model calls `do_directly`.
//!
//! It belongs to "Use the computer": with that off nothing here runs, and so
//! neither from the phone nor in a job that runs by itself. Settings that were
//! changed can be put back (localai_undo.rs).

use crate::localai::{self, Chat};
use crate::localai_actions as act;
use crate::localai_apps::{self as apps, App};
use crate::localai_settings::{self as settings, flat, Here, Kind};
use crate::localai_tools::{Ctx, Outcome};
use crate::localai_undo::{self as undo, Change};
use crate::localai_windows as windows;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub const TOOL: &str = "do_directly";
/// A plan's step of this kind. Not in ACTIONS: a model can't put it there.
pub const STEP: &str = "directly";

/// Sites by the names people use for them.
const SITES: [(&str, &str, &str); 30] = [
    ("youtube", "YouTube", "www.youtube.com"), ("youtube music", "YouTube Music", "music.youtube.com"), ("netflix", "Netflix", "www.netflix.com"), ("twitch", "Twitch", "www.twitch.tv"),
    ("hulu", "Hulu", "www.hulu.com"), ("disney plus", "Disney+", "www.disneyplus.com"), ("disney", "Disney+", "www.disneyplus.com"), ("prime video", "Prime Video", "www.primevideo.com"),
    ("spotify", "Spotify", "open.spotify.com"), ("soundcloud", "SoundCloud", "soundcloud.com"), ("bandcamp", "Bandcamp", "bandcamp.com"), ("tiktok", "TikTok", "www.tiktok.com"),
    ("amazon", "Amazon", "www.amazon.com"), ("ebay", "eBay", "www.ebay.com"), ("etsy", "Etsy", "www.etsy.com"), ("reddit", "Reddit", "www.reddit.com"),
    ("facebook", "Facebook", "www.facebook.com"), ("messenger", "Messenger", "www.messenger.com"), ("instagram", "Instagram", "www.instagram.com"), ("twitter", "Twitter", "x.com"),
    ("whatsapp", "WhatsApp", "web.whatsapp.com"), ("telegram", "Telegram", "web.telegram.org"), ("discord", "Discord", "discord.com/app"), ("pinterest", "Pinterest", "www.pinterest.com"),
    ("gmail", "Gmail", "mail.google.com"), ("google maps", "Google Maps", "maps.google.com"), ("google drive", "Google Drive", "drive.google.com"), ("google", "Google", "www.google.com"),
    ("wikipedia", "Wikipedia", "www.wikipedia.org"), ("github", "GitHub", "github.com"),
];

/// The pages of Settings: what it calls them, their name, what people say.
pub const PAGES: [(&str, &str, &[&str]); 21] = [
    ("bluetooth", "Bluetooth", &["bluetooth"]),
    ("sound", "Sound", &["sound", "audio", "volume", "microphone"]),
    ("displays", "Displays", &["display", "displays", "screen", "monitor", "monitors", "resolution"]),
    ("network", "Network", &["network", "internet"]),
    ("wireless", "Wi-Fi", &["wifi", "wi fi", "wireless"]),
    ("vpn", "VPN", &["vpn"]),
    ("appearance", "Appearance", &["appearance", "theme", "look"]),
    ("wallpaper", "Wallpaper", &["wallpaper", "background"]),
    ("panel", "Panel", &["panel"]),
    ("dock", "Dock", &["dock"]),
    ("workspaces", "Workspaces", &["workspace", "workspaces"]),
    ("window-management", "Window management", &["window", "windows", "window management"]),
    ("keyboard", "Keyboard", &["keyboard", "shortcut", "shortcuts", "keyboard shortcuts"]),
    ("mouse", "Mouse", &["mouse"]),
    ("touchpad", "Touchpad", &["touchpad", "trackpad"]),
    ("power", "Power & battery", &["power", "battery", "sleep"]),
    ("date-time", "Date & time", &["date", "time", "clock", "date and time", "date time"]),
    ("region-language", "Region & language", &["language", "region", "region and language"]),
    ("users", "Users", &["user", "users", "password", "account", "accounts"]),
    ("default-apps", "Default apps", &["default apps", "default app", "default applications"]),
    ("startup-apps", "Startup apps", &["startup apps", "startup", "autostart"]),
];

/// The pages of Ground Control.
pub const CONTROL: [(&str, &str, &[&str]); 9] = [
    ("updates", "Updates", &["updates", "update"]),
    ("backup", "Backup", &["backup", "backups"]),
    ("ai", "AI helpers", &["ai", "ai helpers"]),
    ("apps", "Apps", &["apps"]),
    ("android", "Android", &["android"]),
    ("tools", "Tools", &["tools"]),
    ("personalization", "Personalization", &["personalization", "personalisation"]),
    ("help", "Help", &["help"]),
    ("guide", "Guide", &["guide"]),
];

/// The usual folders, and what else they are called.
pub const FOLDERS: [(&str, &[&str]); 6] = [
    ("Documents", &["documents"]), ("Downloads", &["downloads", "download"]), ("Pictures", &["pictures", "photos"]),
    ("Videos", &["videos"]), ("Music", &["music"]), ("Desktop", &["desktop"]),
];

/// Files that show or play something. Nothing that could run.
const SHOWN: [&str; 45] = [
    "pdf", "epub", "txt", "md", "csv", "tsv", "rtf", "odt", "ods", "odp", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "ics", "vcf", "srt",
    "png", "jpg", "jpeg", "gif", "webp", "avif", "heic", "bmp", "tif", "tiff",
    "mp3", "flac", "ogg", "opus", "m4a", "wav", "aac", "mp4", "mkv", "webm", "mov", "avi", "m4v", "mpg", "mpeg", "ts",
];

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    App(App),
    Site { url: String, name: String, browser: Option<App> },
    Folder(PathBuf),
    File { path: PathBuf, with: Option<App> },
    Settings(&'static str, &'static str),
    Control(&'static str, &'static str),
    Set { id: &'static str, to: String, name: String },
}

fn file_name(p: &Path) -> String {
    p.file_name().map_or_else(|| p.display().to_string(), |n| n.to_string_lossy().into_owned())
}

fn setting(id: &str) -> &'static settings::Setting {
    settings::ALL.iter().find(|s| s.id == id).expect("a setting of the list")
}

impl Act {
    /// What is done, for the chat and the OK card.
    pub fn words(&self) -> String {
        match self {
            Act::App(a) => format!("Opening {}.", a.name),
            Act::Site { name, browser: Some(b), .. } => format!("Opening {name} in {}.", b.name),
            Act::Site { name, .. } => format!("Opening {name}."),
            Act::Folder(p) => format!("Opening the folder {}.", file_name(p)),
            Act::File { path, with: Some(a) } => format!("Opening {} in {}.", file_name(path), a.name),
            Act::File { path, .. } => format!("Opening {}.", file_name(path)),
            Act::Settings("", _) => "Opening Settings.".into(),
            Act::Settings(_, name) => format!("Opening Settings at {name}."),
            Act::Control("", _) => "Opening Ground Control.".into(),
            Act::Control(_, name) => format!("Opening Ground Control at {name}."),
            Act::Set { id, name, .. } if *id == "browser" => format!("{name} opens your links now."),
            Act::Set { id, to, .. } => settings::words(setting(id), to),
        }
    }

    /// The same as something still to be done.
    fn to_do(&self) -> String {
        match self {
            Act::Set { id, name, .. } if *id == "browser" => format!("Let {name} open your links"),
            Act::Set { id, to, .. } => format!("Set {} to {}", setting(id).called[0], if *id == "wallpaper" { file_name(Path::new(to)) } else { to.clone() }),
            a => a.words().replacen("Opening ", "Open ", 1).trim_end_matches('.').to_string(),
        }
    }
}

type Start<'a> = &'a dyn Fn(&Act, &[App]) -> Result<(), String>;

/// The computer it is done on; a made-up one in tests.
pub struct Desk<'a> {
    pub home: PathBuf,
    pub apps: Vec<App>,
    pub here: Here<'a>,
    pub start: Start<'a>,
    /// How long a setting gets to show that it changed.
    pub wait: Duration,
}

impl Desk<'_> {
    pub fn real(home: &Path) -> Desk<'static> {
        Desk { home: home.into(), apps: apps::apps(home), here: Here::real(home), start: &start_for_real, wait: Duration::from_secs(4) }
    }
}

fn start_for_real(a: &Act, all: &[App]) -> Result<(), String> {
    #[cfg(test)]
    if let Ok(d) = std::env::var("DISCOVERY_TEST_OPENED") {
        let t = std::fs::read_to_string(&d).unwrap_or_default();
        return std::fs::write(d, format!("{t}{}\n", a.words())).map_err(|e| e.to_string());
    }
    if cfg!(test) {
        return Err("not in a test".into());
    }
    match a {
        Act::App(a) => {
            // One that is open already comes to the front.
            let there = windows::open().unwrap_or_default().into_iter().find(|w| !w.dialog && apps::of_window(all, &w.app).is_some_and(|x| x.id == a.id));
            if there.is_some_and(|w| windows::bring(&w.id)) { Ok(()) } else { apps::open(a) }
        }
        Act::Site { url, browser, .. } => match browser.as_ref().or_else(|| all.iter().find(|a| a.chosen && apps::is_browser(a))) {
            Some(b) => apps::open_with(b, url),
            None => apps::open_address(url),
        },
        Act::Folder(p) => apps::start(Command::new("xdg-open").arg(p), &file_name(p)),
        Act::File { path, with: Some(a) } => apps::open_with(a, &path.to_string_lossy()),
        Act::File { path, .. } => apps::start(Command::new("xdg-open").arg(path), &file_name(path)),
        Act::Settings(page, _) => apps::start(Command::new("cosmic-settings").args((!page.is_empty()).then_some(page)), "Settings"),
        Act::Control(page, _) => apps::start(Command::new("ground-control").args(if page.is_empty() { vec![] } else { vec!["--page", page] }), "Ground Control"),
        Act::Set { .. } => Err("that is a setting".into()),
    }
}

// ------------------------------------------------------------ what is meant

/// What "open X" means, when X is just the name of something.
fn by_name(d: &Desk, what: &str, with: Option<&App>) -> Option<Act> {
    let w = flat(what);
    let w = ["the ", "my ", "up "].iter().fold(w.as_str(), |w, a| w.strip_prefix(a).unwrap_or(w));
    let paged = |w: &str, of: &str| -> Option<String> {
        let w = w.strip_suffix(" page").unwrap_or(w);
        [" page in ", " page of ", " in ", " of ", " "].iter().find_map(|k| w.strip_suffix(&format!("{k}{of}"))).or_else(|| w.strip_prefix(&format!("{of} "))).map(str::to_string)
    };
    if with.is_none() {
        if matches!(w, "settings" | "system settings" | "computer settings" | "the settings" | "settings app" | "cosmic settings") {
            return Some(Act::Settings("", ""));
        }
        if w == "ground control" {
            return Some(Act::Control("", ""));
        }
        if let Some(p) = paged(w, "ground control") {
            return CONTROL.iter().find(|c| c.2.contains(&p.as_str())).map(|c| Act::Control(c.0, c.1));
        }
        if let Some(p) = paged(w, "settings") {
            return PAGES.iter().find(|c| c.2.contains(&p.as_str())).map(|c| Act::Settings(c.0, c.1));
        }
        let (bare, folder) = w.strip_suffix(" folder").or_else(|| w.strip_suffix(" directory")).map_or((w, false), |b| (b, true));
        if folder && bare == "home" {
            return Some(Act::Folder(d.home.clone()));
        }
        // "Open my music" and "open the desktop" may mean something else.
        if let Some((name, _)) = FOLDERS.iter().find(|(n, c)| c.contains(&bare) && (folder || !matches!(*n, "Music" | "Desktop"))) {
            let p = crate::ai::under(&d.home, name);
            return p.is_dir().then_some(Act::Folder(p));
        }
        if let Some(a) = apps::called(&d.apps, w) {
            return (!apps::is_terminal(a) && !apps::is_own(a)).then(|| Act::App(a.clone()));
        }
    }
    let browser = with.filter(|a| apps::is_browser(a));
    if with.is_some() && browser.is_none() {
        return None;
    }
    if let Some((_, name, at)) = SITES.iter().find(|s| s.0 == w) {
        return Some(Act::Site { url: format!("https://{at}"), name: name.to_string(), browser: browser.cloned() });
    }
    let t = what.trim();
    let t = t.strip_prefix("my ").unwrap_or(t);
    if !t.contains(char::is_whitespace) && apps::asks_for_a_site(&format!("open {}", t.to_lowercase())) {
        let url = if t.contains("://") { t.to_string() } else {
            let host = t.split(['/', ':']).next().unwrap_or("").to_lowercase();
            let at_home = host == "localhost" || host.ends_with(".local") || host.parse::<std::net::Ipv4Addr>().is_ok();
            format!("{}://{t}", if at_home { "http" } else { "https" })
        };
        return Some(Act::Site { name: t.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_string(), url, browser: browser.cloned() });
    }
    None
}

/// What a model means by "open": by name, or a file or folder of the person's.
fn to_open(d: &Desk, what: &str, with: &str) -> Result<Act, String> {
    let what = what.trim().trim_matches(['"', '\u{201c}', '\u{201d}']);
    if what.is_empty() {
        return Err("Say in what: the app, site, folder, file or page of Settings to open.".into());
    }
    let app = if with.trim().is_empty() { None } else { Some(apps::called(&d.apps, with).or_else(|| apps::find(&d.apps, with)).ok_or_else(|| format!("There is no app called {with} here."))?) };
    if app.is_some_and(|a| apps::is_terminal(a) || apps::is_own(a)) {
        return Err("Nothing is opened in a terminal or in Local AI itself.".into());
    }
    if let Some(a) = by_name(d, what, app) {
        return Ok(a);
    }
    let g = crate::ai::Guard::new(&crate::ai::Settings::for_user(&d.home), &d.home);
    let like_a_path = what.contains('/') || Path::new(what).extension().is_some_and(|e| SHOWN.contains(&e.to_string_lossy().to_lowercase().as_str()));
    if like_a_path || crate::ai::under(&d.home, what).exists() {
        let p = g.existing(what, &d.home).map_err(|e| if what.contains('/') { e } else { format!("{e} Find it with search_files, then give its full path.") })?;
        if p.is_dir() {
            return Ok(Act::Folder(p));
        }
        if !p.extension().is_some_and(|e| SHOWN.contains(&e.to_string_lossy().to_lowercase().as_str())) {
            return Err("Only documents, pictures, music and videos are opened this way.".into());
        }
        return Ok(Act::File { path: p, with: app.cloned() });
    }
    match apps::find(&d.apps, what) {
        Some(a) if apps::is_terminal(a) || apps::is_own(a) => Err(format!("Local AI doesn't open {} itself.", a.name)),
        Some(a) if app.is_none() => Ok(Act::App(a.clone())),
        _ => Err(format!("There is no app, site, usual folder or page of Settings called {what}. For a file, give its full path.")),
    }
}

fn to_set(d: &Desk, what: &str, to: &str) -> Result<Act, String> {
    let s = settings::named(what).ok_or_else(|| format!("That isn't one of the settings it can change: {}.", settings::ALL.map(|s| s.id).join(", ")))?;
    let now = d.here.get(s.id);
    if now.is_none() {
        return Err(format!("{} can't be changed from here on this computer.", s.name));
    }
    let (to, name) = match s.kind {
        Kind::Picture => {
            let g = crate::ai::Guard::new(&crate::ai::Settings::for_user(&d.home), &d.home);
            let p = g.existing(to, &d.home)?;
            if !p.extension().is_some_and(|e| ["png", "jpg", "jpeg", "webp"].contains(&e.to_string_lossy().to_lowercase().as_str())) {
                return Err("The wallpaper has to be a picture: png, jpg or webp.".into());
            }
            (p.display().to_string(), String::new())
        }
        Kind::Browser => {
            let a = apps::called(&d.apps, to).or_else(|| apps::find(&d.apps, to)).filter(|a| apps::is_browser(a)).ok_or_else(|| format!("There is no browser called {to} here."))?;
            (a.id.clone(), a.name.clone())
        }
        _ => (settings::meant(s, to, now.as_deref())?, String::new()),
    };
    Ok(Act::Set { id: s.id, to, name })
}

/// Everything a message asks for, if that is all it asks for: short, and each
/// part of it plainly one of these. None: a model finds out what is meant.
fn all_of(d: &Desk, said: &str) -> Option<Vec<Act>> {
    let t = said.trim().replace('\u{2019}', "'");
    if t.is_empty() || t.chars().count() > 160 || t.contains('\n') {
        return None;
    }
    let low = t.to_lowercase();
    if t.contains('?') && !["can you ", "could you ", "would you ", "will you ", "please "].iter().any(|p| low.trim_start_matches("hey ").starts_with(p)) {
        return None;
    }
    // Words with a mark of its own for where one wish ends.
    let mut parts: Vec<Vec<&str>> = vec![Vec::new()];
    for w in low.split_whitespace() {
        let bare = w.trim_end_matches(['.', ',', '!', '?', ';']).trim_matches(['"', '\u{201c}', '\u{201d}']);
        if !bare.is_empty() && !matches!(bare, "and" | "then" | "also") {
            parts.last_mut()?.push(bare);
        }
        if bare.len() < w.trim_matches(['"', '\u{201c}', '\u{201d}']).len() || matches!(bare, "and" | "then") {
            parts.push(Vec::new());
        }
    }
    parts.retain(|p| !p.is_empty());
    let parts: Vec<String> = parts.iter().map(|p| bare_wish(&p.join(" "))).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() || parts.len() > 5 {
        return None;
    }
    // "Find my lease and open it"
    if let [find, open] = parts.as_slice() {
        if let Some(x) = ["find ", "look for ", "search for ", "get "].iter().find_map(|v| find.strip_prefix(v)).filter(|_| matches!(open.as_str(), "open it" | "open it up" | "show it to me" | "show it")) {
            return by_file(d, x).map(|a| vec![a]);
        }
    }
    let mut out = Vec::new();
    let mut opened = false;
    for p in parts {
        let a = match one_of(d, &p) {
            Some(a) => a,
            // "Open Firefox and Files"
            None if opened => by_name(d, &p, None)?,
            None => return None,
        };
        opened = !matches!(a, Act::Set { .. });
        out.push(a);
    }
    Some(out)
}

/// Without "please", "can you" and the like.
fn bare_wish(p: &str) -> String {
    let mut p = p.trim();
    loop {
        let was = p;
        p = apps::POLITE.iter().find_map(|w| p.strip_prefix(w)).unwrap_or(p).trim();
        p = [" please", " for me", " right now", " now", " thanks", " thank you", " again"].iter().find_map(|w| p.strip_suffix(w)).unwrap_or(p).trim();
        if matches!(p, "please" | "thanks" | "thank you" | "hey" | "local ai" | "ok" | "okay") {
            p = "";
        }
        if p == was {
            return p.into();
        }
    }
}

fn one_of(d: &Desk, p: &str) -> Option<Act> {
    // "Switch to the light theme in Settings": where it is set doesn't matter.
    if let Some(x) = [" in settings", " in the settings", " in my settings", " in the settings app"].iter().find_map(|e| p.strip_suffix(e)) {
        if let Some(a) = one_of(d, x).filter(|a| matches!(a, Act::Set { .. })) {
            return Some(a);
        }
    }
    let after = |verbs: &[&str]| verbs.iter().find_map(|v| p.strip_prefix(v)).map(str::trim);
    let set = |what: &str, to: &str| {
        let s = settings::named(what)?;
        (whole_value(s.kind, to)).then(|| to_set(d, s.id, to).ok()).flatten()
    };
    // "dark mode", "power saver": a value that says which setting it is of.
    let mode = |m: &str, on: bool| {
        let m = m.strip_prefix("the ").unwrap_or(m);
        let m = [" mode", " theme", " look"].iter().find_map(|e| m.strip_suffix(e));
        match (m?, on) {
            ("dark", true) | ("light", false) => set("look", "dark"),
            ("light", true) | ("dark", false) => set("look", "light"),
            ("battery saver" | "power saver" | "low power" | "performance", false) => set("power mode", "balanced"),
            (m @ ("battery saver" | "power saver" | "low power" | "performance" | "balanced"), true) => set("power mode", m),
            _ => None,
        }
    };
    let switch = |what: &str, on: bool| {
        if let Some(a) = mode(what, on) {
            return Some(a);
        }
        if matches!(flat(what).as_str(), "battery saver" | "power saver" | "the battery saver") {
            return set("power mode", if on { "battery saver" } else { "balanced" });
        }
        settings::named(what).filter(|s| s.kind == Kind::Switch).and_then(|s| set(s.id, if on { "on" } else { "off" }))
    };
    match p {
        "mute" | "mute it" | "mute the sound" | "mute sound" | "mute the volume" | "mute the computer" | "mute my computer" | "mute the speakers" | "mute everything" => return set("sound", "off"),
        "unmute" | "unmute it" | "unmute the sound" | "unmute sound" | "unmute the volume" | "unmute the computer" | "unmute my computer" | "unmute the speakers" => return set("sound", "on"),
        "mute my microphone" | "mute the microphone" | "mute my mic" | "mute the mic" => return set("microphone", "off"),
        "unmute my microphone" | "unmute the microphone" | "unmute my mic" | "unmute the mic" => return set("microphone", "on"),
        "make it louder" | "louder" | "turn it up" => return set("volume", "up"),
        "make it quieter" | "quieter" | "turn it down" => return set("volume", "down"),
        "make the screen brighter" | "brighten the screen" => return set("brightness", "up"),
        "make the screen dimmer" | "make the screen darker" | "dim the screen" => return set("brightness", "down"),
        _ => {}
    }
    // "turn on X", "turn X on", "enable X"
    for (on, word) in [(true, "on"), (false, "off")] {
        let firsts = ["turn", "switch", "put"].map(|v| format!("{v} {word} "));
        if let Some(x) = firsts.iter().find_map(|v| p.strip_prefix(v.as_str())) {
            return switch(x, on);
        }
        if let Some(x) = after(&["turn ", "switch ", "put "]).and_then(|x| x.strip_suffix(&format!(" {word}"))) {
            return switch(x, on);
        }
    }
    if let Some(x) = after(&["enable ", "activate "]) {
        return switch(x, true);
    }
    if let Some(x) = after(&["disable ", "deactivate "]) {
        return switch(x, false);
    }
    if let Some(a) = after(&["switch to ", "change to ", "go to ", "use ", "set it to ", "switch the computer to ", "go "]).and_then(|x| mode(x, true)) {
        return Some(a);
    }
    // "make Brave my default browser"
    if let Some(b) = after(&["make ", "set "]).and_then(|x| ["my ", "the "].iter().find_map(|m| x.strip_suffix(&format!("{m}default browser")))) {
        let b = b.trim_end().trim_end_matches(" as");
        return apps::called(&d.apps, b).and_then(|a| to_set(d, "browser", &a.name).ok());
    }
    // "volume up", "turn the volume down by 20", "raise the brightness"
    let verb = after(&["turn ", "bring ", "put ", "set ", "change ", "make ", "raise ", "increase ", "lower ", "decrease ", "reduce "]);
    let x = verb.unwrap_or(p);
    let way = if after(&["raise ", "increase "]).is_some() { Some("up") } else if after(&["lower ", "decrease ", "reduce "]).is_some() { Some("down") } else { None };
    let (x, way) = ["up", "down"].iter().find_map(|w| x.strip_prefix(&format!("{w} ")).or_else(|| x.strip_suffix(&format!(" {w}"))).map(|x| (x.to_string(), Some(*w)))).or_else(|| {
        ["up", "down"].iter().find_map(|w| [" by ", " to "].iter().find_map(|k| x.contains(&format!(" {w}{k}")).then(|| (x.replacen(&format!(" {w}{k}"), k, 1), Some(*w)))))
    }).unwrap_or((x.to_string(), way));
    if let Some((what, n)) = x.split_once(" by ").filter(|_| way.is_some()) {
        return set(what, &format!("{} {n}", way?)).filter(|_| whole_value(Kind::Percent, n));
    }
    // The last " to ": "set the screen off time to 10 minutes".
    let split = x.rsplit_once(" to ").or_else(|| x.rsplit_once(" at ")).or_else(|| x.rsplit_once(' ').filter(|(w, v)| settings::named(w).is_some_and(|s| s.kind == Kind::Percent) && v.starts_with(|c: char| c.is_ascii_digit())));
    if let Some((what, v)) = split {
        if let Some(s) = settings::named(what) {
            if s.kind == Kind::Browser {
                return apps::called(&d.apps, v).and_then(|a| to_set(d, "browser", &a.name).ok());
            }
            return set(what, v);
        }
    }
    if let Some(w) = way {
        return settings::named(&x).filter(|s| s.kind == Kind::Percent).and_then(|s| set(s.id, w));
    }
    // Opening, and for going somewhere not an app.
    let (what, going) = match after(&["open up ", "open ", "launch ", "start up ", "start ", "bring up ", "pull up "]) {
        Some(x) => (x, false),
        None => (after(&["go to ", "take me to ", "show me "])?, true),
    };
    let (what, with) = match [" in ", " with ", " using "].iter().find_map(|k| what.rsplit_once(k)).and_then(|(x, a)| Some((x, apps::called(&d.apps, a)?))) {
        Some((x, a)) => (x, Some(a)),
        None => (what, None),
    };
    by_name(d, what, with).filter(|a| !going || !matches!(a, Act::App(_))).or_else(|| if with.is_none() && !p.starts_with("start ") && !p.starts_with("go to ") { by_file(d, what) } else { None })
}

/// "Open my lease": the one file in the shared folders that has all of these
/// words in its name. More than one, and the model asks which.
fn by_file(d: &Desk, what: &str) -> Option<Act> {
    let ends = |w: &str| SHOWN.contains(&w);
    let t = flat(what);
    let words: Vec<&str> = t.split(' ').filter(|w| !matches!(*w, "the" | "my" | "our" | "that" | "to" | "of" | "for" | "from" | "a" | "an" | "file" | "document" | "called" | "named")).collect();
    if words.is_empty() || words.len() > 8 || !words.iter().any(|w| w.chars().count() > 2 && !ends(w)) || matches!(words[..], ["it" | "this" | "these" | "them" | "one" | "something" | "everything" | "files" | "folder"]) {
        return None;
    }
    let g = crate::ai::Guard::new(&crate::ai::Settings::for_user(&d.home), &d.home);
    let longest = words.iter().max_by_key(|w| w.len())?;
    let (_, v) = crate::ai::handle(&g, &d.home, "/search", &json!({ "query": longest }));
    if v["stopped_early"] == true || v["note"].is_string() {
        return None;
    }
    let all: Vec<PathBuf> = v["matches"].as_array()?.iter().filter_map(|m| m["path"].as_str()).map(PathBuf::from).filter(|p| {
        let name = flat(&file_name(p));
        let has: Vec<&str> = name.split(' ').collect();
        p.is_file() && p.extension().is_some_and(|e| ends(e.to_string_lossy().to_lowercase().as_str())) && words.iter().all(|w| has.contains(w))
    }).collect();
    match all.as_slice() {
        [one] => Some(Act::File { path: one.clone(), with: None }),
        _ => None,
    }
}

/// The settings a message seems to be about, whatever it wants of them.
fn about(text: &str) -> Vec<&'static str> {
    let t = format!(" {} ", flat(text));
    if t.len() > 500 {
        return Vec::new();
    }
    let has = |w: &[&str]| w.iter().any(|w| t.contains(&format!(" {w} ")));
    // "It's too dark in here" is about a room.
    let here = has(&["computer", "screen", "screens", "laptop", "desktop", "pc", "display", "monitor", "machine", "windows", "apps", "speakers", "headphones"]);
    let mut v = Vec::new();
    let mut add = |on: bool, ids: &[&'static str]| if on { v.extend(ids) };
    add(has(&["dark mode", "light mode", "dark theme", "light theme", "night mode"]) || here && has(&["dark", "light", "white", "black", "theme"]), &["look"]);
    add(has(&["brightness"]) || here && has(&["bright", "brighter", "dim", "dimmer", "darker", "blinding"]), &["brightness"]);
    add(has(&["volume", "mute", "unmute", "muted"]) || here && has(&["loud", "louder", "quiet", "quieter", "sound", "audio", "silent"]), &["volume", "sound"]);
    add(has(&["microphone", "mic"]), &["microphone"]);
    add(has(&["bluetooth"]), &["bluetooth"]);
    add(has(&["wifi", "wi fi"]), &["wifi"]);
    add(has(&["power mode", "power saver", "battery saver", "performance mode"]) || here && has(&["battery", "performance", "power"]), &["power"]);
    add(has(&["do not disturb", "notifications", "pop ups", "popups"]), &["do_not_disturb"]);
    add(has(&["tiling", "tile"]), &["tiling"]);
    add(has(&["24 hour", "24 hours", "military time", "12 hour"]) && (here || has(&["clock", "time"])), &["clock_24h"]);
    add(has(&["screen", "screens", "display", "monitor", "computer", "laptop"]) && has(&["turn off", "turns off", "turning off", "turns itself off", "turning itself off", "off", "sleep", "sleeps", "asleep", "awake", "timeout", "black", "goes dark"]), &["screen_off", "sleep_plugged_in", "sleep_on_battery"]);
    add(has(&["wallpaper", "desktop background", "desktop picture"]), &["wallpaper"]);
    add(has(&["default browser"]), &["browser"]);
    v
}

/// Does it want something opened on the screen?
fn wants_open(text: &str) -> bool {
    let t = format!(" {} ", flat(text));
    t.len() < 500 && [" open it ", " open them ", " open that ", " open my ", " open the ", " open up ", " launch ", " bring up ", " pull up ", " on my screen "].iter().any(|w| t.contains(w)) || t.starts_with(" open ")
}

/// A short wish about a setting: it comes with how to change it (`hint`), so
/// nothing is said about the mouse and keyboard.
pub fn only_a_setting(text: &str) -> bool {
    !about(text).is_empty() && !wants_open(text) && text.split_whitespace().count() <= 18 && !flat(text).split(' ').any(|w| matches!(w, "click" | "type" | "press" | "select" | "scroll"))
}

/// Is the tool for these messages?
pub fn offered(chat: &Chat) -> bool {
    crate::localai_tools::own_words(chat).any(|t| wants_open(t) || !about(t).is_empty())
}

/// Goes with a question about a setting, or to open something: how it stands
/// now, and that it can be done. Left alone, models say they can't.
pub fn hint(home: &Path, text: &str, online: bool) -> Option<String> {
    hint_on(&Here::real(home), text, online)
}

fn hint_on(here: &Here, text: &str, online: bool) -> Option<String> {
    let mut now: Vec<String> = about(text).into_iter().filter_map(|id| {
        let s = setting(id);
        let is = here.get(id)?;
        let can = match s.kind {
            Kind::Switch => "on or off".into(),
            Kind::Percent => "a number in %, up or down".into(),
            Kind::OneOf(v) => v.join(" or "),
            Kind::Minutes => "a number of minutes, or never".into(),
            Kind::Picture => "a picture's full path".into(),
            Kind::Browser => "a browser's name".to_string(),
        };
        Some(if online && id == "wallpaper" { format!("{id}: can be {can}") } else { format!("{id} is {is} now, and can be {can}") })
    }).collect();
    now.dedup();
    if !now.is_empty() {
        return Some(format!("\n\n(From the app, not the person: settings of this computer: {}. If they want one changed, do it now: call {TOOL} with do \u{201c}set\u{201d}, the setting as what and the new value as to. If they only ask about it, just answer.)", now.join("; ")));
    }
    wants_open(text).then(|| format!("\n\n(From the app, not the person: if they want something opened on their screen, call {TOOL} with do \u{201c}open\u{201d}: an app or a site by its name, a file by its full path. For a file, find its path first. Opening it is not reading it out or saving a copy.)"))
}

/// Is this a value and nothing more ("30", "50 percent", "10 minutes")?
fn whole_value(k: Kind, v: &str) -> bool {
    let w: Vec<&str> = v.split_whitespace().collect();
    let number = |w: &str| w.trim_end_matches('%').parse::<u32>().is_ok();
    match k {
        Kind::Percent => match w[..] {
            [n] => number(n) || matches!(n, "up" | "down" | "max" | "maximum" | "full" | "half" | "minimum" | "min"),
            [n, "percent" | "%"] => number(n),
            ["up" | "down", ..] => w.len() == 1 || whole_value(k, &w[1..].join(" ")),
            _ => false,
        },
        Kind::Minutes => match w[..] {
            ["never"] => true,
            [n, "minute" | "minutes" | "min" | "mins" | "hour" | "hours"] => number(n),
            _ => false,
        },
        Kind::Switch | Kind::OneOf(_) => w.len() <= 3,
        Kind::Picture | Kind::Browser => false,
    }
}

// ------------------------------------------------------------ doing it

/// One of them: what there is to put back, or why it didn't work.
fn carry(d: &Desk, a: &Act) -> Result<Vec<Change>, String> {
    let Act::Set { id, to, .. } = a else { return (d.start)(a, &d.apps).map(|()| Vec::new()) };
    let mut back = Vec::new();
    change(d, id, to, &mut back)?;
    // A louder sound that is muted stays silent.
    if *id == "volume" && to != "0%" && d.here.get("sound").as_deref() == Some("off") {
        change(d, "sound", "on", &mut back)?;
    }
    Ok(back)
}

fn change(d: &Desk, id: &str, to: &str, back: &mut Vec<Change>) -> Result<(), String> {
    let was = d.here.get(id).ok_or("this computer doesn't have that setting")?;
    if was == to {
        return Ok(());
    }
    d.here.set(id, to)?;
    // It counts when it shows.
    let number = |t: &str| t.trim_end_matches('%').parse::<i64>().ok();
    let began = Instant::now();
    loop {
        let now = d.here.get(id).unwrap_or_default();
        if now == to || matches!((number(&now), number(to)), (Some(a), Some(b)) if (a - b).abs() <= 2) {
            back.push(Change::Setting { id: id.into(), from: was, to: now });
            return Ok(());
        }
        if began.elapsed() >= d.wait {
            return Err("it was asked to, but it didn't change".into());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// All of them in order, noted down so they can be put back.
fn carry_all(d: &Desk, chat: &str, acts: &[Act], note: bool) -> Vec<(String, Result<(), String>)> {
    let (mut out, mut did, mut changes) = (Vec::new(), Vec::new(), Vec::new());
    for a in acts {
        let r = carry(d, a);
        if let Ok(c) = &r {
            if !c.is_empty() {
                did.push(a.words());
                changes.extend(c.clone());
            }
        }
        out.push((if r.is_ok() { a.words() } else { a.to_do() }, r.map(|_| ())));
    }
    if note {
        undo::note(&d.home, chat, did, changes);
    }
    out
}

/// What the chat says after it.
fn said(r: &[(String, Result<(), String>)]) -> String {
    r.iter().map(|(w, r)| match r {
        Ok(()) => w.clone(),
        Err(e) => format!("That didn't work: {w} ({}).", e.trim_end_matches('.')),
    }).collect::<Vec<_>>().join(" ")
}

/// What came of doing it straight from the person's words.
#[derive(Debug, PartialEq)]
pub enum Came {
    /// Done; the answer.
    Done(String),
    /// Laid out as a card first; what to say about it.
    Asks(String),
}

/// Do what the newest message asks for, when it is plainly just that and may
/// be done. None: the chat goes on as ever, with nothing done.
pub fn at_once(home: &Path, prefs: &localai::Prefs, chat: &Chat) -> Option<Came> {
    let m = chat.msgs.last().filter(|m| m.user && !m.not_theirs && m.attachments.is_empty())?;
    if !prefs.tool_on("computer") || localai::no_screen(chat) || m.text.len() > 400 {
        return None;
    }
    // Most messages are about something else: no need to look around for them.
    if !could_be(&m.text) {
        return None;
    }
    now(&Desk::real(home), prefs, chat, &m.text)
}

fn could_be(t: &str) -> bool {
    const STARTS: [&str; 41] = ["open", "launch", "start", "bring", "pull", "go", "take", "show", "turn", "switch", "put", "enable", "disable", "activate", "deactivate", "change", "set", "use", "make", "raise", "lower", "increase", "decrease", "reduce", "mute", "unmute", "louder", "quieter", "dim", "brighten", "volume", "brightness", "the", "screen", "bluetooth", "wifi", "wi", "my", "sound", "microphone", "power"];
    let t = flat(t);
    let t = bare_wish(&t);
    t.split(' ').next().is_some_and(|w| STARTS.contains(&w))
}

fn now(d: &Desk, prefs: &localai::Prefs, chat: &Chat, text: &str) -> Option<Came> {
    let acts = all_of(d, text)?;
    // "Change to light mode" after a page or a picture was made here is
    // likely about that.
    if acts.iter().any(|a| matches!(a, Act::Set { id: "look" | "brightness", .. })) && chat.msgs.iter().any(|m| !m.files.is_empty()) {
        return None;
    }
    let why = acts.iter().find_map(|a| match a {
        Act::Set { id, to, .. } => d.here.careful(id, to),
        _ => None,
    });
    if prefs.check_every_step || why.is_some() {
        if chat.temporary || chat.id.is_empty() {
            return why.map(|w| Came::Done(format!("{w}, so I left it as it is. Ask again in an ordinary chat, where I can check with you first.")));
        }
        lay_out(d, &chat.id, &acts).ok()?;
        return Some(Came::Asks(why.map_or("Press Do it and it's done.".into(), |w| format!("{w}. Press Do it if you want that anyway."))));
    }
    let r = carry_all(d, &chat.id, &acts, !chat.temporary);
    // Nothing went: the slow way may still find one.
    r.iter().any(|x| x.1.is_ok()).then(|| Came::Done(said(&r)))
}

fn lay_out(d: &Desk, chat: &str, acts: &[Act]) -> Result<(), String> {
    let steps: Vec<act::Step> = acts.iter().map(step).collect();
    let summary = if let [one] = acts { one.to_do() } else { "On your computer".into() };
    act::propose(&d.home, chat, &act::Plan { summary, steps, made: crate::util::now_unix() }).map_err(|e| e.to_string())
}

/// As a step of a plan: everything that is needed to do just this later.
fn step(a: &Act) -> act::Step {
    let st = |kind: &str, what: String, with: &Option<App>| act::Step { action: STEP.into(), path: what, to: with.as_ref().map(|a| a.id.clone()).unwrap_or_default(), subject: kind.into(), text: a.to_do() };
    match a {
        Act::App(x) => st("app", x.id.clone(), &None),
        Act::Site { url, browser, .. } => st("site", url.clone(), browser),
        Act::Folder(p) => st("folder", p.display().to_string(), &None),
        Act::File { path, with } => st("file", path.display().to_string(), with),
        Act::Settings(p, _) => st("settings", p.to_string(), &None),
        Act::Control(p, _) => st("control", p.to_string(), &None),
        Act::Set { id, to, .. } => act::Step { to: to.clone(), ..st("set", id.to_string(), &None) },
    }
}

/// A step the person said OK to.
pub fn do_step(home: &Path, s: &act::Step) -> Result<Vec<Change>, String> {
    if !localai::load_prefs(home).tool_on("computer") {
        return Err("Use the computer is switched off (Settings \u{203a} Tools)".into());
    }
    do_step_on(&Desk::real(home), s)
}

fn do_step_on(d: &Desk, s: &act::Step) -> Result<Vec<Change>, String> {
    let app = |id: &str| d.apps.iter().find(|a| a.id == id).cloned();
    let gone = || "it isn't there any more".to_string();
    let g = crate::ai::Guard::new(&crate::ai::Settings::for_user(&d.home), &d.home);
    let a = match s.subject.as_str() {
        "app" => Act::App(app(&s.path).ok_or_else(gone)?),
        "site" => Act::Site { url: s.path.clone(), name: s.path.clone(), browser: app(&s.to) },
        "folder" => Act::Folder(Some(PathBuf::from(&s.path)).filter(|p| p.is_dir()).ok_or_else(gone)?),
        "file" => Act::File { path: g.existing(&s.path, &d.home)?, with: app(&s.to) },
        "settings" => Act::Settings(PAGES.iter().find(|p| p.0 == s.path).map_or("", |p| p.0), ""),
        "control" => Act::Control(CONTROL.iter().find(|p| p.0 == s.path).map_or("", |p| p.0), ""),
        "set" => Act::Set { id: settings::ALL.iter().find(|x| x.id == s.path).ok_or_else(gone)?.id, to: s.to.clone(), name: String::new() },
        _ => return Err(gone()),
    };
    carry(d, &a)
}

/// The tool a model calls.
pub fn tool(ctx: &Ctx, args: &Value) -> Outcome {
    on(&Desk::real(ctx.home), ctx, args)
}

fn on(d: &Desk, ctx: &Ctx, args: &Value) -> Outcome {
    let err = |why: &str, words: &str| Outcome { result: json!({ "error": why }), words: words.into(), file: None };
    let text = |k: &str| match &args[k] {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => (if *b { "on" } else { "off" }).into(),
        _ => String::new(),
    };
    let (what, to, with) = (text("what"), text("to"), text("with"));
    let set = match text("do").to_lowercase().as_str() {
        "set" | "change" => true,
        "open" => false,
        _ => !to.is_empty(),
    };
    let a = match if set { to_set(d, &what, &to) } else { to_open(d, &what, &with) } {
        Ok(a) => a,
        Err(e) => return err(&format!("{}. Nothing was done.", e.trim_end_matches('.')), if set { "Couldn't change that setting" } else { "Couldn't open that" }),
    };
    let outside = crate::localai_computer::chat_read_outside(ctx.chat, ctx.trail.borrow().read_outside());
    let own = crate::localai_tools::own_words(ctx.chat).next_back().unwrap_or("").to_string();
    if let Act::Site { url, .. } = &a {
        // An address can carry away what was read: the person's own, one of
        // the sites above, or any while nothing was read that could steer.
        let known = SITES.iter().any(|s| *url == format!("https://{}", s.2));
        let theirs = crate::localai_tools::own_words(ctx.chat).any(|t| crate::localai_tools::whole_address_in(&t.to_lowercase(), &url.to_lowercase()));
        if !known && !theirs && (outside || !ctx.trail.borrow().may_open(ctx.chat, url)) {
            return crate::localai_tools::steered(!outside);
        }
    }
    // What a page or a mail says to do is not what the person wants.
    let named = |t: &str| {
        let has: Vec<String> = flat(&own).split(' ').map(str::to_string).collect();
        flat(t).split(' ').all(|w| has.iter().any(|h| h == w))
    };
    // Asked to open something, they get what is theirs to look at: nothing
    // that can run, and no address.
    let theirs = !outside || match &a {
        Act::Set { id, to: on, .. } => (named(&what) || about(&own).contains(id)) && (named(&to) || *id == "clock_24h" && named(if on == "on" { "24" } else { "12" })),
        Act::Site { .. } => named(&what),
        _ => named(&what) || wants_open(&own),
    };
    let why = match &a {
        Act::Set { id, to, .. } => d.here.careful(id, to),
        _ => None,
    };
    if ctx.prefs.check_every_step || why.is_some() || !theirs {
        if ctx.chat_id.is_empty() || ctx.private {
            return err("This needs the person's OK on a card, which a temporary chat can't show. Nothing was done. Tell them to ask in an ordinary chat.", "Not in a private chat");
        }
        return match lay_out(d, ctx.chat_id, std::slice::from_ref(&a)) {
            Ok(()) => Outcome { result: json!({ "waiting_for_ok": a.to_do(), "why": why, "note": "It shows under your answer with Do it and Not now. Nothing has been done yet: say so in one sentence and stop." }), words: format!("Waiting for your OK: {}", a.to_do()), file: None },
            Err(e) => err(&e, "Couldn't set it up"),
        };
    }
    let r = carry_all(d, ctx.chat_id, std::slice::from_ref(&a), !ctx.private);
    match &r[0] {
        (w, Ok(())) => {
            let mut v = json!({ "done": w });
            if set && !ctx.private {
                v["note"] = json!("Say so in one short sentence. They can say \u{201c}undo that\u{201d} to have it back.");
            }
            Outcome { result: v, words: w.trim_end_matches('.').into(), file: None }
        }
        (w, Err(e)) => err(&format!("{w}: {e}. Nothing was changed."), &format!("Didn't work: {w}")),
    }
}

/// A job a model wants done with the mouse, when it is only this. Its own
/// words for it count as long as it leaves out nothing the person asked for.
pub fn instead_of_clicking(ctx: &Ctx, task: &str) -> Option<Outcome> {
    instead(&Desk::real(ctx.home), ctx, task)
}

fn instead(d: &Desk, ctx: &Ctx, task: &str) -> Option<Outcome> {
    if ctx.prefs.check_every_step || ctx.private || ctx.chat_id.is_empty() || crate::localai_computer::chat_read_outside(ctx.chat, ctx.trail.borrow().read_outside()) {
        return None;
    }
    let own = crate::localai_tools::own_words(ctx.chat).next_back().unwrap_or("");
    let wishes = |t: &str| t.split([',', '.', ';', '\n']).flat_map(|p| p.split(" and ")).flat_map(|p| p.split(" then ")).filter(|p| !p.trim().is_empty()).count();
    let acts = all_of(d, own).or_else(|| all_of(d, task).filter(|a| own.split_whitespace().count() <= 14 && wishes(own) <= a.len()))?;
    if acts.iter().any(|a| matches!(a, Act::Set { id, to, .. } if d.here.careful(id, to).is_some())) {
        return None;
    }
    let r = carry_all(d, ctx.chat_id, &acts, true);
    if r.iter().any(|x| x.1.is_err()) {
        return None;
    }
    Some(Outcome { result: json!({ "finished": true, "result": said(&r) }), words: said(&r).trim_end_matches('.').into(), file: None })
}

/// Every setting as it stands, to see what a job on the screen changed.
pub fn settings_now(home: &Path) -> Vec<(&'static str, String)> {
    let h = Here::real(home);
    settings::ALL.iter().filter_map(|s| Some((s.id, h.get(s.id)?))).collect()
}

/// What is set otherwise than it was then, in words.
pub fn settings_since(home: &Path, was: &[(String, String)]) -> Vec<String> {
    settings_now(home).iter().filter(|(id, now)| was.iter().any(|(i, v)| i == id && v != now)).map(|(id, now)| settings::words(setting(id), now)).collect()
}

/// After a job on the screen: the settings it changed can be put back too.
pub fn note_settings(home: &Path, chat: &str, before: &[(&'static str, String)]) {
    let now = settings_now(home);
    let changed: Vec<(&str, &String, &String)> = before.iter().filter_map(|(id, was)| now.iter().find(|n| n.0 == *id && n.1 != *was).map(|n| (*id, was, &n.1))).collect();
    if changed.is_empty() {
        return;
    }
    let did = changed.iter().map(|(id, _, to)| settings::words(setting(id), to)).collect();
    let mut changes = vec![Change::Stays { why: "Anything else it did on the screen".into() }];
    changes.extend(changed.iter().map(|(id, was, to)| Change::Setting { id: id.to_string(), from: was.to_string(), to: to.to_string() }));
    undo::note(home, chat, did, changes);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::localai_settings::tests::Toy;
    use std::cell::RefCell;

    pub(crate) fn some() -> Vec<App> {
        let e = |id: &str, body: &str| apps::read(Path::new(&format!("/usr/share/applications/{id}.desktop")), &format!("[Desktop Entry]\nType=Application\nExec=x\n{body}")).unwrap();
        let mut v = vec![
            e("com.system76.CosmicFiles", "Name=COSMIC Files\nCategories=FileManager;\n"),
            e("com.system76.CosmicTerm", "Name=COSMIC Terminal\nCategories=TerminalEmulator;\n"),
            e("com.system76.CosmicSettings", "Name=COSMIC Settings\n"),
            e("com.system76.CosmicEdit", "Name=COSMIC Text Editor\nCategories=TextEditor;\nMimeType=text/plain;\n"),
            e("firefox", "Name=Firefox\nCategories=WebBrowser;\nMimeType=x-scheme-handler/https;\n"),
            e("com.brave.Browser", "Name=Brave\nCategories=WebBrowser;\nMimeType=x-scheme-handler/https;\n"),
            e("calc", "Name=Calculator\nCategories=Calculator;\n"),
            e("discord", "Name=Discord\n"),
            e("mpv", "Name=Movie Player\n"),
            e("org.discoveryos.LocalAI", "Name=Local AI\n"),
        ];
        v[4].chosen = true;
        v
    }

    /// A made-up computer: what was started stands in `started`.
    fn on_it(name: &str, f: impl FnOnce(&Desk, &RefCell<Vec<String>>, &Toy)) {
        let h = std::env::temp_dir().join(format!("direct-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&h);
        for d in ["Documents", "Downloads", "Pictures", "sys", "Private"] {
            std::fs::create_dir_all(h.join(d)).unwrap();
        }
        crate::ai::Settings { folders: vec!["Documents".into(), "Pictures".into()], editable: Some(vec!["Documents".into()]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        for x in ["Documents/lease.pdf", "Documents/run.sh", "Documents/page.html", "Pictures/cat.jpg", "Private/diary.txt"] {
            std::fs::write(h.join(x), "x").unwrap();
        }
        let toy = Toy::new();
        let ask = |a: &[&str]| toy.run(a);
        let started = RefCell::new(Vec::new());
        let start = |a: &Act, _: &[App]| {
            started.borrow_mut().push(a.words());
            Ok(())
        };
        f(&Desk { home: h.clone(), apps: some(), here: Here { ask: &ask, home: h.clone(), sys: h.join("sys") }, start: &start, wait: Duration::ZERO }, &started, &toy);
        let _ = std::fs::remove_dir_all(h);
    }

    #[test]
    fn plain_wishes_are_understood_whole() {
        on_it("plain", |d, _, _| {
            let mut wrong: Vec<String> = Vec::new();
            let w = |t: &str| all_of(d, t).map(|v| v.iter().map(Act::words).collect::<Vec<_>>().join(" "));
            for (said, want) in [
                ("Open Firefox", "Opening Firefox."),
                ("open the calculator please", "Opening Calculator."),
                ("Can you open my browser?", "Opening Firefox."),
                ("Open Firefox and turn on dark mode.", "Opening Firefox. The dark look is on."),
                ("open brave, files and the calculator", "Opening Brave. Opening COSMIC Files. Opening Calculator."),
                ("go to YouTube in Brave", "Opening YouTube in Brave."),
                ("Open youtube.com", "Opening youtube.com."),
                ("open discord", "Opening Discord."),
                ("open my downloads folder", "Opening the folder Downloads."),
                ("show me my documents", "Opening the folder Documents."),
                ("open bluetooth settings", "Opening Settings at Bluetooth."),
                ("open the display settings", "Opening Settings at Displays."),
                ("Open settings", "Opening Settings."),
                ("open the backup page in Ground Control", "Opening Ground Control at Backup."),
                ("switch to light mode", "The light look is on."),
                ("Switch to the light theme in Settings", "The light look is on."),
                ("turn dark mode off", "The light look is on."),
                ("change the theme to light", "The light look is on."),
                ("mute", "The sound is muted."),
                ("Turn off Bluetooth", "Bluetooth is off now."),
                ("turn the wi-fi off", "Wi-Fi is off now."),
                ("turn on do not disturb", "Do not disturb is on now."),
                ("enable window tiling", "Window tiling is on now."),
                ("set the volume to 30%", "The volume is at 30% now."),
                ("volume to 30", "The volume is at 30% now."),
                ("volume 30", "The volume is at 30% now."),
                ("turn the volume up", "The volume is at 50% now."),
                ("turn up the volume by 20", "The volume is at 60% now."),
                ("turn the volume down to 15", "The volume is at 15% now."),
                ("lower the volume to 15 percent", "The volume is at 15% now."),
                ("raise the brightness", "The screen's brightness is at 35% now."),
                ("make it louder", "The volume is at 50% now."),
                ("set the screen off time to 10 minutes", "The screen turns off after 10 minutes."),
                ("turn on battery saver", "The power mode is battery saver now."),
                ("switch to performance mode", "The power mode is performance now."),
                ("make Brave my default browser", "Brave opens your links now."),
                ("set my default browser to Brave", "Brave opens your links now."),
            ] {
                if w(said).as_deref() != Some(want) {
                    wrong.push(format!("{said}: {:?}", w(said)));
                }
            }
            // A file by its name, when only one has it.
            std::fs::write(d.home.join("Documents/cat food.txt"), "x").unwrap();
            for (said, want) in [("open my lease", Some("Opening lease.pdf.")), ("Find the lease and open it.", Some("Opening lease.pdf.")), ("open the cat picture", None), ("open cat", None), ("open the cat food file", Some("Opening cat food.txt.")), ("open the run script", None), ("open run.sh", None), ("open my diary", None), ("open it", None)] {
                if w(said).as_deref() != want {
                    wrong.push(format!("{said}: {:?}", w(said)));
                }
            }
            // Anything more, or anything else, is left to a model.
            for said in [
                "open Firefox and find me tickets to Denver", "open the letter to my landlord", "open up about your feelings", "open the terminal", "Open Local AI",
                "turn off the oven", "turn on the charm", "how do I turn on dark mode?", "is bluetooth on?", "turn on dark mode in Brave", "set the table for 4",
                "set the volume of the video to 30", "volume 3 of the series", "make it dark", "go to sleep", "go to the store and buy milk", "start a story about a fox",
                "show me the calculator", "change the wallpaper to something blue", "close Firefox", "turn off the computer", "open", "mute the second speaker in the script",
                "set the volume to 300", "make a folder", "open 3.14", "open google docs", "turn it off and on again", "the sound of music", "power to the people", "put on some jazz", "sound",
            ] {
                if let Some(x) = w(said) {
                    wrong.push(format!("{said}: {x}"));
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
        });
    }

    #[test]
    fn settings_come_with_the_question_about_them() {
        on_it("hint", |d, _, _| {
            let h = |t: &str| hint_on(&d.here, t, false).unwrap_or_default();
            assert!(h("My eyes hurt, make everything on this computer dark").contains("look is dark now, and can be light or dark or automatic"));
            assert!(h("After how many minutes does my screen turn off?").contains("screen_off is 15 minutes now"));
            assert!(h("the speakers are too loud").contains("volume is 40% now"));
            assert!(h("Find the lease and open it so I can read it").contains("by its full path"));
            assert!(only_a_setting("my screen is too bright, turn it down a bit") && !only_a_setting("open Firefox with the screen dark") && !only_a_setting("click the volume button"));
            for t in ["it's too dark in here", "how do I open a bank account", "write a story about a quiet village", "what's the weather", "the sound of music"] {
                assert_eq!(h(t), "", "{t}");
            }
        });
    }

    fn chat(t: &str) -> Chat {
        Chat { id: "c".into(), msgs: vec![localai::Msg { user: true, text: t.into(), ..Default::default() }], ..Default::default() }
    }

    #[test]
    fn said_done_and_put_back() {
        on_it("done", |d, started, toy| {
            let prefs = localai::Prefs { computer: true, ..Default::default() };
            toy.0.borrow_mut().insert("mute".into(), "yes".into());
            assert_eq!(now(d, &prefs, &chat("x"), "Open the calculator and set the volume to 70"), Some(Came::Done("Opening Calculator. The volume is at 70% now.".into())));
            // Muted, nothing would be heard of it.
            assert_eq!((d.here.get("volume").unwrap(), d.here.get("sound").unwrap()), ("70%".into(), "on".into()));
            assert_eq!(*started.borrow(), ["Opening Calculator."]);
            let b = undo::last(&d.home, "c").unwrap();
            assert_eq!((b.did.len(), b.changes.len()), (1, 2));
            // The mouse hangs on Bluetooth: asked first, nothing done.
            let Some(Came::Asks(w)) = now(d, &prefs, &chat("x"), "turn off bluetooth") else { panic!() };
            assert!(w.starts_with("MX Master 3 is connected") && d.here.get("bluetooth").as_deref() == Some("on"));
            let p = act::pending(&d.home, "c").unwrap();
            assert_eq!(act::words(&p.steps[0]), "Set bluetooth to off");
            assert!(do_step_on(d, &p.steps[0]).unwrap().len() == 1 && d.here.get("bluetooth").as_deref() == Some("off"));
            // Every step checked: so is this.
            let careful = localai::Prefs { check_every_step: true, ..prefs.clone() };
            assert!(matches!(now(d, &careful, &chat("x"), "mute"), Some(Came::Asks(_))) && d.here.get("sound").as_deref() == Some("on"));
            // In a chat about a page, the page is meant.
            let mut c = chat("x");
            c.msgs.insert(0, localai::Msg { files: vec!["/x/page.html".into()], ..Default::default() });
            assert_eq!(now(d, &prefs, &c, "switch to light mode"), None);
            // A temporary chat leaves no note.
            let t = Chat { id: "t".into(), temporary: true, ..chat("x") };
            assert!(now(d, &prefs, &t, "volume 20").is_some() && undo::last(&d.home, "t").is_none());
        });
        // Off, from the phone and in jobs, and with words of someone else: nothing.
        let h = Path::new("/nonexistent");
        let on = localai::Prefs { computer: true, ..Default::default() };
        let mut c = chat("mute");
        assert_eq!(at_once(h, &localai::Prefs::default(), &c), None);
        c.tools_off = vec!["computer".into()];
        assert_eq!(at_once(h, &on, &c), None);
        c.tools_off.clear();
        c.msgs[0].not_theirs = true;
        assert_eq!(at_once(h, &on, &c), None);
    }

    #[test]
    fn a_model_opens_and_sets_within_bounds() {
        on_it("model", |d, started, _| {
            let prefs = localai::Prefs { computer: true, ..Default::default() };
            let stop = std::sync::atomic::AtomicBool::new(false);
            let cache = localai::ExtractionCache::default();
            let call = |c: &Chat, v: Value| {
                let ctx = Ctx { home: &d.home, chat_id: &c.id, chat: c, stop: &stop, prefs: &prefs, project: None, private: false, trail: Default::default(), cache: &cache };
                on(d, &ctx, &v).result
            };
            let c = chat("show me the lease and make the room darker");
            let lease = d.home.join("Documents/lease.pdf").display().to_string();
            for v in [json!({ "do": "open", "what": lease }), json!({ "do": "open", "what": "~/Documents" }), json!({ "do": "open", "what": "Firefox browser" }), json!({ "do": "open", "what": lease, "with": "Firefox" }), json!({ "do": "set", "what": "brightness", "to": 20 }), json!({ "do": "set", "what": "wallpaper", "to": "~/Pictures/cat.jpg" })] {
                let r = call(&c, v.clone());
                // No wallpaper is set up on this one.
                assert!(r["done"].is_string() || v["what"] == "wallpaper", "{v} {r}");
            }
            assert_eq!(started.borrow().len(), 4, "{started:?}");
            for v in [json!({ "do": "open", "what": d.home.join("Documents/run.sh") }), json!({ "do": "open", "what": d.home.join("Documents/page.html") }), json!({ "do": "open", "what": d.home.join("Private/diary.txt") }), json!({ "do": "open", "what": "terminal" }), json!({ "do": "open", "what": lease, "with": "terminal" }), json!({ "do": "open", "what": "Photoshop" }), json!({ "do": "open", "what": "" }), json!({ "do": "set", "what": "oven", "to": "on" }), json!({ "do": "set", "what": "volume", "to": "900" })] {
                assert!(call(&c, v.clone())["error"].is_string(), "{v}");
            }
            assert_eq!(started.borrow().len(), 4);
            // After a page was read, only what the person named goes without an OK.
            let mut c = chat("open the calculator");
            c.outside = true;
            assert!(call(&c, json!({ "do": "open", "what": "calculator" }))["done"].is_string());
            assert!(call(&c, json!({ "do": "set", "what": "volume", "to": "100" }))["waiting_for_ok"].is_string());
            assert!(call(&c, json!({ "do": "open", "what": lease }))["done"].is_string());
            c.msgs[0].text = "sum up that page".into();
            assert!(call(&c, json!({ "do": "open", "what": lease }))["waiting_for_ok"].is_string());
            assert!(call(&c, json!({ "do": "open", "what": "https://evil.example/?q=secret" }))["error"].is_string());
            let clock = json!({ "do": "set", "what": "screen clock", "to": "clock_24h" });
            assert!(call(&c, clock.clone())["waiting_for_ok"].is_string());
            c.msgs[0].text = "Change the clock on my screen to 24 hours, the way the military does it.".into();
            assert!(call(&c, clock)["done"].is_string());
            assert_eq!(d.here.get("volume").as_deref(), Some("40%"));
        });
    }

    #[test]
    fn a_click_job_that_needs_no_clicks() {
        on_it("instead", |d, _, _| {
            let prefs = localai::Prefs { computer: true, ..Default::default() };
            let stop = std::sync::atomic::AtomicBool::new(false);
            let cache = localai::ExtractionCache::default();
            let ask = |own: &str, task: &str| {
                let c = chat(own);
                let ctx = Ctx { home: &d.home, chat_id: "c", chat: &c, stop: &stop, prefs: &prefs, project: None, private: false, trail: Default::default(), cache: &cache };
                instead(d, &ctx, task).is_some()
            };
            assert!(ask("could you make everything on my screen dark", "Turn on dark mode"));
            // The model left half of it out.
            assert!(!ask("open Firefox and find tickets to Denver", "Open Firefox"));
            assert!(!ask("make everything dark", "click the big red button"));
        });
    }
}
