//! App permissions like a phone's (5.47): the first time a newly installed
//! App Store (Flatpak) app opens, one card asks whether it may use the
//! internet, the camera, the microphone and your files, listing only what
//! that app asked for. An app that asks for none of them opens without a
//! question. Answers can be changed in Ground Control › Settings › App
//! permissions or with `discovery permissions`.
//!
//! How each answer is kept (all per account, nothing needs a password):
//! - Internet, camera, files: Flatpak's own per-account overrides
//!   (~/.local/share/flatpak/overrides/APP), which survive app updates. Only
//!   the entries written here are ever removed again, so changes made with
//!   Flatseal or `flatpak override` stay.
//! - Camera: a "no" also takes the app's direct access to all devices
//!   (keeping the graphics chip and game controllers) and is written to the
//!   portal's permission store, so an app that asks the modern way is told no
//!   too; a "yes" is written there as well, so COSMIC doesn't ask twice.
//! - Microphone: PipeWire's sound server is told to refuse recording to the
//!   app (pulse.rules, block-record-stream); sound still plays. Direct device
//!   access goes too, as for the camera, since it would reach the
//!   microphone without asking.
//!
//! The question appears before the app's window: while an app still has a
//! question, its desktop file gets a copy in ~/.local/share/applications
//! (which comes first) that opens `discovery app-open APP -- <its command>`.
//! The copy goes as soon as the questions are answered. Apps that were
//! already installed when this arrived, and apps picked in the installer or
//! in Change your apps, count as answered "allow", so nothing that works
//! today changes by itself. If anything here fails, the app opens as it
//! would have without it.

use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The things an app can be asked about, in the order they are asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Net,
    Camera,
    Mic,
    Files,
}

pub const KINDS: [Kind; 4] = [Kind::Net, Kind::Camera, Kind::Mic, Kind::Files];

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Net => "internet",
            Kind::Camera => "camera",
            Kind::Mic => "microphone",
            Kind::Files => "files",
        }
    }
    pub fn from_word(w: &str) -> Option<Kind> {
        match w.to_lowercase().as_str() {
            "internet" | "net" | "network" => Some(Kind::Net),
            "camera" | "cam" => Some(Kind::Camera),
            "microphone" | "mic" => Some(Kind::Mic),
            "files" | "file" | "folders" => Some(Kind::Files),
            _ => None,
        }
    }
}

/// What an app asked for when it was packaged (plus system-wide overrides).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Wants {
    pub net: bool,
    /// Direct access to every device (cameras among them).
    pub all_devices: bool,
    /// The sound server (and with it the microphone).
    pub mic: bool,
    /// Folders of yours, as Flatpak writes them (home, xdg-download, ~/Music…).
    pub files: Vec<String>,
    /// The PipeWire socket itself (a few recording apps).
    pub pipewire: bool,
}

impl Wants {
    pub fn has(&self, k: Kind) -> bool {
        match k {
            Kind::Net => self.net,
            Kind::Camera => self.all_devices,
            Kind::Mic => self.mic || self.pipewire,
            Kind::Files => !self.files.is_empty(),
        }
    }
    pub fn kinds(&self) -> Vec<Kind> {
        KINDS.into_iter().filter(|k| self.has(*k)).collect()
    }
}

/// One app's answers. None: not asked yet.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Answers {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub net: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<bool>,
    /// A choice for single folders (5.67): the folder as Flatpak writes it
    /// ("xdg-download", "~/Notes") to "rw", "ro" or "off". Folders the app
    /// asked for that are not here stay as asked; others are ones you added.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, String>,
    /// The override entries written for these answers ("shared=!network"),
    /// so exactly those can be taken out again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applied: Vec<String>,
    /// When the card was answered (empty: counted as allowed when this arrived).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub asked: String,
}

impl Answers {
    pub fn get(&self, k: Kind) -> Option<bool> {
        match k {
            Kind::Net => self.net,
            Kind::Camera => self.camera,
            Kind::Mic => self.mic,
            Kind::Files => self.files,
        }
    }
    pub fn set(&mut self, k: Kind, v: Option<bool>) {
        match k {
            Kind::Net => self.net = v,
            Kind::Camera => self.camera = v,
            Kind::Mic => self.mic = v,
            Kind::Files => self.files = v,
        }
    }
    fn allow_all(w: &Wants) -> Answers {
        let mut a = Answers::default();
        for k in w.kinds() {
            a.set(k, Some(true));
        }
        a
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Store {
    #[serde(default)]
    pub apps: BTreeMap<String, Answers>,
}

// ---------------------------------------------------------------- places

/// Apps that Discovery's own set-up installed (picked in the installer or in
/// Change your apps): never asked, they were chosen knowingly.
pub const PICKED: &str = "var/lib/discovery/apps-picked";
const MARK: &str = "# DiscoveryOS: asks about app permissions first. Made from ";
const MIC_CONF: &str = ".config/pipewire/pipewire-pulse.conf.d/60-discovery-mic.conf";
const SOUND_WAITING: &str = ".local/state/discovery/mic-rules-waiting";

fn store_path(home: &Path) -> PathBuf {
    home.join(".config/discovery/app-permissions.json")
}

/// Held while the answers are read, changed and saved, so that a tidy-up
/// started by an app being installed and an answer given on the card at the
/// same moment can't write over each other (5.50). Never waits long, and
/// carries on without it rather than not opening an app.
fn store_lock(home: &Path) -> Option<util::Lock> {
    util::Lock::take_wait(&home.join(".local/state/discovery/app-permissions.lock"), 5).ok()
}

fn override_path(home: &Path, id: &str) -> PathBuf {
    home.join(".local/share/flatpak/overrides").join(id)
}

/// Flatpak app ids are letters, digits, dots, dashes and underscores.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 256 && id.contains('.') && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) && !id.starts_with('.')
}

/// Installed apps: id and the folder holding its metadata, for everyone
/// first, then the account's own installation.
pub fn installed(root: &Path, home: &Path) -> BTreeMap<String, PathBuf> {
    let mut out = BTreeMap::new();
    // The account's own comes last and so wins, as it does when the app is opened.
    for base in [root.join("var/lib/flatpak/app"), home.join(".local/share/flatpak/app")] {
        let Ok(rd) = fs::read_dir(&base) else { continue };
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            let meta = e.path().join("current/active/metadata");
            if valid_id(&id) && meta.is_file() {
                out.insert(id, meta);
            }
        }
    }
    out
}

/// Where the desktop files of installed apps are exported.
pub fn export_dirs(root: &Path, home: &Path) -> Vec<PathBuf> {
    vec![home.join(".local/share/flatpak/exports/share/applications"), root.join("var/lib/flatpak/exports/share/applications")]
}

// ---------------------------------------------------------------- reading Flatpak's files

type Context = BTreeMap<String, Vec<String>>;

/// The [Context] lists of a Flatpak metadata or override file.
fn context(text: &str) -> Context {
    let mut out = Context::new();
    let mut inside = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[Context]";
            continue;
        }
        if !inside || t.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            out.insert(k.trim().to_string(), v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect());
        }
    }
    out
}

/// A filesystem entry without its :ro/:rw/:create ending.
fn bare(entry: &str) -> &str {
    let e = entry.trim_start_matches('!');
    match e.rsplit_once(':') {
        Some((p, "ro" | "rw" | "create")) => p,
        _ => e,
    }
}

/// Lay `over` (an override) on top of `base`, as Flatpak does.
fn merge(base: &mut Context, over: &Context) {
    for (k, list) in over {
        let have = base.entry(k.clone()).or_default();
        for t in list {
            let name = bare(t).to_string();
            have.retain(|h| bare(h) != name);
            if !t.starts_with('!') {
                have.push(t.clone());
            }
        }
    }
}

/// Is this filesystem entry one of the person's own folders (as opposed to
/// the app's settings, the system or a socket)?
fn is_yours(entry: &str) -> bool {
    let e = bare(entry);
    if matches!(e, "host" | "home" | "~" | "/home" | "/media" | "/run/media" | "/mnt" | "/var/home") {
        return true;
    }
    if let Some(x) = e.strip_prefix("xdg-") {
        let folder = x.split('/').next().unwrap_or("");
        return matches!(folder, "desktop" | "documents" | "download" | "music" | "pictures" | "public-share" | "videos" | "templates");
    }
    e.starts_with("~/") || e.starts_with("/home/") || e.starts_with("/media/") || e.starts_with("/run/media/") || e.starts_with("/mnt/")
}

