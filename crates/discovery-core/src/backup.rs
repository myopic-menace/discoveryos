//! A copy of your files on another drive (build 5.28).
//!
//! File history keeps earlier copies on the system drive itself, so it does
//! not survive that drive dying, being lost or being overwritten. This keeps
//! a second copy on a USB or second drive that the owner picks once:
//! - a drive with a Linux file system (ext4, Btrfs, XFS, F2FS) gets one dated
//!   folder per backup. Unchanged files are shared between them (hard
//!   links), so each one is a complete copy that costs only what changed;
//! - a drive formatted for other systems (exFAT, FAT, NTFS) gets one folder
//!   `latest`, and files that changed or were deleted since move to
//!   `changed/<date>` instead of being lost.
//! Either way the copy is plain folders and files that any computer can
//! read: Discovery backup/<computer>/….
//!
//! A backup runs about once a day when the drive is plugged in (a timer
//! looks hourly, and plugging the drive in looks at once). It copies from
//! the newest file-history snapshot, so files changing meanwhile cannot
//! leave it half-and-half (or from the home folders themselves when file
//! history has nothing recent).
//!
//! A drive with its own lock (LUKS, build 5.43) can be picked while it is
//! still locked. Its password is asked once; when the owner lets this
//! computer remember it, a random key is added to the drive's lock and kept
//! in /var/lib/discovery/backup-keys (readable by root only, on the system
//! drive). From then on a backup unlocks the drive, copies and locks it
//! again by itself, so it is safe to unplug as soon as it is done.

use crate::careful::Drives;
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "Discovery backup";
const MOUNT_AT: &str = "/run/discovery/backup-drive";
/// The name a drive lock is opened under for a backup. The desktop is told
/// to leave it alone (93-discovery-backup.rules), so it never shows up in
/// Files or holds the drive open.
pub const MAPPER: &str = "discovery-backup";
const NOT_FINISHED: &str = "the drive stopped answering before the copy was finished (was it unplugged?)";
/// What `rsync_result` says of a drive with no room left. `copy` lets go of
/// the oldest backup on exactly this, so the two share the words.
const FULL: &str = "the backup drive is full";
const SOURCE_GONE: &str = "the home folders could no longer be read before the copy was finished";
/// A backup is due when the last good one is older than this (20 hours).
pub const EVERY: i64 = 20 * 3600;

/// Never worth a place on the backup drive: caches, the wastebasket, and
/// large things that download again by themselves. Patterns are rsync's,
/// counted from the folder that holds everyone's home.
pub const DEFAULT_SKIP: &[&str] = &[
    "/*/.cache/",
    "/*/.local/share/Trash/",
    "/*/.local/share/containers/",
    "/*/.local/share/Steam/steamapps/",
    "/*/.var/app/*/cache/",
    "/*/.var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/",
    "/*/.ollama/models/",
    "lost+found",
];

// ---------------------------------------------------------------- which folders (5.67)

/// What goes on the backup drive when an account has not chosen: the files
/// people make and keep. Videos, Downloads and the rest are a tick away.
pub const DEFAULT_FOLDERS: &[&str] = &["Documents", "Pictures", "Music"];
/// The folders Ground Control offers as ticks.
pub const QUICK_FOLDERS: &[&str] = &["Documents", "Pictures", "Music", "Videos", "Desktop", "Downloads"];

/// One account's choice of what is backed up, kept in its own
/// ~/.config/discovery/backup.json, so choosing needs no password.
/// Other drives are never copied, whatever is chosen: a link to one in the
/// home folder is copied as a link, and rsync never crosses into another
/// file system.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    /// Folders in the home folder, by name ("Documents", "Projects/site").
    #[serde(default)]
    pub folders: Vec<String>,
    /// The whole home folder (the only way before 5.67).
    #[serde(default)]
    pub everything: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { folders: DEFAULT_FOLDERS.iter().map(|s| s.to_string()).collect(), everything: false }
    }
}

impl Choice {
    pub fn file(home: &Path) -> PathBuf {
        home.join(".config/discovery/backup.json")
    }

    /// The account's choice, or the default when it has made none.
    pub fn for_home(home: &Path) -> Choice {
        let Some(t) = crate::about::small_plain(&Self::file(home), 256 << 10) else { return Choice::default() };
        // Damaged: every folder that can still be read is copied, and the
        // usual ones with them. A folder too many is better than one missing.
        let mut c = match crate::localai_mend::object_in::<Choice>(t.as_bytes()) {
            (c, None) => c,
            (mut c, Some(_)) => {
                c.folders.extend(DEFAULT_FOLDERS.iter().map(|s| s.to_string()));
                c
            }
        };
        let mut clean: Vec<String> = Vec::new();
        for f in c.folders.iter().filter_map(|f| clean_folder(f)) {
            if !clean.contains(&f) {
                clean.push(f);
            }
        }
        c.folders = clean;
        c
    }

    /// Change the choice as it is now: Ground Control may have been open
    /// since before the command added a folder.
    pub fn change(home: &Path, edit: impl FnOnce(&mut Choice)) -> Result<Choice> {
        let _turn = crate::localai_mend::turn(&Self::file(home).with_extension("lock"))?;
        let mut c = Choice::for_home(home);
        edit(&mut c);
        c.save(home)?;
        Ok(c)
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        let f = Self::file(home);
        if let Some(d) = f.parent() {
            fs::create_dir_all(d)?;
        }
        util::write_atomic(&f, serde_json::to_string_pretty(self)?.as_bytes(), 0o644)
    }

    /// "Documents, Pictures and Music", "your whole home folder", "nothing".
    pub fn words(&self) -> String {
        if self.everything {
            return "your whole home folder".into();
        }
        match self.folders.len() {
            0 => "nothing yet".into(),
            1 => self.folders[0].clone(),
            n => format!("{} and {}", self.folders[..n - 1].join(", "), self.folders[n - 1]),
        }
    }
}

/// A folder as kept in a choice: a plain path inside the home folder, or
/// None. Nothing that could reach outside it. (A name like "Photos [2019]"
/// is fine: the rules for rsync spell it out, see `literal`.)
pub fn clean_folder(f: &str) -> Option<String> {
    let f = f.trim().trim_matches('/');
    if f.is_empty() || f.len() > 300 || f.chars().any(char::is_control) {
        return None;
    }
    if f.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return None;
    }
    Some(f.to_string())
}

/// The account's own name for a standard folder, when its language calls
/// it something else (XDG_PICTURES_DIR="$HOME/Bilder").
fn local_name(home: &Path, folder: &str) -> String {
    let key = match folder {
        "Documents" => "XDG_DOCUMENTS_DIR",
        "Pictures" => "XDG_PICTURES_DIR",
        "Music" => "XDG_MUSIC_DIR",
        "Videos" => "XDG_VIDEOS_DIR",
        "Desktop" => "XDG_DESKTOP_DIR",
        "Downloads" => "XDG_DOWNLOAD_DIR",
        _ => return folder.to_string(),
    };
    let dirs = crate::about::small_plain(&home.join(".config/user-dirs.dirs"), 256 << 10).unwrap_or_default();
    for line in dirs.lines() {
        if let Some(v) = line.trim().strip_prefix(key).and_then(|r| r.trim().strip_prefix('=')) {
            let v = v.trim().trim_matches('"');
            if let Some(name) = v.strip_prefix("$HOME/").and_then(clean_folder) {
                return name;
            }
        }
    }
    folder.to_string()
}

