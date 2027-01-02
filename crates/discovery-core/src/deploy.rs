//! System versions: listing them, preparing an update in a new one, switching
//! to it at shutdown, going back, and cleaning up.

use crate::etcmerge;
use crate::layout::{self, Layout, ENTRY_PREFIX, KEEP_OTHERS, TRIES, UKI_IN_ROOT};
use crate::util::{self, Context, Day, Error, Result};
use crate::{bail, bootcfg, progress, secure};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const ARCHIVE: &str = "https://archive.archlinux.org/repos";
/// Updates use packages this many days old, so early breakage is caught by others first.
pub const DELAY_DAYS: i64 = 3;

// ------------------------------------------------------------------ records

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    pub created: i64,
    /// The package date this version uses, "YYYY/MM/DD".
    pub pin: String,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub origin: String,
}

/// A version that is kept no matter how many newer ones arrive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin {
    pub id: String,
    /// "original" (as installed), "checkpoint" (chosen automatically) or "manual".
    pub kind: String,
    #[serde(default)]
    pub label: String,
    pub time: i64,
}

impl Pin {
    /// How the pin is shown to the person.
    pub fn title(&self) -> String {
        match self.kind.as_str() {
            "original" => "Original".to_string(),
            "checkpoint" => "Checkpoint".to_string(),
            _ if self.label.is_empty() => "Pinned".to_string(),
            _ => format!("Pinned: {}", self.label),
        }
    }
}

/// A version has to have been in use, without being gone back from, for
/// this long before it can become the checkpoint.
pub const CHECKPOINT_PROVEN_DAYS: i64 = 14;
/// The checkpoint moves forward about this often.
pub const CHECKPOINT_EVERY_DAYS: i64 = 30;

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub versions: Vec<Meta>,
    /// A prepared update waiting for the next shutdown.
    #[serde(default)]
    pub staged: Option<String>,
    /// A version that is being made or being taken away. After a power cut in
    /// the middle it is half a system: the clean-up removes it, and Repair on
    /// the USB stick never takes it for the one to start.
    #[serde(default)]
    pub unfinished: Option<String>,
    /// Set by "go back": the version the boot loader was told to start.
    #[serde(default)]
    pub chosen: Option<String>,
    /// Versions the person went back from. Removed at the next clean-up.
    #[serde(default)]
    pub rejected: Vec<String>,
    /// Updates that did not start and were abandoned by the boot loader.
    #[serde(default)]
    pub failed: Vec<String>,
    /// The package date of each update that did not start, so the weekly
    /// background update does not prepare the same packages again.
    #[serde(default)]
    pub failed_pins: std::collections::BTreeMap<String, String>,
    /// The failed update the person has already seen and answered.
    #[serde(default)]
    pub rollback_ack: Option<String>,
    /// Versions kept for good: the original, a checkpoint, and any pinned by hand.
    #[serde(default)]
    pub pins: Vec<Pin>,
    /// When each version first started properly.
    #[serde(default)]
    pub proven: std::collections::BTreeMap<String, i64>,
}

impl State {
    /// For showing things only: a missing or unreadable record reads as empty.
    pub fn load(l: &Layout) -> State {
        Self::read(l).unwrap_or_default()
    }
    /// For anything that changes or removes versions. Only a record that never
    /// existed counts as empty: an empty one would make pinned versions look
    /// disposable. One that is damaged (a power cut, a bad spot on the drive)
    /// is read from its copy, and with that gone too it is made again from
    /// what is on the drive. Until 5.179 it stopped the work instead, and the
    /// computer never got another update.
    pub fn read(l: &Layout) -> Result<State> {
        let path = l.state_file();
        let why = match fs::read(&path) {
            Ok(text) => match serde_json::from_slice(&text) {
                Ok(st) => return Ok(st),
                Err(e) => format!("is damaged: {e}"),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "is missing".to_string(),
            Err(e) if e.raw_os_error() == Some(libc::EIO) => format!("cannot be read: {e}"),
            Err(e) => return Err(Error(format!("could not read {}: {e}", path.display()))),
        };
        if let Some(st) = fs::read(l.state_copy()).ok().and_then(|t| serde_json::from_slice::<State>(&t).ok()) {
            util::log(&format!("the record of system versions {why}; its copy is used"));
            return Ok(st);
        }
        if why == "is missing" {
            return Ok(State::default());
        }
        let Some(st) = Self::from_drive(l) else {
            return Err(Error(format!("the record of system versions ({}) {why}. Nothing was changed.", path.display())));
        };
        util::log(&format!("the record of system versions {why}; it was made again from the versions on the drive"));
        Ok(st)
    }
    /// The record as far as the drive itself tells it. Which versions were
    /// kept for good it does not say, so every one a clean-up would take is
    /// kept: one too many can still be let go of, one too few is lost.
    fn from_drive(l: &Layout) -> Option<State> {
        let ids = list_ids(l);
        let ents = entries(l);
        // (None: the drive is not open here, and every version would look gone.)
        let first = ids.first()?.clone();
        let good: Vec<&String> = ids.iter().filter(|id| ents.iter().any(|e| &e.id == *id && !e.staged && !e.failed())).collect();
        // The running one and the newest others are not taken anyway, and
        // the oldest is most likely the one that was installed.
        let now = clock();
        let pins = good
            .iter()
            .enumerate()
            .filter(|(i, id)| ***id == first || i + KEEP_OTHERS + 1 < good.len())
            .map(|(_, id)| Pin { id: id.to_string(), kind: if **id == first { "original" } else { "manual" }.into(), label: String::new(), time: now })
            .collect();
        let versions = ids
            .iter()
            .map(|id| Meta { id: id.clone(), created: id_unix(id), pin: read_pin(&l.version_root(id)).map(|d| d.slash()).unwrap_or_default(), parent: None, origin: String::new() })
            .collect();
        Some(State { versions, pins, ..State::default() })
    }
    pub fn save(&self, l: &Layout) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        util::write_atomic(&l.state_file(), text.as_bytes(), 0o644)?;
        // Written after the record itself is whole, so one of the two always is.
        let _ = util::write_atomic(&l.state_copy(), text.as_bytes(), 0o644);
        Ok(())
    }
    pub fn meta(&self, id: &str) -> Option<&Meta> {
        self.versions.iter().find(|m| m.id == id)
    }
    pub fn pin_of(&self, id: &str) -> Option<&Pin> {
        self.pins.iter().find(|p| p.id == id)
    }
}

// ------------------------------------------------------------------ ids

/// Version names sort by time: 20261203.141502 (UTC).
pub fn new_id() -> String {
    util::fmt_time(util::now_unix(), "%Y%m%d.%H%M%S", false)
}

/// A name for a version made now. The boot loader starts the newest name:
/// with a clock that was set back (an empty clock battery after a power cut)
/// the update would come after the version it was made from, or a newer one
/// that is kept, and never start. So it is after every other one there is.
fn next_id(l: &Layout, booted: &str, now: i64) -> String {
    let newest = list_ids(l).into_iter().chain([booted.to_string()]).filter(|id| valid_id(id)).max();
    id_after(newest.as_deref().unwrap_or(booted), now)
}

fn id_after(running: &str, now: i64) -> String {
    let after = if valid_id(running) { id_unix(running) + 1 } else { 0 };
    util::fmt_time(now.max(after), "%Y%m%d.%H%M%S", false)
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 15
        && id.as_bytes()[8] == b'.'
        && id.bytes().enumerate().all(|(i, b)| if i == 8 { b == b'.' } else { b.is_ascii_digit() })
}

/// A readable date for a version name, in the computer's time zone.
pub fn id_when(id: &str) -> String {
    if !valid_id(id) {
        return id.to_string();
    }
    util::fmt_time(id_unix(id), "%-d %b %Y, %H:%M", true)
}

/// The moment a (valid) version name stands for.
pub(crate) fn id_unix(id: &str) -> i64 {
    let n = |a: usize, b: usize| id[a..b].parse::<i64>().unwrap_or(0);
    let day = Day { y: n(0, 4) as i32, m: n(4, 6) as u32, d: n(6, 8) as u32 };
    day.to_days() * 86_400 + n(9, 11) * 3600 + n(11, 13) * 60 + n(13, 15)
}

// ------------------------------------------------------------------ the running system

fn root_mount() -> Result<(String, String)> {
    let text = fs::read_to_string("/proc/self/mountinfo")?;
    // Fields: id parent major:minor root mountpoint options ... - fstype source superopts
    let mut found = None;
    for line in text.lines() {
        let (left, right) = match line.split_once(" - ") {
            Some(x) => x,
            None => continue,
        };
        let f: Vec<&str> = left.split(' ').collect();
        if f.len() > 4 && f[4] == "/" {
            let r: Vec<&str> = right.split(' ').collect();
            if r.len() >= 2 {
                found = Some((f[3].to_string(), r[1].to_string()));
            }
        }
    }
    found.ok_or_else(|| Error("could not find the root filesystem".into()))
}

/// The version the computer is running right now.
pub fn booted_id() -> Result<String> {
    if let Ok(id) = std::env::var("DISCOVERY_BOOTED") {
        return Ok(id);
    }
    let (subvol, _) = root_mount()?;
    let id = subvol.strip_prefix("/@sys/").unwrap_or("");
    if !valid_id(id) {
        bail!("this does not look like an installed DiscoveryOS (the system runs from '{subvol}')");
    }
    Ok(id.to_string())
}

/// Make the whole filesystem reachable at `l.top`.
pub fn ensure_top(l: &Layout) -> Result<()> {
    if layout::scratch_mode() || util::is_mountpoint(&l.top) {
        return Ok(());
    }
    fs::create_dir_all(&l.top)?;
    let (_, source) = root_mount()?;
    util::run_ok(&["mount", "-o", "subvolid=5,noatime", &source, util::path_str(&l.top)])
        .ctx("could not open the system drive")?;
    Ok(())
}

/// The boot partition must really be mounted, or startup images would land
/// in an ordinary folder that the boot loader never sees.
pub fn ensure_esp(l: &Layout) -> Result<()> {
    if layout::scratch_mode() || util::is_mountpoint(&l.esp) {
        return Ok(());
    }
    let _ = util::run(&["mount", util::path_str(&l.esp)]);
    if !util::is_mountpoint(&l.esp) {
        bail!("the boot partition is not mounted at {}", l.esp.display());
    }
    Ok(())
}

pub fn list_ids(l: &Layout) -> Vec<String> {
    read_ids(l).unwrap_or_default()
}

/// A complete version inventory, distinct from an unreadable one.
fn read_ids(l: &Layout) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    for e in fs::read_dir(l.sys_dir())? {
        let e = e?;
        if let Ok(name) = e.file_name().into_string() {
            if valid_id(&name) {
                ids.push(name);
            }
        }
    }
    ids.sort();
    Ok(ids)
}

// ------------------------------------------------------------------ boot entries

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub file: PathBuf,
    /// Remaining start attempts while a version is still unproven.
    pub tries_left: Option<u32>,
    pub staged: bool,
}

impl Entry {
    pub fn failed(&self) -> bool {
        self.tries_left == Some(0)
    }
}

pub fn parse_entry_name(name: &str) -> Option<(String, Option<u32>, bool)> {
    let rest = name.strip_prefix(ENTRY_PREFIX)?;
    let (rest, staged) = match rest.strip_suffix(".staged") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    let stem = rest.strip_suffix(".efi")?;
    let (id, tries) = match stem.split_once('+') {
        Some((id, counters)) => {
            let left = counters.split('-').next()?.parse::<u32>().ok()?;
            (id, Some(left))
        }
        None => (stem, None),
    };
    if !valid_id(id) {
        return None;
    }
    Some((id.to_string(), tries, staged))
}

pub fn entries(l: &Layout) -> Vec<Entry> {
    read_entries(l).unwrap_or_default()
}

/// The boot entries, or an error when the boot partition cannot be listed.
pub fn read_entries(l: &Layout) -> Result<Vec<Entry>> {
    let dir = l.entries_dir();
    let rd = fs::read_dir(&dir).map_err(|e| Error(format!("could not list the startup entries in {}: {e}", dir.display())))?;
    let mut v = Vec::new();
    for e in rd {
        // A partial directory read is not an inventory of every entry.
        let e = e.map_err(|e| Error(format!("could not fully list the startup entries in {}: {e}", dir.display())))?;
        let Ok(name) = e.file_name().into_string() else { continue };
        let Some((id, tries_left, staged)) = parse_entry_name(&name) else { continue };
        // A verified directory may obstruct an update, but is not a boot
        // image. Don't let it masquerade as a startable recovery version.
        let kind = e.file_type().map_err(|e| Error(format!("could not inspect a startup entry in {}: {e}", dir.display())))?;
        if kind.is_dir() { continue; }
        v.push(Entry { id, file: e.path(), tries_left, staged });
    }
    v.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(v)
}

/// Marks a version as one whose tries are used up, the way the boot loader
/// does: it is never picked again, the next start takes the newest good one,
/// and from there on everything goes as after an update that did not start.
/// False: there is no other version that counts as good.
pub fn write_off(l: &Layout, id: &str) -> Result<bool> {
    let ents = read_entries(l)?;
    if !ents.iter().any(|e| e.id.as_str() < id && !e.staged && e.tries_left.is_none() && l.version_root(&e.id).is_dir()) {
        return Ok(false);
    }
    for e in ents.iter().filter(|e| e.id == id && !e.staged) {
        fs::rename(&e.file, l.entries_dir().join(format!("{ENTRY_PREFIX}{id}+0-3.efi"))).ctx("could not write this version off")?;
    }
    let _ = util::run(&["sync", "-f", util::path_str(&l.entries_dir())]);
    Ok(true)
}

/// A whole startup image, as far as its first page and its length tell.
fn whole_image(file: &Path, at_least: u64) -> bool {
    use std::io::Read;
    let mut b = Vec::new();
    let Ok(f) = fs::File::open(file) else { return false };
    if f.metadata().map(|m| m.len()).unwrap_or(0) < at_least || f.take(4096).read_to_end(&mut b).is_err() || b.len() < 64 || !b.starts_with(b"MZ") {
        return false;
    }
    let at = u32::from_le_bytes([b[60], b[61], b[62], b[63]]) as usize;
    b.get(at..at + 4) == Some(b"PE\0\0")
}

/// Puts startup images that are damaged on the startup partition back from
/// the copy each version carries. The boot loader leaves out a file it can't
/// read and says nothing: an update never started, without a word, and an
/// earlier version was not there on the day it was needed (5.179).
pub fn mend_images(l: &Layout) -> Result<Vec<String>> {
    let mut mended = Vec::new();
    for e in read_entries(l)?.into_iter().filter(|e| !e.staged && !e.failed()) {
        let own = l.version_root(&e.id).join(UKI_IN_ROOT);
        let len = fs::metadata(&own).map(|m| m.len()).unwrap_or(0);
        if whole_image(&e.file, len) {
            continue;
        }
        if !whole_image(&own, 1) {
            util::log(&format!("the startup image of {} is damaged and there is no good copy of it", e.id));
            continue;
        }
        let tmp = l.entries_dir().join(format!(".{ENTRY_PREFIX}{}.efi.new", e.id));
        util::copy_flush_rename(&own, &tmp)?;
        if secure::keys_exist() {
            if let Err(why) = secure::sign(&tmp) {
                let _ = fs::remove_file(&tmp);
                return Err(why);
            }
        }
        util::move_into_place(&tmp, &e.file)?;
        util::log(&format!("the startup image of {} was damaged and was put back", e.id));
        mended.push(e.id);
    }
    Ok(mended)
}

