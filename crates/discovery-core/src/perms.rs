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
    for base in [home.join(".local/share/flatpak/app"), root.join("var/lib/flatpak/app")] {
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
    if files.iter().any(|f| matches!(bare(f), "host" | "home" | "~" | "/home" | "/var/home")) {
        return "See all your files".into();
    }
    let mut folders: Vec<String> = Vec::new();
    let mut drives = false;
    for f in files {
        let e = bare(f);
        let name = if let Some(x) = e.strip_prefix("xdg-") {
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
                _ => continue,
            };
            if rest.is_empty() { base.to_string() } else { format!("{base}/{rest}") }
        } else if let Some(x) = e.strip_prefix("~/") {
            x.trim_end_matches('/').to_string()
        } else {
            drives = true;
            continue;
        };
        if !folders.contains(&name) {
            folders.push(name);
        }
    }
    let joined = match folders.len() {
        0 => String::new(),
        1 => format!("your {} folder", folders[0]),
        n => format!("your {} and {} folders", folders[..n - 1].join(", "), folders[n - 1]),
    };
    match (joined.is_empty(), drives) {
        (true, _) => "See your other drives".into(),
        (false, true) => format!("See {joined} and other drives"),
        (false, false) => format!("See {joined}"),
    }
}

// ---------------------------------------------------------------- the store

pub fn load(home: &Path) -> Option<Store> {
    let t = fs::read_to_string(store_path(home)).ok()?;
    serde_json::from_str(&t).ok()
}

fn save(home: &Path, s: &Store) -> Result<()> {
    let p = store_path(home);
    if let Some(d) = p.parent() {
        fs::create_dir_all(d)?;
    }
    util::write_atomic(&p, serde_json::to_string_pretty(s)?.as_bytes(), 0o644)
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
    }
    out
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
    ["sink-inputs", "source-outputs"].iter().any(|what| util::run(&["pactl", "list", "short", what]).map(|o| o.code == 0 && !o.out.trim().is_empty()).unwrap_or(false))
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

/// The portal's camera answer for an app that asked the modern way.
pub fn camera_portal(id: &str) -> Option<bool> {
    let o = util::run(&["flatpak", "permissions", "devices", "camera"]).ok()?;
    o.out.lines().find_map(|l| {
        let cols: Vec<&str> = l.split_whitespace().collect();
        let at = cols.iter().position(|c| *c == id)?;
        cols.get(at + 1).map(|v| *v == "yes")
    })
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
    let mut store = match load(home) {
        Some(s) => s,
        None => {
            r.first_time = true;
            Store::default()
        }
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
    }
    let gone: Vec<String> = store.apps.keys().filter(|id| !apps.contains_key(*id)).cloned().collect();
    for id in &gone {
        if let Some(a) = store.apps.remove(id) {
            let _ = apply_override(home, id, &a.applied, &[]);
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
    let w = wants(root, id, &meta);
    let lock = store_lock(home);
    let mut store = load(home).unwrap_or_default();
    let a = store.apps.entry(id.to_string()).or_default();
    let camera_before = a.camera;
    for (k, v) in given {
        a.set(*k, Some(*v));
    }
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
                if v.answers.files == Some(false) {
                    "only files you pick".to_string()
                } else {
                    files_words(&v.wants.files).trim_start_matches("See ").to_string()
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
}