fn wants_from(ctx: &Context) -> Wants {
    let has = |k: &str, v: &str| ctx.get(k).is_some_and(|l| l.iter().any(|t| t == v));
    let fs_list = ctx.get("filesystems").cloned().unwrap_or_default();
    Wants {
        net: has("shared", "network"),
        all_devices: has("devices", "all"),
        mic: has("sockets", "pulseaudio"),
        pipewire: fs_list.iter().any(|f| bare(f) == "xdg-run/pipewire-0"),
        files: fs_list.into_iter().filter(|f| is_yours(f)).collect(),
    }
}

/// What an app asks for: its own metadata with the system-wide overrides on
/// top (Discovery's own, such as the Kiwix folder, count as asked for).
pub fn wants(root: &Path, id: &str, metadata: &Path) -> Wants {
    let mut ctx = context(&fs::read_to_string(metadata).unwrap_or_default());
    for o in ["global", id] {
        if let Ok(t) = fs::read_to_string(root.join("var/lib/flatpak/overrides").join(o)) {
            merge(&mut ctx, &context(&t));
        }
    }
    wants_from(&ctx)
}

/// "See all your files", "See your Music and Pictures folders"…
pub fn files_words(files: &[String]) -> String {
    match FileParts::of(files) {
        None => "See all your files".into(),
        Some(p) => {
            let folders = match p.folders.len() {
                0 => None,
                1 => Some(format!("your {} folder", p.folders[0])),
                n => Some(format!("your {} and {} folders", p.folders[..n - 1].join(", "), p.folders[n - 1])),
            };
            let only_drives = folders.is_none() && p.apps.is_empty() && !p.settings;
            let mut parts: Vec<String> = folders.into_iter().collect();
            parts.extend(p.apps_words());
            if p.settings {
                parts.push("a few settings files".into());
            }
            if p.drives || parts.is_empty() {
                parts.push(if only_drives || parts.is_empty() { "your other drives" } else { "other drives" }.into());
            }
            format!("See {}", and_list(&parts))
        }
    }
}

/// The same in a few words for a list: "Downloads, Desktop and a few settings
/// files", "All your files". Never a path (5.67): the folders of other apps
/// are named by app, hidden folders are "a few settings files".
pub fn files_short(files: &[String]) -> String {
    let Some(p) = FileParts::of(files) else { return "All your files".into() };
    let mut parts = p.folders.clone();
    parts.extend(p.apps_words());
    if p.settings {
        parts.push("a few settings files".into());
    }
    if p.drives || parts.is_empty() {
        parts.push("other drives".into());
    }
    let t = and_list(&parts);
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => t,
    }
}