/// The boot loader can start this version. A version whose only entry is a
/// waiting one (".staged") cannot be started; unless it is the update that
/// is waiting, it is what a preparation that was cut short left behind.
fn startable(ents: &[Entry], id: &str) -> bool {
    ents.iter().any(|e| e.id == id && !e.staged)
}

/// All of a version's startup entries, gone for certain. An entry that stays
/// (a boot partition the system made read-only because it is damaged) stops
/// the removal of its version: the boot loader would start a system that is
/// no longer there.
fn remove_entries(l: &Layout, id: &str) -> Result<()> {
    for e in read_entries(l)?.into_iter().filter(|e| e.id == id) {
        match fs::remove_file(&e.file) {
            Ok(()) => util::step(&format!("startup entry removed: {}", e.file.display())),
            Err(why) if why.kind() == std::io::ErrorKind::NotFound => {}
            Err(why) => bail!("the startup entry of the version from {} could not be removed: {why}", id_when(id)),
        }
    }
    util::sync_dir(&l.entries_dir());
    Ok(())
}

// ------------------------------------------------------------------ package date

pub fn archive_base() -> String {
    std::env::var("DISCOVERY_ARCHIVE").unwrap_or_else(|_| ARCHIVE.to_string())
}

pub fn archive_has(day: Day) -> bool {
    // The day's package lists on GitHub (5.71) say as much, and answer
    // quickly also on the archive's slow days.
    if crate::lists::has(Path::new("/"), day) {
        return true;
    }
    let url = format!("{}/{}/core/os/x86_64/core.db", archive_base(), day.slash());
    util::run(&["curl", "-fsIL", "--max-time", "25", "-o", "/dev/null", &url]).map(|o| o.code == 0).unwrap_or(false)
}

/// A regular Arch mirror, asked first for package files (build 5.46). The
/// dated archive is one far-away server and is slow; a regular mirror is close
/// and fast, and still has most of the very same files. The archive's package
/// lists decide every version and its signatures check every file, so
/// nothing else changes: a file the mirror no longer has, or the mirror not
/// answering, simply comes from the archive.
pub const FAST_MIRROR: &str = "https://geo.mirror.pkgbuild.com";
/// One line: `off`, or the address of another mirror (https://…).
pub const FAST_MIRROR_FILE: &str = "etc/discovery/fast-mirror";

/// A mirror address that is safe to write into pacman's settings.
fn mirror_ok(url: &str) -> bool {
    url.strip_prefix("https://").is_some_and(|rest| !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || "._~:/-".contains(c)))
}

/// What a choice (the file's text, or DISCOVERY_FAST_MIRROR) means.
pub fn fast_mirror_from(choice: Option<&str>, custom_archive: bool) -> Option<String> {
    let line = choice.and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string));
    match line.as_deref() {
        Some("off") | Some("no") => None,
        Some(url) if mirror_ok(url) => Some(url.trim_end_matches('/').to_string()),
        // Another package archive (a test, a private copy) has its own files.
        _ if custom_archive => None,
        _ => Some(FAST_MIRROR.to_string()),
    }
}

/// The mirror to ask first on the system at `root`, if any.
pub fn fast_mirror(root: &Path) -> Option<String> {
    let custom = std::env::var_os("DISCOVERY_ARCHIVE").is_some();
    match std::env::var("DISCOVERY_FAST_MIRROR") {
        Ok(v) if v.trim().is_empty() => None,
        Ok(v) => fast_mirror_from(Some(&v), custom),
        Err(_) => fast_mirror_from(util::read_opt(&root.join(FAST_MIRROR_FILE)).as_deref(), custom),
    }
}

pub fn mirrorlist_for(day: Day, fast: Option<&str>) -> String {
    let first = match fast {
        Some(m) => format!(
            "## Package files are asked for at a nearby mirror first; the dated archive\n\
             ## below decides every version and checks every file. To stop that, put the\n\
             ## word off in /etc/discovery/fast-mirror.\n\
             CacheServer = {m}/$repo/os/$arch\n"
        ),
        None => String::new(),
    };
    format!(
        "## DiscoveryOS uses packages as they were on {}.\n\
         ## 'discovery update' moves this date forward. Please do not edit it by hand:\n\
         ## a date that does not match the installed system leads to broken installs.\n\
         {first}Server = {}/{}/$repo/os/$arch\n",
        day.dash(),
        archive_base(),
        day.slash()
    )
}

/// The package date noted in a system. A note that is empty or damaged is made
/// up for by pacman's own address, which holds the same date.
pub fn read_pin(root: &Path) -> Option<Day> {
    util::read_opt(&root.join("etc/discovery/pin")).and_then(|s| Day::parse(&s)).or_else(|| pin_in_mirrorlist(&util::read_opt(&root.join("etc/pacman.d/mirrorlist"))?))
}

fn pin_in_mirrorlist(list: &str) -> Option<Day> {
    list.lines()
        .filter_map(|l| l.trim().strip_prefix("Server")?.split_once("/$repo/"))
        .find_map(|(url, _)| {
            let mut last = url.rsplit('/');
            let (d, m, y) = (last.next()?, last.next()?, last.next()?);
            Day::parse(&format!("{y}/{m}/{d}"))
        })
}

/// The package date of a system in `root`: a version, or a copy of it taken
/// for undo. When its own note is gone, the record of versions has it too,
/// and what is prepared from it gets a new note: without that no update could
/// ever be prepared again.
pub fn pin_of(l: &Layout, root: &Path, version: &str) -> Option<Day> {
    read_pin(root).or_else(|| State::load(l).meta(version).and_then(|m| Day::parse(&m.pin)))
}

fn pin_of_running(l: &Layout, booted: &str) -> Result<Day> {
    pin_of(l, &l.version_root(booted), booted).ok_or_else(|| Error("the running system has no package date recorded (/etc/discovery/pin)".into()))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DateChoice {
    /// A few days behind the newest packages.
    Delayed,
    /// The newest packages available.
    Latest,
    On(Day),
}

pub fn pick_day(choice: DateChoice) -> Result<Day> {
    let today = Day::from_unix(util::now_unix());
    let (start, tries) = match choice {
        DateChoice::On(d) => {
            if archive_has(d) {
                return Ok(d);
            }
            bail!("the package archive has nothing for {} (or it could not be reached)", d.dash());
        }
        DateChoice::Delayed => (today.minus(DELAY_DAYS), 7),
        DateChoice::Latest => (today.minus(1), 4),
    };
    for back in 0..tries {
        let d = start.minus(back);
        if archive_has(d) {
            return Ok(d);
        }
    }
    bail!("could not reach the package archive. Check the internet connection and try again.")
}

// ------------------------------------------------------------------ subvolumes

pub(crate) fn delete_subvolume(l: &Layout, path: &Path) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    // Anything created inside (rare) has to go first.
    if let Ok(out) = util::run_ok(&["btrfs", "subvolume", "list", "-o", util::path_str(path)]) {
        for line in out.lines() {
            if let Some((_, rel)) = line.split_once(" path ") {
                let inner = l.top.join(rel.trim());
                if inner.starts_with(path) && inner != path {
                    delete_subvolume(l, &inner)?;
                }
            }
        }
    }
    util::run_ok(&["btrfs", "subvolume", "delete", util::path_str(path)]).ctx("could not remove an old system version")?;
    Ok(())
}

fn drop_version(l: &Layout, st: &mut State, id: &str) -> Result<()> {
    remove_entries(l, id)?;
    delete_subvolume(l, &l.version_root(id))?;
    let _ = fs::remove_dir_all(l.etc_base(id));
    st.versions.retain(|m| m.id != id);
    st.rejected.retain(|x| x != id);
    st.pins.retain(|p| p.id != id);
    st.proven.remove(id);
    for one in [&mut st.staged, &mut st.unfinished, &mut st.chosen] {
        if one.as_deref() == Some(id) {
            *one = None;
        }
    }
    Ok(())
}

/// The keyboard label picture of each unlock screen design under `root`.
fn keyboard_labels(root: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let Ok(rd) = fs::read_dir(root.join(crate::unlock::THEMES_DIR)) else { return Vec::new() };
    rd.flatten()
        .map(|e| e.path().join("keyboard.png"))
        .filter_map(|p| fs::read(&p).ok().map(|b| (p, b)))
        .collect()
}

// ------------------------------------------------------------------ rollback

/// An update that did not start, so the computer went back by itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Rollback {
    /// The version that did not start.
    pub failed: String,
    /// The version running now.
    pub running: String,
    /// The person has already answered it.
    pub answered: bool,
}

/// The newest update that did not start and is newer than the running
/// version, if any. Seen from the boot entries straight away, before the
/// clean-up has recorded it.
pub fn rollback_of(st: &State, ents: &[Entry], booted: &str) -> Option<Rollback> {
    let mut ids: Vec<&str> = st.failed.iter().map(|s| s.as_str()).collect();
    ids.extend(ents.iter().filter(|e| e.failed() && !e.staged).map(|e| e.id.as_str()));
    let failed = ids.into_iter().filter(|id| *id > booted).max()?.to_string();
    let answered = st.rollback_ack.as_deref() == Some(failed.as_str());
    Some(Rollback { failed, running: booted.to_string(), answered })
}

pub fn rollback(l: &Layout) -> Option<Rollback> {
    let booted = booted_id().ok()?;
    rollback_of(&State::load(l), &entries(l), &booted)
}

/// Remember that the person has seen the rollback and chosen what to do.
pub fn answer_rollback(l: &Layout) -> Result<Option<String>> {
    let Some(r) = rollback(l) else { return Ok(None) };
    let mut st = State::read(l)?;
    st.rollback_ack = Some(r.failed.clone());
    st.save(l)?;
    Ok(Some(r.failed))
}

/// The newest package date of an update that did not start.
pub fn last_failed_pin(st: &State) -> Option<Day> {
    st.failed_pins.values().filter_map(|p| Day::parse(p)).max()
}

// ------------------------------------------------------------------ clean-up

/// Remove versions that are no longer useful. Returns what was removed.
/// Half-written startup images left on the boot partition by a copy that was
/// cut short (a power cut, a full partition): about 150 MB each, and while
/// they sit there the clean-up removes fallback versions it could have kept.
/// Only ones whose program is gone, or untouched for an hour, go, because a
/// rebuild of the running version's image (after a kernel or driver change)
/// may be writing one now.
pub fn clear_stray_startup_files(l: &Layout, now: i64) -> Vec<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let mut gone = Vec::new();
    let Ok(rd) = fs::read_dir(l.entries_dir()) else { return gone };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let stray = util::is_startup_tmp_name(&name) || (name.starts_with('.') && name.ends_with(".new"));
        if !stray {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        // The program that was writing it is gone (its number is in the name).
        let writer = name.strip_prefix("discovery-").and_then(|n| n.strip_suffix(".tmp"));
        let stopped = writer.is_some_and(|pid| !Path::new("/proc").join(pid).exists());
        if m.is_file() && (stopped || now - m.mtime() > 3600) && fs::remove_file(e.path()).is_ok() {
            util::log(&format!("clean-up: removed a half-written startup image ({name}, {})", util::human_size(m.len())));
            gone.push(e.path());
        }
    }
    gone
}

/// Let go of what the record says about versions that are no longer on the
/// drive. A clean-up removes a version first and writes that down after; one
/// that was stopped in between (a power cut, a forced shutdown) left the
/// version listed for good, and Ground Control, which reads its list from
/// the record, went on offering it as one to go back to. Only when the drive
/// is clearly readable: the running version is on it. Updates that did not
/// start (`failed`) and versions kept for good (`pins`) are left as they are.
fn forget_gone(l: &Layout, st: &mut State, booted: &str) {
    if !l.version_root(booted).is_dir() {
        return;
    }
    let Ok(on_drive) = read_ids(l) else {
        util::log("clean-up: the version inventory could not be read; the recovery record was kept");
        return;
    };
    if !on_drive.iter().any(|id| id == booted) {
        return;
    }
    let gone = |id: &str| !on_drive.iter().any(|x| x == id);
    for m in st.versions.iter().filter(|m| gone(&m.id)) {
        util::log(&format!("clean-up: {} is no longer on the drive; its entry in the record was removed", m.id));
    }
    st.versions.retain(|m| !gone(&m.id));
    st.proven.retain(|id, _| !gone(id));
    st.rejected.retain(|id| !gone(id));
    // The same for the copy of the settings a version was prepared from
    // (passwords among them): it is only there to carry changes over to
    // that version, and stayed for good when its version went first.
    let Some(bases) = l.etc_base("x").parent().map(Path::to_path_buf) else { return };
    for e in fs::read_dir(&bases).into_iter().flatten().flatten() {
        let Ok(name) = e.file_name().into_string() else { continue };
        if valid_id(&name) && gone(&name) && fs::remove_dir_all(e.path()).is_ok() {
            util::log(&format!("clean-up: removed the settings kept for {name}, which is no longer on the drive"));
        }
    }
}

pub fn prune(l: &Layout, keep_others: usize) -> Result<Vec<String>> {
    let booted = booted_id()?;
    // Without the system drive opened here every version would look gone,
    // and its startup entry with it.
    ensure_top(l)?;
    ensure_esp(l)?;
    clear_stray_startup_files(l, util::now_unix());
    let mut st = State::read(l)?;
    let ents = read_entries(l)?;
    let mut removed = Vec::new();
    let mut stuck = None;
    // A version without a startup entry is only treated as left over when the
    // list of entries is clearly complete: the running version must be in it.
    let entries_complete = ents.iter().any(|e| e.id == booted && !e.staged);
    if !entries_complete {
        util::log(&format!("clean-up: no startup entry found for the running version {booted}; versions without an entry are kept"));
    }

    // Pinned versions are never removed here, and do not count toward the limit.
    let protected = |id: &str, st: &State| {
        id == booted || st.staged.as_deref() == Some(id) || st.chosen.as_deref() == Some(id) || st.pin_of(id).is_some()
    };

    // What did not start is written down before it is removed: after a power
    // cut in between, nothing would tell the person that the computer went
    // back by itself, and the weekly update would prepare the same again.
    let failed_now: Vec<String> = ents.iter().filter(|e| e.failed() && !st.failed.contains(&e.id) && l.version_root(&e.id).is_dir()).map(|e| e.id.clone()).filter(|id| !protected(id, &st)).collect();
    if !failed_now.is_empty() {
        for id in failed_now {
            if let Some(pin) = st.meta(&id).map(|m| m.pin.clone()).or_else(|| read_pin(&l.version_root(&id)).map(|d| d.slash())) {
                st.failed_pins.insert(id.clone(), pin);
            }
            st.failed.push(id);
        }
        // On a full drive it is saved below, when there is room again.
        let _ = st.save(l);
    }

    // Failed and rejected versions go first.
    for id in list_ids(l) {
        if protected(&id, &st) {
            continue;
        }
        let failed = ents.iter().any(|e| e.id == id && e.failed());
        let orphan = entries_complete && !startable(&ents, &id);
        if failed || orphan || st.rejected.contains(&id) || st.unfinished.as_deref() == Some(id.as_str()) {
            // One version that cannot be removed (a busy or failing drive)
            // must not lose what was learnt about the others: the record is
            // saved either way, and the error is reported at the end.
            match drop_version(l, &mut st, &id) {
                Ok(()) => removed.push(id),
                Err(e) => {
                    util::log(&format!("clean-up: {id} could not be removed: {e}"));
                    stuck.get_or_insert(e);
                }
            }
        }
    }
    // Boot entries whose system copy is gone. Only when the drive is clearly
    // readable (the running version is on it): with the drive closed in the
    // meantime, as at shutdown, or not answering, every version looks gone,
    // and with all entries removed nothing would start any more.
    for e in &ents {
        if l.version_root(&booted).is_dir() && matches!(l.version_root(&e.id).try_exists(), Ok(false)) {
            let _ = fs::remove_file(&e.file);
        }
    }

    let mut others: Vec<String> = list_ids(l).into_iter().filter(|id| !protected(id, &st)).collect();
    others.sort();
    others.reverse(); // newest first
    for id in others.into_iter().skip(keep_others) {
        match drop_version(l, &mut st, &id) {
            Ok(()) => removed.push(id),
            Err(e) => {
                util::log(&format!("clean-up: {id} could not be removed: {e}"));
                stuck.get_or_insert(e);
            }
        }
    }
    forget_gone(l, &mut st, &booted);
    st.save(l)?;
    match stuck {
        Some(e) => Err(e),
        None => Ok(removed),
    }
}