/// Each account in a folder of homes (`/home` or a file-history snapshot of
/// it) with its choice, read from the live /home (the snapshot may be an hour old).
pub fn homes_in(source: &Path) -> Vec<(String, Choice)> {
    let mut v: Vec<(String, Choice)> = fs::read_dir(source)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n != "lost+found" && !n.starts_with('.'))
                .map(|n| {
                    let live = Path::new("/home").join(&n);
                    let mut c = Choice::for_home(&live);
                    c.folders = c.folders.iter().map(|f| local_name(&live, f)).collect();
                    if !c.everything && !c.folders.is_empty() {
                        c.folders.extend(look_files(&live));
                    }
                    (n, c)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

/// What the desktop's look needs from the home folder: an icon set the
/// person added, and the wallpaper. Small, and without them a computer
/// brought back from the backup would not look like the old one.
fn look_files(home: &Path) -> Vec<String> {
    let mut v = Vec::new();
    let icons = crate::icons::current(home);
    for d in [".local/share/icons", ".icons"] {
        if clean_folder(&icons).is_some_and(|i| !i.contains('/')) && fs::symlink_metadata(home.join(d).join(&icons)).is_ok_and(|m| m.is_dir()) {
            v.push(format!("{d}/{icons}"));
        }
    }
    let paper = crate::about::small_file(&home.join(crate::about::WALLPAPER), 64 << 10).and_then(|t| crate::bringback::wallpaper_file(&t));
    if let Some(rel) = paper.as_deref().map(Path::new).and_then(|p| p.strip_prefix(home).ok()).and_then(|p| clean_folder(p.to_str()?)) {
        if fs::symlink_metadata(home.join(&rel)).is_ok_and(|m| m.is_file()) {
            v.push(rel);
        }
    }
    v
}

/// An account's folder on a drive or in /home: a plain name.
pub fn account_name(user: &str) -> bool {
    !user.is_empty() && user.len() <= 64 && !user.starts_with(['.', '-']) && user != "lost+found" && user.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
}

/// rsync filter rules that copy only the chosen folders of each account
/// (and nothing else in the folder of homes).
pub fn scope_filters(homes: &[(String, Choice)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |r: String| {
        if !out.contains(&r) {
            out.push(r);
        }
    };
    for (user, c) in homes {
        if !account_name(user) {
            continue;
        }
        if c.everything {
            add(format!("--include=/{user}/***"));
            continue;
        }
        let folders: Vec<String> = c.folders.iter().filter_map(|f| clean_folder(f)).collect();
        if folders.is_empty() {
            continue;
        }
        add(format!("--include=/{user}/"));
        for f in folders {
            let parts: Vec<&str> = f.split('/').collect();
            for i in 1..parts.len() {
                add(format!("--include=/{user}/{}/", literal(&parts[..i].join("/"))));
            }
            add(format!("--include=/{user}/{}/***", spelled(&f, true)));
            if parts.len() > 1 {
                // The wallpaper is a file, not a folder.
                add(format!("--include=/{user}/{}", literal(&f)));
            }
        }
        // Local AI's chats and projects ride along with whatever is backed up (5.83).
        for d in [".local/", ".local/share/", ".local/share/discovery/"] {
            add(format!("--include=/{user}/{d}"));
        }
        add(format!("--include=/{user}/.local/share/discovery/local-ai/***"));
    }
    out.push("--exclude=*".into());
    out
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// The chosen drive's file system id.
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub fstype: String,
    /// Extra folders to leave out, as paths under /home ("al/Videos/raw").
    #[serde(default)]
    pub skip: Vec<String>,
    #[serde(default)]
    pub last_ok: i64,
    #[serde(default)]
    pub last_try: i64,
    #[serde(default)]
    pub last_error: String,
    /// Something worth knowing about the last good backup ("3 files could not be copied").
    #[serde(default)]
    pub last_note: String,
    /// The drive lock's id, when the file system is behind one (5.43).
    #[serde(default)]
    pub luks_uuid: String,
    /// This computer's folder on the drive (5.153): its name, unless that
    /// belongs to another computer, or the folder of the backup it was
    /// brought back from. Empty until the first backup.
    #[serde(default)]
    pub folder: String,
}

impl Config {
    /// This computer's folder on the drive, for showing.
    pub fn folder_name(&self) -> String {
        if self.folder.is_empty() { host() } else { self.folder.clone() }
    }

    pub fn name(&self) -> String {
        if self.label.is_empty() { "the backup drive".to_string() } else { format!("\u{201c}{}\u{201d}", self.label) }
    }
}

pub fn file(l: &Layout) -> PathBuf {
    l.state.join("backup.json")
}

pub fn load(l: &Layout) -> Option<Config> {
    // One damaged entry doesn't end the backups without a word.
    let c: Config = crate::localai_mend::object_in(&fs::read(file(l)).ok()?).0;
    Some(c).filter(|c| !c.uuid.is_empty())
}

/// A drive was chosen, but which one can't be read any more.
pub fn lost(l: &Layout) -> bool {
    file(l).exists() && load(l).is_none()
}

pub fn save(l: &Layout, c: &Config) -> Result<()> {
    fs::create_dir_all(&l.state)?;
    util::write_atomic(&file(l), serde_json::to_string_pretty(c)?.as_bytes(), 0o644)
}

pub fn forget(l: &Layout) {
    let _ = fs::remove_file(file(l));
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drive {
    pub path: String,
    pub uuid: String,
    pub label: String,
    pub fstype: String,
    pub size: u64,
    pub mountpoint: Option<String>,
    pub model: String,
    /// Behind a drive lock (LUKS), so the copy cannot be read without its password.
    pub locked: bool,
    /// The drive lock's id, or empty.
    pub luks_uuid: String,
    /// Still locked: `uuid` is the lock's own id and nothing inside can be read yet.
    pub closed: bool,
    pub partlabel: String,
}

impl Drive {
    pub fn title(&self) -> String {
        let name = if !self.label.is_empty() {
            self.label.clone()
        } else if !self.partlabel.is_empty() {
            self.partlabel.clone()
        } else if !self.model.is_empty() {
            self.model.clone()
        } else {
            self.path.clone()
        };
        if self.closed {
            return format!("{name} ({}, locked)", util::human_size(self.size));
        }
        format!("{name} ({}, {})", util::human_size(self.size), self.fstype)
    }

    /// A name to show for it: its label, else its partition name, else its model.
    pub fn name(&self) -> String {
        [&self.label, &self.partlabel, &self.model].into_iter().find(|x| !x.is_empty()).cloned().unwrap_or_else(|| self.path.clone())
    }
}

/// Keeps permissions, owners and links, so dated folders can share files.
pub fn posix(fstype: &str) -> bool {
    matches!(fstype, "ext4" | "ext3" | "btrfs" | "xfs" | "f2fs")
}

fn usable(fstype: &str) -> bool {
    posix(fstype) || matches!(fstype, "exfat" | "vfat" | "ntfs")
}

/// Drives a backup could go to, from `lsblk -J -b -l -o
/// PATH,KNAME,PKNAME,UUID,LABEL,FSTYPE,SIZE,MOUNTPOINT,TYPE,MODEL,PARTLABEL`. Anything
/// on the drive the system itself is on is left out: a copy there is lost
/// together with the original.
pub fn parse_drives(lsblk_json: &str, system: &Drives) -> Vec<Drive> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else {
        return Vec::new();
    };
    let rows: Vec<&Value> = v["blockdevices"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
    let parent = |kname: &str| rows.iter().find(|r| r["kname"].as_str() == Some(kname)).map(|r| (*r).clone());
    let mut out = Vec::new();
    for r in &rows {
        let (path, fstype) = (s(r, "path"), s(r, "fstype"));
        let size = r["size"].as_u64().or_else(|| r["size"].as_str().and_then(|x| x.parse().ok())).unwrap_or(0);
        // A drive lock that is still locked: offered as itself. Once it is
        // open, the file system inside stands for it instead.
        let closed = fstype == "crypto_LUKS" && !rows.iter().any(|c| c["pkname"].as_str() == Some(s(r, "kname").as_str()));
        if !(usable(&fstype) || closed) || s(r, "uuid").is_empty() || size < (2u64 << 30) {
            continue;
        }
        // Walk up to the whole drive.
        let (mut on_system, mut model, mut locked) = (system.disks.contains(&path) || system.parts.contains(&path), s(r, "model"), s(r, "type") == "crypt" || closed);
        let (mut luks_uuid, mut partlabel) = (if closed { s(r, "uuid") } else { String::new() }, s(r, "partlabel"));
        let mut up = s(r, "pkname");
        for _ in 0..6 {
            if up.is_empty() {
                break;
            }
            let dev = format!("/dev/{up}");
            if system.disks.contains(&dev) || system.parts.contains(&dev) {
                on_system = true;
            }
            let Some(p) = parent(&up) else { break };
            if model.is_empty() {
                model = s(&p, "model");
            }
            locked = locked || s(&p, "type") == "crypt" || s(&p, "fstype") == "crypto_LUKS";
            if luks_uuid.is_empty() && s(&p, "fstype") == "crypto_LUKS" {
                luks_uuid = s(&p, "uuid");
                if partlabel.is_empty() {
                    partlabel = s(&p, "partlabel");
                }
            }
            up = s(&p, "pkname");
        }
        let mp = s(r, "mountpoint");
        if on_system || mp == "/" || mp == "[SWAP]" || out.iter().any(|d: &Drive| d.uuid == s(r, "uuid")) {
            continue;
        }
        out.push(Drive { path, uuid: s(r, "uuid"), label: s(r, "label"), fstype, size, mountpoint: (!mp.is_empty()).then_some(mp), model: model.trim().to_string(), locked, luks_uuid, closed, partlabel });
    }
    out
}

/// The rows of lsblk's list that have no file system noted and could hold
/// one: those are asked directly. A drive that is divided into partitions
/// holds none itself, and neither does an empty slot (a card reader with no
/// card, an unused loop device), so those are not asked (5.52: before, the
/// hourly look for the backup drive asked every one of them each time).
fn unnoted(list: &Value) -> Vec<String> {
    let Some(rows) = list["blockdevices"].as_array() else { return Vec::new() };
    let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
    let parents: Vec<String> = rows.iter().map(|r| s(r, "pkname")).filter(|p| !p.is_empty()).collect();
    rows.iter()
        .filter(|r| s(r, "fstype").is_empty() && !s(r, "path").is_empty())
        .filter(|r| !parents.contains(&s(r, "kname")))
        .filter(|r| r["size"].as_u64().or_else(|| r["size"].as_str().and_then(|x| x.parse().ok())) != Some(0))
        .map(|r| s(r, "path"))
        .collect()
}

pub fn drives(system: &Drives) -> Vec<Drive> {
    let Ok(o) = util::run(&["lsblk", "-J", "-b", "-l", "-o", "PATH,KNAME,PKNAME,UUID,LABEL,FSTYPE,SIZE,MOUNTPOINT,TYPE,MODEL,PARTLABEL"]) else {
        return Vec::new();
    };
    // lsblk reads what the system noted when the drive appeared. Where that
    // is missing (a drive plugged in this very second), ask the drive itself.
    let Ok(mut v) = serde_json::from_str::<Value>(&o.out) else {
        return Vec::new();
    };
    let ask = unnoted(&v);
    if let Some(rows) = v["blockdevices"].as_array_mut() {
        for r in rows.iter_mut() {
            let path = r["path"].as_str().unwrap_or("").to_string();
            if !ask.contains(&path) {
                continue;
            }
            // (With no list of its own from before: it would answer from that,
            // about the drive that had this name a moment ago.)
            let Ok(b) = util::run(&["blkid", "-c", "/dev/null", "-o", "export", &path]) else { continue };
            for line in b.out.lines() {
                match line.split_once('=') {
                    Some(("TYPE", t)) => r["fstype"] = Value::String(t.to_string()),
                    Some(("UUID", u)) => r["uuid"] = Value::String(u.to_string()),
                    Some(("LABEL", l)) => r["label"] = Value::String(l.to_string()),
                    _ => {}
                }
            }
        }
    }
    parse_drives(&v.to_string(), system)
}

/// "2026-12-07_2145", in local time. Sorts by age.
pub fn stamp(unix: i64) -> String {
    util::fmt_time(unix, "%Y-%m-%d_%H%M", true)
}

pub fn is_stamp(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 15 && b.iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        10 => *c == b'_',
        _ => c.is_ascii_digit(),
    })
}

/// Which dated folders to remove: the newest of each of the 14 most recent
/// days with a backup stays, then the newest of each of the 6 months before.
pub fn to_prune(names: &[String]) -> Vec<String> {
    let mut all: Vec<&String> = names.iter().filter(|n| is_stamp(n)).collect();
    all.sort();
    all.reverse();
    let (mut days, mut months, mut keep): (Vec<&str>, Vec<&str>, Vec<&String>) = (Vec::new(), Vec::new(), Vec::new());
    for n in &all {
        let (day, month) = (&n[..10], &n[..7]);
        if days.contains(&day) {
            continue; // an older one from a day already kept
        }
        if days.len() < 14 {
            days.push(day);
            keep.push(n);
        } else if !months.contains(&month) && !days.iter().any(|d| d.starts_with(month)) && months.len() < 6 {
            months.push(month);
            keep.push(n);
        }
    }
    all.into_iter().filter(|n| !keep.contains(n)).cloned().collect()
}

/// A folder's name as an rsync pattern that matches that folder only:
/// "Videos [raw]" is a name, not a choice of letters. (rsync reads a
/// backslash as "the next letter as it is" only in a pattern that has one
/// of * ? [ in it.)
fn literal(path: &str) -> String {
    spelled(path, false)
}

/// The same for a path that goes into a rule with stars of its own ("/***"),
/// where a backslash always means "the next letter as it is".
fn spelled(path: &str, stars: bool) -> String {
    if !stars && !path.contains(['*', '?', '[']) {
        return path.to_string();
    }
    let mut out = String::with_capacity(path.len() + 4);
    for c in path.chars() {
        if matches!(c, '*' | '?' | '[' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// rsync's arguments. `link_dest`: the previous dated folder (Linux file
/// systems). `changed`: where replaced and deleted files go (other drives).
pub fn rsync_args(posix: bool, src: &str, dest: &str, link_dest: Option<&str>, changed: Option<&str>, skip: &[String], scope: &[String], progress: bool) -> Vec<String> {
    let mut a: Vec<String> = vec!["rsync".into()];
    if posix {
        a.extend(["-aHAX", "--numeric-ids"].map(String::from));
        if let Some(l) = link_dest {
            a.push(format!("--link-dest={l}"));
        }
    } else {
        // No owners, permissions or links there; times are kept, to the 2 seconds FAT can store.
        a.extend(["-rt", "--modify-window=2", "--delete", "--delete-excluded"].map(String::from));
        if let Some(c) = changed {
            a.push("--backup".into());
            a.push(format!("--backup-dir={c}"));
        }
    }
    a.push("--one-file-system".into());
    if progress {
        a.push("--info=progress2".into());
    }
    for s in DEFAULT_SKIP {
        a.push(format!("--exclude={s}"));
    }
    for s in skip {
        let s = s.trim().trim_matches('/');
        if !s.is_empty() {
            a.push(format!("--exclude=/{}/", literal(s)));
        }
    }
    // Which folders of each home (scope_filters); after the skips, so those still apply inside.
    a.extend(scope.iter().cloned());
    a.push(format!("{}/", src.trim_end_matches('/')));
    a.push(format!("{}/", dest.trim_end_matches('/')));
    a
}

/// A path under /home as kept in the skip list ("al/Videos"), or None when
/// it is not under /home.
pub fn skip_entry(path: &str, cwd: &Path) -> Option<String> {
    let abs = crate::careful::tidy(path, cwd);
    let rel = abs.strip_prefix("/home/")?.trim_matches('/').to_string();
    (!rel.is_empty()).then_some(rel)
}

pub fn host() -> String {
    let h = util::read_opt(Path::new("/etc/hostname")).unwrap_or_default();
    let h: String = h.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.').collect();
    if h.is_empty() || h.starts_with('.') { "this-computer".to_string() } else { h }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Where the copy is, as the person finds it on the drive.
    pub folder: String,
    /// Empty, or something worth knowing.
    pub note: String,
    /// The drive was mounted for the backup and is safe to unplug again.
    pub unplug_ok: bool,
}

fn dated(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_stamp(n) && dir.join(n).is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// Folders of backups that did not finish ("2026-12-07_2145.part"), newest first.
fn unfinished(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| n.strip_suffix(".part").is_some_and(|x| is_stamp(x.strip_suffix(".0").unwrap_or(x))))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v.reverse();
    v
}

/// Is everything written under `path` really on the drive? Only a clear
/// "no" from the drive counts (it was unplugged, or is failing).
pub(crate) fn flushed(path: &Path) -> bool {
    util::run(&["sync", "-f", util::path_str(path)]).map(|o| o.code == 0).unwrap_or(true)
}

/// rsync's own progress ("1,234,567  12%  95.30MB/s  0:00:12") as lines for
/// Ground Control. Its percentage is left out: it is of the files found so
/// far, and stands at 99 long before a large first copy is done.
fn tell_progress(from: impl std::io::Read, mut say: impl FnMut(String)) {
    use std::io::BufRead as _;
    for part in std::io::BufReader::new(from).split(b'\r').map_while(std::result::Result::ok) {
        let part = String::from_utf8_lossy(&part).into_owned();
        for l in part.lines() {
            if let Some(t) = progress_words(l) {
                say(format!("@progress \t{t}"));
            }
        }
    }
}

fn progress_words(line: &str) -> Option<String> {
    let mut w = line.split_whitespace();
    let bytes: u64 = w.next()?.replace([',', '.'], "").parse().ok()?;
    w.next()?.strip_suffix('%')?.parse::<u32>().ok()?;
    let speed = w.next()?.strip_suffix("B/s")?;
    let at = speed.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(speed.len());
    Some(format!("{} copied so far, {} {}B a second", crate::util::human_size(bytes), &speed[..at], &speed[at..]))
}

fn rsync(args: &[String], interactive: bool) -> Result<(i32, String)> {
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    if interactive {
        // Progress goes straight to the terminal. What rsync complains about
        // is read here as well, so a full or read-only drive is known for
        // what it is, then shown.
        util::log(&format!("run (terminal): {}", argv.join(" ")));
        let window = crate::window::on();
        let mut c = std::process::Command::new(argv[0]);
        c.args(&argv[1..]).stdout(if window { std::process::Stdio::piped() } else { std::process::Stdio::inherit() }).stderr(std::process::Stdio::piped());
        let o = if window {
            c.stdin(std::process::Stdio::null());
            let mut child = c.spawn().ctx("could not start 'rsync'")?;
            let out = child.stdout.take();
            let reader = std::thread::spawn(move || out.map(|o| tell_progress(o, |l| {
                use std::io::Write as _;
                let _ = writeln!(std::io::stdout(), "{l}");
            })));
            let o = child.wait_with_output().ctx("could not wait for 'rsync'")?;
            let _ = reader.join();
            o
        } else {
            c.output().ctx("could not start 'rsync'")?
        };
        let (code, said) = (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stderr).into_owned());
        if code != 0 {
            util::log(&format!("  exit {code}: {}", said.trim()));
        }
        // Written, not printed: a terminal window that was closed meanwhile
        // must not end this program before the drive is unmounted again.
        use std::io::Write as _;
        let _ = std::io::stderr().write_all(said.as_bytes());
        if code == 20 {
            // Stopped with Ctrl-C. Writing out what is still on its way to
            // a slow drive can take a minute: say so, or it looks stuck.
            let _ = std::io::stderr().write_all(b"\nStopped. One moment: what was copied so far is being saved to the drive.\n");
        }
        return Ok((code, said));
    }
    let o = util::run(&argv)?;
    Ok((o.code, o.err))
}

/// A dated folder moved aside while a newer copy of the same name took its
/// place ("2026-12-07_2145.replaced").
const REPLACED: &str = ".replaced";

/// Put a finished copy in place under its dated name. A backup already there
/// under that name (a second one in the same minute, or a clock set back onto
/// an earlier name) is moved aside first and removed only once the new one is
/// in place, and it comes back if the new one cannot be put there. Never is
/// the old one deleted before the new one has its name.
fn put_in_place(part: &Path, done: &Path, complete: bool) -> Result<()> {
    let name = done.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let aside = done.with_file_name(format!("{name}{REPLACED}"));
    let had = fs::symlink_metadata(done).is_ok();
    // A partial copy may be missing files that the earlier one still holds.
    // In a timestamp collision leave it under .part for the next backup,
    // rather than marking it latest or discarding the good copy.
    if had && !complete {
        crate::bail!("some files could not be copied; the earlier backup is intact. Try again.");
    }
    if had {
        let _ = fs::remove_dir_all(&aside);
        fs::rename(done, &aside).ctx("the finished backup could not be put in place")?;
    }
    if let Err(e) = fs::rename(part, done) {
        if had {
            let _ = fs::rename(&aside, done);
        }
        return Err(util::Error(format!("the finished backup could not be put in place: {e}")));
    }
    if had {
        let _ = fs::remove_dir_all(&aside);
    }
    Ok(())
}

/// After `put_in_place` was cut short (the drive pulled out, the power gone):
/// a folder moved aside goes back under its name when nothing took its
/// place, and is removed only when the newer copy is there.
fn bring_back_replaced(root: &Path) {
    let Ok(rd) = fs::read_dir(root) else { return };
    for e in rd.flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(name) = n.strip_suffix(REPLACED).filter(|x| is_stamp(x)) else { continue };
        if !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let done = root.join(name);
        if fs::symlink_metadata(&done).is_ok() {
            let _ = fs::remove_dir_all(e.path());
        } else {
            let _ = fs::rename(e.path(), &done);
        }
    }
}

/// Remove an older backup. It loses its name first: cut short (the drive
/// pulled out, the power gone), what is left of it must not pass for a whole
/// backup. As an unfinished one it goes the next time.
fn let_go(root: &Path, old: &str) {
    let (whole, part) = (root.join(old), root.join(format!("{old}.part")));
    let _ = fs::remove_dir_all(&part);
    let _ = fs::remove_dir_all(if fs::rename(&whole, &part).is_ok() { part } else { whole });
}

/// Thin out older backups once `name` is in place. A copy that left some
/// files out (rsync 23, `complete` false) is kept, but nothing older goes
/// because of it: an earlier backup may be the only one holding the files it
/// missed, and what unfinished ones copied may be too.
fn tidy(root: &Path, name: &str, complete: bool, keep: &Keep) {
    if !complete {
        util::log("backup: some files were not copied, so no earlier backup was removed this time");
        return;
    }
    // Never the one just made, whatever the clock said when the others were
    // (a clock set back sorts it as the oldest).
    for old in to_prune(&dated(root)).into_iter().filter(|o| o != name && !only_copy(root, o, name, keep)) {
        let_go(root, &old);
    }
    for old in unfinished(root) {
        let _ = fs::remove_dir_all(root.join(old));
    }
}

/// Something in earlier backups that this computer does not have itself
/// (5.153), so no backup may tidy it away.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Keep {
    /// The dated backup this computer was brought back from, when some of it
    /// did not fit here.
    pub stamp: String,
    /// What did not fit, as "al/Videos".
    pub paths: Vec<String>,
    /// Someone whose account has another name since: the old one and the new.
    pub renamed: Option<(String, String)>,
}

/// The files of someone with a new account name are still theirs: in the
/// backup the next one builds on, their folder gets the new name too, so
/// nothing is copied a second time.
fn follow_name(before: &Path, source: &Path, keep: &Keep) {
    let Some((old, new)) = &keep.renamed else { return };
    if !account_name(old) || !account_name(new) || people_in(source).contains(old) || !source.join(new).is_dir() {
        return;
    }
    let (a, b) = (before.join(old), before.join(new));
    if fs::symlink_metadata(&a).is_ok_and(|m| m.is_dir()) && fs::symlink_metadata(&b).is_err() {
        let _ = fs::rename(a, b);
    }
}

/// The accounts in one backup.
fn people_in(dir: &Path) -> Vec<String> {
    fs::read_dir(dir).map(|d| d.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).filter(|n| account_name(n)).collect()).unwrap_or_default()
}

/// Is `old` the last backup holding someone's files? Someone who is not in
/// the newest one (`name`): their account is not on this computer, such as
/// after it was set up again for one person.
fn only_copy(root: &Path, old: &str, name: &str, keep: &Keep) -> bool {
    if !keep.stamp.is_empty() && keep.stamp == old {
        return true;
    }
    let now = people_in(&root.join(name));
    let later: Vec<String> = dated(root).into_iter().filter(|d| d.as_str() > old && d != name).collect();
    people_in(&root.join(old)).iter().any(|p| !now.contains(p) && !later.iter().any(|d| root.join(d).join(p).is_dir()))
}

/// For a drive with one folder `latest`: what is there of someone whose
/// account is not on this computer, and what did not fit here, stays.
fn hands_off(latest: &Path, source: &Path, keep: &Keep) -> Vec<String> {
    let here = people_in(source);
    let mut v: Vec<String> = people_in(latest).into_iter().filter(|p| !here.contains(p)).collect();
    v.extend(keep.paths.iter().filter_map(|p| clean_folder(p)));
    v.iter()
        .map(|p| if fs::symlink_metadata(latest.join(p)).is_ok_and(|m| m.is_dir()) { format!("--filter=P /{}/***", spelled(p, true)) } else { format!("--filter=P /{}", literal(p)) })
        .collect()
}

/// The largest file FAT32 can hold.
pub const FAT_MOST: u64 = (4 << 30) - 1;

/// What to say of the files that were too big for the drive, from rsync's log
/// ("2026/12/30 03:59:27 [946] al/Videos/film.mkv is over max-size").
fn over_words(log: &str) -> String {
    let files: Vec<&str> = log.lines().filter_map(|l| l.strip_suffix(" is over max-size")?.split_once("] ").map(|x| x.1)).collect();
    let why = "This drive is formatted as FAT32, which can't hold a file over 4 GB (exFAT can)";
    match files.as_slice() {
        [] => String::new(),
        [one] => format!("{why}, so {} was not copied.", one.rsplit('/').next().unwrap_or(one)),
        more => format!("{why}, so {} files were not copied.", more.len()),
    }
}

/// What rsync's exit code means for a backup: Ok(note) or Err(why).
pub fn rsync_result(code: i32, said: &str) -> std::result::Result<String, String> {
    let full = said.contains("No space left on device");
    // Only the backup drive is written to, so only it can answer this. Each
    // file then fails by itself, which would otherwise read as "some files".
    let read_only = said.contains("Read-only file system");
    match code {
        0 | 24 => Ok(String::new()),
        _ if full => Err(FULL.to_string()),
        _ if read_only => Err("the backup drive can only be read, not written to".to_string()),
        23 => Ok("Some files could not be copied (the details are in /var/log/discovery/discovery.log).".to_string()),
        20 => Err("it was stopped".to_string()),
        c => Err(format!("copying stopped with an error (rsync {c})")),
    }
}

/// Nothing can be read there: not mounted, or a file-history snapshot that
/// has been removed.
fn unreadable(source: &Path) -> bool {
    fs::read_dir(source).map(|mut d| d.next().is_none()).unwrap_or(true)
}

/// Copy `source` (a folder holding everyone's home) to the backup folder at
/// `mount` now. Split from `run` so it can be tried on any two folders.
pub fn copy(source: &Path, mount: &Path, fstype: &str, skip: &[String], scope: &[String], now: i64, interactive: bool) -> Result<(String, String)> {
    copy_to(source, mount, &host(), fstype, skip, scope, now, interactive, &Keep::default())
}

/// Which folder on the drive is this computer's: `want`, unless a different
/// computer wrote the one there (two can have the same name, and one set up
/// afresh is a different computer): then "NAME-2" and so on. `own` is this
/// computer's word for itself, `was` that of the one it was brought back
/// from. A folder without a description was made by an older build, or is
/// new: it is used, as before.
pub fn folder_for(base: &Path, want: &str, own: &str, was: Option<&str>) -> String {
    for n in 1..100 {
        let name = if n == 1 { want.to_string() } else { format!("{want}-{n}") };
        match crate::about::read(&base.join(&name)).map(|a| a.id) {
            Some(id) if !(id.is_empty() || id == own || was == Some(id.as_str())) => continue,
            _ => return name,
        }
    }
    want.to_string()
}

/// The backup's folders on the drive are folders, not links that lead
/// somewhere else: what is written and tidied there is the administrator's doing.
fn stays_on_the_drive(mount: &Path, root: &Path, dated: bool) -> Result<()> {
    let link = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink());
    let mut all = vec![mount.join(FOLDER), root.to_path_buf()];
    if !dated {
        // With dated backups "latest" is a link of our own, which nothing is written through.
        all.extend([root.join("latest"), root.join("changed")]);
    }
    if let Some(p) = all.iter().find(|p| link(p)) {
        crate::bail!("\u{201c}{}\u{201d} on the backup drive is a link to somewhere else, not a folder, so nothing was copied. Take it off the drive and back up again", p.strip_prefix(mount).unwrap_or(p).display());
    }
    Ok(())
}