/// The exact folders behind those words, for "Show folders": one line each,
/// as plain as they can be written ("Downloads", ".config/lutris").
pub fn files_detail(files: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for f in files {
        let e = bare(f);
        let line = match e {
            "host" | "home" | "~" | "/home" | "/var/home" => "Your whole home folder".to_string(),
            _ => match xdg_name(e) {
                Some(Some(n)) => n,
                Some(None) => continue,
                None => e.strip_prefix("~/").unwrap_or(e).trim_end_matches('/').to_string(),
            },
        };
        if !line.is_empty() && !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

/// "xdg-download/x" → Some(Some("Downloads/x")); other xdg-* entries that are
/// settings → handled by the caller; xdg-run and the like → Some(None).
fn xdg_name(e: &str) -> Option<Option<String>> {
    let x = e.strip_prefix("xdg-")?;
    let (first, rest) = x.split_once('/').unwrap_or((x, ""));
    let base = match first {
        "desktop" => "Desktop",
        "documents" => "Documents",
        "download" => "Downloads",
        "music" => "Music",
        "pictures" => "Pictures",
        "public-share" => "Public",
        "videos" => "Videos",
        "templates" => "Templates",
        "config" => ".config",
        "data" => ".local/share",
        "cache" => ".cache",
        _ => return Some(None),
    };
    Some(Some(if rest.is_empty() { base.to_string() } else { format!("{base}/{rest}") }))
}

/// Apps whose folders other apps ask for, by a word in the path.
const KNOWN_APPS: [(&str, &str, bool); 6] = [("steam", "Steam", true), ("lutris", "Lutris", true), ("heroic", "Heroic", true), ("bottles", "Bottles", true), ("minecraft", "Minecraft", true), ("firefox", "Firefox", false)];

fn and_list(parts: &[String]) -> String {
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        n => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
    }
}

/// The kind of thing one folder entry is, in words a person knows.
enum Class {
    All,
    /// Not files (a socket under xdg-run).
    Skip,
    Folder(String),
    /// Another app's own folders (its name, whether it is a game app).
    App(String, bool),
    Settings,
    Drives,
}

fn classify(e: &str) -> Class {
    if matches!(e, "host" | "home" | "~" | "/home" | "/var/home") {
        return Class::All;
    }
    let path = match xdg_name(e) {
        Some(Some(n)) => n,
        Some(None) => return Class::Skip,
        None => match e.strip_prefix("~/") {
            Some(x) => x.trim_end_matches('/').to_string(),
            None => return Class::Drives,
        },
    };
    if path.is_empty() {
        return Class::Skip;
    }
    if !path.starts_with('.') && !path.starts_with("snap/") {
        return Class::Folder(path);
    }
    let low = path.to_lowercase();
    if let Some((_, n, g)) = KNOWN_APPS.iter().find(|(w, _, _)| low.contains(w)) {
        return Class::App(n.to_string(), *g);
    }
    match path.strip_prefix(".var/app/").and_then(|x| x.split('/').next()).and_then(|id| id.rsplit('.').next()).filter(|s| !s.is_empty()) {
        Some(last) => Class::App(last.to_string(), false),
        None => Class::Settings,
    }
}

/// What a list of Flatpak folder entries comes to, in kinds a person knows.
#[derive(Debug, Default)]
struct FileParts {
    /// Folders with a name: Downloads, Music/Podcasts, Games.
    folders: Vec<String>,
    /// Other apps whose own folders it reads (name, is a game app).
    apps: Vec<(String, bool)>,
    /// Hidden folders that belong to no app we can name.
    settings: bool,
    /// Anything outside the home folder.
    drives: bool,
}

impl FileParts {
    /// None when the app sees every file anyway.
    fn of(files: &[String]) -> Option<FileParts> {
        if files.iter().any(|f| matches!(bare(f), "host" | "home" | "~" | "/home" | "/var/home")) {
            return None;
        }
        let mut p = FileParts::default();
        for f in files {
            match classify(bare(f)) {
                Class::All | Class::Skip => {}
                Class::Folder(n) => {
                    if !p.folders.contains(&n) {
                        p.folders.push(n);
                    }
                }
                Class::App(n, game) => {
                    if !p.apps.iter().any(|(x, _)| *x == n) {
                        p.apps.push((n, game));
                    }
                }
                Class::Settings => p.settings = true,
                Class::Drives => p.drives = true,
            }
        }
        Some(p)
    }

    /// "the folders of your game apps (Steam, Lutris)".
    fn apps_words(&self) -> Option<String> {
        if self.apps.is_empty() {
            return None;
        }
        let mut names: Vec<&str> = self.apps.iter().take(4).map(|(n, _)| n.as_str()).collect();
        if self.apps.len() > 4 {
            names.push("others");
        }
        let kind = if self.apps.iter().all(|(_, g)| *g) { "your game apps" } else { "other apps" };
        Some(format!("the folders of {kind} ({})", names.join(", ")))
    }
}

// ---------------------------------------------------------------- the store

/// The answers, for showing and asking: None when there are none or they
/// cannot be read (then every app asks).
pub fn load(home: &Path) -> Option<Store> {
    load_store(home).ok().flatten()
}

/// A copy of the answers as last saved whole, used when the answers file
/// cannot be read or has gone (5.84).
fn last_good_path(home: &Path) -> PathBuf {
    home.join(".config/discovery/app-permissions.last-good.json")
}

/// The answers. Ok(None) only when there have never been any: the first
/// run, when every app already here counts as allowed. A file that cannot
/// be read or is damaged is never taken for that (it used to be, which
/// allowed every app again, 5.84): the last good copy stands in, and without
/// one this is an error, so nothing is changed and every limit stays.
pub fn load_store(home: &Path) -> std::result::Result<Option<Store>, String> {
    let p = store_path(home);
    let main = match fs::read_to_string(&p) {
        Ok(t) => match serde_json::from_str::<Store>(&t) {
            Ok(s) => return Ok(Some(s)),
            Err(e) => format!("{} is damaged ({e})", p.display()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => format!("{} could not be read ({e})", p.display()),
    };
    let lg = last_good_path(home);
    match fs::read_to_string(&lg) {
        Ok(t) => match serde_json::from_str::<Store>(&t) {
            Ok(s) => {
                util::log(&format!("app permissions: {}; the last good copy is used", if main.is_empty() { "the answers file has gone".to_string() } else { main }));
                Ok(Some(s))
            }
            Err(_) if main.is_empty() => Err(format!("{} has gone and its last good copy is damaged", p.display())),
            Err(_) => Err(main),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && main.is_empty() => Ok(None),
        Err(_) if main.is_empty() => Err(format!("{} has gone and its last good copy could not be read", p.display())),
        Err(_) => Err(main),
    }
}

fn save(home: &Path, s: &Store) -> Result<()> {
    let p = store_path(home);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let text = serde_json::to_string_pretty(s)?;
    for path in [p, last_good_path(home)] {
        if fs::read(&path).ok().as_deref() != Some(text.as_bytes()) {
            util::write_atomic(&path, text.as_bytes(), 0o644)?;
        }
    }
    Ok(())
}

fn picked(root: &Path) -> BTreeSet<String> {
    fs::read_to_string(root.join(PICKED)).unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// Note that Discovery's set-up installed these apps (runs as root).
pub fn mark_picked(root: &Path, ids: &[String]) -> Result<()> {
    let mut have = picked(root);
    let before = have.len();
    have.extend(ids.iter().filter(|i| valid_id(i)).cloned());
    if have.len() == before {
        return Ok(());
    }
    let p = root.join(PICKED);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    let body: String = have.into_iter().map(|i| i + "\n").collect();
    util::write_atomic(&p, body.as_bytes(), 0o644)
}

/// The questions an app still has: what it wants that has no answer yet.
pub fn open_questions(w: &Wants, a: &Answers) -> Vec<Kind> {
    w.kinds().into_iter().filter(|k| a.get(*k).is_none()).collect()
}

// ---------------------------------------------------------------- what the answers write

/// The override entries for an app's answers ("shared=!network").
pub fn entries_for(w: &Wants, a: &Answers) -> Vec<String> {
    let mut out = Vec::new();
    if w.net && a.net == Some(false) {
        out.push("shared=!network".to_string());
    }
    // Direct device access reaches cameras and microphones without asking.
    if w.all_devices && (a.camera == Some(false) || a.mic == Some(false)) {
        out.push("devices=!all".into());
        out.push("devices=dri".into());
        out.push("devices=input".into());
    }
    if w.pipewire && a.mic == Some(false) {
        out.push("filesystems=!xdg-run/pipewire-0".into());
    }
    if a.files == Some(false) {
        for f in &w.files {
            out.push(format!("filesystems=!{}", bare(f)));
        }
    } else {
        // Folder by folder (5.67). An entry for a folder replaces the app's own.
        for f in &w.files {
            let e = bare(f);
            match (a.folders.get(e).map(String::as_str), asked_mode(f)) {
                (Some("off"), _) => out.push(format!("filesystems=!{e}")),
                (Some("ro"), Mode::Change) => out.push(format!("filesystems={e}:ro")),
                (Some("rw"), Mode::See) => out.push(format!("filesystems={e}")),
                _ => {}
            }
        }
        for (e, m) in &a.folders {
            if w.files.iter().any(|f| bare(f) == e) || !entry_ok(e) {
                continue;
            }
            match m.as_str() {
                "rw" => out.push(format!("filesystems={e}")),
                "ro" => out.push(format!("filesystems={e}:ro")),
                _ => {}
            }
        }
    }
    out
}

// ---------------------------------------------------------------- folder by folder

/// What an app may do with one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Change,
    See,
    Off,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Change, Mode::See, Mode::Off];
    pub fn label(self) -> &'static str {
        match self {
            Mode::Change => "See and change",
            Mode::See => "See only",
            Mode::Off => "Off",
        }
    }
    fn word(self) -> &'static str {
        match self {
            Mode::Change => "rw",
            Mode::See => "ro",
            Mode::Off => "off",
        }
    }
    pub fn from_word(w: &str) -> Option<Mode> {
        Some(match w.to_lowercase().as_str() {
            "rw" | "change" | "allow" | "on" | "yes" => Mode::Change,
            "ro" | "see" | "read" => Mode::See,
            "off" | "deny" | "no" => Mode::Off,
            _ => return None,
        })
    }
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

fn asked_mode(entry: &str) -> Mode {
    if entry.ends_with(":ro") { Mode::See } else { Mode::Change }
}

/// A folder entry that is safe to write into an override file.
fn entry_ok(e: &str) -> bool {
    !e.is_empty() && e.len() < 1024 && (e.starts_with("~/") || e.starts_with('/')) && !e.chars().any(|c| c == ';' || c == '\\' || c.is_control()) && !e.split('/').any(|p| p == "..")
}

/// One line of the folder chooser: a folder, or a handful that belong
/// together (an app's folders, "a few settings files").
#[derive(Debug, Clone, PartialEq)]
pub struct FileGroup {
    pub label: String,
    /// The exact folders, as plain as they can be written.
    pub detail: Vec<String>,
    /// The same as Flatpak writes them; what `set_folders` takes.
    pub entries: Vec<String>,
    pub mode: Mode,
    /// A folder you added, not one the app asked for.
    pub added: bool,
}

/// The folder chooser of an app: what it asked for, grouped and in plain
/// words, then the folders you added.
pub fn file_groups(w: &Wants, a: &Answers) -> Vec<FileGroup> {
    let all_off = a.files == Some(false);
    let mode_of = |e: &str, asked: Mode| if all_off { Mode::Off } else { a.folders.get(e).and_then(|m| Mode::from_word(m)).unwrap_or(asked) };
    let mut out: Vec<FileGroup> = Vec::new();
    for f in &w.files {
        let e = bare(f);
        let label = match classify(e) {
            Class::Skip => continue,
            Class::All => "All your files".to_string(),
            Class::Folder(n) => n,
            Class::App(n, _) => format!("{n}\u{2019}{} folders", if n.ends_with('s') { "" } else { "s" }),
            Class::Settings => "A few settings files".into(),
            Class::Drives => "Other drives".into(),
        };
        let m = mode_of(e, asked_mode(f));
        let detail = files_detail(&[e.to_string()]);
        match out.iter_mut().find(|g| g.label == label) {
            Some(g) => {
                g.entries.push(e.to_string());
                g.detail.extend(detail.into_iter().filter(|d| *d != label));
                // Shown as the most it may do anywhere in the group.
                let rank = |m: Mode| Mode::ALL.iter().position(|x| *x == m).unwrap_or(0);
                if rank(m) < rank(g.mode) {
                    g.mode = m;
                }
            }
            None => out.push(FileGroup { detail: detail.into_iter().filter(|d| *d != label).collect(), label, entries: vec![e.to_string()], mode: m, added: false }),
        }
    }
    for (e, m) in &a.folders {
        if w.files.iter().any(|f| bare(f) == e) || !entry_ok(e) {
            continue;
        }
        let Some(m) = Mode::from_word(m) else { continue };
        let label = e.strip_prefix("~/").unwrap_or(e).to_string();
        out.push(FileGroup { label, detail: Vec::new(), entries: vec![e.clone()], mode: if all_off { Mode::Off } else { m }, added: true });
    }
    // Folders with a name first, then other apps' folders, settings, drives; yours last.
    let rank = |g: &FileGroup| if g.added { 5 } else if g.label.starts_with("A few") { 3 } else if g.label.starts_with("Other drives") { 4 } else if g.label.ends_with(" folders") { 2 } else { 1 };
    out.sort_by_key(rank);
    out
}

/// "Downloads, Desktop and a few settings files" from what is switched on
/// now; "Only files you pick" when nothing is.
pub fn files_now(w: &Wants, a: &Answers) -> String {
    // Nothing changed: the short way to say what it asked for.
    if a.files != Some(false) && a.folders.is_empty() {
        return files_short(&w.files);
    }
    let on: Vec<String> = file_groups(w, a).into_iter().filter(|g| g.mode != Mode::Off).enumerate().map(|(i, g)| if i > 0 && (g.label.starts_with("A few") || g.label.starts_with("All your") || g.label.starts_with("Other")) { let mut c = g.label.chars(); c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default() } else { g.label }).collect();
    if on.is_empty() { "Only files you pick".into() } else { and_list(&on) }
}

/// A folder picked in a file chooser, as Flatpak writes it ("~/Notes").
pub fn folder_entry(home: &Path, path: &Path) -> Result<String> {
    let e = match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => crate::bail!("That is your whole home folder. Pick a folder inside it."),
        Ok(rest) => format!("~/{}", rest.to_string_lossy()),
        Err(_) => path.to_string_lossy().to_string(),
    };
    let e = e.trim_end_matches('/').to_string();
    let outside = !e.starts_with("~/") && !["/mnt/", "/media/", "/run/media/"].iter().any(|p| e.starts_with(p));
    if outside || !entry_ok(&e) {
        crate::bail!("Apps can only be given folders of yours or on your drives.");
    }
    Ok(e)
}

/// Set folders of an app (entries as `file_groups` gives them, or one from
/// `folder_entry`) to a mode. Off on a folder you added takes it away.
pub fn set_folders(root: &Path, home: &Path, id: &str, entries: &[String], mode: Mode) -> Result<()> {
    if let Some(bad) = entries.iter().find(|e| e.chars().any(|c| c == ';' || c == '\\' || c.is_control()) || (!entry_ok(e) && !is_yours(e))) {
        crate::bail!("'{bad}' is not a folder an app can be given");
    }
    change(root, home, id, |w, a| {
        // Coming from "only files you pick": the others stay off.
        if a.files == Some(false) {
            for f in &w.files {
                a.folders.insert(bare(f).to_string(), "off".into());
            }
        }
        for e in entries {
            let asked = w.files.iter().find(|f| bare(f) == e).map(|f| asked_mode(f));
            match (asked, mode) {
                (None, Mode::Off) => {
                    a.folders.remove(e);
                }
                // As asked, and never more than the app asked for itself.
                (Some(m), _) if m == mode || (m == Mode::See && mode == Mode::Change) => {
                    a.folders.remove(e);
                }
                _ => {
                    a.folders.insert(e.clone(), mode.word().into());
                }
            }
        }
        let any_on = w.files.iter().any(|f| a.folders.get(bare(f)).map(String::as_str) != Some("off")) || a.folders.iter().any(|(e, m)| m != "off" && !w.files.iter().any(|f| bare(f) == e));
        a.files = Some(any_on);
    })
}

/// Change the account's override file of an app: take out `old` entries,
/// put in `new` ones, keep everything else (Flatseal's changes too).
pub fn rewrite_override(text: &str, old: &[String], new: &[String]) -> String {
    let split = |e: &String| e.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()));
    let mut ctx_lines: Vec<(String, Vec<String>)> = Vec::new();
    let mut before: Vec<String> = Vec::new();
    let mut after: Vec<String> = Vec::new();
    let mut section = String::new();
    let mut seen_ctx = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            section = t.to_string();
            if section == "[Context]" {
                seen_ctx = true;
                continue;
            }
        }
        if section == "[Context]" {
            if let Some((k, v)) = t.split_once('=') {
                ctx_lines.push((k.trim().to_string(), v.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()));
            }
            continue;
        }
        if seen_ctx { after.push(line.to_string()) } else { before.push(line.to_string()) }
    }
    for (k, v) in old.iter().filter_map(split) {
        if let Some((_, l)) = ctx_lines.iter_mut().find(|(kk, _)| *kk == k) {
            l.retain(|t| *t != v);
        }
    }
    for (k, v) in new.iter().filter_map(split) {
        match ctx_lines.iter_mut().find(|(kk, _)| *kk == k) {
            Some((_, l)) => {
                if !l.contains(&v) {
                    l.push(v);
                }
            }
            None => ctx_lines.push((k, vec![v])),
        }
    }
    ctx_lines.retain(|(_, l)| !l.is_empty());
    let mut out = String::new();
    for l in &before {
        out.push_str(l);
        out.push('\n');
    }
    if !ctx_lines.is_empty() {
        if !out.is_empty() && !out.ends_with("\n\n") {
            out.push('\n');
        }
        out.push_str("[Context]\n");
        for (k, l) in &ctx_lines {
            out.push_str(&format!("{k}={};\n", l.join(";")));
        }
    }
    for l in &after {
        out.push_str(l);
        out.push('\n');
    }
    let trimmed = out.trim();
    if trimmed.is_empty() { String::new() } else { format!("{trimmed}\n") }
}