// ------------------------------------------------------------------ preparing an update

pub struct UpdateOpts {
    pub date: DateChoice,
    /// Let the package manager ask its questions instead of answering for it.
    pub interactive: bool,
    /// Prepare a new version even if the package date does not change.
    pub force: bool,
    /// Extra files to unpack into the new version (a newer DiscoveryOS tool set).
    pub overlay: Option<PathBuf>,
    /// With `overlay`: add the files and leave the packages as they are,
    /// without asking the package archive anything (5.66). For an upgrade on
    /// a day when the archive is slow or does not answer; the next update
    /// brings the packages.
    pub files_only: bool,
    /// Go ahead although Arch's news says a step by hand may be needed
    /// (news.rs). Never set by the weekly update in the background.
    pub anyway: bool,
}

#[derive(Debug, PartialEq)]
pub enum Staged {
    UpToDate(Day),
    Ready { id: String, from: Day, to: Day },
    /// Newer packages are there, but Arch's news says a step by hand may be
    /// needed first. Nothing was prepared; `news` is what to show.
    Held { from: Day, to: Day, news: Vec<crate::news::Item> },
}

fn in_stage(root: &Path, argv: &[&str]) -> Result<i32> {
    let prog = layout::chroot_program();
    let mut full: Vec<&str> = vec![&prog, util::path_str(root)];
    full.extend_from_slice(argv);
    util::run_tty(&full, &[("DISCOVERY_STAGING", "1")])
}

/// Listed in the release, one path per line: files a newer build dropped.
pub const OBSOLETE: &str = "usr/share/discovery/obsolete-files.txt";

/// The services an installed system has switched on, one per line.
const UNITS: &str = "usr/share/discovery/enable-units.txt";

fn remove_obsolete(root: &Path) {
    let Some(list) = util::read_opt(&root.join(OBSOLETE)) else { return };
    for line in list.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') || line.contains("..") || !line.starts_with("usr/") {
            continue;
        }
        // A line ending in "/" is a whole folder (5.19: the Borealis icons),
        // allowed only in Discovery's own places.
        if let Some(dir) = line.strip_suffix('/') {
            let p = root.join(dir);
            let ours = ["usr/share/icons/", "usr/share/discovery/"].iter().any(|b| dir.starts_with(b) && dir.len() > b.len());
            if ours && p.is_dir() && !p.is_symlink() {
                let _ = fs::remove_dir_all(&p);
                util::log(&format!("removed {line}, which this build no longer has"));
            }
            continue;
        }
        let p = root.join(line);
        if p.is_file() || p.is_symlink() {
            let _ = fs::remove_file(&p);
            util::log(&format!("removed {line}, which this build no longer has"));
        }
    }
}

/// What a watched command's output says about its progress.
#[derive(Clone, Copy, PartialEq)]
enum Watch {
    Refresh,
    Pacman,
    Initcpio,
}

fn dir_size(dir: &Path) -> u64 {
    let mut total = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            match e.file_type() {
                Ok(t) if t.is_dir() => todo.push(e.path()),
                Ok(t) if t.is_file() => total += e.metadata().map(|m| m.len()).unwrap_or(0),
                _ => {}
            }
        }
    }
    total
}

/// What the bar says while the package list downloads: how much has arrived,
/// and after half a minute that a long wait is normal. The bar creeps a
/// little (to 5% of this step) so that it is seen to be alive.
pub fn refresh_words(bytes: u64, secs: u64) -> (f64, String) {
    // The three lists are about 9 MB together.
    let f = 0.01 + 0.04 * (bytes as f64 / 9e6).min(1.0);
    // From half a MB on, so it never reads "0 MB so far".
    let got = if bytes >= 500_000 { format!("downloading the package list, {} so far", progress::mb(bytes)) } else { "downloading the package list".to_string() };
    let d = if secs >= 30 { format!("{got} (this can take several minutes; it is working)") } else { got };
    (f, d)
}