/// `copy` into the folder `folder`, leaving alone what `keep` names.
#[allow(clippy::too_many_arguments)]
pub fn copy_to(source: &Path, mount: &Path, folder: &str, fstype: &str, skip: &[String], scope: &[String], now: i64, interactive: bool, keep: &Keep) -> Result<(String, String)> {
    // No home folders to read (not mounted, say) is not the same as
    // everything having been deleted: never copy that over a good backup.
    if unreadable(source) {
        crate::bail!("the home folders could not be read, so nothing was copied");
    }
    let root = mount.join(FOLDER).join(folder);
    stays_on_the_drive(mount, &root, posix(fstype))?;
    fs::create_dir_all(&root).ctx("the backup folder could not be made on the drive (is it read-only?)")?;
    let src = util::path_str(source).to_string();
    if posix(fstype) {
        bring_back_replaced(&root);
        let name = stamp(now);
        let part = root.join(format!("{name}.part"));
        // An attempt cut short in this very minute: keep what it copied, under another name.
        if part.is_dir() && fs::rename(&part, root.join(format!("{name}.0.part"))).is_err() {
            let _ = fs::remove_dir_all(&part);
        }
        for attempt in 0..2 {
            let _ = fs::remove_dir_all(&part);
            let before = dated(&root);
            // Backups that were cut short (the drive unplugged, the computer
            // shut down): what they already copied is linked into this one
            // instead of being copied again. Only the newest two are kept.
            let stale = unfinished(&root);
            for old in stale.iter().skip(2) {
                let _ = fs::remove_dir_all(root.join(old));
            }
            if let Some(p) = before.last() {
                follow_name(&root.join(p), source, keep);
            }
            let link = before.last().map(|p| format!("../{p}"));
            let mut args = rsync_args(true, &src, util::path_str(&part), link.as_deref(), None, skip, scope, interactive);
            if let Some(at) = args.iter().position(|a| a == "--one-file-system") {
                for s in stale.iter().take(2).rev() {
                    args.insert(at, format!("--link-dest=../{s}"));
                }
            }
            let (code, said) = rsync(&args, interactive)?;
            // The folder copied from went away meanwhile. rsync calls that
            // "files vanished" and ends well, with part of the files: not a
            // backup. What it copied stays, and the next one carries on.
            if unreadable(source) {
                crate::bail!("{SOURCE_GONE}");
            }
            // With its progress shown, rsync's own words are not read here:
            // an input/output stop on a drive with no room left is a full drive.
            let full_unsaid = said.is_empty() && matches!(code, 11 | 12 | 23) && crate::space::free_and_total(&root).is_some_and(|(free, _)| free < (16 << 20));
            let said = if full_unsaid { "No space left on device".to_string() } else { said };
            match rsync_result(code, &said) {
                Ok(note) => {
                    // A dated folder is a complete copy: it gets its name, and
                    // older ones go, only once all of it is on the drive.
                    if !flushed(&part) {
                        let _ = fs::remove_dir_all(&part);
                        crate::bail!("{NOT_FINISHED}");
                    }
                    let done = root.join(&name);
                    // Same-minute replacements bypass the retention pass.
                    // Never replace the recovery source of an incomplete
                    // restore or a copy holding an account not in this one.
                    if done.is_dir() && (keep.stamp == name
                        || people_in(&done).iter().any(|p| !people_in(&part).contains(p))) {
                        crate::bail!("an earlier backup needs to be kept; this copy will carry on next time. Try again in a minute.");
                    }
                    put_in_place(&part, &done, note.is_empty())?;
                    let latest = root.join("latest");
                    let _ = fs::remove_file(&latest);
                    let _ = std::os::unix::fs::symlink(&name, &latest);
                    tidy(&root, &name, note.is_empty(), keep);
                    if !said.trim().is_empty() {
                        util::log(&format!("backup: rsync said: {}", said.lines().take(20).collect::<Vec<_>>().join(" | ")));
                    }
                    return Ok((format!("{FOLDER}/{folder}/{name}"), note));
                }
                Err(why) => {
                    if why == FULL {
                        // A full drive: let go of this attempt, of what earlier
                        // unfinished ones left, and of the oldest backup, and
                        // try once more.
                        let _ = fs::remove_dir_all(&part);
                        // The oldest that may go: not the newest, nor the last
                        // one with someone's files.
                        let newest = before.last().cloned().unwrap_or_default();
                        let oldest = before.iter().find(|o| **o != newest && !only_copy(&root, o, &newest, keep));
                        if attempt == 0 && (!stale.is_empty() || oldest.is_some()) {
                            for old in &stale {
                                let _ = fs::remove_dir_all(root.join(old));
                            }
                            if let Some(oldest) = oldest {
                                let_go(&root, oldest);
                            }
                            continue;
                        }
                    }
                    // Otherwise what was copied stays (as NAME.part), and the
                    // next backup carries on from it.
                    crate::bail!("{why}");
                }
            }
        }
        crate::bail!("{FULL}");
    }
    let name = stamp(now);
    let latest = root.join("latest");
    fs::create_dir_all(&latest)?;
    let changed = root.join("changed").join(&name);
    let mut args = rsync_args(false, &src, util::path_str(&latest), None, Some(util::path_str(&changed)), skip, scope, interactive);
    // A file FAT32 can't hold ends rsync there and then, and everything after
    // it was never copied, at any backup (5.164). They are passed over, and
    // said. (rsync's list of them goes through a file: its own words can go
    // straight to a terminal.)
    let too_big = root.join(".too-big");
    let _ = fs::remove_file(&too_big);
    if fstype == "vfat" {
        let mut log = std::ffi::OsString::from("--log-file=");
        log.push(&too_big);
        for a in [format!("--max-size={FAT_MOST}"), "--info=skip1".into(), "--log-file-format=".into(), log.to_string_lossy().into_owned()] {
            args.insert(1, a);
        }
    }
    follow_name(&latest, source, keep);
    for f in hands_off(&latest, source, keep) {
        args.insert(1, f);
    }
    let once = || -> Result<(i32, String)> {
        let (code, said) = rsync(&args, interactive)?;
        // As above: with its progress shown rsync's words are not read here, so
        // a drive with no room left is told by the room itself (5.78).
        let full_unsaid = said.is_empty() && matches!(code, 11 | 12 | 23) && crate::space::free_and_total(&root).is_some_and(|(free, _)| free < (16 << 20));
        Ok((code, if full_unsaid { "No space left on device".to_string() } else { said }))
    };
    let (mut code, mut said) = once()?;
    // A full drive: the oldest set of replaced files goes, as the oldest
    // dated backup does above, and the copy is tried once more. Until 5.140
    // such a drive stayed full, with no backups, until the two months were up.
    if rsync_result(code, &said).is_err_and(|why| why == FULL) {
        if let Some(oldest) = dated(&root.join("changed")).into_iter().next().filter(|n| *n < name) {
            let _ = fs::remove_dir_all(root.join("changed").join(&oldest));
            util::log(&format!("backup: the drive is full, so the replaced files from {oldest} were let go"));
            (code, said) = once()?;
        }
    }
    let big = over_words(&util::read_opt(&too_big).unwrap_or_default());
    let _ = fs::remove_file(&too_big);
    match rsync_result(code, &said) {
        // As above: the folder copied from went away, so this is not all of it.
        Ok(_) if unreadable(source) => crate::bail!("{SOURCE_GONE}"),
        Ok(note) => {
            // Earlier versions are kept for about two months.
            let old = stamp(now - 60 * 86_400);
            let sets: Vec<i64> = dated(&root.join("changed")).iter().filter(|n| **n != name).filter_map(|n| Some(util::Day::parse(&n[..10])?.to_days() * 86_400)).collect();
            if let Some(rd) = util::may_age(now, &sets).then(|| fs::read_dir(root.join("changed")).ok()).flatten() {
                for e in rd.flatten() {
                    let n = e.file_name().to_string_lossy().to_string();
                    if is_stamp(&n) && n < old {
                        let _ = fs::remove_dir_all(e.path());
                    }
                }
            }
            if !said.trim().is_empty() {
                util::log(&format!("backup: rsync said: {}", said.lines().take(20).collect::<Vec<_>>().join(" | ")));
            }
            let note = [big, note].into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" ");
            Ok((format!("{FOLDER}/{folder}/latest"), note))
        }
        Err(why) => crate::bail!("{why}"),
    }
}