fn apply_override(home: &Path, id: &str, old: &[String], new: &[String]) -> Result<()> {
    if old == new {
        return Ok(());
    }
    let p = override_path(home, id);
    let text = fs::read_to_string(&p).unwrap_or_default();
    let out = rewrite_override(&text, old, new);
    if out.is_empty() {
        if p.exists() {
            fs::remove_file(&p)?;
        }
        return Ok(());
    }
    if out != text {
        fs::create_dir_all(p.parent().unwrap_or(Path::new("/")))?;
        util::write_atomic(&p, out.as_bytes(), 0o644)?;
    }
    Ok(())
}

/// The sound server's rules for apps that may not use the microphone.
pub fn mic_rules(denied: &BTreeSet<String>) -> String {
    let mut s = String::from("# DiscoveryOS: apps that may not use the microphone. Sound still plays.\n# Change in Ground Control \u{203a} Settings \u{203a} App permissions.\npulse.rules = [\n    {\n        matches = [\n");
    for id in denied {
        s.push_str(&format!("            {{ pipewire.access.portal.app_id = \"{id}\" }}\n"));
    }
    s.push_str("        ]\n        actions = { quirks = [ block-record-stream ] }\n    }\n]\n");
    s
}

/// Write the microphone rules; true when they changed.
fn write_mic_rules(home: &Path, store: &Store) -> Result<bool> {
    let denied: BTreeSet<String> = store.apps.iter().filter(|(_, a)| a.mic == Some(false)).map(|(id, _)| id.clone()).collect();
    let p = home.join(MIC_CONF);
    let old = fs::read_to_string(&p).ok();
    if denied.is_empty() {
        if old.is_some() {
            fs::remove_file(&p)?;
            return Ok(true);
        }
        return Ok(false);
    }
    let new = mic_rules(&denied);
    if old.as_deref() == Some(new.as_str()) {
        return Ok(false);
    }
    fs::create_dir_all(p.parent().unwrap_or(Path::new("/")))?;
    util::write_atomic(&p, new.as_bytes(), 0o644)?;
    Ok(true)
}

/// Is anything playing or recording sound right now?
fn sound_busy() -> bool {
    if !util::have("pactl") {
        return false;
    }
    ["sink-inputs", "source-outputs"].iter().any(|what| util::run(&["pactl", "list", what]).map(|o| o.code == 0 && any_stream_live(&o.out)).unwrap_or(false))
}

/// In `pactl list sink-inputs`: is any stream going? A paused one ("Corked:
/// yes": a paused video in a browser tab stays that way for days) is not
/// in the middle of anything, and used to hold the restart off for ever.
/// A stream that does not say counts as going.
pub fn any_stream_live(listing: &str) -> bool {
    let mut blocks = listing.split("\n\n").map(str::trim).filter(|b| !b.is_empty()).peekable();
    blocks.peek().is_some() && blocks.any(|b| !b.lines().any(|l| l.trim() == "Corked: yes"))
}

/// The sound server reads its rules when it starts: restart it, but never
/// in the middle of something playing. While it waits, apps that may not
/// use the microphone open without the sound server at all (see
/// `launch_args`), and this is tried again a minute later.
pub fn apply_sound_rules(home: &Path) {
    apply_sound_rules_from(home, false)
}