/// Like in_stage, but while the update screen is on, the output is read
/// instead of shown, and turned into the progress bar. Nothing is asked
/// (stdin is empty): only commands that never ask come here.
fn in_stage_watched(root: &Path, argv: &[&str], kind: Watch) -> Result<i32> {
    use std::io::BufRead;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::time::Duration;
    if !progress::active() {
        return in_stage(root, argv);
    }
    let prog = layout::chroot_program();
    let mut full: Vec<&str> = vec![&prog, util::path_str(root)];
    full.extend_from_slice(argv);
    util::log(&format!("run (watched): {}", full.join(" ")));
    let mut c = Command::new("sh");
    // The bar follows pacman's own lines, which it must say in English.
    util::plain_words(&mut c);
    c.arg("-c").arg("exec \"$@\" 2>&1").arg("sh").args(&full);
    c.env("DISCOVERY_STAGING", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = c.spawn().ctx(format!("could not start '{}'", argv[0]))?;
    let out = child.stdout.take().ok_or("no output to read")?;
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out)
            .split(b'\n')
            .map_while(|l| l.ok())
        {
            if tx
                .send(String::from_utf8_lossy(&line).replace('\r', ""))
                .is_err()
            {
                break;
            }
        }
    });
    // The program's own output is a log (as in 'discovery upgrade'): it keeps every line.
    let echo = unsafe { libc::isatty(1) } != 1;
    let mut tail: std::collections::VecDeque<String> = Default::default();
    let mut watch = progress::PacmanWatch::default();
    let cache = Path::new("/var/cache/pacman/pkg");
    let mut cache_before: Option<u64> = None;
    let mut hooks_run = 0usize;
    // The package list comes from the dated archive, one far-away server:
    // on some days it takes minutes (six, on one laptop, each of five tries
    // in a row), and the bar stood still at "refreshing the package list"
    // the whole time. It looked stuck, so the upgrade was started again, or
    // the computer restarted, and the work was lost. Now the bar says how
    // much has arrived and that the wait is expected (5.66).
    let lists = root.join("usr/lib/discovery/pacman/sync");
    let lists_before = if kind == Watch::Refresh { dir_size(&lists) } else { 0 };
    let started = std::time::Instant::now();
    if kind == Watch::Refresh {
        progress::within(0.01, "refreshing the package list");
    }
    loop {
        match rx.recv_timeout(Duration::from_millis(300)) {
            Ok(line) => {
                if echo {
                    println!("{line}");
                }
                tail.push_back(line.clone());
                if tail.len() > 25 {
                    tail.pop_front();
                }
                match kind {
                    Watch::Refresh => {}
                    Watch::Pacman => {
                        if let Some((f, d)) = watch.line(&line) {
                            progress::within(f, &d);
                        }
                        if watch.phase == progress::Phase::Downloading && cache_before.is_none() {
                            cache_before = Some(dir_size(cache));
                        }
                    }
                    Watch::Initcpio => {
                        let t = line.trim();
                        let step = if t.contains("Running build hook") {
                            hooks_run += 1;
                            Some((
                                0.05 + 0.5 * (hooks_run as f64 / 14.0).min(1.0),
                                "adding what starting up needs",
                            ))
                        } else if t.contains("Generating module dependencies") {
                            Some((0.6, "listing drivers"))
                        } else if t.contains("Creating") && t.contains("initcpio image") {
                            Some((0.68, "packing it up"))
                        } else if t.contains("unified kernel image") {
                            Some((0.9, "making it one file"))
                        } else {
                            None
                        };
                        if let Some((f, d)) = step {
                            progress::within(f, d);
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if kind == Watch::Refresh {
                    let got = dir_size(&lists).saturating_sub(lists_before);
                    let (f, d) = refresh_words(got, started.elapsed().as_secs());
                    progress::within(f, &d);
                    continue;
                }
                if let (Some(before), true) =
                    (cache_before, watch.phase == progress::Phase::Downloading)
                {
                    if let Some((f, d)) = watch.downloaded(dir_size(cache).saturating_sub(before)) {
                        progress::within(f, &d);
                        continue;
                    }
                }
                progress::tick();
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let code = child
        .wait()
        .ctx(format!("could not wait for '{}'", argv[0]))?
        .code()
        .unwrap_or(-1);
    if code != 0 {
        progress::finish(false);
        if !echo {
            // What the command said last, so the reason is visible.
            println!();
            for l in &tail {
                println!("  {l}");
            }
        }
    }
    Ok(code)
}

fn stage_mount(l: &Layout, id: &str) -> Result<PathBuf> {
    let root = l.version_root(id);
    if layout::scratch_mode() {
        return Ok(root);
    }
    let stage = l.stage_dir();
    stage_umount(l);
    fs::create_dir_all(&stage)?;
    util::run_ok(&["mount", "--bind", util::path_str(&root), util::path_str(&stage)])?;
    // /var is shared between versions: packages cache, flatpaks, logs.
    util::run_ok(&["mount", "--bind", "/var", util::path_str(&stage.join("var"))])?;
    Ok(stage)
}

fn stage_umount(l: &Layout) {
    if layout::scratch_mode() {
        return;
    }
    let stage = l.stage_dir();
    if util::is_mountpoint(&stage) {
        let _ = util::run(&["umount", "-R", util::path_str(&stage)]);
    }
}

fn largest_uki(l: &Layout) -> u64 {
    entries(l).iter().filter_map(|e| fs::metadata(&e.file).ok()).map(|m| m.len()).max().unwrap_or(150 << 20)
}

/// Install packages into the version waiting for a restart, the way an
/// update does. For upgrades that bring in a new package (build 4.2: fastfetch).
/// The startup image is not rebuilt, so only packages without startup files.
pub fn add_to_staged(l: &Layout, pkgs: &[String]) -> Result<()> {
    let st = State::read(l)?;
    let Some(id) = st.staged.clone() else { bail!("no update is waiting for a restart") };
    if pkgs.is_empty() {
        return Ok(());
    }
    ensure_top(l)?;
    let stage = stage_mount(l, &id)?;
    let mut argv = vec!["pacman", "-S", "--needed", "--noconfirm"];
    argv.extend(pkgs.iter().map(|s| s.as_str()));
    let code = in_stage_watched(&stage, &argv, Watch::Pacman);
    stage_umount(l);
    if let c @ 1.. = code? {
        bail!("the package manager returned {c}");
    }
    // They belong to DiscoveryOS, so 'discovery added' and 'discovery reset' leave them alone.
    let base_file = l.state.join("base-packages");
    if let Some(base) = util::read_opt(&base_file) {
        let known: Vec<&str> = base.split_whitespace().collect();
        let new: Vec<&String> = pkgs.iter().filter(|p| !known.contains(&p.as_str())).collect();
        if !new.is_empty() {
            let mut text = base.trim_end().to_string();
            for p in new {
                text.push('\n');
                text.push_str(p);
            }
            text.push('\n');
            util::write_atomic(&base_file, text.as_bytes(), 0o644)?;
        }
    }
    Ok(())
}

/// The DiscoveryOS build carried by the version waiting for a restart
/// ("5.56"), when one waits and its release file can be read.
pub fn waiting_build(l: &Layout) -> Option<String> {
    let id = State::load(l).staged?;
    let text = util::read_opt(&l.version_root(&id).join("usr/share/discovery/release.json"))?;
    crate::release::Release::parse(&text).map(|r| r.version)
}

/// Throw away a prepared update that has not been switched to yet.
pub fn cancel_staged(l: &Layout) -> Result<Option<String>> {
    ensure_top(l)?;
    let running = booted_id().ok();
    let staged = State::read(l)?.staged;
    // If there is actually something to remove, an unmounted EFI partition
    // must not be mistaken for an empty ordinary directory.
    if staged.is_some() && staged.as_deref() != running.as_deref() {
        ensure_esp(l)?;
    }
    cancel_staged_unless_running(l, running.as_deref())
}

fn cancel_staged_unless_running(l: &Layout, running: Option<&str>) -> Result<Option<String>> {
    let mut st = State::read(l)?;
    let Some(id) = st.staged.clone() else { return Ok(None) };
    // A shutdown that lost power (or had a full drive) right after the switch
    // leaves the record saying "waiting" for the version that then starts
    // (see finalize). That version is in use: only the record is corrected.
    if running == Some(id.as_str()) {
        st.staged = None;
        st.save(l)?;
        util::log(&format!("update {id} is the running version, not a waiting one; the record was brought up to date"));
        return Ok(None);
    }
    stage_umount(l);
    // The decision first: cut short after the startup image was removed, the
    // record still said "waiting", and package changes and weekly updates
    // were refused until a shutdown noticed. On a full drive this cannot be
    // written, and removing the version is what makes room.
    st.staged = None;
    st.unfinished = Some(id.clone());
    let _ = st.save(l);
    drop_version(l, &mut st, &id)?;
    st.save(l)?;
    Ok(Some(id))
}

/// Too little room is left for anything to go on.
fn drive_full(l: &Layout) -> bool {
    !layout::scratch_mode() && util::free_bytes(&l.top).is_ok_and(|n| n < 700 << 20)
}

fn archive_answers() -> bool {
    let base = archive_base();
    !base.starts_with("http") || util::run(&["curl", "-sI", "--max-time", "8", "-o", "/dev/null", &base]).is_ok_and(|o| o.code == 0)
}

fn internet_back(secs: u64) -> bool {
    let begun = std::time::Instant::now();
    while begun.elapsed().as_secs() < secs {
        progress::within(0.02, "waiting for the internet");
        std::thread::sleep(std::time::Duration::from_secs(3));
        if archive_answers() {
            return true;
        }
    }
    false
}

/// Why the package manager gave up, when that is one of the two things a
/// person can do something about. Its own words say neither plainly.
fn known_reason(l: &Layout) -> Option<String> {
    if drive_full(l) {
        Some("The drive is full. Nothing was changed. Delete some files, or use Free up space in Ground Control, then update again.".into())
    } else if !archive_answers() {
        Some("The internet connection stopped. Nothing was changed. Update again once it is back; what had arrived is kept.".into())
    } else {
        None
    }
}

/// What to do inside the fresh copy of the system.
pub enum Work<'a> {
    /// Bring every package up to the copy's package date.
    Update(&'a UpdateOpts),
    /// Remove these packages, with their settings and anything only they needed.
    Remove(Vec<String>),
    /// Leave it exactly as copied.
    Nothing,
}

/// Which earlier /etc to compare against at shutdown, to find settings the
/// person changed while the new version was waiting.
pub enum EtcBase {
    /// The copy's own /etc as it is when staging starts (the usual case).
    AsCopied,
    /// A saved /etc folder.
    Saved(PathBuf),
    /// Do not carry any settings over.
    Skip,
}

pub struct Plan<'a> {
    /// The subvolume to copy.
    pub source: PathBuf,
    pub pin: Day,
    pub origin: &'a str,
    pub etc_base: EtcBase,
    pub work: Work<'a>,
}

/// Remove older versions until the boot partition has room for one more
/// startup image, never going below one fallback.
fn make_room(l: &Layout) -> Result<()> {
    ensure_esp(l)?;
    let need_esp = largest_uki(l) * 13 / 10 + (16 << 20);
    if !fewer_versions(l, need_esp)? {
        bail!("The startup partition has no room for another version. Nothing was changed. Another system's files there take it, or versions kept for good: 'sudo discovery unpin' lets go of one.");
    }
    if util::free_bytes(&l.top)? < crate::health::UPDATE_ROOM {
        bail!("less than 5 GB is free on the system drive. Free some space, then try again.");
    }
    Ok(())
}

/// Older versions go, the oldest first and never the newest fallback, until
/// `need` bytes are free on the boot partition. False: there is still less.
fn fewer_versions(l: &Layout, need: u64) -> Result<bool> {
    let mut keep = KEEP_OTHERS.saturating_sub(1).max(1);
    prune(l, keep)?;
    while util::free_bytes(&l.esp)? < need && keep > 1 {
        keep -= 1;
        prune(l, keep)?;
    }
    Ok(util::free_bytes(&l.esp)? >= need)
}

fn preparing_file(l: &Layout) -> PathBuf {
    l.run.join("preparing")
}

/// A system version is being prepared right now, from a copy already made.
pub fn being_prepared(l: &Layout) -> bool {
    let f = preparing_file(l);
    f.exists() && util::Lock::take(&f).is_err()
}

/// Build a new system version from a plan and leave it waiting for the next
/// restart. The running system is not touched. Returns the new version's name.
pub fn stage_version(l: &Layout, plan: &Plan, say: &mut dyn FnMut(&str)) -> Result<String> {
    ensure_top(l)?;
    let booted = booted_id()?;
    if !plan.source.is_dir() {
        bail!("the system copy to start from was not found ({})", plan.source.display());
    }
    // A copy taken while the package manager is half-way through a change
    // would be a broken system. (App set-up after installing uses it too.)
    let busy = l.version_root(&booted).join("usr/lib/discovery/pacman/db.lck");
    // A lock left over from a stopped pacman is cleared (5.42), so updates
    // never wait on nothing.
    let secs = std::time::Duration::from_secs;
    // From the copy on, packages installed in the running system would be
    // missing after the restart, so they are refused until then, as they are
    // while a finished update waits (being_prepared; the package manager's
    // hook asks). One that began before is waited for and is in the copy.
    let _preparing = loop {
        if crate::pkg::wait_free_with(&busy, secs(600), secs(5), secs(30), &crate::pkg::pacman_running, &mut |m| say(m)).is_err() {
            bail!("the package manager is busy with something else. Try again when it has finished.");
        }
        let preparing = util::Lock::take_wait(&preparing_file(l), 5)?;
        if !busy.exists() {
            break preparing;
        }
    };
    if let Some(old) = cancel_staged(l)? {
        util::log(&format!("replaced the earlier prepared version {old}"));
    }
    make_room(l)?;

    let id = next_id(l, &booted, util::now_unix());
    let new_root = l.version_root(&id);
    // Written down before there is anything of it.
    let mut st = State::read(l)?;
    st.unfinished = Some(id.clone());
    st.save(l)?;
    say("Making a copy of the system to work on");
    util::run_ok(&["btrfs", "subvolume", "snapshot", util::path_str(&plan.source), util::path_str(&new_root)])
        .ctx("could not copy the system")?;
    // No pacman runs inside a copy that was just made: a lock file in it
    // (a pacman started in the moment between the check and the copy) would
    // only stop the update, and every later install, with "unable to lock".
    let _ = fs::remove_file(new_root.join("usr/lib/discovery/pacman/db.lck"));

    let mut st = State::read(l)?;
    st.versions.push(Meta {
        id: id.clone(),
        created: util::now_unix(),
        pin: plan.pin.slash(),
        parent: Some(booted.clone()),
        origin: plan.origin.to_string(),
    });
    st.save(l)?;

    let result = build_stage(l, plan, &id, &new_root, say);
    stage_umount(l);
    match result {
        Ok(()) => {
            let mut st = State::read(l)?;
            st.staged = Some(id.clone());
            st.unfinished = None;
            st.save(l)?;
            Ok(id)
        }
        Err(e) => {
            let mut st = State::read(l)?;
            if let Err(e2) = drop_version(l, &mut st, &id) {
                util::log(&format!("clean-up after a failed attempt also failed: {e2}"));
            }
            // On a full drive there is room for the record only once the
            // drive has let go of the copy, a moment later.
            for _ in 0..10 {
                if st.save(l).is_ok() {
                    break;
                }
                let _ = util::run(&["btrfs", "filesystem", "sync", util::path_str(&l.top)]);
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            Err(e)
        }
    }
}

/// Prepare an update in a new copy of the system. The running system is not touched.
pub fn stage_update(l: &Layout, o: &UpdateOpts, say: &mut dyn FnMut(&str)) -> Result<Staged> {
    ensure_top(l)?;
    let booted = booted_id()?;
    let cur_root = l.version_root(&booted);
    if !cur_root.is_dir() {
        bail!("the running system version ({booted}) was not found on the drive");
    }
    let from = pin_of_running(l, &booted)?;

    let files_only = o.files_only && o.overlay.is_some();
    if !files_only {
        say("Checking for updates");
    }
    let to = if files_only { from } else { pick_day(o.date)? };
    if to <= from && !o.force && o.overlay.is_none() {
        // Up to date: no note of Arch's is waited on any more (news.rs).
        crate::news::check(l, from, to, false, &[]);
        return Ok(Staged::UpToDate(from));
    }
    let to = if to < from { from } else { to };
    // Arch's news, before the package date moves (news.rs). A newer
    // DiscoveryOS build is not held up by it: the build comes now with the
    // packages left as they are, as on a day the archive does not answer,
    // and the packages wait for the person's word like any other update.
    // A note the running build, or the build being added, says it takes care
    // of holds nothing (release.json "news", 2026-12-14).
    let held = if files_only { Vec::new() } else { crate::news::check(l, from, to, o.anyway, &builds_handle(o.overlay.as_deref())) };
    if !held.is_empty() && o.overlay.is_none() {
        return Ok(Staged::Held { from, to, news: held });
    }
    let without_packages = UpdateOpts { date: o.date, interactive: o.interactive, force: o.force, overlay: o.overlay.clone(), files_only: true, anyway: false };
    let (o, to) = if held.is_empty() {
        (o, to)
    } else {
        util::log("update: the packages stay as they are (Arch's news asks for a step by hand); the new build is added without them");
        (&without_packages, from)
    };
    let plan = Plan { source: cur_root, pin: to, origin: "update", etc_base: EtcBase::AsCopied, work: Work::Update(o) };
    let id = stage_version(l, &plan, say)?;
    Ok(Staged::Ready { id, from, to })
}

/// Prepare a version without the packages that were added on top of the
/// system as installed. The home folder is not involved.
pub fn stage_reset(l: &Layout, remove: Vec<String>, say: &mut dyn FnMut(&str)) -> Result<String> {
    ensure_top(l)?;
    let booted = booted_id()?;
    let cur_root = l.version_root(&booted);
    let pin = pin_of_running(l, &booted)?;
    let plan = Plan { source: cur_root, pin, origin: "reset", etc_base: EtcBase::AsCopied, work: Work::Remove(remove) };
    stage_version(l, &plan, say)
}

/// The notes from Arch's news that the running build and, for an upgrade,
/// the build being added say they take care of themselves.
fn builds_handle(overlay: Option<&Path>) -> Vec<String> {
    let mut handled = crate::news::handled_by(&crate::release::Release::load());
    if let Some(tar) = overlay {
        if let Some(r) = util::run(&["tar", "-xOf", util::path_str(tar), "usr/share/discovery/release.json"]).ok().filter(|o| o.code == 0).and_then(|o| crate::release::Release::parse(&o.out)) {
            handled.extend(crate::news::handled_by(&r));
        }
    }
    handled
}

/// Only a check that ran and said yes keeps a sudo settings file. One that
/// could not be run at all says nothing about the file, and the dots are
/// not worth a sudo that refuses to work: the file is left out then too.
fn sudo_said_yes(checked: &Result<util::Output>) -> bool {
    matches!(checked, Ok(o) if o.code == 0)
}

/// Unpack the upgrade's files into the new version, and what goes with that.
fn add_overlay(new_root: &Path, o: &UpdateOpts, say: &mut dyn FnMut(&str)) -> Result<()> {
    let Some(tar) = &o.overlay else { return Ok(()) };
    {
        say("Adding the DiscoveryOS files you supplied");
        // The unlock screens name this computer's keyboard layout (drawn by
        // the installer); the upgrade file only has the default label.
        let labels = keyboard_labels(new_root);
        let units_before = util::read_opt(&new_root.join(UNITS)).unwrap_or_default();
        util::run_ok(&["tar", "--no-same-owner", "-xf", util::path_str(tar), "-C", util::path_str(new_root)])?;
        for (path, bytes) in labels {
            let _ = fs::write(path, bytes);
        }
        // Then drawn afresh from the layout the unlock screen really
        // types with (build 5.15), which also covers designs that are
        // new in this build and a label that had fallen behind.
        let drawer = new_root.join("usr/bin/discovery-installer");
        if drawer.exists() {
            match util::run(&[util::path_str(&drawer), "--keyboard-labels", util::path_str(new_root)]) {
                Ok(o) if o.code == 0 => util::log(&format!("unlock screens: {}", o.out.trim())),
                Ok(o) => util::log(&format!("unlock screens: the keyboard label could not be redrawn: {}", o.err.trim())),
                Err(e) => util::log(&format!("unlock screens: the keyboard label could not be redrawn: {e}")),
            }
        }
        // sudo refuses to work at all when one of its settings files does
        // not read. Ours (password dots, 5.75) is checked with the sudo that
        // will read it, and left out if that sudo cannot.
        let dots = new_root.join("etc/sudoers.d/20-discovery-password-dots");
        if dots.exists() && new_root.join("usr/bin/visudo").exists() {
            let checked = util::run(&["chroot", util::path_str(new_root), "/usr/bin/visudo", "-cf", "/etc/sudoers.d/20-discovery-password-dots"]);
            if !sudo_said_yes(&checked) {
                util::log("sudo could not read the password-dots setting; it was left out");
                let _ = fs::remove_file(&dots);
            }
        }
        // Services this build is the first to have are switched on here, in
        // one go with the files (upgrade.sh does so for all of them after
        // this, but the update is waiting by then: closed or cut off in
        // between, it was switched to without them, for good).
        let after = util::read_opt(&new_root.join(UNITS)).unwrap_or_default();
        for unit in after.lines().map(str::trim).filter(|u| !u.is_empty() && !u.starts_with('#') && !units_before.lines().any(|b| b.trim() == *u)) {
            match util::run(&["systemctl", &format!("--root={}", util::path_str(new_root)), "enable", unit]) {
                Ok(o) if o.code == 0 => util::log(&format!("switched on {unit}, new in this build")),
                Ok(o) => util::log(&format!("could not switch on {unit}: {}", o.err.trim())),
                Err(e) => util::log(&format!("could not switch on {unit}: {e}")),
            }
        }
        // Files earlier builds had and this one no longer does (an overlay
        // only adds). Only Discovery's own files under /usr are listed.
        remove_obsolete(new_root);
        // Settings that live in files Arch packages own (and the icon picker),
        // as the package manager's hook would have set them.
        let defaults = new_root.join("usr/lib/discovery/bin/apply-defaults");
        if defaults.exists() {
            let _ = util::run_env(&["bash", util::path_str(&defaults)], &[("DISCOVERY_ROOT", util::path_str(new_root))], None);
        }
        // pacman's own hook may have built the startup image already, before
        // these files (unlock screens, startup hooks) were in place.
        let _ = fs::remove_file(new_root.join(UKI_IN_ROOT));
    }
    Ok(())
}

fn build_stage(l: &Layout, plan: &Plan, id: &str, new_root: &Path, say: &mut dyn FnMut(&str)) -> Result<()> {
    // Remember an /etc to compare with at shutdown, to find later changes.
    let base = l.etc_base(id);
    let _ = fs::remove_dir_all(&base);
    fs::create_dir_all(base.parent().unwrap())?;
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(base.parent().unwrap(), fs::Permissions::from_mode(0o700))?;
    }
    let base_from = match &plan.etc_base {
        EtcBase::AsCopied => Some(new_root.join("etc")),
        EtcBase::Saved(p) => Some(p.clone()),
        EtcBase::Skip => None,
    };
    if let Some(from) = base_from {
        util::run_ok(&["cp", "-a", "--reflink=auto", util::path_str(&from), util::path_str(&base)])?;
    }

    // Give the copy its own identity. Its startup image names the old
    // version, so it is always rebuilt.
    bootcfg::write_identity(new_root, id, plan.pin)?;
    let _ = fs::remove_file(new_root.join(UKI_IN_ROOT));

    let stage = stage_mount(l, id)?;
    match &plan.work {
        Work::Update(o) if o.files_only && o.overlay.is_some() => {
            util::log("the package archive is left alone: only the DiscoveryOS files are added");
            add_overlay(new_root, o, say)?;
        }
        Work::Update(o) => {
            say("Downloading and installing updates");
            // The day's package lists from GitHub when they are there (5.71);
            // otherwise the package manager fetches them from the archive.
            progress::within(0.01, "fetching the package list");
            let refresh: &[&str] = if crate::lists::place(new_root, plan.pin) {
                &["pacman", "-S", "--noconfirm", "--needed", "archlinux-keyring"]
            } else {
                &["pacman", "-Sy", "--noconfirm", "--needed", "archlinux-keyring"]
            };
            // Each step gets a second go by itself. A download cut short by a
            // power cut or a poor connection stays in the package folder; the
            // package manager finds it damaged, throws it away and gives up,
            // and only the next go fetches it again. While the internet is
            // away, the next go waits for it a little (5.179).
            let again = |argv: &[&str], kind: Watch| -> Result<i32> {
                let mut code = in_stage_watched(&stage, argv, kind)?;
                for go in 2..=4 {
                    if code == 0 || drive_full(l) {
                        break;
                    }
                    let away = !archive_answers();
                    if (away && !internet_back(90)) || (go > 2 && !away) {
                        break;
                    }
                    util::log(&format!("the package manager returned {code}; going again ({go})"));
                    code = in_stage_watched(&stage, argv, kind)?;
                }
                Ok(code)
            };
            let code = again(refresh, Watch::Refresh)?;
            if code != 0 {
                let why = format!("could not refresh the package list (the package manager returned {code})");
                return Err(Error(known_reason(l).unwrap_or(why)));
            }
            let mut upgrade = vec!["pacman", "-Su"];
            if !o.interactive {
                upgrade.push("--noconfirm");
            }
            let code = if o.interactive { in_stage(&stage, &upgrade)? } else { again(&upgrade, Watch::Pacman)? };
            if code != 0 {
                let why = format!(
                    "the package manager could not finish (it returned {code}). Nothing was changed. \
                     Running 'discovery update --ask' lets you answer its questions yourself."
                );
                return Err(Error(known_reason(l).unwrap_or(why)));
            }
            add_overlay(new_root, o, say)?;
        }
        Work::Remove(pkgs) => {
            if !pkgs.is_empty() {
                say("Removing what was added");
                // "u" leaves alone anything another package still needs.
                let mut argv = vec!["pacman", "-Rnsu", "--noconfirm"];
                argv.extend(pkgs.iter().map(|s| s.as_str()));
                let code = in_stage_watched(&stage, &argv, Watch::Pacman)?;
                if code != 0 {
                    bail!("the package manager could not remove everything (it returned {code}). Nothing was changed.");
                }
            }
        }
        Work::Nothing => {}
    }

    let uki = new_root.join(UKI_IN_ROOT);
    if !uki.exists() {
        say("Building the startup image");
        let code = in_stage_watched(&stage, &["mkinitcpio", "-P"], Watch::Initcpio)?;
        if code != 0 || !uki.exists() {
            bail!("the startup image could not be built. Nothing was changed.");
        }
    }

    say("Checking the new version");
    check_version(new_root)?;

    place_waiting_image(l, id, new_root, say)?;
    if secure::keys_exist() {
        // The boot loader updates itself from these signed copies.
        secure::sign_loader_copies(new_root);
    }
    // Everything is on the drive before the record says an update is
    // waiting. Saving the record alone does not flush the new version's
    // files: after a power cut it would be incomplete, yet switched to.
    util::run_ok(&["sync", "-f", util::path_str(new_root)]).ctx("could not write the new version to the drive")?;
    Ok(())
}

fn waiting_image(l: &Layout, id: &str) -> PathBuf {
    l.entries_dir().join(format!("{ENTRY_PREFIX}{id}.efi.staged"))
}

/// Put a version's own startup image on the boot partition, under the
/// waiting name that the boot loader does not look at.
fn place_waiting_image(l: &Layout, id: &str, root: &Path, say: &mut dyn FnMut(&str)) -> Result<()> {
    let uki = root.join(UKI_IN_ROOT);
    let staged = waiting_image(l, id);
    util::copy_flush_rename(&uki, &staged).ctx("could not put the startup image on the boot partition")?;
    if !util::same_bytes(&uki, &staged) {
        let _ = fs::remove_file(&staged);
        bail!("the startup image did not copy to the boot partition correctly");
    }
    // With Secure Boot keys on this computer, an unsigned image would not
    // start, so a version that cannot be signed is not kept.
    if secure::keys_exist() {
        say("Signing the startup image for Secure Boot");
        if let Err(e) = secure::sign(&staged) {
            let _ = fs::remove_file(&staged);
            bail!("the startup image could not be signed for Secure Boot ({e}). Nothing was changed.");
        }
    }
    Ok(())
}

/// A startup image on the boot partition is all there: at least as long as
/// the one kept inside its version (a signature only adds to it). What a
/// power cut or the check of the partition after one leaves of a file is
/// empty or cut short.
fn image_whole(file: &Path, root: &Path) -> bool {
    let len = |p: &Path| fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
    len(file).is_some_and(|n| n > 0 && n >= len(&root.join(UKI_IN_ROOT)).unwrap_or(0))
}

/// Cheap checks that catch a version that could not possibly start.
pub fn check_version(root: &Path) -> Result<()> {
    let uki = root.join(UKI_IN_ROOT);
    let size = fs::metadata(&uki).map(|m| m.len()).unwrap_or(0);
    if size < (8 << 20) {
        bail!("the startup image is missing or too small ({size} bytes)");
    }
    for must in ["usr/lib/systemd/systemd", "usr/bin/bash", "etc/fstab", "etc/kernel/cmdline"] {
        if !root.join(must).exists() {
            bail!("the new version is missing /{must}");
        }
    }
    let has_kernel = fs::read_dir(root.join("usr/lib/modules"))
        .map(|rd| rd.flatten().any(|e| e.path().join("vmlinuz").exists()))
        .unwrap_or(false);
    if !has_kernel {
        bail!("the new version has no kernel");
    }
    let cmdline = fs::read_to_string(root.join("etc/kernel/cmdline"))?;
    let id = util::read_opt(&root.join("etc/discovery/version")).unwrap_or_default();
    if !cmdline.contains(&format!("subvol=@sys/{}", id.trim())) {
        bail!("the new version's startup settings point at a different version");
    }
    Ok(())
}

// ------------------------------------------------------------------ switching at shutdown

/// Runs at shutdown: carry over late settings changes, then make the prepared
/// update the one that starts next.
pub fn finalize(l: &Layout) -> Result<Option<String>> {
    let st = State::read(l)?;
    // Every shutdown: a password changed today should also work in the other versions.
    if booted_id().is_ok() {
        if let Err(e) = sync_passwords(l) {
            util::log(&format!("could not bring passwords in other versions up to date: {e}"));
        }
    }
    let Some(id) = st.staged.clone() else { return Ok(None) };
    ensure_top(l)?;
    ensure_esp(l)?;
    let booted = booted_id()?;
    let new_root = l.version_root(&id);
    // The drive can be closed again at any moment during a shutdown, or not
    // answer. That says nothing about the update, which stays prepared.
    if !l.version_root(&booted).is_dir() {
        bail!("the system drive could not be read; the update stays prepared and is tried again at the next shutdown");
    }
    let staged = waiting_image(l, &id);
    let live: Vec<Entry> = entries(l).into_iter().filter(|e| e.id == id && !e.staged).collect();
    // A shutdown that lost power right after the update was activated left
    // the record saying "still waiting" although its startup entry is already
    // live (and may be the version running now). That update is complete:
    // only the record is brought up to date, and nothing is removed.
    if booted == id || live.iter().any(|e| image_whole(&e.file, &new_root)) {
        // Both names, when the cut fell in the middle of the renaming.
        let _ = fs::remove_file(&staged);
        // The computer may have started the version before it once more (after
        // a "go back" that was still in force). What was changed there comes
        // along as well; the record of the earlier settings is there until
        // the update has run.
        let base = l.etc_base(&id);
        if booted != id && base.is_dir() {
            let rep = etcmerge::merge_etc(&base, &l.version_root(&booted).join("etc"), &new_root.join("etc"))?;
            util::log(&format!("settings carried over to {id}: {}", rep.summary()));
            drive_folders(&new_root);
            util::run_ok(&["sync", "-f", util::path_str(&new_root)])?;
        }
        let mut st = State::read(l)?;
        st.staged = None;
        // The rest of the switch that was cut short (see the end of this
        // function): an earlier "go back" must not keep the update, which
        // was prepared after it, from starting.
        st.chosen = None;
        if !layout::no_efi_vars() {
            let _ = util::run(&["bootctl", "set-default", ""]);
        }
        st.save(l)?;
        util::log(&format!("update {id} was already activated; the record was brought up to date"));
        return Ok(None);
    }
    // A package change inside it (add_to_staged) that was cut short: some
    // program or library may be half there. It is made afresh instead.
    let half = new_root.join("usr/lib/discovery/pacman/db.lck").exists();
    if half || !new_root.is_dir() || !image_whole(&staged, &new_root) && check_version(&new_root).is_err() {
        let mut st = State::read(l)?;
        drop_version(l, &mut st, &id)?;
        st.save(l)?;
        let why = "the prepared update was incomplete and has been removed";
        mark_switch_set_aside(l, &id, why);
        bail!("{why}");
    }
    // The update is all there and only its startup image on the boot
    // partition was lost with the power: it is put there again.
    if !image_whole(&staged, &new_root) {
        for e in live.iter().filter(|e| e.file.is_file()) {
            let _ = fs::remove_file(&e.file);
        }
        util::log(&format!("the startup image of update {id} was missing or cut short; putting it back"));
        place_waiting_image(l, &id, &new_root, &mut |_| {})?;
    }

    let base = l.etc_base(&id);
    if base.is_dir() {
        let rep = etcmerge::merge_etc(&base, &l.version_root(&booted).join("etc"), &new_root.join("etc"))?;
        util::log(&format!("settings carried over to {id}: {}", rep.summary()));
        for c in &rep.conflicts {
            util::log(&format!("  both changed /etc/{c}; the update's version is in /etc/{c}.pacnew"));
        }
    } else {
        util::log("no record of the earlier settings; skipping the settings carry-over");
        // Still never last week's password, nor an account less: nobody
        // could sign in with today's ('discovery undo' of a change whose
        // settings were not written down).
        people_as_now(&l.version_root(&booted).join("etc"), &new_root.join("etc"))?;
    }
    drive_folders(&new_root);
    // Flush the system drive before touching the boot partition.
    util::run_ok(&["sync", "-f", util::path_str(&new_root)]).ctx("could not write the update to the drive; it stays prepared and is tried again at the next shutdown")?;

    let active = l.entries_dir().join(format!("{ENTRY_PREFIX}{id}+{TRIES}.efi"));
    util::move_into_place(&staged, &active).ctx("could not activate the update on the boot partition")?;

    let mut st = State::read(l)?;
    st.staged = None;
    st.chosen = None;
    if !layout::no_efi_vars() {
        // An earlier "go back" (or the USB stick's repair) told the boot
        // loader to prefer an old version. The setting is cleared at every
        // switch, also when the record has no trace of it (build 5.48): a
        // setting that outlived its record would keep this update, and every
        // later one, from ever starting.
        let _ = util::run(&["bootctl", "set-default", ""]);
    }
    st.save(l)?;
    Ok(Some(id))
}

/// The folders the drives in the settings open in. A version made by
/// 'discovery undo' is a copy from before the change: a drive set to open at
/// startup since then came along in the settings, but not its folder, and a
/// drive slow to appear cannot get one once the system files are read-only.
fn drive_folders(new_root: &Path) {
    let tab = fs::read_to_string(new_root.join("etc/fstab")).unwrap_or_default();
    for at in crate::drives::folders(&tab) {
        if let Err(e) = fs::create_dir_all(new_root.join(at.trim_start_matches('/'))) {
            util::log(&format!("could not make the folder {at}: {e}"));
        }
    }
}

// ------------------------------------------------------------------ a switch that keeps failing

/// How many shutdowns in a row may fail to switch to the same prepared
/// update before it is set aside.
pub const SWITCH_TRIES: u32 = 3;

fn switch_record(l: &Layout) -> PathBuf {
    l.state.join("switch-failed")
}

/// A shutdown could not switch to the prepared update `id`. Returns how many
/// shutdowns in a row that makes for this update.
///
/// Before build 5.48 nothing counted: an update that could not be switched to
/// (a settings file that cannot be carried over, a drive that will not take
/// the write) was tried again at every shutdown for good, with no sign of
/// it, and while it waited package changes stayed refused and the weekly
/// updates stopped.
pub fn note_switch_failure(l: &Layout, id: &str, why: &str) -> u32 {
    let n = match read_switch_record(l) {
        Some((Some(n), old, _)) if old == id => n + 1,
        _ => 1,
    };
    let _ = util::write_atomic(&switch_record(l), format!("{n}\n{id}\n{}\n", why.replace('\n', " ")).as_bytes(), 0o644);
    n
}

/// The update was set aside after `SWITCH_TRIES` failed shutdowns (the
/// health check says so until a later update is switched to).
pub fn mark_switch_set_aside(l: &Layout, id: &str, why: &str) {
    let _ = util::write_atomic(&switch_record(l), format!("set aside\n{id}\n{}\n", why.replace('\n', " ")).as_bytes(), 0o644);
}

pub fn clear_switch_failures(l: &Layout) {
    let _ = fs::remove_file(switch_record(l));
}

/// (count, or None once set aside; the update; why).
fn read_switch_record(l: &Layout) -> Option<(Option<u32>, String, String)> {
    let t = fs::read_to_string(switch_record(l)).ok()?;
    let mut lines = t.lines();
    let (first, id, why) = (lines.next()?, lines.next()?, lines.next().unwrap_or(""));
    Some((first.parse::<u32>().ok(), id.to_string(), why.to_string()))
}

/// The update that was set aside because it could not be switched to, and why.
pub fn switch_set_aside(l: &Layout) -> Option<(String, String)> {
    match read_switch_record(l)? {
        (None, id, why) => Some((id, why)),
        _ => None,
    }
}

// ------------------------------------------------------------------ pinned versions

/// The time used for checkpoint decisions (shiftable so it can be tested).
fn clock() -> i64 {
    util::now_unix() + std::env::var("DISCOVERY_TIME_SHIFT").ok().and_then(|s| s.parse::<i64>().ok()).unwrap_or(0)
}

/// Keep a version for good. `kind` is "original", "checkpoint" or "manual".
/// There is one original and one checkpoint; a new one replaces the old.
pub fn pin(l: &Layout, id: &str, kind: &str, label: &str) -> Result<()> {
    ensure_top(l)?;
    if !l.version_root(id).is_dir() || !entries(l).iter().any(|e| e.id == id && !e.staged && !e.failed()) {
        bail!("there is no startable version named {id}");
    }
    let mut st = State::read(l)?;
    add_pin(&mut st.pins, id, kind, label, clock());
    st.save(l)
}

fn add_pin(pins: &mut Vec<Pin>, id: &str, kind: &str, label: &str, time: i64) {
    if kind != "manual" {
        pins.retain(|p| p.kind != kind);
    }
    match pins.iter_mut().find(|p| p.id == id) {
        // The original is kept for good already.
        Some(p) if p.kind == "original" && kind == "manual" => {}
        // The checkpoint is not: it moves on after a month, and the version
        // it leaves is cleaned up. Pinned by hand, it becomes a pin of its
        // own (until 5.165 it stayed only the checkpoint, and went with it).
        Some(p) => {
            p.kind = kind.to_string();
            p.label = label.to_string();
        }
        None => pins.push(Pin { id: id.to_string(), kind: kind.to_string(), label: label.to_string(), time }),
    }
}

/// Let a pinned version be cleaned up like any other. Returns what it was.
pub fn unpin(l: &Layout, id: &str) -> Result<Pin> {
    let mut st = State::read(l)?;
    let Some(i) = st.pins.iter().position(|p| p.id == id) else { bail!("that version is not pinned") };
    let p = st.pins.remove(i);
    st.save(l)?;
    Ok(p)
}

/// Decide whether the checkpoint should move, and to which version.
/// `candidates` are startable versions that were not gone back from, with
/// the time each first started properly.
pub fn pick_checkpoint(candidates: &[(String, i64)], pins: &[Pin], now: i64) -> Option<String> {
    let current = pins.iter().find(|p| p.kind == "checkpoint");
    if let Some(c) = current {
        if now - c.time < CHECKPOINT_EVERY_DAYS * 86_400 {
            return None;
        }
    }
    let original = pins.iter().find(|p| p.kind == "original").map(|p| p.id.as_str());
    candidates
        .iter()
        .filter(|(id, proven)| now - proven >= CHECKPOINT_PROVEN_DAYS * 86_400 && Some(id.as_str()) != original)
        .map(|(id, _)| id.clone())
        .max()
        .filter(|id| current.map(|c| &c.id != id).unwrap_or(true))
}

fn refresh_checkpoint(l: &Layout, st: &mut State) {
    let ents = entries(l);
    let candidates: Vec<(String, i64)> = list_ids(l)
        .into_iter()
        .filter(|id| !st.rejected.contains(id) && ents.iter().any(|e| &e.id == id && !e.staged && e.tries_left.is_none()))
        .filter_map(|id| st.proven.get(&id).map(|t| (id.clone(), *t)))
        .collect();
    if let Some(id) = pick_checkpoint(&candidates, &st.pins, clock()) {
        st.pins.retain(|p| p.kind != "checkpoint");
        // One already pinned by hand stays as it is and serves as both.
        if st.pin_of(&id).is_none() {
            st.pins.push(Pin { id: id.clone(), kind: "checkpoint".into(), label: String::new(), time: clock() });
            util::log(&format!("version {id} is the new checkpoint"));
        }
    }
}

/// A shadow file with the passwords of the given accounts brought in line
/// with the current ones. Accounts the file does not have are left out.
pub fn shadow_with_passwords(pinned: &str, current: &str, accounts: &[String]) -> String {
    let line_for = |name: &str| current.lines().find(|l| l.split(':').next() == Some(name));
    let mut out: Vec<&str> = Vec::new();
    for l in pinned.lines() {
        let name = l.split(':').next().unwrap_or("");
        match (accounts.iter().any(|a| a == name), line_for(name)) {
            (true, Some(now)) => out.push(now),
            _ => out.push(l),
        }
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// People's accounts (not system ones) in a passwd file.
pub fn human_accounts(passwd: &str) -> Vec<String> {
    passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let uid: u32 = f.get(2)?.parse().ok()?;
            (1000..60000).contains(&uid).then(|| f[0].to_string())
        })
        .collect()
}

/// Keep the sign-in passwords in every other version the same as today's, so
/// one that is gone back to (or chosen in the start menu) can be signed in to
/// after a password change. Until 5.164 only pinned versions got them: going
/// back to last week's version asked for last week's password.
pub fn sync_passwords(l: &Layout) -> Result<usize> {
    ensure_top(l)?;
    let booted = booted_id()?;
    let st = State::read(l)?;
    let now = People::read(&l.version_root(&booted).join("etc"));
    if now.passwd.is_empty() || now.shadow.is_empty() {
        return Ok(0);
    }
    let mut changed = 0;
    // A prepared update gets them with the other settings, when it is
    // switched to (finalize); one still being made is left alone.
    for id in list_ids(l).into_iter().filter(|id| *id != booted && st.staged.as_ref() != Some(id) && st.unfinished.as_ref() != Some(id)) {
        changed += usize::from(bring_up_to(&l.version_root(&id).join("etc"), &now)?);
    }
    Ok(changed)
}

fn bring_up_to(etc: &Path, now: &People) -> Result<bool> {
    let old = People::read(etc);
    if old.passwd.is_empty() || old.shadow.is_empty() {
        return Ok(false);
    }
    let new = old.brought_up_to(now);
    if new != old {
        new.write(etc, &old)?;
    }
    Ok(new != old)
}

/// Passwords and people as in the running version's /etc.
fn people_as_now(from: &Path, to: &Path) -> Result<bool> {
    let now = People::read(from);
    if now.passwd.is_empty() || now.shadow.is_empty() {
        return Ok(false);
    }
    bring_up_to(to, &now)
}

/// The lists that say who has an account, as text.
#[derive(Debug, Clone, Default, PartialEq)]
struct People {
    passwd: String,
    shadow: String,
    group: String,
    gshadow: String,
    subuid: String,
    subgid: String,
}

impl People {
    fn read(etc: &Path) -> People {
        let r = |f: &str| fs::read_to_string(etc.join(f)).unwrap_or_default();
        People { passwd: r("passwd"), shadow: r("shadow"), group: r("group"), gshadow: r("gshadow"), subuid: r("subuid"), subgid: r("subgid") }
    }

    /// passwd last: an account is there once everything about it is.
    fn write(&self, etc: &Path, old: &People) -> Result<()> {
        for (f, new, old, mode) in [
            ("group", &self.group, &old.group, 0o644),
            ("gshadow", &self.gshadow, &old.gshadow, 0o600),
            ("subuid", &self.subuid, &old.subuid, 0o644),
            ("subgid", &self.subgid, &old.subgid, 0o644),
            ("shadow", &self.shadow, &old.shadow, 0o600),
            ("passwd", &self.passwd, &old.passwd, 0o644),
        ] {
            if new != old {
                util::write_atomic(&etc.join(f), new.as_bytes(), mode)?;
            }
        }
        Ok(())
    }

    /// These lists with today's passwords, and with the people whose accounts
    /// were made since: without them, someone could not sign in after going
    /// back, and the next update from there would have dropped their account
    /// for good. Nobody is ever taken out.
    fn brought_up_to(&self, now: &People) -> People {
        let mut p = self.clone();
        p.shadow = shadow_with_passwords(&p.shadow, &now.shadow, &human_accounts(&now.passwd));
        for name in human_accounts(&now.passwd) {
            let (Some(line), Some(secret)) = (line_of(&now.passwd, &name), line_of(&now.shadow, &name)) else { continue };
            let (uid, gid) = (field(line, 2), field(line, 3));
            if line_of(&p.passwd, &name).is_some() || p.passwd.lines().any(|l| field(l, 2) == uid) {
                continue;
            }
            // Their own group. A number that means another group here would
            // hand them that group's files.
            let Some(own) = now.group.lines().find(|l| field(l, 2) == gid) else { continue };
            match line_of(&p.group, field(own, 0)) {
                Some(l) if field(l, 2) == gid => {}
                None if !p.group.lines().any(|l| field(l, 2) == gid) => {
                    add_line(&mut p.group, own);
                    if let Some(l) = line_of(&now.gshadow, field(own, 0)) {
                        add_line(&mut p.gshadow, l);
                    }
                }
                _ => continue,
            }
            p.group = in_groups_as(&p.group, &now.group, &name);
            p.gshadow = in_groups_as(&p.gshadow, &now.gshadow, &name);
            for (mine, theirs) in [(&mut p.subuid, &now.subuid), (&mut p.subgid, &now.subgid)] {
                if line_of(mine, &name).is_none() {
                    for l in theirs.lines().filter(|l| field(l, 0) == name) {
                        add_line(mine, l);
                    }
                }
            }
            if line_of(&p.shadow, &name).is_none() {
                add_line(&mut p.shadow, secret);
            }
            add_line(&mut p.passwd, line);
        }
        p
    }
}

fn field(line: &str, n: usize) -> &str {
    line.split(':').nth(n).unwrap_or("")
}

fn line_of<'a>(list: &'a str, name: &str) -> Option<&'a str> {
    list.lines().find(|l| !name.is_empty() && field(l, 0) == name)
}

fn add_line(list: &mut String, line: &str) {
    if !list.is_empty() && !list.ends_with('\n') {
        list.push('\n');
    }
    list.push_str(line);
    list.push('\n');
}

/// The groups in `list`, with `who` a member of each that has them in `now`.
fn in_groups_as(list: &str, now: &str, who: &str) -> String {
    let member = |l: &str| l.rsplit(':').next().unwrap_or("").split(',').any(|m| m == who);
    list.lines()
        .map(|l| {
            if member(l) || !line_of(now, field(l, 0)).is_some_and(member) {
                format!("{l}\n")
            } else if l.ends_with(':') {
                format!("{l}{who}\n")
            } else {
                format!("{l},{who}\n")
            }
        })
        .collect()
}

/// Runs after a version has started properly.
pub fn after_good_boot(l: &Layout) -> Result<()> {
    ensure_top(l)?;
    let booted = booted_id()?;
    let _ = fs::remove_dir_all(l.etc_base(&booted));
    let mut st = State::read(l)?;
    st.proven.entry(booted.clone()).or_insert_with(clock);
    refresh_checkpoint(l, &mut st);
    if st.staged.as_deref() == Some(booted.as_str()) {
        // The shutdown that switched to it was cut short (see finalize): an
        // earlier "go back" is over too.
        st.staged = None;
        st.chosen = None;
        if !layout::no_efi_vars() {
            let _ = util::run(&["bootctl", "set-default", ""]);
        }
    }
    if st.chosen.as_deref() == Some(booted.as_str()) {
        // Keep preferring it until the next update, but nothing more to do.
    }
    // A record that cannot be saved (a full drive) is reported at the end,
    // after the clean-up: removing old versions is what makes room again.
    let saved = st.save(l);
    // An old version that will not go away is tried again at the next
    // clean-up; the rest of what follows a good start still happens.
    if let Err(e) = prune(l, KEEP_OTHERS) {
        util::log(&format!("clean-up after a good start: {e}"));
    }
    crate::undo::prune(l);
    if let Err(e) = sync_passwords(l) {
        util::log(&format!("could not bring passwords in other versions up to date: {e}"));
    }
    saved
}

// ------------------------------------------------------------------ going back

pub fn previous_good(l: &Layout, than: &str) -> Option<String> {
    let ents = entries(l);
    list_ids(l)
        .into_iter()
        .rev()
        .find(|id| id.as_str() < than && ents.iter().any(|e| &e.id == id && !e.failed() && !e.staged))
}

/// Earlier versions that can be started, newest first.
pub fn earlier_good(l: &Layout, than: &str) -> Vec<String> {
    let ents = entries(l);
    list_ids(l)
        .into_iter()
        .rev()
        .filter(|id| id.as_str() < than && ents.iter().any(|e| &e.id == id && !e.failed() && !e.staged))
        .collect()
}

/// Tell the boot loader to start an earlier version from now on.
pub fn go_back(l: &Layout, target: Option<&str>) -> Result<String> {
    ensure_top(l)?;
    let booted = booted_id()?;
    let target = match target {
        Some(t) => {
            let ents = entries(l);
            if !ents.iter().any(|e| e.id == t && !e.staged) || !l.version_root(t).is_dir() {
                bail!("there is no version named {t}");
            }
            // The same rule as going back without a name, and as keeping a version.
            if ents.iter().any(|e| e.id == t && e.failed()) {
                bail!("the version from {} did not start when it was last tried, so it cannot be gone back to", id_when(t));
            }
            t.to_string()
        }
        None => previous_good(l, &booted).ok_or("there is no earlier version to go back to")?,
    };
    if target == booted {
        bail!("that is the version already running");
    }
    // The choice is recorded, then the boot loader is told, and only then is
    // a waiting update removed: if the boot loader refuses, the record is put
    // back and the update keeps waiting. (A record without the boot loader
    // setting does no harm; the setting without the record would keep later
    // updates from starting, because nothing would ever clear it.) The one
    // record says both things: with the update still noted as waiting, a
    // power cut before it was removed had the next shutdown switch to it,
    // away from the version gone back to.
    let mut st = State::read(l)?;
    let before = (st.chosen.clone(), st.staged.clone(), st.unfinished.clone());
    st.chosen = Some(target.clone());
    // (Never the running version: see cancel_staged_unless_running.)
    let dropped = st.staged.take().filter(|id| *id != booted);
    if dropped.is_some() {
        st.unfinished = dropped.clone();
    }
    st.save(l)?;
    if !layout::no_efi_vars() {
        if let Err(e) = util::run_ok(&["bootctl", "set-default", &format!("{ENTRY_PREFIX}{target}.efi")]) {
            (st.chosen, st.staged, st.unfinished) = before;
            let _ = st.save(l);
            return Err(e).ctx("could not tell the boot loader which version to start");
        }
    }
    if let Some(id) = dropped {
        stage_umount(l);
        // One that will not go now goes at the next clean-up.
        if let Err(e) = drop_version(l, &mut st, &id) {
            util::log(&format!("the update {id} that was waiting could not be removed yet: {e}"));
        }
        let _ = st.save(l);
    }
    let mut st = State::read(l)?;
    // A version picked on purpose is wanted again, even if it was left
    // earlier: it stays as a fallback instead of going at the next clean-up.
    let wanted_again = st.rejected.contains(&target);
    st.rejected.retain(|x| x != &target);
    let leaving = target < booted && !st.rejected.contains(&booted);
    if leaving {
        st.rejected.push(booted);
    }
    if wanted_again || leaving {
        st.save(l)?;
    }
    note_going_back(l, &target);
    Ok(target)
}

fn going_back_note(l: &Layout) -> PathBuf {
    l.run.join("going-back")
}

fn note_going_back(l: &Layout, target: &str) {
    let _ = fs::create_dir_all(&l.run);
    let _ = fs::write(going_back_note(l), target);
}

/// True from a "go back" until the restart that carries it out (the note is
/// in /run, which is emptied at every start). The weekly update waits for
/// that restart: prepared before it, the update would be made from the
/// version being left and would start instead of the one gone back to.
pub fn going_back(l: &Layout) -> bool {
    let chosen = State::load(l).chosen;
    chosen.is_some() && util::read_opt(&going_back_note(l)).map(|t| t.trim().to_string()) == chosen
}

/// What is installed now would be missing after the next restart: another
/// version is being prepared, waits for it, or was chosen to go back to.
pub fn restart_first(l: &Layout) -> bool {
    being_prepared(l) || State::load(l).staged.is_some() || going_back(l)
}

// ------------------------------------------------------------------ status

#[derive(Debug, Clone)]
pub struct VersionInfo {
    pub id: String,
    pub pin: Option<Day>,
    pub running: bool,
    pub waiting: bool,
    pub failed: bool,
    pub unproven: bool,
    pub next: bool,
    /// "Original", "Checkpoint" or "Pinned: name" when the version is kept for good.
    pub kept: Option<String>,
}

pub fn status(l: &Layout) -> Result<(Vec<VersionInfo>, State)> {
    ensure_top(l)?;
    let booted = booted_id()?;
    let st = State::read(l)?;
    let ents = entries(l);
    let ids = list_ids(l);
    let next = st
        .staged
        .clone()
        .or_else(|| st.chosen.clone())
        .or_else(|| ids.iter().rev().find(|id| ents.iter().any(|e| &e.id == *id && !e.staged && !e.failed())).cloned());
    let mut out: Vec<VersionInfo> = ids
        .iter()
        .map(|id| {
            let e = ents.iter().find(|e| &e.id == id && !e.staged);
            VersionInfo {
                id: id.clone(),
                pin: read_pin(&l.version_root(id)),
                running: *id == booted,
                waiting: st.staged.as_deref() == Some(id.as_str()),
                failed: e.map(|e| e.failed()).unwrap_or(false),
                unproven: e.map(|e| e.tries_left.is_some() && !e.failed()).unwrap_or(false),
                next: next.as_deref() == Some(id.as_str()),
                kept: st.pin_of(id).map(|p| p.title()),
            }
        })
        .collect();
    out.reverse();
    Ok((out, st))
}

// ------------------------------------------------------------------ rebuilding in place

/// Called after the startup image was rebuilt inside the running system (for
/// example by installing a driver): put it on the boot partition under the
/// name the boot loader already knows.
pub fn publish_in_place(l: &Layout) -> Result<Option<PathBuf>> {
    if std::env::var_os("DISCOVERY_STAGING").is_some() || std::env::var_os("DISCOVERY_INSTALLING").is_some() {
        return Ok(None); // the update or the installer places it itself
    }
    let Ok(booted) = booted_id() else { return Ok(None) };
    let uki = Path::new("/").join(UKI_IN_ROOT);
    let uki = std::env::var_os("DISCOVERY_UKI").map(PathBuf::from).unwrap_or(uki);
    if !uki.is_file() {
        bail!("the rebuilt startup image was not found at {}", uki.display());
    }
    // Try to mount it first, as updates do: otherwise the old image would
    // start next time with its kernel's modules gone.
    if ensure_esp(l).is_err() {
        bail!("the boot partition is not mounted at {}; the new startup image was not put in place", l.esp.display());
    }
    // Prepare and sign a copy next to it first, so a failed signature never
    // replaces the working, signed entry.
    let tmp = l.entries_dir().join(format!(".{ENTRY_PREFIX}{booted}.efi.new"));
    // The new image lies beside the old one until it is whole. On a small or
    // shared boot partition the older versions could have left no room for
    // that, and the old image stayed in use, with a kernel or drivers that
    // were no longer there (5.165). An update being prepared makes its own.
    let need = fs::metadata(&uki)?.len() + (16 << 20);
    if util::free_bytes(&l.esp).is_ok_and(|free| free < need) && !being_prepared(l) {
        if let Err(e) = fewer_versions(l, need) {
            util::log(&format!("making room for the rebuilt startup image: {e}"));
        }
    }
    util::copy_flush_rename(&uki, &tmp)?;
    if secure::keys_exist() {
        if let Err(e) = secure::sign(&tmp) {
            let _ = fs::remove_file(&tmp);
            return Err(Error(format!("the rebuilt startup image could not be signed for Secure Boot, so the old one was kept: {e}")));
        }
    }
    // Looked up last: a new version's first start being counted as good
    // meanwhile changes the name.
    let dest = entries(l)
        .into_iter()
        .find(|e| e.id == booted && !e.staged)
        .map(|e| e.file)
        .unwrap_or_else(|| l.entries_dir().join(format!("{ENTRY_PREFIX}{booted}.efi")));
    util::move_into_place(&tmp, &dest).ctx("could not put the rebuilt startup image in place")?;
    Ok(Some(dest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch_layout(tag: &str) -> Layout {
        let d = std::env::temp_dir().join(format!("discovery-unit-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("state")).unwrap();
        Layout { top: d.join("top"), esp: d.join("esp"), state: d.join("state"), logdir: d.join("log"), run: d.join("run") }
    }

    #[test]
    fn an_update_that_cannot_be_switched_to_is_counted_then_set_aside() {
        let l = scratch_layout("switch");
        let (a, b) = ("20261201.100000", "20261208.100000");
        assert_eq!(switch_set_aside(&l), None);
        assert_eq!(note_switch_failure(&l, a, "a settings file could not be copied"), 1);
        assert_eq!(note_switch_failure(&l, a, "a settings file could not be copied"), 2);
        // Another update starts its own count.
        assert_eq!(note_switch_failure(&l, b, "the drive is full"), 1);
        assert_eq!(note_switch_failure(&l, b, "the drive\nis full"), 2);
        assert_eq!(note_switch_failure(&l, b, "the drive is full"), SWITCH_TRIES);
        assert_eq!(switch_set_aside(&l), None, "counting is not yet set aside");
        mark_switch_set_aside(&l, b, "the drive is full");
        assert_eq!(switch_set_aside(&l), Some((b.to_string(), "the drive is full".to_string())));
        // A later failure of a new update counts from one again.
        assert_eq!(note_switch_failure(&l, a, "x"), 1);
        clear_switch_failures(&l);
        assert_eq!(switch_set_aside(&l), None);
    }

    #[test]
    fn the_package_list_download_is_seen_to_move() {
        let (f0, d0) = refresh_words(0, 2);
        assert_eq!(d0, "downloading the package list");
        let (f1, d1) = refresh_words(4_500_000, 20);
        assert!(f1 > f0 && d1.contains("so far") && !d1.contains("minutes"), "{d1}");
        let (f2, d2) = refresh_words(40_000_000, 200);
        assert!(f2 > f1 && f2 <= 0.05 + 1e-9 && d2.contains("several minutes"), "{d2}");
    }

    #[test]
    fn half_written_startup_images_go_once_they_are_old() {
        let l = scratch_layout("stray");
        let dir = l.entries_dir();
        fs::create_dir_all(&dir).unwrap();
        let keep = dir.join("discovery-20261101.090000.efi");
        // One of a program that is still at work, one of a program that is gone.
        let (mine, gone_one) = (util::startup_tmp_name(std::process::id()), "discovery-4294967295.tmp");
        for f in ["discovery.tmp", &mine, gone_one, ".discovery-20261101.090000.efi.new", "discovery-20261101.090000.efi", ".hidden"] {
            fs::write(dir.join(f), "x").unwrap();
        }
        assert_eq!(parse_entry_name(&util::startup_tmp_name(4242)), None, "a copy in progress is never taken for a startup entry");
        let now = util::now_unix();
        // Just written: a rebuild may be using them, unless its program was stopped.
        assert_eq!(clear_stray_startup_files(&l, now), vec![dir.join(gone_one)]);
        // Untouched for more than an hour: gone, and nothing else is.
        let mut gone = clear_stray_startup_files(&l, now + 3700);
        gone.sort();
        assert_eq!(gone, vec![dir.join(".discovery-20261101.090000.efi.new"), dir.join(&mine), dir.join("discovery.tmp")]);
        assert!(keep.is_file() && dir.join(".hidden").is_file());
    }

    #[test]
    fn a_damaged_startup_image_is_put_back_from_its_version() {
        let l = scratch_layout("mend-images");
        let (a, b, c, d) = ("20261201.100000", "20261208.100000", "20261215.100000", "20261222.100000");
        let mut image = vec![7u8; 9000];
        image[..2].copy_from_slice(b"MZ");
        image[60..64].copy_from_slice(&128u32.to_le_bytes());
        image[128..132].copy_from_slice(b"PE\0\0");
        fs::create_dir_all(l.entries_dir()).unwrap();
        let entry = |id: &str, more: &str| l.entries_dir().join(format!("discovery-{id}{more}.efi"));
        for id in [a, b, c, d] {
            fs::create_dir_all(l.version_root(id).join("boot")).unwrap();
            fs::write(l.version_root(id).join(UKI_IN_ROOT), &image).unwrap();
        }
        fs::write(entry(a, ""), &image).unwrap();
        fs::write(entry(b, "+3"), vec![0u8; 9000]).unwrap();
        fs::write(entry(c, ""), &image[..5000]).unwrap();
        fs::write(entry(d, ""), "nothing").unwrap();
        fs::write(l.version_root(d).join(UKI_IN_ROOT), "nothing either").unwrap();
        assert_eq!(mend_images(&l).unwrap(), [b, c]);
        assert_eq!(fs::read(entry(b, "+3")).unwrap(), image);
        assert_eq!(fs::read(entry(c, "")).unwrap(), image);
        assert_eq!(fs::read(entry(d, "")).unwrap(), b"nothing");
        assert!(mend_images(&l).unwrap().is_empty());
    }

    #[test]
    fn a_version_written_off_is_told_about_and_never_the_last_one() {
        let dir = std::env::temp_dir().join(format!("write-off-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let l = Layout { top: dir.join("top"), esp: dir.join("efi"), state: dir.join("state"), logdir: dir.join("log"), run: dir.join("run") };
        let (old, new) = ("20261201.100000", "20261208.100000");
        fs::create_dir_all(l.entries_dir()).unwrap();
        for id in [old, new] {
            fs::create_dir_all(l.version_root(id)).unwrap();
        }
        fs::write(l.entries_dir().join(format!("discovery-{new}.efi")), "new").unwrap();
        fs::write(l.entries_dir().join(format!("discovery-{old}+0-3.efi")), "old").unwrap();
        assert!(!write_off(&l, new).unwrap(), "the other one does not start either");
        fs::rename(l.entries_dir().join(format!("discovery-{old}+0-3.efi")), l.entries_dir().join(format!("discovery-{old}.efi"))).unwrap();
        assert!(!write_off(&l, old).unwrap(), "nothing came before it");
        assert!(write_off(&l, new).unwrap());
        let ents = entries(&l);
        assert!(ents.iter().any(|e| e.id == new && e.failed()) && ents.iter().any(|e| e.id == old && e.tries_left.is_none()));
        assert_eq!(rollback_of(&State::default(), &ents, old).unwrap().failed, new);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rollback_is_seen_and_answered() {
        let mut st = State::default();
        let e = |id: &str, tries: Option<u32>| Entry { id: id.into(), file: PathBuf::from(format!("/x/{id}")), tries_left: tries, staged: false };
        let old = "20261201.100000";
        let new = "20261208.100000";
        assert_eq!(rollback_of(&st, &[e(old, None)], old), None, "nothing failed");
        let r = rollback_of(&st, &[e(old, None), e(new, Some(0))], old).unwrap();
        assert_eq!((r.failed.as_str(), r.answered), (new, false), "seen from the boot entry before the clean-up");
        st.failed.push(new.into());
        st.rollback_ack = Some(new.into());
        assert!(rollback_of(&st, &[e(old, None)], old).unwrap().answered);
        assert_eq!(rollback_of(&st, &[], "20261215.100000"), None, "a newer version started fine since");
        st.failed_pins.insert(new.into(), "2026/12/05".into());
        assert_eq!(last_failed_pin(&st).map(|d| d.dash()), Some("2026-12-05".to_string()));
    }

    #[test]
    fn damaged_state_is_read_from_its_copy_or_the_drive_never_empty() {
        let l = scratch_layout("state");
        assert!(State::read(&l).unwrap().pins.is_empty(), "no record yet reads as empty");
        let broken = b"{\"pins\": [ {\"id\": ";
        fs::write(l.state_file(), broken).unwrap();
        assert!(State::read(&l).is_err(), "with the drive closed, a damaged record must not read as empty");
        assert!(State::load(&l).pins.is_empty(), "showing things still works");
        assert!(read_entries(&l).is_err(), "a boot partition that cannot be listed is an error");
        // Made again from the drive: what a clean-up would take is kept.
        let ids: Vec<String> = (1..=8).map(|d| format!("2026120{d}.100000")).collect();
        fs::create_dir_all(l.entries_dir()).unwrap();
        for id in &ids {
            fs::create_dir_all(l.version_root(id).join("etc/discovery")).unwrap();
            fs::write(l.version_root(id).join("etc/discovery/pin"), "2026/11/30\n").unwrap();
            let tries = if id == &ids[6] { "+0-3" } else { "" };
            fs::write(l.entries_dir().join(format!("discovery-{id}{tries}.efi")), "x").unwrap();
        }
        let st = State::read(&l).unwrap();
        assert_eq!(st.versions.len(), 8);
        assert_eq!(st.meta(&ids[3]).unwrap().pin, "2026/11/30");
        let pins: Vec<(&str, &str)> = st.pins.iter().map(|p| (p.id.as_str(), p.kind.as_str())).collect();
        assert_eq!(pins, vec![(ids[0].as_str(), "original"), (ids[1].as_str(), "manual")]);
        // Saved once, there is a copy, and that one knows everything.
        let mut st = st;
        st.pins[1].label = "Before the trip".into();
        st.save(&l).unwrap();
        for text in [&b""[..], &[0u8; 700][..], broken] {
            fs::write(l.state_file(), text).unwrap();
            assert_eq!(State::read(&l).unwrap().pins[1].label, "Before the trip");
        }
        fs::remove_file(l.state_file()).unwrap();
        assert_eq!(State::read(&l).unwrap().pins[1].label, "Before the trip");
        // And with both damaged, the drive again.
        fs::write(l.state_file(), broken).unwrap();
        fs::write(l.state_copy(), broken).unwrap();
        assert_eq!(State::read(&l).unwrap().pins.len(), 2);
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn cannot_remove_a_version_when_startup_entries_cannot_be_listed() {
        let l = scratch_layout("unreadable-startup");
        let id = "20261208.100000";
        let mut st = State { unfinished: Some(id.into()), ..Default::default() };
        // The startup partition is missing/unreadable. The removal path must
        // not pretend that every entry was removed, nor forget the version.
        assert!(drop_version(&l, &mut st, id).is_err());
        assert_eq!(st.unfinished.as_deref(), Some(id));
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn a_folder_in_the_way_of_an_entry_starts_nothing() {
        let l = scratch_layout("unremovable-startup");
        let id = "20261208.100000";
        let path = l.entries_dir().join(format!("{ENTRY_PREFIX}{id}.efi"));
        // No startup manager starts a folder: an update that can't be
        // switched to because of one is still set aside (tests/versions.sh).
        fs::create_dir_all(&path).unwrap();
        assert!(!startable(&read_entries(&l).unwrap(), id), "a directory is not a bootable startup entry");
        remove_entries(&l, id).unwrap();
        assert!(path.is_dir());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, "image").unwrap();
        assert!(startable(&read_entries(&l).unwrap(), id));
        remove_entries(&l, id).unwrap();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn a_real_entry_that_cannot_be_removed_keeps_the_version() {
        use std::os::unix::fs::PermissionsExt;
        let l = scratch_layout("held-startup");
        fs::create_dir_all(l.entries_dir()).unwrap();
        let id = "20261208.100000";
        let path = l.entries_dir().join(format!("{ENTRY_PREFIX}{id}.efi"));
        fs::write(&path, "image").unwrap();
        let mut st = State { unfinished: Some(id.into()), ..Default::default() };
        fs::set_permissions(l.entries_dir(), fs::Permissions::from_mode(0o555)).unwrap();
        {
            let _as = if util::is_root() { Some(util::AsUser::enter(65534, 65534).unwrap()) } else { None };
            assert!(startable(&read_entries(&l).unwrap(), id));
            assert!(drop_version(&l, &mut st, id).is_err());
        }
        assert_eq!(st.unfinished.as_deref(), Some(id));
        assert!(path.is_file());
        fs::set_permissions(l.entries_dir(), fs::Permissions::from_mode(0o755)).unwrap();
        remove_entries(&l, id).unwrap();
        assert!(!path.exists());
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn unreadable_version_inventory_keeps_the_recovery_record() {
        use std::os::unix::fs::PermissionsExt;
        let l = scratch_layout("unreadable-inventory");
        let (running, older, gone) = ("20261208.100000", "20261201.100000", "20261125.100000");
        for id in [running, older] {
            fs::create_dir_all(l.version_root(id)).unwrap();
        }
        for id in [older, gone] {
            fs::create_dir_all(l.etc_base(id)).unwrap();
            fs::write(l.etc_base(id).join("settings"), "saved").unwrap();
        }
        let mut st = State {
            versions: [running, older, gone].iter().map(|id| Meta { id: id.to_string(), created: 0, pin: "2026/12/01".into(), parent: None, origin: "".into() }).collect(),
            proven: [(older.into(), 42)].into_iter().collect(),
            rejected: vec![older.into()],
            ..Default::default()
        };
        // Known paths can still be stat'ed, but the inventory can't be read.
        // The filesystem-user guard makes this realistic in root CI too.
        fs::set_permissions(l.sys_dir(), fs::Permissions::from_mode(0o111)).unwrap();
        {
            let _as = util::AsUser::enter(65534, 65534).unwrap();
            assert!(l.version_root(running).is_dir());
            assert!(fs::read_dir(l.sys_dir()).is_err());
            forget_gone(&l, &mut st, running);
        }
        fs::set_permissions(l.sys_dir(), fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(st.versions.len(), 3, "an unreadable list is not evidence that versions are gone");
        assert_eq!(st.proven.get(older), Some(&42));
        assert!(st.rejected.contains(&older.to_string()));
        assert!(l.etc_base(older).join("settings").is_file());
        // When the inventory is readable, really missing versions are
        // forgotten as usual, not the system copies that still exist.
        forget_gone(&l, &mut st, running);
        assert_eq!(st.versions.len(), 2);
        assert!(l.etc_base(older).join("settings").is_file());
        assert!(!l.etc_base(gone).exists());
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn cancelling_never_removes_the_running_version() {
        let l = scratch_layout("cancel");
        let ents = l.entries_dir();
        fs::create_dir_all(&ents).unwrap();
        // The record still says "waiting" for the version that is running.
        let running = "20261208.100000";
        fs::create_dir_all(l.version_root(running).join("etc")).unwrap();
        let live = ents.join(format!("{ENTRY_PREFIX}{running}+3.efi"));
        fs::write(&live, b"image").unwrap();
        State { staged: Some(running.into()), ..Default::default() }.save(&l).unwrap();
        assert_eq!(cancel_staged_unless_running(&l, Some(running)).unwrap(), None);
        assert!(l.version_root(running).join("etc").is_dir() && live.is_file(), "the running version and its startup entry stay");
        assert_eq!(State::read(&l).unwrap().staged, None, "only the record is corrected");
        // An update that really is waiting is still dropped (its copy is already gone here).
        let waiting = "20261209.100000";
        let file = ents.join(format!("{ENTRY_PREFIX}{waiting}.efi.staged"));
        fs::write(&file, b"image").unwrap();
        State { staged: Some(waiting.into()), ..Default::default() }.save(&l).unwrap();
        assert_eq!(cancel_staged_unless_running(&l, Some(running)).unwrap().as_deref(), Some(waiting));
        assert!(!file.exists() && live.is_file());
        assert_eq!(State::read(&l).unwrap().staged, None);
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn going_back_is_known_until_the_choice_changes() {
        let l = scratch_layout("goingback");
        let old = "20261201.100000";
        State { chosen: Some(old.into()), ..Default::default() }.save(&l).unwrap();
        assert!(!going_back(&l), "a choice from before this start is not waiting for a restart");
        note_going_back(&l, old);
        assert!(going_back(&l));
        assert!(restart_first(&l), "an app installed now goes into the version being left");
        // An update switched to since (or another choice) ends it.
        State::default().save(&l).unwrap();
        assert!(!going_back(&l) && !restart_first(&l));
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn a_sudo_settings_file_is_kept_only_when_the_check_ran_and_said_yes() {
        let said = |code: i32| -> Result<util::Output> { Ok(util::Output { code, out: String::new(), err: String::new() }) };
        assert!(sudo_said_yes(&said(0)));
        assert!(!sudo_said_yes(&said(1)), "sudo cannot read it");
        assert!(!sudo_said_yes(&said(-1)), "the check was stopped");
        assert!(!sudo_said_yes(&Err(Error("could not start 'chroot'".into()))), "the check could not be run");
    }

    #[test]
    fn a_waiting_entry_alone_cannot_be_started() {
        let e = |id: &str, staged: bool| Entry { id: id.into(), file: PathBuf::from(format!("/x/{id}")), tries_left: None, staged };
        let ents = [e("20261201.100000", false), e("20261208.100000", true)];
        assert!(startable(&ents, "20261201.100000"));
        assert!(!startable(&ents, "20261208.100000"), "what a preparation that was cut short leaves behind");
        assert!(!startable(&ents, "20261209.100000"), "no entry at all");
    }

    #[test]
    fn ids() {
        assert!(valid_id("20261203.141502"));
        assert!(!valid_id("20261203-141502"));
        assert!(!valid_id("2026120.3141502"));
        assert!(!valid_id("latest"));
        let id = new_id();
        assert!(valid_id(&id), "{id}");
    }

    #[test]
    fn a_new_version_is_named_after_the_running_one_whatever_the_clock_says() {
        let running = "20261203.141502";
        assert_eq!(id_after(running, id_unix(running) + 86_400), "20261204.141502");
        assert_eq!(id_after(running, 0), "20261203.141503", "a clock that was set back");
        assert_eq!(id_after("test", 86_400), "19700102.000000");
    }

    #[test]
    fn a_new_version_is_named_after_every_other_with_a_clock_set_back() {
        // Gone back from a pinned version to the one before it; then the
        // clock lost its time. A name before the pinned one would never
        // start, and the pinned one's own name was waited for without end.
        let l = scratch_layout("names");
        let (running, pinned) = ("20261203.141502", "20261203.141503");
        for id in [running, pinned] {
            fs::create_dir_all(l.version_root(id)).unwrap();
        }
        assert_eq!(next_id(&l, running, 0), "20261203.141504");
        assert_eq!(next_id(&l, running, id_unix(running) + 86_400), "20261204.141502");
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn an_image_cut_short_is_not_whole() {
        let l = scratch_layout("whole");
        let root = l.version_root("20261203.141502");
        fs::create_dir_all(root.join("boot")).unwrap();
        fs::write(root.join(UKI_IN_ROOT), b"startup image").unwrap();
        let f = l.state.join("entry.efi");
        assert!(!image_whole(&f, &root), "not there");
        for (bytes, whole) in [(&b""[..], false), (b"startup", false), (b"startup image", true), (b"startup image, signed", true)] {
            fs::write(&f, bytes).unwrap();
            assert_eq!(image_whole(&f, &root), whole);
        }
        assert!(!image_whole(&l.state, &root), "a folder in the way is no image");
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn entry_names() {
        assert_eq!(parse_entry_name("discovery-20261203.141502.efi"), Some(("20261203.141502".into(), None, false)));
        assert_eq!(parse_entry_name("discovery-20261203.141502+3.efi"), Some(("20261203.141502".into(), Some(3), false)));
        assert_eq!(parse_entry_name("discovery-20261203.141502+2-1.efi"), Some(("20261203.141502".into(), Some(2), false)));
        assert_eq!(parse_entry_name("discovery-20261203.141502+0-3.efi"), Some(("20261203.141502".into(), Some(0), false)));
        assert_eq!(
            parse_entry_name("discovery-20261203.141502.efi.staged"),
            Some(("20261203.141502".into(), None, true))
        );
        assert_eq!(parse_entry_name("discovery.tmp"), None);
        assert_eq!(parse_entry_name("arch-linux.efi"), None);
        assert_eq!(parse_entry_name("discovery-oops.efi"), None);
    }

    #[test]
    fn pinning_the_checkpoint_by_hand_keeps_it() {
        let mut pins = vec![];
        add_pin(&mut pins, "v1", "original", "", 1);
        add_pin(&mut pins, "v3", "checkpoint", "", 2);
        add_pin(&mut pins, "v3", "manual", "before the trip", 3);
        // The next checkpoint takes the place of the last one, and of nothing pinned by hand.
        add_pin(&mut pins, "v5", "checkpoint", "", 4);
        add_pin(&mut pins, "v1", "manual", "", 5);
        let kinds: Vec<(&str, &str)> = pins.iter().map(|p| (p.id.as_str(), p.kind.as_str())).collect();
        assert_eq!(kinds, [("v1", "original"), ("v3", "manual"), ("v5", "checkpoint")]);
        assert_eq!(pins[1].title(), "Pinned: before the trip");
    }

    #[test]
    fn checkpoint_choice() {
        let day = 86_400;
        let now = 2_000_000_000;
        let pin = |id: &str, kind: &str, age_days: i64| Pin { id: id.into(), kind: kind.into(), label: String::new(), time: now - age_days * day };
        let v = |id: &str, proven_days_ago: i64| (id.to_string(), now - proven_days_ago * day);
        let original = pin("v1", "original", 100);
        // Nothing has been in use for two weeks yet.
        assert_eq!(pick_checkpoint(&[v("v2", 13), v("v3", 6)], &[original.clone()], now), None);
        // The newest version that has: v3, not the older v2, and never the original.
        assert_eq!(pick_checkpoint(&[v("v1", 100), v("v2", 30), v("v3", 15), v("v4", 2)], &[original.clone()], now).as_deref(), Some("v3"));
        // A checkpoint younger than a month stays put.
        assert_eq!(pick_checkpoint(&[v("v3", 40), v("v5", 20)], &[original.clone(), pin("v3", "checkpoint", 29)], now), None);
        // After a month it moves forward.
        assert_eq!(pick_checkpoint(&[v("v3", 45), v("v5", 20)], &[original.clone(), pin("v3", "checkpoint", 31)], now).as_deref(), Some("v5"));
        // With nothing newer to move to, it stays.
        assert_eq!(pick_checkpoint(&[v("v3", 45), v("v6", 3)], &[original, pin("v3", "checkpoint", 31)], now), None);
    }

    #[test]
    fn passwords_in_pinned_versions() {
        let passwd = "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\nsam:x:1001:1001::/home/sam:/bin/bash\ncups:x:209:209::/:/usr/bin/nologin\nnobody:x:65534:65534::/:/usr/bin/nologin\n";
        assert_eq!(human_accounts(passwd), vec!["al", "sam"]);
        let pinned = "root:!:19000::::::\nal:OLD:19000:0:99999:7:::\ncups:!*:19000::::::\n";
        let current = "root:ROOTNEW:19500::::::\nal:NEW:19500:0:99999:7:::\nsam:SAM:19500:0:99999:7:::\ncups:CHANGED:19500::::::\n";
        let out = shadow_with_passwords(pinned, current, &human_accounts(passwd));
        // Only the people's passwords follow; system accounts and missing accounts are left alone.
        assert_eq!(out, "root:!:19000::::::\nal:NEW:19500:0:99999:7:::\ncups:!*:19000::::::\n");
    }

    #[test]
    fn someone_who_came_since_has_an_account_after_going_back() {
        let then = People {
            passwd: "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\n".into(),
            shadow: "root:!:1::::::\nal:OLD:1:0:99999:7:::\n".into(),
            group: "root:x:0:\nwheel:x:998:al\nvideo:x:985:\nal:x:1000:\n".into(),
            gshadow: "root:::\nwheel:!*::al\nvideo:!*::\nal:!::\n".into(),
            subuid: "al:100000:65536\n".into(),
            subgid: "al:100000:65536\n".into(),
        };
        let now = People {
            passwd: then.passwd.clone() + "newpkg:x:970:970::/:/usr/bin/nologin\nsam:x:1001:1001:Sam:/home/sam:/bin/bash\n",
            shadow: "root:!:1::::::\nal:NEW:2:0:99999:7:::\nnewpkg:!*:2::::::\nsam:SAM:2:0:99999:7:::\n".into(),
            group: "root:x:0:\nwheel:x:998:al,sam\nvideo:x:985:sam\nal:x:1000:\nnewpkg:x:970:sam\nsam:x:1001:\n".into(),
            gshadow: "root:::\nwheel:!*::al,sam\nvideo:!*::sam\nal:!::\nnewpkg:!*::sam\nsam:!::\n".into(),
            subuid: "al:100000:65536\nsam:165536:65536\n".into(),
            subgid: "al:100000:65536\nsam:165536:65536\n".into(),
        };
        let p = then.brought_up_to(&now);
        assert_eq!(p.passwd, then.passwd.clone() + "sam:x:1001:1001:Sam:/home/sam:/bin/bash\n");
        assert_eq!(p.shadow, "root:!:1::::::\nal:NEW:2:0:99999:7:::\nsam:SAM:2:0:99999:7:::\n");
        assert_eq!(p.group, "root:x:0:\nwheel:x:998:al,sam\nvideo:x:985:sam\nal:x:1000:\nsam:x:1001:\n");
        assert_eq!(p.gshadow, "root:::\nwheel:!*::al,sam\nvideo:!*::sam\nal:!::\nsam:!::\n");
        assert_eq!(p.subuid, now.subuid);
        assert_eq!(p.brought_up_to(&now), p, "once is enough");
        // The same from folder to folder, as when a change is undone.
        let d = std::env::temp_dir().join(format!("discovery-people-{}", std::process::id()));
        for (n, x) in [("then", &then), ("now", &now)] {
            fs::create_dir_all(d.join(n)).unwrap();
            x.write(&d.join(n), &People::default()).unwrap();
        }
        assert!(people_as_now(&d.join("now"), &d.join("then")).unwrap());
        assert_eq!(People::read(&d.join("then")), p);
        assert!(!people_as_now(&d.join("now"), &d.join("then")).unwrap());
        assert!(!people_as_now(&d.join("nowhere"), &d.join("then")).unwrap());
        let _ = fs::remove_dir_all(&d);
        // An account taken away since stays where it is.
        assert_eq!(p.brought_up_to(&then).passwd, p.passwd);
        // Its number belongs to someone else there: not touched.
        let mut other = then.clone();
        other.passwd.push_str("eve:x:1001:1002::/home/eve:/bin/bash\n");
        assert_eq!(other.brought_up_to(&now).passwd, other.passwd);
        let mut other = then.clone();
        other.group.push_str("games:x:1001:\n");
        assert_eq!(other.brought_up_to(&now).passwd, other.passwd);
    }

    #[test]
    fn mirrorlist() {
        let day = Day { y: 2026, m: 11, d: 30 };
        let m = mirrorlist_for(day, None);
        assert!(m.contains("Server = https://archive.archlinux.org/repos/2026/11/30/$repo/os/$arch\n"));
        assert!(!m.contains("CacheServer"));
        // The nearby mirror is asked first, so its line comes before the archive's.
        let m = mirrorlist_for(day, Some(FAST_MIRROR));
        let (fast, dated) = (m.find("CacheServer = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n").unwrap(), m.find("Server = https://archive.archlinux.org/repos/2026/11/30/").unwrap());
        assert!(fast < dated);
        assert_eq!(m.lines().filter(|l| !l.starts_with('#')).count(), 2);
        // The date comes back out of it when the note of it is lost.
        assert_eq!(pin_in_mirrorlist(&m), Some(day));
        assert_eq!(pin_in_mirrorlist("Server = https://geo.mirror.pkgbuild.com/$repo/os/$arch\n"), None);
    }

    #[test]
    fn fast_mirror_choice() {
        assert_eq!(fast_mirror_from(None, false).as_deref(), Some(FAST_MIRROR));
        assert_eq!(fast_mirror_from(Some("off\n"), false), None);
        assert_eq!(fast_mirror_from(Some("# my note\n\noff\n"), false), None);
        assert_eq!(fast_mirror_from(Some("https://mirror.example.org/archlinux/\n"), false).as_deref(), Some("https://mirror.example.org/archlinux"));
        // Nothing that is not a plain https address reaches pacman's settings.
        assert_eq!(fast_mirror_from(Some("http://plain.example.org"), false).as_deref(), Some(FAST_MIRROR));
        assert_eq!(fast_mirror_from(Some("https://x.org/a b\nServer = evil"), false).as_deref(), Some(FAST_MIRROR));
        assert_eq!(fast_mirror_from(Some(""), false).as_deref(), Some(FAST_MIRROR));
        // A private archive has its own files: no public mirror unless one is named.
        assert_eq!(fast_mirror_from(None, true), None);
        assert_eq!(fast_mirror_from(Some("https://mirror.example.org"), true).as_deref(), Some("https://mirror.example.org"));
    }

    #[test]
    fn retired_folders_go_only_from_discovery_places() {
        let r = std::env::temp_dir().join(format!("obsolete-{}", std::process::id()));
        let _ = fs::remove_dir_all(&r);
        for d in ["usr/share/icons/Discovery-Borealis/48x48/apps", "usr/share/icons/Discovery", "usr/lib/keep", "usr/share/discovery"] {
            fs::create_dir_all(r.join(d)).unwrap();
        }
        fs::write(r.join("usr/share/icons/Discovery-Borealis/48x48/apps/a.png"), b"x").unwrap();
        fs::write(r.join("usr/share/discovery/old.txt"), b"x").unwrap();
        fs::write(r.join(OBSOLETE), "# test\nusr/share/icons/Discovery-Borealis/\nusr/share/icons/\nusr/lib/keep/\nusr/share/discovery/old.txt\n").unwrap();
        remove_obsolete(&r);
        assert!(!r.join("usr/share/icons/Discovery-Borealis").exists());
        assert!(r.join("usr/share/icons/Discovery").is_dir() && r.join("usr/lib/keep").is_dir());
        assert!(!r.join("usr/share/discovery/old.txt").exists());
        let _ = fs::remove_dir_all(&r);
    }
}