// ---------------------------------------------------------------- drive locks (5.43)

fn safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn lock_dev(luks_uuid: &str) -> Result<String> {
    if !safe_id(luks_uuid) {
        crate::bail!("the drive lock's id looks wrong");
    }
    Ok(format!("/dev/disk/by-uuid/{luks_uuid}"))
}

/// Where the remembered key for a drive lock is kept.
pub fn key_path(l: &Layout, luks_uuid: &str) -> PathBuf {
    l.state.join("backup-keys").join(format!("{}.key", luks_uuid.replace(['/', '.'], "")))
}

pub fn has_key(l: &Layout, luks_uuid: &str) -> bool {
    safe_id(luks_uuid) && key_path(l, luks_uuid).is_file()
}

/// How a drive lock is opened.
pub enum Secret<'a> {
    Password(&'a str),
    Key(PathBuf),
}

fn opened_ok(o: &util::Output, what: &str) -> Result<()> {
    match o.code {
        0 => Ok(()),
        // cryptsetup: 2 = no key slot takes this password or key.
        2 => crate::bail!("{what} did not open the drive"),
        5 => crate::bail!("the drive is already open somewhere (lock it in Files first)"),
        c => crate::bail!("the drive could not be unlocked (cryptsetup {c}: {})", o.err.trim().lines().last().unwrap_or("")),
    }
}

/// Does this password or key open the lock? Opens nothing.
pub fn check(luks_uuid: &str, secret: &Secret) -> Result<()> {
    check_on(&lock_dev(luks_uuid)?, secret)
}

fn check_on(dev: &str, secret: &Secret) -> Result<()> {
    let dev = dev.to_string();
    let o = match secret {
        Secret::Password(p) => util::run_env(&["cryptsetup", "open", "--test-passphrase", "--key-file=-", &dev], &[], Some(p.as_bytes()))?,
        Secret::Key(k) => util::run(&["cryptsetup", "open", "--test-passphrase", "--key-file", util::path_str(k), &dev])?,
    };
    opened_ok(&o, if matches!(secret, Secret::Password(_)) { "that password" } else { "the remembered password" })
}

/// Open the drive lock as MAPPER, then wait for the file system inside to show.
pub fn unlock(luks_uuid: &str, secret: &Secret) -> Result<()> {
    let dev = lock_dev(luks_uuid)?;
    let _ = util::run(&["cryptsetup", "close", MAPPER]); // left over from a stop halfway
    let o = match secret {
        Secret::Password(p) => util::run_env(&["cryptsetup", "open", "--type", "luks", "--key-file=-", &dev, MAPPER], &[], Some(p.as_bytes()))?,
        Secret::Key(k) => util::run(&["cryptsetup", "open", "--type", "luks", "--key-file", util::path_str(k), &dev, MAPPER])?,
    };
    opened_ok(&o, if matches!(secret, Secret::Password(_)) { "that password" } else { "the remembered password" })?;
    let _ = util::run(&["udevadm", "settle", "--timeout=10"]);
    Ok(())
}