/// `retry`: this is the minute-later try itself (`permissions apply-sound`).
pub fn apply_sound_rules_from(home: &Path, retry: bool) {
    if cfg!(test) {
        return;
    }
    let waiting = home.join(SOUND_WAITING);
    if sound_busy() {
        // One line of retries at a time: each try touches the note, so a
        // note under a minute and a half old means a try is on its way.
        let on_its_way = retry_pending(&waiting, std::time::SystemTime::now());
        if let Some(d) = waiting.parent() {
            let _ = fs::create_dir_all(d);
        }
        let _ = fs::write(&waiting, b"");
        // No fixed unit name (5.52): the retry runs inside the unit of that
        // name, so its own next try was refused, and with music playing the
        // rule (and the app's sound) waited for the hourly check instead.
        if retry || !on_its_way {
            let _ = util::run(&["systemd-run", "--user", "--quiet", "--collect", "--on-active=60", "/usr/bin/discovery", "permissions", "apply-sound"]);
        }
        return;
    }
    let _ = util::run(&["systemctl", "--user", "try-restart", "pipewire-pulse.service"]);
    let _ = fs::remove_file(&waiting);
}

/// Whether a retry is already on its way: the note was touched less than a
/// minute and a half before `now`.
fn retry_pending(note: &Path, now: std::time::SystemTime) -> bool {
    fs::metadata(note).and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok()).is_some_and(|age| age.as_secs() < 90)
}

/// Keep the portal's camera answer the same as ours.
fn camera_store(id: &str, allow: bool) {
    if !cfg!(test) && util::have("flatpak") {
        let _ = util::run(&["flatpak", "permission-set", "devices", "camera", id, if allow { "yes" } else { "no" }]);
    }
}

// ---------------------------------------------------------------- the question before the app opens

/// The question copy of an app's desktop file: every command goes through
/// `discovery app-open`, and D-Bus starting is off so the command is used.
pub fn ask_copy(text: &str, from: &Path, id: &str) -> String {
    let renamed = crate::names::renamed(text, from);
    let mut out = format!("{MARK}{}\n", from.display());
    let mut in_entry = false;
    for line in renamed.lines().skip(1) {
        let t = line.trim_start();
        if t.starts_with('[') {
            in_entry = t.trim_end() == "[Desktop Entry]";
        }
        if t.starts_with("DBusActivatable=") {
            continue;
        }
        if let Some(cmd) = t.strip_prefix("Exec=") {
            out.push_str(&format!("Exec=/usr/bin/discovery app-open {id} -- {cmd}\n"));
            continue;
        }
        let _ = in_entry;
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The desktop files an app exported (its own id, and id.something).
fn exported(exports: &[PathBuf], id: &str) -> Vec<(String, PathBuf)> {
    let mut out: BTreeMap<String, PathBuf> = BTreeMap::new();
    for dir in exports {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".desktop") && (name == format!("{id}.desktop") || name.starts_with(&format!("{id}."))) {
                out.entry(name).or_insert_with(|| e.path());
            }
        }
    }
    out.into_iter().collect()
}

/// Make the question copies for apps with open questions and remove the
/// others. A desktop file of the person's own is never touched; Discovery's
/// shorter-name copy is replaced (it comes back after the answers).
fn sync_copies(home: &Path, exports: &[PathBuf], asking: &BTreeSet<String>, all: &BTreeSet<String>) -> usize {
    let dest = home.join(".local/share/applications");
    let mut changed = 0;
    let mut keep: BTreeSet<String> = BTreeSet::new();
    for id in asking {
        for (name, path) in exported(exports, id) {
            let Ok(text) = fs::read_to_string(&path) else { continue };
            let target = dest.join(&name);
            if let Ok(old) = fs::read_to_string(&target) {
                if !old.starts_with(MARK) && !old.starts_with("# Discovery OS: shorter name.") {
                    continue;
                }
            }
            keep.insert(name.clone());
            let new = ask_copy(&text, &path, id);
            if fs::read_to_string(&target).ok().as_deref() != Some(new.as_str()) {
                let _ = fs::create_dir_all(&dest);
                if util::write_atomic(&target, new.as_bytes(), 0o644).is_ok() {
                    changed += 1;
                }
            }
        }
    }
    let _ = all;
    if let Ok(rd) = fs::read_dir(&dest) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if keep.contains(&name) || !name.ends_with(".desktop") {
                continue;
            }
            if fs::read_to_string(e.path()).map(|t| t.starts_with(MARK)).unwrap_or(false) && fs::remove_file(e.path()).is_ok() {
                changed += 1;
            }
        }
    }
    changed
}

/// What `refresh` found.
#[derive(Debug, Default, PartialEq)]
pub struct Refresh {
    pub asking: Vec<String>,
    pub forgotten: Vec<String>,
    pub first_time: bool,
}

/// Bring everything in line with the installed apps: the first time, every
/// app already here counts as allowed; new apps get their question copy;
/// apps that went away are forgotten (their entries taken out, so a later
/// install asks again). Runs at sign-in, hourly and when apps change.
pub fn refresh(root: &Path, home: &Path) -> Result<Refresh> {
    let apps = installed(root, home);
    let mut r = Refresh::default();
    let _lock = store_lock(home);
    let mut store = match load_store(home) {
        Ok(Some(s)) => s,
        Ok(None) => {
            r.first_time = true;
            Store::default()
        }
        // Unreadable answers are not a first run: nothing is changed, so
        // every app keeps the limits it has (5.84).
        Err(e) => crate::bail!("app permission answers could not be read: {e}. Nothing was changed; every app keeps its limits"),
    };
    let picked = picked(root);
    let mut asking = BTreeSet::new();
    for (id, meta) in &apps {
        let w = wants(root, id, meta);
        let a = store.apps.entry(id.clone()).or_insert_with(|| if r.first_time || picked.contains(id) { Answers::allow_all(&w) } else { Answers::default() });
        // An app that was here before this arrived and now wants something new
        // (an update) is asked about the new thing only; a picked app is not.
        if picked.contains(id) {
            for k in open_questions(&w, a) {
                a.set(k, Some(true));
            }
        }
        if !open_questions(&w, a).is_empty() {
            asking.insert(id.clone());
        }
        // An update may ask for more folders or devices than there were when
        // the answers were given: a "no" covers those too.
        let new = entries_for(&w, a);
        if new != a.applied && apply_override(home, id, &a.applied, &new).is_ok() {
            a.applied = new;
        }
    }
    let gone: Vec<String> = store.apps.keys().filter(|id| !apps.contains_key(*id)).cloned().collect();
    for id in &gone {
        let Some(a) = store.apps.get(id) else { continue };
        // Remembered until its limits are really gone (5.135): forgotten too
        // early, they would still hold when the app is installed again.
        if apply_override(home, id, &a.applied, &[]).is_ok() {
            store.apps.remove(id);
        }
    }
    r.forgotten = gone;
    save(home, &store)?;
    if write_mic_rules(home, &store)? {
        apply_sound_rules(home);
    } else if home.join(SOUND_WAITING).exists() {
        apply_sound_rules(home);
    }
    let all: BTreeSet<String> = apps.keys().cloned().collect();
    if sync_copies(home, &export_dirs(root, home), &asking, &all) > 0 {
        let _ = crate::names::apply_default(home);
    }
    r.asking = asking.into_iter().collect();
    Ok(r)
}

/// An app's questions, if it has any (for the card and `app-open`).
pub fn questions(root: &Path, home: &Path, id: &str) -> Option<(Wants, Answers, Vec<Kind>)> {
    let meta = installed(root, home).remove(id)?;
    let w = wants(root, id, &meta);
    let a = load(home).and_then(|s| s.apps.get(id).cloned()).unwrap_or_default();
    // No record at all (refresh hasn't run since it was installed): ask.
    let q = open_questions(&w, &a);
    (!q.is_empty()).then_some((w, a, q))
}

/// Save answers (all or some) for an app and put them into effect. Kinds
/// not given keep their answer.
pub fn answer(root: &Path, home: &Path, id: &str, given: &[(Kind, bool)]) -> Result<()> {
    if !valid_id(id) {
        crate::bail!("'{id}' is not an app id");
    }
    let Some(meta) = installed(root, home).remove(id) else {
        crate::bail!("{id} is not installed");
    };
    let _ = meta;
    change(root, home, id, |w, a| {
        for (k, v) in given {
            a.set(*k, Some(*v));
            // The Files switch back on with every folder off: as asked again.
            if *k == Kind::Files && *v && w.files.iter().all(|f| a.folders.get(bare(f)).map(String::as_str) == Some("off")) {
                for f in &w.files {
                    a.folders.remove(bare(f));
                }
            }
        }
    })
}

/// Change an app's answers and write what follows from them.
fn change(root: &Path, home: &Path, id: &str, edit: impl FnOnce(&Wants, &mut Answers)) -> Result<()> {
    if !valid_id(id) {
        crate::bail!("'{id}' is not an app id");
    }
    let Some(meta) = installed(root, home).remove(id) else {
        crate::bail!("{id} is not installed");
    };
    let w = wants(root, id, &meta);
    let lock = store_lock(home);
    let mut store = load_store(home).map_err(|e| format!("your app permission answers could not be read: {e}. Nothing was changed"))?.unwrap_or_default();
    let a = store.apps.entry(id.to_string()).or_default();
    let camera_before = a.camera;
    edit(&w, a);
    if a.asked.is_empty() {
        a.asked = util::fmt_time(util::now_unix(), "%Y-%m-%d", true);
    }
    let new = entries_for(&w, a);
    let old = std::mem::take(&mut a.applied);
    let res = apply_override(home, id, &old, &new);
    a.applied = if res.is_ok() { new } else { old };
    let camera_now = a.camera;
    save(home, &store)?;
    res?;
    if camera_now != camera_before {
        if let Some(c) = camera_now {
            camera_store(id, c);
        }
    }
    if write_mic_rules(home, &store)? {
        apply_sound_rules(home);
    }
    drop(lock);
    let _ = refresh(root, home);
    Ok(())
}

/// The command to open an app with: as given, but while the sound server
/// still waits to take up new microphone rules, an app that may not use
/// the microphone opens without it.
pub fn launch_args(home: &Path, id: &str, argv: &[String]) -> Vec<String> {
    let denied = load(home).and_then(|s| s.apps.get(id).map(|a| a.mic == Some(false))).unwrap_or(false);
    if !denied || !home.join(SOUND_WAITING).exists() {
        return argv.to_vec();
    }
    let mut out = argv.to_vec();
    if let Some(at) = out.iter().position(|a| a == "run") {
        if out.first().is_some_and(|f| f.ends_with("flatpak")) {
            out.insert(at + 1, "--nosocket=pulseaudio".into());
        }
    }
    out
}

/// One app as Ground Control and `discovery permissions` show it.
#[derive(Debug, Clone)]
pub struct AppView {
    pub id: String,
    pub name: String,
    pub wants: Wants,
    pub answers: Answers,
}