/// Lock the drive again (after a backup that opened it). Tries for a few
/// seconds, as the system may still be looking at the drive.
pub fn relock() -> bool {
    if !Path::new("/dev/mapper").join(MAPPER).exists() {
        return true;
    }
    for _ in 0..10 {
        if util::run(&["cryptsetup", "close", MAPPER]).map(|o| o.code == 0).unwrap_or(false) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    false
}

/// Remember the password on this computer: a random key is added to the
/// drive's lock (the password keeps working) and kept here, readable by
/// root only. The key is long and random, so it needs no slow hashing and
/// unlocking takes a moment.
pub fn remember(l: &Layout, luks_uuid: &str, password: &str) -> Result<()> {
    let dev = lock_dev(luks_uuid)?;
    let key = key_path(l, luks_uuid);
    let dir = key.parent().unwrap_or(Path::new("/"));
    fs::create_dir_all(dir)?;
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    remember_on(&dev, &key, password)
}

/// The type of the LUKS2 token that marks the key slot holding a key
/// remembered here (5.84), so a key that stopped working can have its slot
/// taken off again instead of leaving it behind.
const KEY_TOKEN: &str = "discoveryos-remembered";

/// The drive lock's own description (LUKS2), or None (LUKS1, or unreadable).
fn luks_json(dev: &str) -> Option<serde_json::Value> {
    let o = util::run(&["cryptsetup", "luksDump", "--dump-json-metadata", dev]).ok()?;
    (o.code == 0).then(|| serde_json::from_str(&o.out).ok())?
}

/// The key slots our tokens mark, with each token's number.
fn marked_slots(dev: &str) -> Vec<(String, String)> {
    let Some(j) = luks_json(dev) else { return Vec::new() };
    let mut out = Vec::new();
    for (id, t) in j["tokens"].as_object().cloned().unwrap_or_default() {
        if t["type"].as_str() == Some(KEY_TOKEN) {
            let slots = t["keyslots"].as_array().cloned().unwrap_or_default();
            // A token whose slot is gone already (taken off by hand) goes too.
            if slots.is_empty() {
                let _ = util::run(&["cryptsetup", "token", "remove", "--token-id", &id, dev]);
            }
            for s in slots {
                if let Some(s) = s.as_str() {
                    out.push((id.clone(), s.to_string()));
                }
            }
        }
    }
    out
}

/// The key slot a password or key opens, from cryptsetup's own words.
fn slot_opened_by(dev: &str, secret: &Secret, slot: Option<&str>) -> Option<String> {
    let mut argv = vec!["cryptsetup", "open", "--test-passphrase", "-v"];
    if let Some(s) = slot {
        argv.extend(["--key-slot", s]);
    }
    let o = match secret {
        Secret::Password(p) => {
            argv.extend(["--key-file=-", dev]);
            util::run_env(&argv, &[], Some(p.as_bytes())).ok()?
        }
        Secret::Key(k) => {
            argv.extend(["--key-file", util::path_str(k), dev]);
            util::run(&argv).ok()?
        }
    };
    if o.code != 0 {
        return None;
    }
    format!("{}\n{}", o.out, o.err).lines().find_map(|l| l.trim().strip_prefix("Key slot ")?.strip_suffix(" unlocked.").map(str::to_string))
}

/// `remember` on a given device and key file (a plain file in tests).
///
/// A new key goes on the drive only when the remembered one opens nothing
/// any more (cryptsetup's answer 2), never because the drive could not be
/// asked just then (5.84: each such time added one more key slot, and a
/// drive has only 8 to 32). The slot of the key that stopped working is
/// taken off again when our token marks it as ours and the password itself
/// is not in it.
fn remember_on(dev: &str, key: &Path, password: &str) -> Result<()> {
    if key.is_file() {
        let o = util::run(&["cryptsetup", "open", "--test-passphrase", "--key-file", util::path_str(key), dev])?;
        match o.code {
            0 => return Ok(()),
            2 => {}
            _ => return opened_ok(&o, "the remembered password"),
        }
    }
    // The password must open the drive before anything changes.
    let o = util::run_env(&["cryptsetup", "open", "--test-passphrase", "--key-file=-", dev], &[], Some(password.as_bytes()))?;
    opened_ok(&o, "that password")?;
    let pw_slot = slot_opened_by(dev, &Secret::Password(password), None);
    for (token, slot) in marked_slots(dev) {
        // Never the password's own slot, and only a slot whose key is not the one kept here.
        if Some(&slot) == pw_slot.as_ref() || (key.is_file() && slot_opened_by(dev, &Secret::Key(key.to_path_buf()), Some(&slot)).is_some()) {
            continue;
        }
        let k = util::run_env(&["cryptsetup", "luksKillSlot", "--batch-mode", "--key-file=-", dev, &slot], &[], Some(password.as_bytes()))?;
        if k.code == 0 {
            util::log(&format!("backup: the key slot {slot} of a remembered password that stopped working was taken off"));
        }
        let _ = util::run(&["cryptsetup", "token", "remove", "--token-id", &token, dev]);
    }
    let mut bytes = [0u8; 64];
    {
        use std::io::Read as _;
        fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    }
    // The new key is kept beside the old one until it is on the drive.
    let new = key.with_extension("key.new");
    util::write_atomic(&new, &bytes, 0o400)?;
    let o = util::run_env(
        &["cryptsetup", "luksAddKey", "--key-file=-", "--pbkdf", "pbkdf2", "--pbkdf-force-iterations", "1000", dev, util::path_str(&new)],
        &[],
        Some(password.as_bytes()),
    )?;
    if let Err(e) = opened_ok(&o, "that password") {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    fs::rename(&new, key)?;
    // Mark the new key's slot as ours (LUKS2 only; LUKS1 has no tokens).
    if let Some(slot) = slot_opened_by(dev, &Secret::Key(key.to_path_buf()), None) {
        let t = serde_json::json!({ "type": KEY_TOKEN, "keyslots": [slot] }).to_string();
        let _ = util::run_env(&["cryptsetup", "token", "import", dev], &[], Some(t.as_bytes()));
    }
    Ok(())
}

/// Forget the remembered password: the key is taken off the drive's lock
/// when the drive is plugged in, and the copy here is removed either way
/// (without it, the key left on the drive opens nothing).
pub fn forget_key(l: &Layout, luks_uuid: &str) -> bool {
    let key = key_path(l, luks_uuid);
    if !key.is_file() {
        return false;
    }
    if present(luks_uuid) {
        if let Ok(dev) = lock_dev(luks_uuid) {
            let _ = util::run(&["cryptsetup", "luksRemoveKey", "--key-file", util::path_str(&key), &dev]);
        }
    }
    let _ = fs::remove_file(&key);
    true
}

/// Plugged in, locked or not.
pub fn plugged_in(cfg: &Config) -> bool {
    present(&cfg.uuid) || (!cfg.luks_uuid.is_empty() && present(&cfg.luks_uuid))
}

/// Plugged in but locked, and its password is not remembered here (or no
/// longer opens it): a backup needs someone to type it.
pub fn needs_password(l: &Layout, cfg: &Config) -> bool {
    if cfg.luks_uuid.is_empty() || present(&cfg.uuid) || !present(&cfg.luks_uuid) {
        return false;
    }
    !has_key(l, &cfg.luks_uuid) || check(&cfg.luks_uuid, &Secret::Key(key_path(l, &cfg.luks_uuid))).is_err()
}

/// True while a backup is being made (by Back up now, or by itself).
pub fn busy(l: &Layout) -> bool {
    // Looked up, not tried: trying would hold the lock for a moment itself,
    // and a backup starting in that moment would be turned away (5.54).
    util::lock_held(&l.run.join("backup.lock"))
}

/// Back up now to the chosen drive. The drive must be plugged in. When it
/// has its own lock, it is opened with `password`, or else with the key
/// remembered on this computer, and locked again afterwards.
pub fn run(l: &Layout, cfg: &mut Config, system: &Drives, interactive: bool, password: Option<&str>) -> Result<Outcome> {
    let _lock = util::Lock::take(&l.run.join("backup.lock")).ctx("a backup is already running")?;
    // Files that are not back yet would look deleted to it.
    if crate::bringback::waits_on(l, &cfg.uuid) {
        crate::bail!("{}", crate::bringback::NO_BACKUP_YET);
    }
    // Ctrl-C, or closing the window, stops the copy; this program goes on to
    // unmount the drive and lock it again, so it is never left open.
    let _stay = interactive.then(util::Unstopped::hold);
    let now = util::now_unix();
    cfg.last_try = now;
    let r = run_inner(l, cfg, system, now, interactive, password);
    match &r {
        Ok(o) => {
            cfg.last_ok = now;
            cfg.last_error.clear();
            cfg.last_note = o.note.clone();
        }
        Err(e) => cfg.last_error = e.to_string(),
    }
    keep_outcome(l, cfg);
    r
}

/// Write down how a backup ended. The copy can take hours, and meanwhile
/// backups may have been turned off, another drive chosen or a folder left
/// out: only the outcome is added to the choices as they are now.
fn keep_outcome(l: &Layout, cfg: &Config) {
    let Some(mut kept) = load(l).filter(|c| c.uuid == cfg.uuid) else { return };
    (kept.last_ok, kept.last_try) = (cfg.last_ok, cfg.last_try);
    (kept.last_error, kept.last_note) = (cfg.last_error.clone(), cfg.last_note.clone());
    // Noted during this backup (a drive picked before 5.43 while open in Files).
    if kept.luks_uuid.is_empty() {
        kept.luks_uuid = cfg.luks_uuid.clone();
    }
    if !cfg.folder.is_empty() {
        kept.folder = cfg.folder.clone();
    }
    let _ = save(l, &kept);
}

/// File history takes a snapshot every hour; one older than this no longer
/// shows the files as they are.
const FRESH: i64 = 2 * 3600;

fn source_note(l: &Layout) -> PathBuf {
    l.run.join("backup-source")
}

/// The file-history snapshot a backup is copying from right now, if any.
/// File history keeps that one until the backup is done: a long first
/// backup, or one that sat through a night's sleep, would otherwise have
/// its files taken away halfway. A note left by a backup that was stopped
/// holds nothing back, as no backup is running then.
pub fn copying_from(l: &Layout) -> Option<PathBuf> {
    let p = PathBuf::from(util::read_opt(&source_note(l))?.trim());
    (p.starts_with(l.home_history()) && busy(l)).then_some(p)
}

/// Unlocked by a backup itself (nothing else uses this name).
fn our_lock(d: &Drive) -> bool {
    d.path == format!("/dev/mapper/{MAPPER}")
}

/// Mounted by a backup itself (nothing else mounts there).
fn our_mount(d: &Drive) -> bool {
    d.mountpoint.as_deref() == Some(MOUNT_AT)
}

/// Where to copy from: the newest file-history snapshot, so files changing
/// meanwhile cannot leave the copy half-and-half, but only while it is
/// recent. File history pauses when the system's drive is nearly full, and a
/// backup must not go on copying the files of weeks ago and call that done.
/// Without a recent snapshot the home folders themselves are copied.
pub fn pick_source(snapshots: &[(i64, PathBuf)], now: i64) -> PathBuf {
    snapshots.last().filter(|(t, p)| (-300..=FRESH).contains(&(now - t)) && p.is_dir()).map(|(_, p)| p.clone()).unwrap_or_else(|| PathBuf::from("/home"))
}

fn run_inner(l: &Layout, cfg: &mut Config, system: &Drives, now: i64, interactive: bool, password: Option<&str>) -> Result<Outcome> {
    let mut found = drives(system).into_iter().find(|d| d.uuid == cfg.uuid && !d.closed);
    // Still unlocked from a backup that was stopped halfway (the computer
    // went on, the backup did not): this one locks it again when it is done.
    let mut opened = found.as_ref().is_some_and(our_lock);
    if found.is_none() && !cfg.luks_uuid.is_empty() && present(&cfg.luks_uuid) {
        let secret = match password {
            Some(p) => Secret::Password(p),
            None if has_key(l, &cfg.luks_uuid) => Secret::Key(key_path(l, &cfg.luks_uuid)),
            None => crate::bail!("{} is locked and its password is not remembered on this computer. Press Back up now in Ground Control to type it", cfg.name()),
        };
        tell(interactive, &format!("opening {}", cfg.name()));
        unlock(&cfg.luks_uuid, &secret)?;
        opened = true;
        for _ in 0..20 {
            found = drives(system).into_iter().find(|d| d.uuid == cfg.uuid && !d.closed);
            if found.is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
        }
        if found.is_none() {
            relock();
            crate::bail!("{} opened, but the backup's file system is not on it (was the drive formatted again? Choose it again)", cfg.name());
        }
    }
    let Some(d) = found else {
        crate::bail!("{} is not plugged in", cfg.name());
    };
    // Picked before 5.43 while open in Files: note its lock now, so later
    // backups can open it by themselves.
    if cfg.luks_uuid.is_empty() && !d.luks_uuid.is_empty() {
        cfg.luks_uuid = d.luks_uuid.clone();
    }
    let r = run_open(l, cfg, &d, now, interactive);
    let unplug_after = opened && relock();
    let mut o = r?;
    if opened {
        o.unplug_ok = unplug_after;
    }
    Ok(o)
}

fn run_open(l: &Layout, cfg: &mut Config, d: &Drive, now: i64, interactive: bool) -> Result<Outcome> {
    // From the newest file-history snapshot when there is a recent one.
    let _ = crate::deploy::ensure_top(l);
    let snapshots = crate::homesnap::list(l);
    let source = pick_source(&snapshots, now);
    if !snapshots.is_empty() && !source.starts_with(l.home_history()) {
        util::log("backup: file history has no recent snapshot, so the home folders are copied as they are now");
    }
    let (mount, ours) = match &d.mountpoint {
        // Where only a backup mounts it: left there by one that was stopped
        // halfway, and unmounted again after this one.
        // Not where the app drive holds it: that is let go of when it is done.
        Some(m) if !m.starts_with(crate::appdrive::MOUNT_AT) => (PathBuf::from(m), our_mount(d)),
        _ => {
            fs::create_dir_all(MOUNT_AT)?;
            let dev = format!("UUID={}", d.uuid);
            let mut argv = vec!["mount", "-o", "rw,nosuid,nodev"];
            if d.fstype == "ntfs" {
                argv.extend(["-t", "ntfs3"]);
            }
            argv.extend([dev.as_str(), MOUNT_AT]);
            util::run_ok(&argv).ctx("the backup drive could not be opened")?;
            (PathBuf::from(MOUNT_AT), true)
        }
    };
    // Opened to read only then (ntfs.rs), which by itself explains nothing.
    if d.fstype == "ntfs" && crate::ntfs::left(&Path::new("/dev/disk/by-uuid").join(&d.uuid)) == Some(crate::ntfs::Left::Asleep) {
        if ours {
            let _ = util::run(&["umount", util::path_str(&mount)]);
        }
        crate::bail!("Windows still has {} in use. Plug it into that computer once and eject it there", cfg.name());
    }
    let homes = homes_in(&source);
    let scope = scope_filters(&homes);
    // File history is told which snapshot is in use (see `copying_from`).
    let note = source_note(l);
    let _ = if source.starts_with(l.home_history()) { fs::write(&note, util::path_str(&source)) } else { fs::remove_file(&note) };
    let from = crate::bringback::record(l).filter(|b| b.pick.uuid == cfg.uuid);
    let (own, base) = (crate::about::own_id(l), mount.join(FOLDER));
    let want = if !cfg.folder.is_empty() { cfg.folder.clone() } else { from.as_ref().map(|b| b.pick.computer.clone()).unwrap_or_else(host) };
    let folder = folder_for(&base, &want, &own, from.as_ref().map(|b| b.pick.id.as_str()));
    let keep = from.filter(|b| b.pick.computer == folder).map(|b| b.keep()).unwrap_or_default();
    // How much there is to copy is not known, so this has no number.
    tell(interactive, &format!("copying what is new or changed to {}", cfg.name()));
    let r = copy_to(&source, &mount, &folder, &d.fstype, &cfg.skip, &scope, now, interactive, &keep);
    tell(interactive, "making sure everything is on the drive");
    if r.is_ok() {
        // What this computer is like, for setting up a new one the same way.
        let people: Vec<(String, PathBuf)> = homes.iter().filter(|(n, c)| account_name(n) && (c.everything || !c.folders.is_empty())).map(|(n, _)| (n.clone(), Path::new("/home").join(n))).collect();
        crate::about::write(l, &base.join(&folder), &people, now);
        cfg.folder = folder;
    }
    let _ = fs::remove_file(&note);
    let on_drive = flushed(&mount);
    let mut unplug_ok = false;
    if ours {
        unplug_ok = util::run(&["umount", MOUNT_AT]).map(|o| o.code == 0).unwrap_or(false);
    }
    let (folder, note) = match r {
        Ok(x) if on_drive => x,
        Ok(_) => crate::bail!("{NOT_FINISHED}"),
        // The usual reason for a copy that stops: the drive was pulled out.
        Err(_) if pulled_out(&cfg.uuid, &cfg.luks_uuid) => crate::bail!("{} was unplugged before the copy was finished", cfg.name()),
        Err(e) => return Err(e),
    };
    Ok(Outcome { folder, note, unplug_ok })
}

fn tell(interactive: bool, words: &str) {
    if interactive {
        crate::window::doing(words);
    }
}

/// Should the hourly look start a backup?
pub fn due(cfg: &Config, now: i64) -> bool {
    // After a failure wait an hour before trying again, never a whole day.
    let waited = if cfg.last_try > cfg.last_ok { (now - cfg.last_try).abs() >= 3600 } else { true };
    // A time well ahead of the clock was written while the clock was wrong
    // (or it is wrong now): that must not put backups off for good.
    let since = now - cfg.last_ok;
    (since >= EVERY || since <= -EVERY) && waited
}

pub fn present(uuid: &str) -> bool {
    present_in(Path::new("/dev/disk/by-uuid"), uuid)
}

fn present_in(by_uuid: &Path, uuid: &str) -> bool {
    !uuid.is_empty() && uuid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && by_uuid.join(uuid).exists()
}

/// Was a drive that is being used pulled out? What is behind an opened lock
/// stays listed until the lock is closed, so there the lock itself is asked
/// for: it goes with the drive.
pub fn pulled_out(uuid: &str, luks_uuid: &str) -> bool {
    pulled_out_in(Path::new("/dev/disk/by-uuid"), uuid, luks_uuid)
}

fn pulled_out_in(by_uuid: &Path, uuid: &str, luks_uuid: &str) -> bool {
    !present_in(by_uuid, uuid) || (!luks_uuid.is_empty() && !present_in(by_uuid, luks_uuid))
}

/// A word that is different each time this drive is plugged in: its device
/// name and the number the kernel gives every drive as it appears. Empty
/// when the drive is not here. (5.52: the note about a locked backup drive is
/// said once per plug-in by this; before, it came back every hour.)
pub fn plug_mark(uuid: &str) -> String {
    plug_mark_in(Path::new("/dev/disk/by-uuid"), Path::new("/sys/class/block"), uuid)
}

fn plug_mark_in(by_uuid: &Path, sys_block: &Path, uuid: &str) -> String {
    if uuid.is_empty() || !uuid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return String::new();
    }
    let Ok(dev) = fs::canonicalize(by_uuid.join(uuid)) else { return String::new() };
    let name = dev.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // A part has no number of its own; the drive it is on (one folder up) has.
    let seq = fs::canonicalize(sys_block.join(&name))
        .ok()
        .and_then(|sys| util::read_opt(&sys.join("diskseq")).or_else(|| sys.parent().and_then(|p| util::read_opt(&p.join("diskseq")))))
        .unwrap_or_default();
    format!("{name} {}", seq.trim()).trim().to_string()
}

/// "today", "yesterday", "5 days ago".
pub fn ago(then: i64, now: i64) -> String {
    match (now - then).max(0) / 86_400 {
        0 if now - then < 3600 => "just now".to_string(),
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        n => format!("{n} days ago"),
    }
}

#[cfg(test)]
mod tests {
    fn partial_names(names: &[&str]) -> Vec<String> {
        let dir = std::env::temp_dir().join(format!("discovery-partial-{}-{:?}", std::process::id(), std::thread::current().id()));
        fs::create_dir(&dir).unwrap();
        for name in names {
            fs::create_dir(dir.join(name)).unwrap();
        }
        std::os::unix::fs::symlink(&dir, dir.join("2026-12-07_2146.part")).unwrap();
        let found = unfinished(&dir);
        fs::remove_dir_all(dir).unwrap();
        found
    }

    #[test]
    fn an_old_backup_loses_its_name_before_its_files() {
        let d = std::env::temp_dir().join(format!("discovery-let-go-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (a, b) = ("2026-11-20_0900", "2026-11-21_0900");
        for f in [a.to_string(), b.to_string(), format!("{a}.part")] {
            fs::create_dir_all(d.join(&f).join("al")).unwrap();
            fs::write(d.join(&f).join("al/letter.txt"), "dear").unwrap();
        }
        let_go(&d, a);
        assert_eq!(dated(&d), [b]);
        assert!(unfinished(&d).is_empty());
        // Cut short after the first half of it, it is an unfinished backup like any other.
        fs::rename(d.join(b), d.join(format!("{b}.part"))).unwrap();
        assert!(dated(&d).is_empty());
        assert_eq!(unfinished(&d), [format!("{b}.part")]);
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_locked_drive_that_was_pulled_out_is_gone() {
        let d = std::env::temp_dir().join(format!("discovery-pulled-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        for u in ["inner-1", "lock-1"] {
            fs::write(d.join(u), "").unwrap();
        }
        assert!(!pulled_out_in(&d, "inner-1", "lock-1"));
        assert!(!pulled_out_in(&d, "inner-1", ""));
        // Its opened lock is still listed after the drive went.
        fs::remove_file(d.join("lock-1")).unwrap();
        assert!(pulled_out_in(&d, "inner-1", "lock-1"));
        assert!(pulled_out_in(&d, "other", ""));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn audit_partial_names_only_match_our_two_formats() {
        assert_eq!(
            partial_names(&["2026-12-07_2145.part", "2026-12-07_2145.0.part", "2026-12-07_2145-notes.part"]),
            ["2026-12-07_2145.part", "2026-12-07_2145.0.part"]
        );
    }

    #[test]
    fn audit_ignore_unicode_partial_folder() {
        assert!(partial_names(&["2026-12-07_214é.part"]).is_empty());
    }

    /// A remembered key that stops working is replaced in its own slot, so
    /// the drive's slots never fill up (5.84). Needs cryptsetup; works on a
    /// plain file, no drive needed.
    #[test]
    fn a_remembered_key_that_stops_working_does_not_add_slots() {
        if !util::have("cryptsetup") {
            eprintln!("cryptsetup is missing; skipped");
            return;
        }
        let d = std::env::temp_dir().join(format!("discovery-luks-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let img = d.join("drive.img");
        let dev = util::path_str(&img).to_string();
        util::run_ok(&["truncate", "-s", "32M", &dev]).unwrap();
        util::run_env(&["cryptsetup", "luksFormat", "-q", "--type", "luks2", "--pbkdf", "pbkdf2", "--pbkdf-force-iterations", "1000", "--key-file=-", &dev], &[], Some(b"pw")).unwrap();
        let slots = || luks_json(&dev).unwrap()["keyslots"].as_object().unwrap().len();
        let key = d.join("drive.key");
        remember_on(&dev, &key, "pw").unwrap();
        assert_eq!(slots(), 2);
        remember_on(&dev, &key, "pw").unwrap();
        assert_eq!(slots(), 2, "a key that works is kept");
        for _ in 0..4 {
            // The key here no longer opens the drive (restored from an old copy, say).
            fs::remove_file(&key).unwrap();
            fs::write(&key, [7u8; 64]).unwrap();
            remember_on(&dev, &key, "pw").unwrap();
            assert_eq!(slots(), 2, "the stale key's slot was taken off");
            check_on(&dev, &Secret::Key(key.clone())).unwrap();
        }
        check_on(&dev, &Secret::Password("pw")).unwrap();
        assert!(remember_on(&dev, &d.join("other.key"), "wrong").is_err());
        assert_eq!(slots(), 2);
        let _ = fs::remove_dir_all(&d);
    }

    use super::*;

    const LSBLK: &str = r#"{"blockdevices":[
      {"path":"/dev/nvme0n1","kname":"nvme0n1","pkname":null,"uuid":null,"label":null,"fstype":null,"size":500107862016,"mountpoint":null,"type":"disk","model":"WD_BLACK SN770"},
      {"path":"/dev/nvme0n1p1","kname":"nvme0n1p1","pkname":"nvme0n1","uuid":"AAAA-BBBB","label":"DISCOVERY","fstype":"vfat","size":4294967296,"mountpoint":"/efi","type":"part","model":null},
      {"path":"/dev/nvme0n1p2","kname":"nvme0n1p2","pkname":"nvme0n1","uuid":"1111","label":"DiscoveryOS (locked)","fstype":"crypto_LUKS","size":400000000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/mapper/discovery","kname":"dm-0","pkname":"nvme0n1p2","uuid":"2222","label":"DiscoveryOS","fstype":"btrfs","size":400000000000,"mountpoint":"/","type":"crypt","model":null},
      {"path":"/dev/nvme0n1p3","kname":"nvme0n1p3","pkname":"nvme0n1","uuid":"3333","label":"Data","fstype":"ext4","size":90000000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/sda","kname":"sda","pkname":null,"uuid":null,"label":null,"fstype":null,"size":1000204886016,"mountpoint":null,"type":"disk","model":"Portable SSD T7 "},
      {"path":"/dev/sda1","kname":"sda1","pkname":"sda","uuid":"4444","label":"Backups","fstype":"ext4","size":1000203837440,"mountpoint":"/run/media/al/Backups","type":"part","model":null},
      {"path":"/dev/sdb","kname":"sdb","pkname":null,"uuid":null,"label":null,"fstype":null,"size":64000000000,"mountpoint":null,"type":"disk","model":"Ultra"},
      {"path":"/dev/sdb1","kname":"sdb1","pkname":"sdb","uuid":"5555-6666","label":"","fstype":"exfat","size":63999000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/sdc","kname":"sdc","pkname":null,"uuid":"2026-12-07-00","label":"DISCOVERY_INSTALL","fstype":"iso9660","size":4000000000,"mountpoint":null,"type":"disk","model":"Stick"},
      {"path":"/dev/sdd1","kname":"sdd1","pkname":"sdd","uuid":"7777","label":"Vault","fstype":"crypto_LUKS","size":500000000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/mapper/luks-7777","kname":"dm-1","pkname":"sdd1","uuid":"8888","label":"Vault","fstype":"btrfs","size":499000000000,"mountpoint":null,"type":"crypt","model":null},
      {"path":"/dev/sde","kname":"sde","pkname":null,"uuid":null,"label":null,"fstype":null,"size":256000000000,"mountpoint":null,"type":"disk","model":"Flash Drive"},
      {"path":"/dev/sde1","kname":"sde1","pkname":"sde","uuid":"AB12-CD34","label":"STICK-OPEN","fstype":"vfat","size":8000000000,"mountpoint":null,"type":"part","model":null,"partlabel":"STICK-OPEN"},
      {"path":"/dev/sde2","kname":"sde2","pkname":"sde","uuid":"9999","label":"","fstype":"crypto_LUKS","size":248000000000,"mountpoint":null,"type":"part","model":null,"partlabel":"STICK-CRYPT"},
      {"path":"/dev/sdf1","kname":"sdf1","pkname":"sdf","uuid":"tiny","label":"","fstype":"crypto_LUKS","size":1000000000,"mountpoint":null,"type":"part","model":null}
    ]}"#;

    fn system() -> Drives {
        Drives { disks: vec!["/dev/nvme0n1".into()], parts: vec!["/dev/nvme0n1p1".into(), "/dev/nvme0n1p2".into(), "/dev/dm-0".into()] }
    }

    #[test]
    fn a_running_backup_is_seen() {
        let base = std::env::temp_dir().join(format!("discovery-backup-busy-{}", std::process::id()));
        let l = Layout { top: base.join("top"), esp: base.join("efi"), state: base.join("state"), logdir: base.join("log"), run: base.join("run") };
        assert!(!busy(&l));
        let held = util::Lock::take(&l.run.join("backup.lock")).unwrap();
        // Seen wherever the kernel's list of locks names files as stat does
        // (see util::lock_held; always so in /run, where the real one is).
        let seen = busy(&l);
        drop(held);
        assert!(util::tests::gone_soon(|| !busy(&l)), "seen while it ran: {seen}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn file_history_is_told_which_snapshot_a_backup_copies_from() {
        let base = std::env::temp_dir().join(format!("discovery-backup-from-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let l = Layout { top: base.join("top"), esp: base.join("efi"), state: base.join("state"), logdir: base.join("log"), run: base.join("run") };
        let snap = l.home_history().join("20261210-090000");
        assert_eq!(copying_from(&l), None, "no backup, no note");
        let held = util::Lock::take(&l.run.join("backup.lock")).unwrap();
        assert_eq!(copying_from(&l), None, "a backup copying from the home folders themselves");
        fs::write(source_note(&l), util::path_str(&snap)).unwrap();
        // As in `a_running_backup_is_seen`: told wherever a held lock can be seen.
        if busy(&l) {
            assert_eq!(copying_from(&l), Some(snap.clone()));
            fs::write(source_note(&l), "/home").unwrap();
            assert_eq!(copying_from(&l), None, "only ever a file-history snapshot");
            fs::write(source_note(&l), util::path_str(&snap)).unwrap();
        }
        // The backup was stopped and left its note: it holds nothing back.
        drop(held);
        assert!(util::tests::gone_soon(|| copying_from(&l).is_none()));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn what_a_stopped_backup_left_open_is_closed_by_the_next() {
        let rows = format!(
            r#"{{"blockdevices":[
              {{"path":"/dev/sdd1","kname":"sdd1","pkname":"sdd","uuid":"7777","label":"","fstype":"crypto_LUKS","size":500000000000,"mountpoint":null,"type":"part","model":null}},
              {{"path":"/dev/mapper/{MAPPER}","kname":"dm-1","pkname":"sdd1","uuid":"8888","label":"Vault","fstype":"ext4","size":499000000000,"mountpoint":"{MOUNT_AT}","type":"crypt","model":null}},
              {{"path":"/dev/sde1","kname":"sde1","pkname":"sde","uuid":"4444","label":"Backups","fstype":"ext4","size":64000000000,"mountpoint":"/run/media/guest/Backups","type":"part","model":null}},
              {{"path":"/dev/mapper/luks-9999","kname":"dm-2","pkname":"sdf1","uuid":"5555","label":"Own","fstype":"ext4","size":64000000000,"mountpoint":null,"type":"crypt","model":null}}
            ]}}"#
        );
        let d = parse_drives(&rows, &system());
        let by = |uuid: &str| d.iter().find(|x| x.uuid == uuid).unwrap();
        // Unlocked and mounted by a backup that was stopped with Ctrl-C.
        assert!(our_lock(by("8888")) && our_mount(by("8888")));
        // Opened in Files by the person: theirs to close, never ours.
        assert!(!our_lock(by("4444")) && !our_mount(by("4444")));
        assert!(!our_lock(by("5555")) && !our_mount(by("5555")));
    }

    #[test]
    fn each_plug_in_has_its_own_mark() {
        let t = std::env::temp_dir().join(format!("discovery-plug-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let (dev, by, sys) = (t.join("dev"), t.join("dev/disk/by-uuid"), t.join("sys/class/block"));
        let drive = t.join("sys/devices/usb1/block/sde");
        fs::create_dir_all(&by).unwrap();
        fs::create_dir_all(&sys).unwrap();
        fs::create_dir_all(drive.join("sde2")).unwrap();
        fs::write(dev.join("sde2"), b"").unwrap();
        std::os::unix::fs::symlink("../../sde2", by.join("9999")).unwrap();
        std::os::unix::fs::symlink(drive.join("sde2"), sys.join("sde2")).unwrap();
        fs::write(drive.join("diskseq"), "7\n").unwrap();
        assert_eq!(plug_mark_in(&by, &sys, "9999"), "sde2 7");
        // Pulled out and plugged in again: same name, a new number.
        fs::write(drive.join("diskseq"), "12\n").unwrap();
        assert_eq!(plug_mark_in(&by, &sys, "9999"), "sde2 12");
        // A kernel without the number: the name alone, never nothing.
        fs::remove_file(drive.join("diskseq")).unwrap();
        assert_eq!(plug_mark_in(&by, &sys, "9999"), "sde2");
        assert_eq!(plug_mark_in(&by, &sys, "0000"), "", "not plugged in");
        assert_eq!(plug_mark_in(&by, &sys, "../9999"), "");
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn only_rows_that_could_hold_files_are_asked_directly() {
        let v: Value = serde_json::from_str(LSBLK).unwrap();
        assert!(unnoted(&v).is_empty(), "drives divided into partitions hold no file system themselves: {:?}", unnoted(&v));
        let fresh: Value = serde_json::from_str(
            r#"{"blockdevices":[
              {"path":"/dev/sda","kname":"sda","pkname":null,"fstype":null,"size":64000000000,"type":"disk"},
              {"path":"/dev/sda1","kname":"sda1","pkname":"sda","fstype":null,"size":"63000000000","type":"part"},
              {"path":"/dev/sdb","kname":"sdb","pkname":null,"fstype":null,"size":0,"type":"disk"},
              {"path":"/dev/loop3","kname":"loop3","pkname":null,"fstype":null,"size":"0","type":"loop"},
              {"path":"/dev/sdc","kname":"sdc","pkname":null,"fstype":null,"size":32000000000,"type":"disk"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(unnoted(&fresh), vec!["/dev/sda1", "/dev/sdc"], "a part plugged in this second and a drive with no parts; no empty slots");
    }

    #[test]
    fn offers_other_drives_only() {
        let d = parse_drives(LSBLK, &system());
        let ids: Vec<&str> = d.iter().map(|x| x.uuid.as_str()).collect();
        assert_eq!(ids, vec!["4444", "5555-6666", "8888", "AB12-CD34", "9999"], "nothing on the system's own drive, no installer stick, an open lock only through what is inside, nothing tiny");
        assert_eq!(d[0].model, "Portable SSD T7");
        assert_eq!(d[0].mountpoint.as_deref(), Some("/run/media/al/Backups"));
        assert!(!d[0].locked && d[2].locked, "the copy on Vault is behind its own lock");
        assert_eq!((d[2].luks_uuid.as_str(), d[2].closed), ("7777", false), "an open lock: the file system inside, with the lock's id");
        let stick = &d[4];
        assert!(stick.closed && stick.locked && stick.luks_uuid == "9999" && stick.fstype == "crypto_LUKS");
        assert_eq!(stick.name(), "STICK-CRYPT");
        assert!(stick.title().ends_with(", locked)"), "{}", stick.title());
        assert_eq!(d[0].luks_uuid, "");
        assert!(d[1].title().starts_with("Ultra ("));
        assert!(parse_drives("nonsense", &system()).is_empty());
    }

    #[test]
    fn dated_folders_thin_out_with_age() {
        assert!(is_stamp("2026-12-07_2145") && !is_stamp("latest") && !is_stamp("2026-12-07_2145.part") && !is_stamp("../../etc/passwd"));
        let mut names: Vec<String> = Vec::new();
        // Two a day for 20 days in December, one a day through November and October.
        for d in 1..=20 {
            names.push(format!("2026-12-{d:02}_0900"));
            names.push(format!("2026-12-{d:02}_1800"));
        }
        for d in 1..=30 {
            names.push(format!("2026-11-{d:02}_0900"));
            names.push(format!("2026-10-{d:02}_0900"));
        }
        names.push("latest".into());
        let gone = to_prune(&names);
        let kept: Vec<&String> = names.iter().filter(|n| is_stamp(n) && !gone.contains(n)).collect();
        assert_eq!(kept.len(), 16, "{kept:?}");
        assert!(kept.contains(&&"2026-12-20_1800".to_string()) && !kept.contains(&&"2026-12-20_0900".to_string()), "the newest of a day");
        assert!(kept.contains(&&"2026-12-07_1800".to_string()) && !kept.contains(&&"2026-12-06_1800".to_string()), "14 days");
        assert!(kept.contains(&&"2026-11-30_0900".to_string()) && kept.contains(&&"2026-10-30_0900".to_string()), "then one a month");
        assert!(!gone.contains(&"latest".to_string()));
        assert!(to_prune(&["2026-12-01_0900".to_string()]).is_empty(), "the only backup always stays");
    }

    #[test]
    fn rsync_is_told_the_right_things() {
        let a = rsync_args(true, "/run/discovery/top/@home-history/x", "/mnt/b/2026.part", Some("../2026-12-06_0900"), None, &["al/Videos/raw/".into()], &[], false);
        assert_eq!(a[0], "rsync");
        assert!(a.contains(&"-aHAX".to_string()) && a.contains(&"--link-dest=../2026-12-06_0900".to_string()));
        assert!(a.contains(&"--exclude=/*/.cache/".to_string()) && a.contains(&"--exclude=/al/Videos/raw/".to_string()));
        assert!(!a.iter().any(|x| x == "--delete"), "a fresh dated folder needs no deleting");
        assert_eq!(&a[a.len() - 2..], &["/run/discovery/top/@home-history/x/".to_string(), "/mnt/b/2026.part/".to_string()]);
        let b = rsync_args(false, "/home", "/mnt/b/latest", None, Some("/mnt/b/changed/2026-12-07_0900"), &[], &[], true);
        assert!(b.contains(&"-rt".to_string()) && b.contains(&"--delete".to_string()) && b.contains(&"--backup-dir=/mnt/b/changed/2026-12-07_0900".to_string()) && b.contains(&"--info=progress2".to_string()));
        assert!(!b.iter().any(|x| x.starts_with("-a")));
        // A left-out folder is a name, never a pattern: only that folder stays behind.
        let c = rsync_args(true, "/home", "/mnt/b/x.part", None, None, &["guest/Videos [raw]".into(), "guest/What now?".into(), "guest/a\\b".into(), "guest/a\\b*".into()], &[], false);
        for want in ["--exclude=/guest/Videos \\[raw]/", "--exclude=/guest/What now\\?/", "--exclude=/guest/a\\b/", "--exclude=/guest/a\\\\b\\*/"] {
            assert!(c.contains(&want.to_string()), "{want} in {c:?}");
        }
        assert!(c.contains(&"--exclude=/*/.cache/".to_string()), "the built-in ones stay patterns");
    }

    #[test]
    fn rsync_progress_is_told_in_plain_words() {
        let mut said = Vec::new();
        tell_progress(&b"\r      1,500,000  12%   95.30MB/s    0:00:12  \r  3,000,000,000  40%  800.00kB/s    0:10:12 (xfr#5, to-chk=169/396)\nskipping x\n"[..], |l| said.push(l));
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].starts_with("@progress \t") && said[0].ends_with(" copied so far, 95.30 MB a second"), "{said:?}");
        assert!(said[1].ends_with("800.00 kB a second"), "{said:?}");
    }

    #[test]
    fn rsync_endings_are_read_plainly() {
        assert_eq!(rsync_result(0, ""), Ok(String::new()));
        assert_eq!(rsync_result(24, "file has vanished"), Ok(String::new()));
        assert!(rsync_result(23, "rsync: [sender] read errors").unwrap().contains("could not be copied"));
        assert_eq!(rsync_result(11, "rsync: write failed: No space left on device (28)"), Err("the backup drive is full".to_string()));
        assert_eq!(rsync_result(23, "No space left on device"), Err("the backup drive is full".to_string()));
        assert_eq!(rsync_result(11, "No space left on device").unwrap_err(), FULL, "the words `copy` lets go of the oldest backup on");
        assert!(rsync_result(12, "").is_err());
        // Every file fails by itself on a drive that went read-only: that is not "some files".
        let ro = "rsync: [receiver] mkstemp \"/run/media/guest/USB/Discovery backup/pc/latest/guest/.a.txt.Xy12Zw\" failed: Read-only file system (30)\nrsync error: some files/attrs were not transferred (see previous errors) (code 23) at main.c(1338) [sender=3.4.1]";
        assert!(rsync_result(23, ro).unwrap_err().contains("only be read"));
        assert_eq!(rsync_result(0, ro), Ok(String::new()), "a clean ending stays one");
    }

    #[test]
    fn a_file_too_big_for_fat_does_not_end_the_backup() {
        let base = std::env::temp_dir().join(format!("discovery-backup-fat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, drive) = (base.join("home"), base.join("drive"));
        fs::create_dir_all(src.join("al/Videos")).unwrap();
        fs::create_dir_all(&drive).unwrap();
        fs::File::create(src.join("al/Videos/a film.mkv")).unwrap().set_len(FAT_MOST + 1).unwrap();
        fs::write(src.join("al/Videos/b.txt"), "after it").unwrap();
        let (folder, note) = copy(&src, &drive, "vfat", &[], &[], 1_800_000_000, false).unwrap();
        assert_eq!(fs::read_to_string(drive.join(&folder).join("al/Videos/b.txt")).unwrap(), "after it");
        assert!(!drive.join(&folder).join("al/Videos/a film.mkv").exists());
        assert!(note.contains("4 GB") && note.ends_with("so a film.mkv was not copied."), "{note}");
        assert!(!drive.join(&folder).parent().unwrap().join(".too-big").exists());
        // Without one there is nothing to say.
        fs::remove_file(src.join("al/Videos/a film.mkv")).unwrap();
        assert_eq!(copy(&src, &drive, "vfat", &[], &[], 1_800_000_600, false).unwrap().1, "");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn nothing_to_read_is_not_a_backup() {
        let base = std::env::temp_dir().join(format!("discovery-backup-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, drive) = (base.join("home"), base.join("drive"));
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&drive).unwrap();
        for (from, kind) in [(&src, "ext4"), (&src, "exfat"), (&base.join("not-there"), "exfat")] {
            let e = copy(from, &drive, kind, &[], &[], 1_800_000_000, false).unwrap_err();
            assert!(e.to_string().contains("could not be read"), "{e}");
        }
        assert!(fs::read_dir(&drive).unwrap().next().is_none(), "the drive is not touched");
        // The same look after the copy: a snapshot removed meanwhile.
        assert!(unreadable(&src) && unreadable(&base.join("not-there")));
        fs::create_dir_all(src.join("guest")).unwrap();
        assert!(!unreadable(&src));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copies_from_a_snapshot_only_while_it_is_recent() {
        let base = std::env::temp_dir().join(format!("discovery-backup-source-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (old, new) = (base.join("20261201-090000"), base.join("20261210-090000"));
        fs::create_dir_all(&old).unwrap();
        fs::create_dir_all(&new).unwrap();
        let now = 1_800_000_000;
        let home = PathBuf::from("/home");
        let snaps = vec![(now - 9 * 86_400, old.clone()), (now - 1800, new.clone())];
        assert_eq!(pick_source(&snaps, now), new, "the newest, taken within the hour");
        assert_eq!(pick_source(&snaps, now - 1805), new, "taken a moment after the backup began");
        // File history stood still for nine days (a nearly full drive): the
        // files as they are now are copied, not those of nine days ago.
        assert_eq!(pick_source(&snaps[..1], now), home);
        assert_eq!(pick_source(&snaps, now + 3 * 3600), home);
        assert_eq!(pick_source(&snaps, now - 86_400), home, "a clock set back: its age is not known");
        assert_eq!(pick_source(&[(now - 60, base.join("gone"))], now), home);
        assert_eq!(pick_source(&[], now), home);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_outcome_is_added_to_the_choices_as_they_are_now() {
        let base = std::env::temp_dir().join(format!("discovery-backup-outcome-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let l = Layout { top: base.join("top"), esp: base.join("efi"), state: base.join("state"), logdir: base.join("log"), run: base.join("run") };
        let began = Config { uuid: "4444".into(), label: "Backups".into(), ..Default::default() };
        save(&l, &began).unwrap();
        assert!(!busy(&l));
        // While the copy ran, a folder was left out.
        let mut meanwhile = began.clone();
        meanwhile.skip.push("guest/Videos/raw".into());
        save(&l, &meanwhile).unwrap();
        let ended = Config { last_ok: 1_800_000_000, last_try: 1_800_000_000, last_note: "note".into(), ..began.clone() };
        {
            let _held = util::Lock::take(&l.run.join("backup.lock")).unwrap();
            assert!(busy(&l));
            keep_outcome(&l, &ended);
        }
        let kept = load(&l).unwrap();
        assert_eq!(kept.skip, vec!["guest/Videos/raw".to_string()], "the folder stays left out");
        assert_eq!((kept.last_ok, kept.last_note.as_str()), (1_800_000_000, "note"));
        // Another drive was chosen meanwhile: its record is not touched.
        save(&l, &Config { uuid: "5555".into(), ..Default::default() }).unwrap();
        keep_outcome(&l, &ended);
        assert_eq!(load(&l).unwrap().last_ok, 0);
        // Backups were turned off meanwhile: they stay off.
        forget(&l);
        keep_outcome(&l, &ended);
        assert!(load(&l).is_none());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn due_once_a_day_and_patient_after_a_failure() {
        let now = 1_800_000_000;
        let never = Config { uuid: "x".into(), ..Default::default() };
        assert!(!plugged_in(&never));
        let old_file: Config = serde_json::from_str(r#"{"uuid":"x","label":"STICK-OLD","fstype":"ext4"}"#).unwrap();
        assert_eq!(old_file.luks_uuid, "", "a choice saved before 5.43 still reads");
        assert!(due(&never, now));
        let fresh = Config { uuid: "x".into(), last_ok: now - 3600, last_try: now - 3600, ..Default::default() };
        assert!(!due(&fresh, now));
        let old = Config { uuid: "x".into(), last_ok: now - 2 * 86_400, last_try: now - 2 * 86_400, ..Default::default() };
        assert!(due(&old, now));
        let just_failed = Config { uuid: "x".into(), last_ok: now - 2 * 86_400, last_try: now - 600, ..Default::default() };
        assert!(!due(&just_failed, now));
        // Times written while the clock was wrong must not stop backups for good.
        let years_ahead = Config { uuid: "x".into(), last_ok: now + 400 * 86_400, last_try: now + 400 * 86_400, ..Default::default() };
        assert!(due(&years_ahead, now));
        let an_hour_ahead = Config { uuid: "x".into(), last_ok: now + 3600, last_try: now + 3600, ..Default::default() };
        assert!(!due(&an_hour_ahead, now) && due(&an_hour_ahead, now + 3600 + EVERY));
        let failed_ahead = Config { uuid: "x".into(), last_ok: now - 2 * 86_400, last_try: now + 400 * 86_400, ..Default::default() };
        assert!(due(&failed_ahead, now));
        assert_eq!(ago(now - 100, now), "just now");
        assert_eq!(ago(now - 5 * 3600, now), "today");
        assert_eq!(ago(now - 30 * 3600, now), "yesterday");
        assert_eq!(ago(now - 5 * 86_400, now), "5 days ago");
    }

    #[test]
    fn keys_stay_in_their_folder() {
        let l = Layout { state: PathBuf::from("/var/lib/discovery"), ..Layout::from_env() };
        assert_eq!(key_path(&l, "9999-aaaa"), PathBuf::from("/var/lib/discovery/backup-keys/9999-aaaa.key"));
        assert_eq!(key_path(&l, "../../etc/x"), PathBuf::from("/var/lib/discovery/backup-keys/etcx.key"));
        assert!(!safe_id("../x") && !safe_id("") && safe_id("0f8e-11"));
        assert!(lock_dev("a b").is_err());
        assert!(!has_key(&l, "../x"));
    }

    #[test]
    fn only_the_chosen_folders_and_never_another_drive() {
        assert_eq!(Choice::default().folders, vec!["Documents", "Pictures", "Music"]);
        assert_eq!(Choice::default().words(), "Documents, Pictures and Music");
        assert_eq!(clean_folder("/Projects/site/"), Some("Projects/site".into()));
        for bad in ["", "..", "a/../b", "a\nb", "a//b", "./x"] {
            assert_eq!(clean_folder(bad), None, "{bad}");
        }
        let al = Choice { folders: vec!["Documents".into(), "Projects/site".into(), "BigDrive".into()], everything: false };
        let f = scope_filters(&[("al".into(), al.clone()), ("bo".into(), Choice { folders: vec![], everything: true }), ("../x".into(), Choice::default())]);
        assert_eq!(
            f,
            vec![
                "--include=/al/",
                "--include=/al/Documents/***",
                "--include=/al/Projects/",
                "--include=/al/Projects/site/***",
                "--include=/al/Projects/site",
                "--include=/al/BigDrive/***",
                "--include=/al/.local/",
                "--include=/al/.local/share/",
                "--include=/al/.local/share/discovery/",
                "--include=/al/.local/share/discovery/local-ai/***",
                "--include=/bo/***",
                "--exclude=*"
            ]
        );
        assert_eq!(scope_filters(&[]), vec!["--exclude=*"], "nobody chose anything: nothing is copied");

        if !util::have("rsync") {
            return;
        }
        let base = std::env::temp_dir().join(format!("discovery-backup-scope-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, drive, big) = (base.join("home"), base.join("drive"), base.join("bigdrive"));
        for d in ["al/Documents", "al/Videos", "al/Projects/site", "al/Projects/other", "al/.config"] {
            fs::create_dir_all(src.join(d)).unwrap();
        }
        fs::create_dir_all(&drive).unwrap();
        fs::create_dir_all(big.join("Films")).unwrap();
        fs::write(big.join("Films/huge.mkv"), "lots").unwrap();
        std::os::unix::fs::symlink(&big, src.join("al/BigDrive")).unwrap();
        for (f, t) in [("al/Documents/a.txt", "a"), ("al/Videos/v.mp4", "v"), ("al/Projects/site/i.html", "i"), ("al/Projects/other/o", "o"), ("al/.config/x", "x"), ("al/top.txt", "t")] {
            fs::write(src.join(f), t).unwrap();
        }
        let scope = scope_filters(&[("al".into(), al)]);
        let (folder, _) = copy(&src, &drive, "ext4", &[], &scope, 1_800_000_000, false).unwrap();
        let got = drive.join(folder).join("al");
        assert!(got.join("Documents/a.txt").exists() && got.join("Projects/site/i.html").exists());
        assert!(!got.join("Videos").exists() && !got.join("Projects/other").exists() && !got.join(".config").exists() && !got.join("top.txt").exists());
        assert!(fs::symlink_metadata(got.join("BigDrive")).is_err(), "a link to another drive is not followed, even when picked");
        // With the whole home folder, the link goes along as a link and the drive behind it stays behind.
        let (f2, _) = copy(&src, &drive, "ext4", &[], &scope_filters(&[("al".into(), Choice { folders: vec![], everything: true })]), 1_800_090_000, false).unwrap();
        let all = drive.join(f2).join("al");
        assert!(all.join("Videos/v.mp4").exists() && all.join("top.txt").exists());
        assert!(fs::symlink_metadata(all.join("BigDrive")).unwrap().file_type().is_symlink());
        assert!(!all.join("BigDrive").canonicalize().unwrap().starts_with(&drive), "nothing from the other drive was copied");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_folder_with_brackets_in_its_name_is_backed_up_and_protected() {
        let c = Choice { folders: vec!["Photos [2019]".into(), "a\\b".into(), "What? *now*/x\\y".into()], everything: false };
        let scope = scope_filters(&[("al".into(), c)]);
        if !util::have("rsync") {
            return;
        }
        let base = std::env::temp_dir().join(format!("discovery-backup-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, drive) = (base.join("home"), base.join("drive"));
        fs::create_dir_all(&drive).unwrap();
        for d in ["Photos [2019]", "Photos 2", "a\\b", "ab", "What? *now*/x\\y", "What? *now*/xy"] {
            fs::create_dir_all(src.join("al").join(d)).unwrap();
            fs::write(src.join("al").join(d).join("f"), "x").unwrap();
        }
        // A drive with one folder ("latest"), as FAT and exFAT ones have.
        let (folder, _) = copy(&src, &drive, "exfat", &[], &scope, 1_800_000_000, false).unwrap();
        let at = drive.join(FOLDER).join(host()).join("latest/al");
        assert!(at.is_dir(), "{folder}");
        for (d, there) in [("Photos [2019]", true), ("Photos 2", false), ("a\\b", true), ("ab", false), ("What? *now*/x\\y", true), ("What? *now*/xy", false)] {
            assert_eq!(at.join(d).join("f").exists(), there, "{d}");
        }
        // What did not fit on this computer stays on the drive.
        let keep = Keep { paths: vec!["al/Photos [2019]".into(), "al/a\\b".into()], ..Default::default() };
        for d in ["Photos [2019]", "a\\b", "What? *now*"] {
            fs::remove_dir_all(src.join("al").join(d)).unwrap();
        }
        copy_to(&src, &drive, &host(), "exfat", &[], &scope, 1_800_090_000, false, &keep).unwrap();
        for (d, there) in [("Photos [2019]", true), ("a\\b", true), ("What? *now*/x\\y", false)] {
            assert_eq!(at.join(d).join("f").exists(), there, "{d} after the next backup");
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn skip_entries_are_paths_under_home() {
        assert_eq!(skip_entry("Videos/raw", Path::new("/home/al")).as_deref(), Some("al/Videos/raw"));
        assert_eq!(skip_entry("/home/al/VMs/", Path::new("/")).as_deref(), Some("al/VMs"));
        assert_eq!(skip_entry("/etc", Path::new("/")), None);
        assert_eq!(skip_entry("/home", Path::new("/")), None);
    }

    #[test]
    fn a_second_backup_in_the_same_minute_never_loses_the_first() {
        let base = std::env::temp_dir().join(format!("discovery-backup-same-minute-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let root = base.join("root");
        let name = "2026-12-07_2145";
        fs::create_dir_all(root.join(name)).unwrap();
        fs::write(root.join(name).join("a.txt"), "first").unwrap();
        // The new copy cannot be put in place (it is not there): the first stays.
        assert!(put_in_place(&root.join("missing.part"), &root.join(name), true).is_err());
        assert_eq!(fs::read_to_string(root.join(name).join("a.txt")).unwrap(), "first");
        assert!(!root.join(format!("{name}{REPLACED}")).exists());
        // It can: the newer one takes the name and nothing is left aside.
        let part = root.join(format!("{name}.part"));
        fs::create_dir_all(&part).unwrap();
        fs::write(part.join("a.txt"), "second").unwrap();
        // A partially copied backup in the same minute is not a replacement
        // for the previous good one; hold on to both for the next attempt.
        assert!(put_in_place(&part, &root.join(name), false).is_err());
        assert_eq!(fs::read_to_string(root.join(name).join("a.txt")).unwrap(), "first");
        assert_eq!(fs::read_to_string(part.join("a.txt")).unwrap(), "second");
        put_in_place(&part, &root.join(name), true).unwrap();
        assert_eq!(fs::read_to_string(root.join(name).join("a.txt")).unwrap(), "second");
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        // Cut short half-way: the old one moved aside, the new one never got
        // its name. It comes back under its own name.
        fs::rename(root.join(name), root.join(format!("{name}{REPLACED}"))).unwrap();
        bring_back_replaced(&root);
        assert_eq!(fs::read_to_string(root.join(name).join("a.txt")).unwrap(), "second");
        // Both there: the one aside is the older and goes.
        fs::create_dir_all(root.join(format!("{name}{REPLACED}"))).unwrap();
        bring_back_replaced(&root);
        assert!(root.join(name).is_dir() && !root.join(format!("{name}{REPLACED}")).exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_copy_that_left_files_out_thins_out_nothing() {
        let base = std::env::temp_dir().join(format!("discovery-backup-partial-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        // Two backups on the same day and an unfinished one: normally the
        // older of the day and the unfinished one go.
        for n in ["2026-12-07_0900", "2026-12-07_2145", "2026-12-07_2200.part"] {
            fs::create_dir_all(base.join(n)).unwrap();
        }
        tidy(&base, "2026-12-07_2145", false, &Keep::default());
        assert!(base.join("2026-12-07_0900").is_dir() && base.join("2026-12-07_2200.part").is_dir(), "kept after a partial copy");
        tidy(&base, "2026-12-07_2145", true, &Keep::default());
        assert!(!base.join("2026-12-07_0900").exists() && !base.join("2026-12-07_2200.part").exists());
        assert!(base.join("2026-12-07_2145").is_dir());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copies_to_a_folder_twice_and_shares_what_did_not_change() {
        if !util::have("rsync") {
            return;
        }
        let base = std::env::temp_dir().join(format!("discovery-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, drive) = (base.join("home"), base.join("drive"));
        fs::create_dir_all(src.join("al/Documents")).unwrap();
        fs::create_dir_all(src.join("al/.cache/big")).unwrap();
        fs::create_dir_all(src.join("al/Videos/raw")).unwrap();
        fs::create_dir_all(src.join("al/Clips [raw]")).unwrap();
        fs::create_dir_all(src.join("al/Clips r")).unwrap();
        fs::write(src.join("al/Clips [raw]/clip"), "huge").unwrap();
        fs::write(src.join("al/Clips r/clip"), "kept").unwrap();
        fs::create_dir_all(&drive).unwrap();
        fs::write(src.join("al/Documents/a.txt"), "one").unwrap();
        fs::write(src.join("al/Documents/b.txt"), "stays").unwrap();
        fs::write(src.join("al/.cache/big/x"), "cache").unwrap();
        fs::write(src.join("al/Videos/raw/clip"), "huge").unwrap();
        let skip = vec!["al/Videos/raw".to_string(), "al/Clips [raw]".to_string()];
        let t0 = 1_800_000_000;
        let (folder, note) = copy(&src, &drive, "ext4", &skip, &[], t0, false).unwrap();
        assert!(note.is_empty(), "{note}");
        let first = drive.join(&folder);
        assert!(!first.join("al/Clips [raw]").exists() && first.join("al/Clips r/clip").exists(), "a left-out folder with [ ] in its name: that one, and only that one");
        assert_eq!(fs::read_to_string(first.join("al/Documents/a.txt")).unwrap(), "one");
        assert!(!first.join("al/.cache").exists() && !first.join("al/Videos/raw").exists(), "caches and skipped folders stay behind");
        // A day later one file changed and one was deleted.
        fs::write(src.join("al/Documents/a.txt"), "two!").unwrap();
        fs::remove_file(src.join("al/Documents/b.txt")).unwrap();
        let (folder2, _) = copy(&src, &drive, "ext4", &skip, &[], t0 + 86_400, false).unwrap();
        let second = drive.join(&folder2);
        assert_ne!(first, second);
        assert_eq!(fs::read_to_string(second.join("al/Documents/a.txt")).unwrap(), "two!");
        assert_eq!(fs::read_to_string(first.join("al/Documents/a.txt")).unwrap(), "one", "the earlier backup is untouched");
        assert!(first.join("al/Documents/b.txt").exists() && !second.join("al/Documents/b.txt").exists());
        assert_eq!(fs::read_link(drive.join(FOLDER).join(host()).join("latest")).unwrap(), PathBuf::from(stamp(t0 + 86_400)));
        // A backup that was cut short (the drive pulled out) left its folder behind:
        // the next one links in what was already copied and tidies up.
        let root = drive.join(FOLDER).join(host());
        let cut = root.join(format!("{}.part", stamp(t0 + 2 * 86_400)));
        fs::create_dir_all(cut.join("al/Documents")).unwrap();
        fs::write(src.join("al/Documents/new.bin"), vec![7u8; 4096]).unwrap();
        let st = std::process::Command::new("rsync").args(["-aHAX"]).arg(src.join("al/Documents/new.bin")).arg(cut.join("al/Documents/")).status().unwrap();
        assert!(st.success());
        fs::write(cut.join("al/Documents/gone-since.txt"), "deleted before the next backup").unwrap();
        fs::create_dir_all(root.join(format!("{}.part", stamp(t0 + 86_400 + 60)))).unwrap();
        fs::create_dir_all(root.join(format!("{}.part", stamp(t0 + 86_400 + 120)))).unwrap();
        let (folder3, _) = copy(&src, &drive, "ext4", &skip, &[], t0 + 3 * 86_400, false).unwrap();
        let third = drive.join(&folder3);
        use std::os::unix::fs::MetadataExt as _;
        assert_eq!(fs::read(third.join("al/Documents/new.bin")).unwrap(), vec![7u8; 4096]);
        assert!(!third.join("al/Documents/gone-since.txt").exists(), "only what is in the home folder now");
        assert_eq!(fs::metadata(third.join("al/Documents/a.txt")).unwrap().ino(), fs::metadata(second.join("al/Documents/a.txt")).unwrap().ino(), "unchanged files are still shared with the backup before");
        assert!(unfinished(&root).is_empty(), "the unfinished folders are gone once a backup finishes");
        assert!(second.is_dir() && first.is_dir());
        // The clock has gone back two minutes since the last one (same day,
        // earlier name): the backup just made is never the one thinned out.
        let (folder4, _) = copy(&src, &drive, "ext4", &skip, &[], t0 + 3 * 86_400 - 120, false).unwrap();
        assert!(drive.join(&folder4).is_dir(), "the backup just made is never the one thinned out");
        assert_eq!(fs::read_link(root.join("latest")).unwrap(), PathBuf::from(stamp(t0 + 3 * 86_400 - 120)));
        // Again in that same minute: the newer copy takes the name, and the
        // one it replaces is gone only once it is in place.
        fs::write(src.join("al/Documents/a.txt"), "same minute").unwrap();
        let (folder5, _) = copy(&src, &drive, "ext4", &skip, &[], t0 + 3 * 86_400 - 120, false).unwrap();
        assert_eq!(folder5, folder4);
        assert_eq!(fs::read_to_string(drive.join(&folder5).join("al/Documents/a.txt")).unwrap(), "same minute");
        assert!(fs::read_dir(&root).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(REPLACED)));
        fs::write(src.join("al/Documents/a.txt"), "two!").unwrap();
        // The other kind of drive: one folder, and what changed is set aside.
        let plain = base.join("plain");
        fs::create_dir_all(&plain).unwrap();
        copy(&src, &plain, "exfat", &skip, &[], t0, false).unwrap();
        fs::write(src.join("al/Documents/a.txt"), "three").unwrap();
        let (f3, _) = copy(&src, &plain, "exfat", &skip, &[], t0 + 86_400, false).unwrap();
        assert!(f3.ends_with("/latest"));
        let root = plain.join(FOLDER).join(host());
        assert_eq!(fs::read_to_string(root.join("latest/al/Documents/a.txt")).unwrap(), "three");
        assert_eq!(fs::read_to_string(root.join("changed").join(stamp(t0 + 86_400)).join("al/Documents/a.txt")).unwrap(), "two!");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn what_this_computer_does_not_have_stays_in_the_backup() {
        let base = std::env::temp_dir().join(format!("discovery-keep-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let put = |p: PathBuf| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "x").unwrap();
        };
        let (homes, drive) = (base.join("homes"), base.join("drive"));
        put(homes.join("bea/Documents/a"));
        let choice = |f: &[&str]| vec![("bea".to_string(), Choice { everything: false, folders: f.iter().map(|x| x.to_string()).collect(), ..Default::default() })];
        let keep = Keep { stamp: String::new(), paths: vec!["bea/Videos".into()], renamed: Some(("al".into(), "bea".into())) };
        // One folder: the account that has a new name, one that is not here,
        // and folders that did not fit.
        let latest = drive.join(FOLDER).join("study/latest");
        for f in ["al/Documents/a", "al/Videos/v", "al/Documents/gone", "cy/Music/m"] {
            put(latest.join(f));
        }
        copy_to(&homes, &drive, "study", "vfat", &[], &scope_filters(&choice(&["Documents"])), 1_800_000_000, false, &keep).unwrap();
        for (f, there) in [("bea/Documents/a", true), ("bea/Videos/v", true), ("cy/Music/m", true), ("bea/Documents/gone", false), ("al", false)] {
            assert_eq!(latest.join(f).exists(), there, "{f}");
        }
        // Dated ones: the last with someone's files is never tidied away.
        let root = drive.join(FOLDER).join("den");
        for f in ["2026-12-07_0900/cy/Music/m", "2026-12-07_1000/bea/a", "2026-12-07_1100/bea/a", "2026-12-07_1200/bea/a"] {
            put(root.join(f));
        }
        tidy(&root, "2026-12-07_1200", true, &Keep { stamp: "2026-12-07_1000".into(), ..Default::default() });
        assert_eq!(dated(&root), ["2026-12-07_0900", "2026-12-07_1000", "2026-12-07_1200"]);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_timestamp_collision_cannot_replace_protected_history() {
        if !util::have("rsync") { return; }
        let base = std::env::temp_dir().join(format!("discovery-backup-protected-collision-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (homes, drive) = (base.join("homes"), base.join("drive"));
        let put = |p: PathBuf| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, "keep me").unwrap();
        };
        put(homes.join("bea/Documents/current"));
        let t = 1_800_000_000;
        let name = stamp(t);
        for (folder, keep, old_file) in [
            ("restored", Keep { stamp: name.clone(), paths: vec!["bea/Videos".into()], ..Default::default() }, "bea/Videos/archive"),
            ("missing-account", Keep::default(), "cy/Documents/archive"),
        ] {
            let root = drive.join(FOLDER).join(folder);
            let old = root.join(&name).join(old_file);
            put(old.clone());
            std::os::unix::fs::symlink(&name, root.join("latest")).unwrap();
            assert!(copy_to(&homes, &drive, folder, "ext4", &[], &[], t, false, &keep).is_err());
            assert_eq!(fs::read_to_string(&old).unwrap(), "keep me");
            assert_eq!(fs::read_link(root.join("latest")).unwrap(), PathBuf::from(&name));
            // In the next minute the new copy gets its own name and past data stays.
            let (new, _) = copy_to(&homes, &drive, folder, "ext4", &[], &[], t + 60, false, &keep).unwrap();
            assert!(drive.join(new).join("bea/Documents/current").is_file());
            assert_eq!(fs::read_to_string(&old).unwrap(), "keep me");
        }
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn nothing_is_written_through_a_link_on_the_drive() {
        let base = std::env::temp_dir().join(format!("discovery-drive-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (homes, other) = (base.join("homes"), base.join("other"));
        fs::create_dir_all(homes.join("al/Documents")).unwrap();
        fs::write(homes.join("al/Documents/a"), "a").unwrap();
        fs::create_dir_all(other.join("al")).unwrap();
        fs::write(other.join("al/mine"), "mine").unwrap();
        for (n, (at, kind)) in [(FOLDER.to_string(), "ext4"), (format!("{FOLDER}/study"), "ext4"), (format!("{FOLDER}/study/latest"), "ntfs"), (format!("{FOLDER}/study/changed"), "ntfs")].into_iter().enumerate() {
            let drive = base.join(format!("drive{n}"));
            let link = drive.join(&at);
            fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&other, &link).unwrap();
            let e = copy_to(&homes, &drive, "study", kind, &[], &[], 1_800_000_000, false, &Keep::default()).unwrap_err();
            assert!(e.to_string().contains(&at) && e.to_string().contains("is a link"), "{e}");
            assert_eq!(fs::read_dir(&other).unwrap().count(), 1, "{at}");
            assert_eq!(fs::read_to_string(other.join("al/mine")).unwrap(), "mine");
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_choice_is_read_through_a_link_but_never_waited_for() {
        let home = std::env::temp_dir().join(format!("discovery-choice-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join("dotfiles")).unwrap();
        let mine = Choice { folders: vec!["Videos".into()], everything: false };
        fs::create_dir_all(Choice::file(&home).parent().unwrap()).unwrap();
        fs::write(home.join("dotfiles/b.json"), serde_json::to_string(&mine).unwrap()).unwrap();
        std::os::unix::fs::symlink(home.join("dotfiles/b.json"), Choice::file(&home)).unwrap();
        assert_eq!(Choice::for_home(&home), mine);
        fs::remove_file(Choice::file(&home)).unwrap();
        assert!(util::run(&["mkfifo", util::path_str(&Choice::file(&home))]).unwrap().code == 0);
        assert_eq!(Choice::for_home(&home), Choice::default());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_damaged_note_of_the_drive_still_names_it() {
        let root = std::env::temp_dir().join(format!("discovery-drive-damaged-{}", std::process::id()));
        let l = Layout { state: root.clone(), ..Layout::from_env() };
        fs::create_dir_all(&root).unwrap();
        assert!(load(&l).is_none() && !lost(&l));
        fs::write(file(&l), "{\"uuid\": \"1234-ABCD\", \"label\": \"Copies\", \"skip\": [\"al/raw\"], \"last_ok\": \"x\", \"folder\": \"pc\"}").unwrap();
        let c = load(&l).unwrap();
        assert_eq!((c.uuid.as_str(), c.label.as_str(), c.folder.as_str(), c.skip.len(), c.last_ok), ("1234-ABCD", "Copies", "pc", 1, 0));
        fs::write(file(&l), "{\"uuid\": \"1234-ABCD\", \"label\": \"Cop").unwrap();
        assert_eq!(load(&l).unwrap().uuid, "1234-ABCD");
        fs::write(file(&l), "").unwrap();
        assert!(load(&l).is_none() && lost(&l));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_damaged_choice_still_copies_the_folders_it_names() {
        let home = std::env::temp_dir().join(format!("discovery-choice-damaged-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        Choice::change(&home, |c| c.folders.push("Recipes".into())).unwrap();
        // Two windows, each with the other's folder unseen.
        std::thread::scope(|t| {
            for i in 0..10 {
                let h = &home;
                t.spawn(move || Choice::change(h, |c| c.folders.push(format!("F{i}"))).unwrap());
            }
        });
        let all = Choice::for_home(&home).folders;
        assert_eq!(all.len(), DEFAULT_FOLDERS.len() + 11);
        for bad in ["{\"folders\": [\"Recipes\", 5], \"everything\": false}", "{\"folders\": [\"Recipes\"], \"everything\": fa"] {
            fs::write(Choice::file(&home), bad).unwrap();
            let c = Choice::for_home(&home);
            assert!(c.folders.contains(&"Recipes".to_string()) && c.folders.contains(&"Documents".to_string()), "{bad}: {c:?}");
        }
        fs::write(Choice::file(&home), "{\"folders\": 3, \"everything\": true}").unwrap();
        assert!(Choice::for_home(&home).everything);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn two_computers_with_one_name_have_two_folders() {
        let base = std::env::temp_dir().join(format!("discovery-folders-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("study")).unwrap();
        let (a, b) = ("a".repeat(32), "b".repeat(32));
        assert_eq!(folder_for(&base, "study", &a, None), "study", "made by an older build");
        let about = crate::about::About { version: crate::about::VERSION, id: a.clone(), ..Default::default() };
        fs::write(base.join("study").join(crate::about::FILE), serde_json::to_string(&about).unwrap()).unwrap();
        assert_eq!(folder_for(&base, "study", &a, None), "study");
        assert_eq!(folder_for(&base, "study", &b, None), "study-2");
        assert_eq!(folder_for(&base, "study", &b, Some(&a)), "study", "brought back from it");
        let _ = fs::remove_dir_all(&base);
    }
}