/// The installed apps that ask for anything, by name.
pub fn list(root: &Path, home: &Path) -> Vec<AppView> {
    let store = load(home).unwrap_or_default();
    let exports = export_dirs(root, home);
    let mut out: Vec<AppView> = installed(root, home)
        .into_iter()
        .filter_map(|(id, meta)| {
            let w = wants(root, &id, &meta);
            if w.kinds().is_empty() {
                return None;
            }
            let name = exported(&exports, &id)
                .into_iter()
                .find_map(|(_, p)| fs::read_to_string(p).ok().and_then(|t| t.lines().find_map(|l| l.strip_prefix("Name=").map(|n| crate::names::shorter(n).unwrap_or_else(|| n.trim().to_string())))))
                .unwrap_or_else(|| id.rsplit('.').next().unwrap_or(&id).to_string());
            let answers = store.apps.get(&id).cloned().unwrap_or_default();
            Some(AppView { id, name, wants: w, answers })
        })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

/// "Internet, camera · no microphone" for a list.
pub fn summary(v: &AppView) -> String {
    let mut yes = Vec::new();
    let mut no = Vec::new();
    for k in v.wants.kinds() {
        let word = match k {
            Kind::Files => {
                let now = files_now(&v.wants, &v.answers);
                if now == "Only files you pick" {
                    "only files you pick".to_string()
                } else if ["All your", "A few", "The folders", "Other drives"].iter().any(|p| now.starts_with(p)) {
                    let mut c = now.chars();
                    format!("files: {}", c.next().map(|f| f.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default())
                } else {
                    format!("files: {now}")
                }
            }
            _ => k.word().to_string(),
        };
        match (k, v.answers.get(k)) {
            (Kind::Files, Some(false)) => yes.push(word),
            (_, Some(false)) => no.push(format!("no {word}")),
            (_, None) => yes.push(format!("{word} (asks first)")),
            _ => yes.push(word),
        }
    }
    let mut s = yes.join(", ");
    if !no.is_empty() {
        if !s.is_empty() {
            s.push_str(" \u{b7} ");
        }
        s.push_str(&no.join(", "));
    }
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-perms-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn app(root: &Path, id: &str, ctx: &str) {
        let d = root.join("var/lib/flatpak/app").join(id).join("current/active");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("metadata"), format!("[Application]\nname={id}\nruntime=org.x/x86_64/1\n\n[Context]\n{ctx}\n")).unwrap();
        let ex = root.join("var/lib/flatpak/exports/share/applications");
        fs::create_dir_all(&ex).unwrap();
        fs::write(ex.join(format!("{id}.desktop")), format!("[Desktop Entry]\nName=App {id}\nExec=/usr/bin/flatpak run --branch=stable --arch=x86_64 --command=x --file-forwarding {id} @@u %U @@\nDBusActivatable=true\nIcon={id}\n\n[Desktop Action new]\nName=New\nExec=/usr/bin/flatpak run --command=x {id} --new\n")).unwrap();
    }

    #[test]
    fn reads_what_an_app_asks_for() {
        let c = context("[Application]\nname=x\n[Context]\nshared=network;ipc;\nsockets=x11;wayland;pulseaudio;\ndevices=all;\nfilesystems=xdg-download;xdg-config/kdeglobals:ro;~/Music:ro;xdg-run/pipewire-0;\n");
        let w = wants_from(&c);
        assert!(w.net && w.all_devices && w.mic && w.pipewire);
        assert_eq!(w.files, vec!["xdg-download".to_string(), "~/Music:ro".to_string()]);
        assert_eq!(w.kinds(), KINDS.to_vec());
        assert_eq!(files_words(&w.files), "See your Downloads and Music folders");
        assert_eq!(files_words(&["home".into(), "xdg-music".into()]), "See all your files");
        assert_eq!(files_words(&["xdg-pictures".into()]), "See your Pictures folder");
        assert_eq!(files_words(&["xdg-music".into(), "/run/media".into()]), "See your Music folder and other drives");
        assert_eq!(files_words(&["/media".into()]), "See your other drives");
        // 5.67: never a path. Other apps' folders by app name, hidden folders as settings.
        let pu: Vec<String> = ["~/.var/app/com.valvesoftware.Steam/data/Steam:create", "~/.local/share/lutris/runners", "~/.var/app/net.lutris.Lutris/data/lutris/pga.db", "~/.var/app/com.heroicgameslauncher.hgl/config/heroic", "~/.var/app/com.usebottles.bottles/data/bottles/runners", "~/snap/steam", "~/.steam"].iter().map(|s| s.to_string()).collect();
        assert_eq!(files_words(&pu), "See the folders of your game apps (Steam, Lutris, Heroic, Bottles)");
        assert_eq!(files_short(&pu), "The folders of your game apps (Steam, Lutris, Heroic, Bottles)");
        let br: Vec<String> = ["~/.config/kioslaverc:ro", "xdg-download", "xdg-desktop", "~/.local/share/icons", "xdg-config/dconf:ro", "xdg-run/pipewire-0"].iter().map(|s| s.to_string()).collect();
        assert_eq!(files_words(&br), "See your Downloads and Desktop folders and a few settings files");
        assert_eq!(files_short(&br), "Downloads, Desktop and a few settings files");
        assert_eq!(files_detail(&br), [".config/kioslaverc", "Downloads", "Desktop", ".local/share/icons", ".config/dconf"]);
        assert_eq!(files_short(&["~/.cert/nm-openvpn".into()]), "A few settings files");
        assert_eq!(files_short(&["~/.var/app/org.x.Notes/data".into(), "~/.steam".into()]), "The folders of other apps (Notes, Steam)");
        assert_eq!(files_short(&["home".into()]), "All your files");
        assert_eq!(files_short(&["/media".into()]), "Other drives");

        // Folder by folder.
        let w = Wants { files: br.clone(), ..Default::default() };
        let mut a = Answers { files: Some(true), ..Default::default() };
        let g = file_groups(&w, &a);
        assert_eq!(g.iter().map(|g| (g.label.as_str(), g.mode)).collect::<Vec<_>>(), [("Downloads", Mode::Change), ("Desktop", Mode::Change), ("A few settings files", Mode::Change)]);
        assert_eq!(g[2].entries, ["~/.config/kioslaverc", "~/.local/share/icons", "xdg-config/dconf"]);
        assert!(entries_for(&w, &a).is_empty(), "as asked writes nothing");
        a.folders.insert("xdg-desktop".into(), "off".into());
        a.folders.insert("xdg-download".into(), "ro".into());
        a.folders.insert("~/Notes".into(), "rw".into());
        a.folders.insert("~/bad;x".into(), "rw".into());
        assert_eq!(entries_for(&w, &a), ["filesystems=xdg-download:ro", "filesystems=!xdg-desktop", "filesystems=~/Notes"]);
        assert_eq!(files_now(&w, &a), "Downloads, a few settings files and Notes");
        a.files = Some(false);
        assert_eq!(files_now(&w, &a), "Only files you pick");
        assert_eq!(entries_for(&w, &a).len(), 6, "everything asked for is off, the added folder is not given");
        let home = Path::new("/home/x");
        assert_eq!(folder_entry(home, Path::new("/home/x/Documents/Work/")).unwrap(), "~/Documents/Work");
        assert_eq!(folder_entry(home, Path::new("/mnt/Big/Films")).unwrap(), "/mnt/Big/Films");
        assert!(folder_entry(home, Path::new("/etc")).is_err());
        assert!(folder_entry(home, home).is_err());
        let none = wants_from(&context("[Context]\nsockets=wayland;\nfilesystems=xdg-config/foo;\ndevices=dri;\n"));
        assert!(none.kinds().is_empty(), "nothing to ask: opens without a question");
    }

    #[test]
    fn system_overrides_count() {
        let mut c = context("[Context]\nshared=network;\nfilesystems=xdg-download;\n");
        merge(&mut c, &context("[Context]\nshared=!network;\nfilesystems=~/Kiwix;!xdg-download;\n"));
        let w = wants_from(&c);
        assert!(!w.net);
        assert_eq!(w.files, vec!["~/Kiwix".to_string()]);
    }

    #[test]
    fn answers_become_override_entries() {
        let w = Wants { net: true, all_devices: true, mic: true, pipewire: true, files: vec!["home".into(), "xdg-music:ro".into()] };
        let mut a = Answers::allow_all(&w);
        assert!(entries_for(&w, &a).is_empty(), "allowing everything changes nothing");
        a.net = Some(false);
        a.files = Some(false);
        assert_eq!(entries_for(&w, &a), vec!["shared=!network", "filesystems=!home", "filesystems=!xdg-music"]);
        a.net = Some(true);
        a.files = Some(true);
        a.mic = Some(false);
        assert_eq!(entries_for(&w, &a), vec!["devices=!all", "devices=dri", "devices=input", "filesystems=!xdg-run/pipewire-0"]);
    }

    #[test]
    fn override_file_keeps_other_changes() {
        let flatseal = "[Context]\nfilesystems=~/Games;\nsockets=!x11;\n\n[Environment]\nFOO=1\n";
        let ours = vec!["shared=!network".to_string(), "filesystems=!home".to_string()];
        let w = rewrite_override(flatseal, &[], &ours);
        assert!(w.contains("filesystems=~/Games;!home;") && w.contains("shared=!network;") && w.contains("sockets=!x11;") && w.contains("[Environment]\nFOO=1"));
        let back = rewrite_override(&w, &ours, &[]);
        assert!(back.contains("filesystems=~/Games;") && !back.contains("network") && !back.contains("!home") && back.contains("FOO=1"));
        assert_eq!(rewrite_override("[Context]\nshared=!network;\n", &["shared=!network".into()], &[]), "", "nothing left: the file goes");
        let fresh = rewrite_override("", &[], &["devices=!all".into(), "devices=dri".into()]);
        assert_eq!(fresh, "[Context]\ndevices=!all;dri;\n");
    }

    #[test]
    fn question_copy_goes_through_discovery() {
        let t = "[Desktop Entry]\nName=COSMIC Thing\nExec=/usr/bin/flatpak run --command=x org.a.B @@u %U @@\nDBusActivatable=true\n[Desktop Action n]\nExec=/usr/bin/flatpak run org.a.B --new\n";
        let c = ask_copy(t, Path::new("/x/org.a.B.desktop"), "org.a.B");
        assert!(c.starts_with(MARK));
        assert!(c.contains("Name=Thing\n"), "shorter names still apply");
        assert!(c.contains("Exec=/usr/bin/discovery app-open org.a.B -- /usr/bin/flatpak run --command=x org.a.B @@u %U @@\n"));
        assert!(c.contains("Exec=/usr/bin/discovery app-open org.a.B -- /usr/bin/flatpak run org.a.B --new\n"));
        assert!(!c.contains("DBusActivatable"));
        assert!(!c.contains("shorter name"));
    }

    #[test]
    fn one_line_of_retries_for_the_sound_rules() {
        let note = std::env::temp_dir().join(format!("discovery-mic-note-{}", std::process::id()));
        let _ = fs::remove_file(&note);
        let now = std::time::SystemTime::now();
        assert!(!retry_pending(&note, now), "no note: nothing on its way");
        fs::write(&note, b"").unwrap();
        assert!(retry_pending(&note, now + std::time::Duration::from_secs(30)), "touched just now: a try is coming");
        assert!(!retry_pending(&note, now + std::time::Duration::from_secs(200)), "an old note (signed out meanwhile): start again");
        let _ = fs::remove_file(&note);
    }

    #[test]
    fn ids_are_checked() {
        assert!(valid_id("org.signal.Signal") && valid_id("app.zen_browser.zen") && valid_id("com.github.tchx84-Flatseal"));
        assert!(!valid_id("x") && !valid_id("a.b;rm -rf") && !valid_id("../x.y") && !valid_id(".a.b") && !valid_id("a b.c"));
    }

    #[test]
    fn launch_without_sound_only_while_waiting() {
        let home = tmp("launch");
        let argv: Vec<String> = ["/usr/bin/flatpak", "run", "--command=x", "org.a.B"].iter().map(|s| s.to_string()).collect();
        let mut s = Store::default();
        s.apps.insert("org.a.B".into(), Answers { mic: Some(false), ..Default::default() });
        save(&home, &s).unwrap();
        assert_eq!(launch_args(&home, "org.a.B", &argv), argv);
        fs::create_dir_all(home.join(SOUND_WAITING).parent().unwrap()).unwrap();
        fs::write(home.join(SOUND_WAITING), "").unwrap();
        assert_eq!(launch_args(&home, "org.a.B", &argv)[2], "--nosocket=pulseaudio");
        assert_eq!(launch_args(&home, "org.c.D", &argv), argv);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn unreadable_answers_never_allow_everything_again() {
        let d = tmp("unreadable");
        let (root, home) = (d.join("root"), d.join("home"));
        app(&root, "org.old.App", "sockets=wayland;\n");
        refresh(&root, &home).unwrap();
        app(&root, "org.signal.Signal", "shared=network;\nsockets=pulseaudio;\n");
        refresh(&root, &home).unwrap();
        answer(&root, &home, "org.signal.Signal", &[(Kind::Net, false), (Kind::Mic, false)]).unwrap();
        let over = override_path(&home, "org.signal.Signal");
        let mic = home.join(MIC_CONF);
        let (over_before, mic_before) = (fs::read_to_string(&over).unwrap(), fs::read_to_string(&mic).unwrap());
        assert!(over_before.contains("!network") && mic_before.contains("org.signal.Signal"));
        // Damaged, with the last good copy there: that copy stands in.
        fs::write(store_path(&home), "{\"apps\": {\"org.sig").unwrap();
        let r = refresh(&root, &home).unwrap();
        assert!(!r.first_time);
        assert_eq!(load(&home).unwrap().apps["org.signal.Signal"].net, Some(false));
        // Damaged and no good copy: nothing changes, every limit stays.
        fs::write(store_path(&home), "not json").unwrap();
        fs::remove_file(last_good_path(&home)).unwrap();
        assert!(refresh(&root, &home).is_err());
        assert!(answer(&root, &home, "org.old.App", &[]).is_err());
        assert_eq!(fs::read_to_string(&over).unwrap(), over_before);
        assert_eq!(fs::read_to_string(&mic).unwrap(), mic_before);
        assert_eq!(fs::read_to_string(store_path(&home)).unwrap(), "not json");
        // Gone, with its good copy damaged: not a first run either.
        fs::remove_file(store_path(&home)).unwrap();
        fs::write(last_good_path(&home), "{").unwrap();
        assert!(refresh(&root, &home).is_err());
        assert_eq!(fs::read_to_string(&mic).unwrap(), mic_before);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_no_covers_what_an_update_asks_for_later() {
        let d = tmp("grown");
        let (root, home) = (d.join("root"), d.join("home"));
        refresh(&root, &home).unwrap();
        let id = "org.grown.App";
        app(&root, id, "filesystems=xdg-download;\nsockets=pulseaudio;\n");
        answer(&root, &home, id, &[(Kind::Files, false), (Kind::Mic, false)]).unwrap();
        // The next version wants the whole home folder, and every device.
        app(&root, id, "filesystems=home;\nsockets=pulseaudio;\ndevices=all;\n");
        refresh(&root, &home).unwrap();
        let over = fs::read_to_string(override_path(&home, id)).unwrap();
        assert!(over.contains("!home") && over.contains("!all"), "{over}");
        // Allowed again: nothing of ours is left behind.
        answer(&root, &home, id, &[(Kind::Files, true), (Kind::Mic, true), (Kind::Camera, true)]).unwrap();
        assert!(!override_path(&home, id).exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn whole_flow() {
        let d = tmp("flow");
        let (root, home) = (d.join("root"), d.join("home"));
        // Already here when this arrives: allowed, no question.
        app(&root, "org.old.App", "shared=network;\nsockets=pulseaudio;\n");
        app(&root, "org.calc.Calc", "sockets=wayland;\n");
        let r = refresh(&root, &home).unwrap();
        assert!(r.first_time && r.asking.is_empty());
        let s = load(&home).unwrap();
        assert_eq!(s.apps["org.old.App"].net, Some(true));
        assert!(!home.join(".local/share/applications/org.old.App.desktop").exists());
        // Installed later from the App Store: asked first.
        app(&root, "org.signal.Signal", "shared=network;\nsockets=pulseaudio;\ndevices=all;\nfilesystems=xdg-download;\n");
        // Picked in Change your apps: not asked.
        app(&root, "org.picked.App", "shared=network;\n");
        mark_picked(&root, &["org.picked.App".into()]).unwrap();
        let r = refresh(&root, &home).unwrap();
        assert_eq!(r.asking, vec!["org.signal.Signal".to_string()]);
        let copy = fs::read_to_string(home.join(".local/share/applications/org.signal.Signal.desktop")).unwrap();
        assert!(copy.contains("discovery app-open org.signal.Signal --"));
        let (w, _, q) = questions(&root, &home, "org.signal.Signal").unwrap();
        assert_eq!(q, KINDS.to_vec());
        assert!(w.all_devices);
        assert!(questions(&root, &home, "org.calc.Calc").is_none());
        assert!(questions(&root, &home, "org.picked.App").is_none());
        // Someone's own desktop file is never replaced.
        app(&root, "org.mine.App", "shared=network;\n");
        fs::write(home.join(".local/share/applications/org.mine.App.desktop"), "[Desktop Entry]\nName=Mine\n").unwrap();
        refresh(&root, &home).unwrap();
        assert_eq!(fs::read_to_string(home.join(".local/share/applications/org.mine.App.desktop")).unwrap(), "[Desktop Entry]\nName=Mine\n");
        // The answers: no internet, no microphone, only picked files.
        answer(&root, &home, "org.signal.Signal", &[(Kind::Net, false), (Kind::Camera, true), (Kind::Mic, false), (Kind::Files, false)]).unwrap();
        assert!(questions(&root, &home, "org.signal.Signal").is_none());
        assert!(!home.join(".local/share/applications/org.signal.Signal.desktop").exists(), "the question copy goes");
        let o = fs::read_to_string(home.join(".local/share/flatpak/overrides/org.signal.Signal")).unwrap();
        assert_eq!(o, "[Context]\nshared=!network;\ndevices=!all;dri;input;\nfilesystems=!xdg-download;\n");
        let mic = fs::read_to_string(home.join(MIC_CONF)).unwrap();
        assert!(mic.contains("pipewire.access.portal.app_id = \"org.signal.Signal\"") && mic.contains("block-record-stream"));
        // Changed later in Ground Control: the internet back on.
        answer(&root, &home, "org.signal.Signal", &[(Kind::Net, true), (Kind::Mic, true)]).unwrap();
        let o = fs::read_to_string(home.join(".local/share/flatpak/overrides/org.signal.Signal")).unwrap();
        assert_eq!(o, "[Context]\nfilesystems=!xdg-download;\n");
        assert!(!home.join(MIC_CONF).exists());
        // Folder by folder (5.67): a folder of its own, read only, while Downloads stays off.
        let sid = "org.signal.Signal";
        let ov = || fs::read_to_string(home.join(".local/share/flatpak/overrides/org.signal.Signal")).unwrap_or_default();
        set_folders(&root, &home, sid, &["~/Notes".into()], Mode::See).unwrap();
        assert_eq!(ov(), "[Context]\nfilesystems=!xdg-download;~/Notes:ro;\n");
        set_folders(&root, &home, sid, &["xdg-download".into()], Mode::See).unwrap();
        assert_eq!(ov(), "[Context]\nfilesystems=xdg-download:ro;~/Notes:ro;\n");
        set_folders(&root, &home, sid, &["~/Notes".into()], Mode::Off).unwrap();
        set_folders(&root, &home, sid, &["xdg-download".into()], Mode::Change).unwrap();
        assert_eq!(ov().replace("[Context]\n", ""), "", "as asked again: nothing of ours is left");
        assert!(set_folders(&root, &home, sid, &["~/a;b".into()], Mode::See).is_err());
        set_folders(&root, &home, sid, &["xdg-download".into()], Mode::Off).unwrap();
        assert_eq!(load(&home).unwrap().apps[sid].files, Some(false), "nothing on is the same as only files you pick");
        answer(&root, &home, sid, &[(Kind::Files, true)]).unwrap();
        assert_eq!(ov().replace("[Context]\n", ""), "", "the switch back on gives what it asked for");
        answer(&root, &home, sid, &[(Kind::Files, false)]).unwrap();
        let v = list(&root, &home);
        let sig = v.iter().find(|a| a.id == "org.signal.Signal").unwrap();
        assert_eq!(sig.name, "App org.signal.Signal");
        assert_eq!(summary(sig), "Internet, camera, microphone, only files you pick");
        assert!(!v.iter().any(|a| a.id == "org.calc.Calc"), "apps that ask for nothing aren't listed");
        // An update that wants something new: asked about that only.
        app(&root, "org.old.App", "shared=network;\nsockets=pulseaudio;\nfilesystems=home;\n");
        refresh(&root, &home).unwrap();
        assert_eq!(questions(&root, &home, "org.old.App").unwrap().2, vec![Kind::Files]);
        // Uninstalled: forgotten, its entries taken out.
        fs::remove_dir_all(root.join("var/lib/flatpak/app/org.signal.Signal")).unwrap();
        let r = refresh(&root, &home).unwrap();
        assert_eq!(r.forgotten, vec!["org.signal.Signal".to_string()]);
        assert!(!home.join(".local/share/flatpak/overrides/org.signal.Signal").exists());
        let _ = fs::remove_dir_all(&d);
    }

    /// 5.78: a paused stream does not hold the sound server's restart off.
    #[test]
    fn paused_sound_is_not_sound_playing() {
        assert!(!any_stream_live(""));
        assert!(!any_stream_live("Sink Input #52\n\tDriver: PipeWire\n\tCorked: yes\n\tMute: no\n"));
        assert!(any_stream_live("Sink Input #52\n\tCorked: yes\n\nSink Input #60\n\tDriver: PipeWire\n\tCorked: no\n"));
        assert!(any_stream_live("Sink Input #7\n\tDriver: PipeWire\n"));
    }
}
