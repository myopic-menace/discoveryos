//! A new computer brought back from a Discovery backup (5.153): the
//! installer is pointed at the backup drive and the files, the apps and the
//! look come back.
//!
//! The installer copies the files as its very last step, when DiscoveryOS
//! itself is already complete on the drive and would start. So a copy that
//! is put off, cut short by a power cut or stopped by an unplugged drive
//! costs nothing: what is left is written down (`bring-back.json`), and the
//! installed system carries on by itself whenever the drive is plugged in
//! (discovery-bring-back.service). Settings and app data come first, so they
//! are there before anyone signs in; the big folders follow.
//!
//! What is on the drive is not trusted, as anyone may have written it:
//! - the drive is opened read-only, down to its lock, with no link on it
//!   followed and no journal replayed: not a byte on it changes;
//! - everything is written with the new account's own rights, never root's.
//!   The copying program may read any file (the backup's owner numbers mean
//!   nothing here) but can only write where the account itself can;
//! - only files, folders and links are copied, links as links. Device files,
//!   owners, set-user marks and permissions for others to write are left out.
//!
//! What the person already has always wins. A file is replaced only while it
//! is exactly the one every new account starts with.

use crate::about::{self, About};
use crate::backup::{self, Drive, Keep};
use crate::careful::Drives;
use crate::layout::Layout;
use crate::util::{self, AsUser, Context, Result};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

pub const NO_BACKUP_YET: &str = "your files are still coming back from the last backup. New backups start when that is done";
const MOUNT_AT: &str = "/run/discovery/bring-back";

/// Whose files, from which backup: what was picked in the installer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pick {
    /// The drive's file system.
    pub uuid: String,
    /// Its name, to ask for it by.
    #[serde(default)]
    pub drive: String,
    /// Its lock's id, or empty.
    #[serde(default)]
    pub luks_uuid: String,
    /// The computer's folder, the backup in it ("2026-12-07_2145" or
    /// "latest") and the person's folder in that.
    pub computer: String,
    pub snapshot: String,
    pub person: String,
    /// What that computer called itself (about.rs), or empty.
    #[serde(default)]
    pub id: String,
    /// Bring back what was added besides the installer's own list, too.
    #[serde(default)]
    pub other_apps: Vec<(String, String)>,
    #[serde(default)]
    pub packages: Vec<String>,
}

impl Pick {
    /// Plain names only: they become paths on the drive.
    pub fn valid(&self) -> bool {
        folder_name_ok(&self.computer)
            && (self.snapshot == "latest" || backup::is_stamp(self.snapshot.strip_suffix(".replaced").unwrap_or(&self.snapshot)))
            && backup::account_name(&self.person)
            && [&self.uuid, &self.luks_uuid].iter().all(|u| u.len() <= 64 && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            && !self.uuid.is_empty()
            && self.other_apps.iter().all(|(id, _)| crate::perms::valid_id(id))
            && self.packages.iter().all(|p| about::package_name_ok(p))
    }
    fn on(&self, drive: &Path) -> PathBuf {
        drive.join(backup::FOLDER).join(&self.computer).join(&self.snapshot).join(&self.person)
    }
}

/// Something that stayed on the backup drive.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Left {
    pub name: String,
    pub bytes: u64,
    /// There was no room for it (otherwise it could not be read).
    pub no_room: bool,
}

/// What is being brought back, and how far it is.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Job {
    #[serde(flatten)]
    pub pick: Pick,
    /// The new account.
    pub user: String,
    pub started: i64,
    #[serde(default)]
    pub finished: i64,
    #[serde(default)]
    pub done: Vec<String>,
    /// Being copied when it was last written down, and how often it was tried.
    #[serde(default)]
    pub current: String,
    #[serde(default)]
    pub tries: u32,
    /// How much of it was still to come at that try.
    #[serde(default)]
    pub still: u64,
    #[serde(default)]
    pub left: Vec<Left>,
    /// The backup was gone from the drive before all of it was here.
    #[serde(default)]
    pub lost: bool,
}

impl Job {
    pub fn drive_name(&self) -> String {
        if self.pick.drive.is_empty() { "the backup drive".into() } else { format!("\u{201c}{}\u{201d}", self.pick.drive) }
    }
    /// "Videos and Music", for what did not fit; empty when all of it came back.
    pub fn left_words(&self) -> String {
        let mut v: Vec<&str> = self.left.iter().filter(|x| !x.name.starts_with('.')).map(|x| x.name.as_str()).collect();
        if v.len() < self.left.len() {
            v.push("some app data");
        }
        match v.len() {
            0 => String::new(),
            1 => v[0].to_string(),
            n if n > 4 => format!("{} and {} more", v[..3].join(", "), n - 3),
            n => format!("{} and {}", v[..n - 1].join(", "), v[n - 1]),
        }
    }
    /// What the next backups must leave alone on the drive.
    pub fn keep(&self) -> Keep {
        let left = !self.left.is_empty();
        // The next dated backup first repairs a moved-aside copy to its
        // original name. Protect that name if some files stayed on the drive.
        let stamp = self.pick.snapshot.strip_suffix(".replaced").unwrap_or(&self.pick.snapshot);
        Keep {
            stamp: if left && backup::is_stamp(stamp) { stamp.to_string() } else { String::new() },
            paths: self.left.iter().map(|x| format!("{}/{}", self.user, x.name)).collect(),
            renamed: (self.pick.person != self.user).then(|| (self.pick.person.clone(), self.user.clone())),
        }
    }
}

fn pending_file(l: &Layout) -> PathBuf {
    l.state.join("bring-back.json")
}
/// The key of the drive's lock (not its password), so the rest can be copied
/// without asking again. For root only, and gone as soon as all is back.
///
/// It opens the backup drive for good, so it is written to this computer's
/// drive only when that drive has a lock itself. Without one it stays in
/// memory, and after a restart the password is asked for again.
pub fn key_file(l: &Layout) -> PathBuf {
    let kept = l.state.join("bring-back.key");
    if kept.is_file() || util::read_opt(Path::new("/proc/cmdline")).is_some_and(|c| c.contains("rd.luks.name=")) {
        kept
    } else {
        l.run.join("bring-back.key")
    }
}
fn record_file(l: &Layout) -> PathBuf {
    l.state.join("brought-back.json")
}
fn read_job(p: &Path) -> Option<Job> {
    serde_json::from_str::<Job>(&util::read_opt(p)?).ok().filter(|j| j.pick.valid() && backup::account_name(&j.user))
}
/// Files that are still to come back, if any.
pub fn pending(l: &Layout) -> Option<Job> {
    read_job(&pending_file(l))
}
/// Is something still to come back from this very drive?
pub fn waits_on(l: &Layout, uuid: &str) -> bool {
    pending(l).is_some_and(|j| j.pick.uuid == uuid)
}
/// The backup this computer was brought back from, if it was.
pub fn record(l: &Layout) -> Option<Job> {
    read_job(&record_file(l))
}
fn save(l: &Layout, j: &Job) -> Result<()> {
    fs::create_dir_all(&l.state)?;
    util::write_atomic(&pending_file(l), serde_json::to_string_pretty(j)?.as_bytes(), 0o644)
}
/// Write down what is to come back, before anything is copied.
pub fn begin(l: &Layout, pick: &Pick, user: &str) -> Result<()> {
    if !pick.valid() {
        crate::bail!("the backup that was picked has a name that can't be used");
    }
    save(l, &Job { pick: pick.clone(), user: user.to_string(), started: util::now_unix(), ..Default::default() })
}
/// All that will come is here (or the rest is no longer waited for).
pub fn finish(l: &Layout, mut j: Job) -> Result<()> {
    j.finished = util::now_unix();
    j.current.clear();
    util::write_atomic(&record_file(l), serde_json::to_string_pretty(&j)?.as_bytes(), 0o644)?;
    let _ = fs::remove_file(key_file(l));
    fs::remove_file(pending_file(l))?;
    Ok(())
}

pub fn busy(l: &Layout) -> bool {
    util::lock_held(&l.run.join("bring-back.lock"))
}

// ---------------------------------------------------------------- looking at a drive

/// One person's files in the newest backup of one computer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Someone {
    pub computer: String,
    pub person: String,
    /// Their name, or the account's when it is not known.
    pub name: String,
    pub snapshot: String,
    /// "7 December 2026"
    pub when: String,
    /// Sorts by age.
    pub stamp: String,
    pub id: String,
    /// The folders people see.
    pub folders: Vec<String>,
    /// A description came with it, so apps are known.
    pub described: bool,
    /// The look, and the mouse buttons, come back too.
    pub look: bool,
    pub mouse: bool,
    pub apps: Vec<String>,
    pub parts: Vec<String>,
    pub other_apps: Vec<(String, String)>,
    pub packages: Vec<String>,
}

/// A drive with a backup on it, or a locked one that could have one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub uuid: String,
    pub luks_uuid: String,
    pub name: String,
    /// The whole drive it is on: never to be installed on.
    pub disk: String,
    pub locked: bool,
    pub people: Vec<Someone>,
}

impl Source {
    pub fn pick(&self, s: &Someone, others: bool) -> Pick {
        Pick {
            uuid: self.uuid.clone(),
            drive: self.name.clone(),
            luks_uuid: self.luks_uuid.clone(),
            computer: s.computer.clone(),
            snapshot: s.snapshot.clone(),
            person: s.person.clone(),
            id: s.id.clone(),
            other_apps: if others { s.other_apps.clone() } else { Vec::new() },
            packages: if others { s.packages.clone() } else { Vec::new() },
        }
    }
}

fn folder_name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= 80 && !n.starts_with(['.', '-']) && n.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The real folders in `dir`, by name (a link to a folder is none).
fn folders_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).map(|d| d.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn real_folder(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
}

/// The newest whole one; one moved aside for a newer copy that never
/// got its name counts when there is no other.
fn newest_snapshot<'a>(dir: &Path, all: &'a [String]) -> Option<&'a String> {
    let newest = all.iter().filter(|n| backup::is_stamp(n)).next_back()
        .or_else(|| all.iter().filter(|n| n.strip_suffix(".replaced").is_some_and(backup::is_stamp)).next_back())
        .or_else(|| all.iter().find(|n| *n == "latest"))?;
    // A bad future clock must not override the drive's valid latest link.
    let tomorrow = backup::stamp(util::now_unix() + 86_400);
    if newest > &tomorrow && backup::is_stamp(newest) {
        if let Some(linked) = fs::read_link(dir.join("latest")).ok().and_then(|p| p.to_str().map(str::to_string)) {
            if linked < tomorrow && backup::is_stamp(&linked) {
                if let Some(current) = all.iter().find(|n| **n == linked) {
                    return Some(current);
                }
            }
        }
    }
    Some(newest)
}

/// Everyone whose files are in a backup on an opened drive, newest first.
pub fn look(drive: &Path) -> Vec<Someone> {
    let mut out = Vec::new();
    let base = drive.join(backup::FOLDER);
    if !real_folder(&base) {
        return out;
    }
    for computer in folders_in(&base).into_iter().filter(|n| folder_name_ok(n)) {
        let dir = base.join(&computer);
        let all = folders_in(&dir);
        let Some(snapshot) = newest_snapshot(&dir, &all).cloned() else { continue };
        let info = about::read(&dir);
        // Someone who isn't in the newest one any more (their account was
        // removed) still has the last backup with their files: it is kept
        // for that. Not one that only has another name since.
        let mut found: Vec<(String, String)> = Vec::new();
        let (mut names, mut owners) = (Vec::new(), Vec::new());
        let older = all.iter().rev().filter(|n| backup::is_stamp(n) && **n < snapshot);
        for snap in std::iter::once(&snapshot).chain(older) {
            let here: Vec<(String, u32)> = folders_in(&dir.join(snap)).into_iter().filter(|n| backup::account_name(n)).filter_map(|n| Some((n.clone(), fs::symlink_metadata(dir.join(snap).join(n)).ok()?.uid()))).collect();
            for (n, uid) in here {
                if *snap == snapshot || !names.contains(&n) && !owners.contains(&uid) {
                    found.push((snap.clone(), n.clone()));
                    names.push(n);
                    owners.push(uid);
                }
            }
        }
        for (snapshot, person) in found {
            let at = dir.join(&snapshot);
            let stamp = if snapshot == "latest" {
                let made = info.as_ref().map(|a| a.made).filter(|m| *m > 0).or_else(|| Some(fs::symlink_metadata(&at).ok()?.mtime())).unwrap_or(0);
                backup::stamp(made)
            } else {
                snapshot[..15].to_string()
            };
            let home = at.join(&person);
            // The computer-wide description is overwritten on each backup,
            // not a history of the older copies.
            let described = info.as_ref().filter(|_| newest_snapshot(&dir, &all) == Some(&snapshot));
            let about = described.and_then(|a| a.people.get(&person));
            let known = |x: &str| about.is_some_and(|p| p.settings.keys().any(|k| k.starts_with(x)));
            let has = |x: &str| fs::symlink_metadata(home.join(x)).is_ok();
            let a = described.cloned().unwrap_or_default();
            out.push(Someone {
                computer: computer.clone(),
                name: about.map(|p| p.name.clone()).unwrap_or_else(|| person.clone()),
                snapshot: snapshot.clone(),
                when: day_words(&stamp),
                stamp: stamp.clone(),
                id: info.as_ref().map(|a| a.id.clone()).unwrap_or_default(),
                folders: in_order(folders_in(&home).into_iter().filter(|n| !n.starts_with('.') && n != "lost+found").collect()),
                described: described.is_some(),
                look: known(".config/cosmic/") || has(".config/cosmic"),
                mouse: known(crate::mouse::CONF) || has(crate::mouse::CONF),
                apps: a.apps,
                parts: a.parts,
                other_apps: a.other_apps,
                packages: a.packages,
                person,
            });
        }
    }
    out.sort_by(|a, b| b.stamp.cmp(&a.stamp).then(a.computer.cmp(&b.computer)).then(a.name.cmp(&b.name)));
    out
}

/// "7 December 2026" from "2026-12-07_2145".
fn day_words(stamp: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let n = |r: std::ops::Range<usize>| stamp.get(r).and_then(|t| t.parse::<usize>().ok()).unwrap_or(0);
    match MONTHS.get(n(5..7).wrapping_sub(1)) {
        Some(m) => format!("{} {m} {}", n(8..10), n(0..4)),
        None => String::new(),
    }
}

/// What matters most first, in case not everything fits.
fn in_order(mut v: Vec<String>) -> Vec<String> {
    let rank = |n: &str| ["Documents", "Desktop", "Pictures", "Music"].iter().position(|x| *x == n).unwrap_or(9);
    v.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
    v
}

/// The whole drive a partition (or what is behind its lock) is on.
pub fn whole_disk(dev: &str) -> String {
    let o = util::run(&["lsblk", "-nrpso", "NAME,TYPE", dev]).map(|o| o.out).unwrap_or_default();
    o.lines().filter_map(|l| l.split_once(' ')).filter(|(_, t)| matches!(t.trim(), "disk" | "loop")).map(|(n, _)| n.to_string()).last().unwrap_or_else(|| dev.to_string())
}

/// The whole drive a picked backup is on, when it is plugged in.
pub fn disk_of(p: &Pick, system: &Drives) -> Option<String> {
    let all = backup::drives(system);
    all.iter().find(|d| d.uuid == p.uuid || (!p.luks_uuid.is_empty() && d.luks_uuid == p.luks_uuid)).map(|d| whole_disk(&d.path))
}

/// Could a locked drive hold a backup? Not DiscoveryOS's own, nor one on a
/// drive that a system starts from.
fn could_be(d: &Drive, part_types: &str) -> bool {
    !crate::layout::is_luks_label(&d.label) && !crate::layout::is_root_partlabel(&d.partlabel) && !part_types.to_ascii_lowercase().contains("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
}

/// Look at every plugged-in drive. Read-only.
pub fn find(system: &Drives) -> Vec<Source> {
    let mut out = Vec::new();
    for d in backup::drives(system) {
        let disk = whole_disk(&d.path);
        let mut s = Source { uuid: d.uuid.clone(), luks_uuid: d.luks_uuid.clone(), name: about::tidy_name(&d.name(), "USB drive"), disk, locked: d.closed, people: Vec::new() };
        if d.closed {
            let types = util::run(&["lsblk", "-nro", "PARTTYPE", &s.disk]).map(|o| o.out).unwrap_or_default();
            if could_be(&d, &types) {
                out.push(s);
            }
            continue;
        }
        match Opened::open(&d) {
            Ok(o) => s.people = look(&o.dir),
            Err(e) => util::log(&format!("bring back: {} was not looked at: {e}", d.name())),
        }
        if !s.people.is_empty() {
            out.push(s);
        }
    }
    out
}

/// Open a drive's lock (reading only), look inside, and leave it open. Its
/// key goes to `key`, so the installed system can carry on without asking.
pub fn unlock(luks_uuid: &str, password: &str, key: &Path, system: &Drives) -> Result<Source> {
    if luks_uuid.is_empty() || !luks_uuid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        crate::bail!("the drive's lock has a strange name");
    }
    let dev = format!("/dev/disk/by-uuid/{luks_uuid}");
    backup::relock();
    let o = util::run_env(&["cryptsetup", "open", "--readonly", "--type", "luks", "--key-file=-", &dev, backup::MAPPER], &[], Some(password.as_bytes()))?;
    match o.code {
        0 => {}
        2 => crate::bail!("That password did not open it. Try again."),
        5 => crate::bail!("The drive is open already in Files. Close it there first."),
        _ => crate::bail!("The drive could not be opened. Unplug it, plug it in again and try once more."),
    }
    if let Err(e) = keep_key(&dev, password, key) {
        util::log(&format!("bring back: the drive's key was not kept: {e}"));
    }
    let _ = util::run(&["udevadm", "settle", "--timeout=10"]);
    for _ in 0..20 {
        if let Some(s) = find(system).into_iter().find(|s| s.luks_uuid == luks_uuid && !s.locked) {
            return Ok(s);
        }
        if backup::drives(system).iter().any(|d| d.luks_uuid == luks_uuid && !d.closed) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    backup::relock();
    let _ = fs::remove_file(key);
    crate::bail!("That drive opened, but there is no DiscoveryOS backup on it. Plug in another one, or start fresh.")
}

/// The key a lock's contents are written with. It opens this one lock and
/// says nothing about the password, which is never kept.
fn keep_key(dev: &str, password: &str, to: &Path) -> Result<()> {
    if let Some(d) = to.parent() {
        fs::create_dir_all(d)?;
    }
    let _ = fs::remove_file(to);
    let o = util::run_env(&["cryptsetup", "luksDump", "--batch-mode", "--dump-volume-key", "--volume-key-file", util::path_str(to), "--key-file=-", dev], &[], Some(password.as_bytes()))?;
    if o.code != 0 {
        crate::bail!("cryptsetup {}", o.code);
    }
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(to, fs::Permissions::from_mode(0o400))?;
    Ok(())
}

/// A drive opened for reading. Closed again when this goes.
pub struct Opened {
    pub dir: PathBuf,
    ours: bool,
    relock: bool,
}

impl Opened {
    pub fn open(d: &Drive) -> Result<Opened> {
        let own = Path::new(MOUNT_AT).join(d.uuid.replace(['/', '.'], ""));
        fs::create_dir_all(&own)?;
        // Left here by one that was stopped halfway.
        // Its rsync can go on reading for a moment.
        for _ in 0..10 {
            if !util::is_mountpoint(&own) || util::run(&["umount", util::path_str(&own)]).is_ok_and(|o| o.code == 0) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(300));
        }
        if util::is_mountpoint(&own) {
            let _ = util::run(&["umount", "-l", util::path_str(&own)]);
        }
        let elsewhere = d.mountpoint.as_deref().filter(|m| Path::new(m) != own);
        crate::appdrive::open_quietly(&d.uuid, &d.path, &d.fstype, elsewhere, &own).ctx(format!("{} could not be opened", d.name()))?;
        Ok(Opened { dir: own, ours: true, relock: false })
    }
    /// A folder in a drive's place (tests).
    pub fn folder(dir: &Path) -> Opened {
        Opened { dir: dir.to_path_buf(), ours: false, relock: false }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.ours {
            for _ in 0..5 {
                if util::run(&["umount", util::path_str(&self.dir)]).is_ok_and(|o| o.code == 0) {
                    let _ = fs::remove_dir(&self.dir);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            if util::is_mountpoint(&self.dir) {
                let _ = util::run(&["umount", "-l", util::path_str(&self.dir)]);
            }
        }
        if self.relock {
            backup::relock();
        }
    }
}

/// Is the drive (or its lock) plugged in?
pub fn plugged_in(p: &Pick) -> bool {
    backup::present(&p.uuid) || (!p.luks_uuid.is_empty() && backup::present(&p.luks_uuid))
}

/// Plugged in, but locked, with nothing here to open it with.
pub fn needs_password(l: &Layout, p: &Pick) -> bool {
    !p.luks_uuid.is_empty() && !backup::present(&p.uuid) && backup::present(&p.luks_uuid) && !key_file(l).is_file()
}

/// Ask the drive's lock with a password someone typed, and keep its key
/// until all is back.
pub fn take_password(l: &Layout, p: &Pick, password: &str) -> Result<()> {
    backup::check(&p.luks_uuid, &backup::Secret::Password(password))?;
    keep_key(&format!("/dev/disk/by-uuid/{}", p.luks_uuid), password, &key_file(l))
}

/// Find the drive of `p` and open it. None: it is not plugged in, or locked
/// with no key here.
fn open_for(l: &Layout, p: &Pick, system: &Drives) -> Result<Option<Opened>> {
    let mut unlocked = false;
    for _ in 0..20 {
        let all = backup::drives(system);
        if let Some(d) = all.iter().find(|d| d.uuid == p.uuid && !d.closed) {
            let ours = d.path == format!("/dev/mapper/{}", backup::MAPPER) && unlocked;
            let r = Opened::open(d);
            return match r {
                Ok(mut o) => {
                    o.relock = ours;
                    Ok(Some(o))
                }
                Err(e) => {
                    if ours {
                        backup::relock();
                    }
                    Err(e)
                }
            };
        }
        if unlocked {
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        }
        if p.luks_uuid.is_empty() || !all.iter().any(|d| d.closed && d.luks_uuid == p.luks_uuid) || !key_file(l).is_file() {
            return Ok(None);
        }
        let dev = format!("/dev/disk/by-uuid/{}", p.luks_uuid);
        let o = util::run(&["cryptsetup", "open", "--readonly", "--type", "luks", "--volume-key-file", util::path_str(&key_file(l)), &dev, backup::MAPPER])?;
        if o.code != 0 {
            util::log(&format!("bring back: the key that was kept did not open the drive (cryptsetup {})", o.code));
            // Of another lock: asked for again. (5: the drive is busy.)
            if o.code == 1 || o.code == 2 {
                let _ = fs::remove_file(key_file(l));
            }
            return Ok(None);
        }
        let _ = util::run(&["udevadm", "settle", "--timeout=10"]);
        unlocked = true;
    }
    if unlocked {
        backup::relock();
    }
    Ok(None)
}

// ---------------------------------------------------------------- copying

/// The new account's home and numbers, by its name.
pub fn home_of(root: &Path, user: &str) -> Option<(PathBuf, u32, u32)> {
    let passwd = util::read_opt(&root.join("etc/passwd"))?;
    let f: Vec<&str> = passwd.lines().map(|l| l.split(':').collect::<Vec<_>>()).find(|f| f.len() >= 7 && f[0] == user)?;
    let (uid, gid) = (f[2].parse::<u32>().ok()?, f[3].parse::<u32>().ok()?);
    let home = root.join(f[5].trim_start_matches('/'));
    (uid >= 1000 && real_folder(&home) && util::folder_owner(&home).is_some_and(|(u, _)| u == uid)).then_some((home, uid, gid))
}

/// Where the files go.
pub struct To<'a> {
    pub home: &'a Path,
    /// What every new account starts with.
    pub skel: &'a Path,
    pub uid: u32,
    pub gid: u32,
    /// The person may have signed in already.
    pub in_use: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum End {
    /// All of it is here (but for what `Job::left` names).
    Done(Job),
    /// Put off by the person.
    Later,
    /// The drive was pulled out, or was never there.
    Unplugged,
}

/// Carry on with what is still to come back. `stop` is asked all along;
/// `say` hears how many bytes are done, of how many.
pub fn carry_on(l: &Layout, system: &Drives, to: &To, stop: &dyn Fn() -> bool, say: &mut dyn FnMut(u64, u64)) -> Result<End> {
    let Some(job) = pending(l) else { crate::bail!("nothing is waiting to come back") };
    let _lock = util::Lock::take(&l.run.join("bring-back.lock")).ctx("your files are being copied already")?;
    let Some(drive) = open_for(l, &job.pick, system)? else { return Ok(End::Unplugged) };
    let _awake = util::KeepAwake::new("DiscoveryOS", "Bringing your files back");
    copy(l, job, &drive.dir, to, stop, say)
}

/// Never brought back: what the backup leaves out as well, and what was just
/// chosen in the installer.
const CHOSEN_NOW: [&str; 2] = [".config/cosmic/com.system76.CosmicComp/v1/xkb_config", ".config/cosmic/com.system76.CosmicAppletTime/v1/military_time"];
const TEMP: &str = ".local/state/discovery/coming-back";

fn left_out() -> Vec<String> {
    let mut v: Vec<String> = backup::DEFAULT_SKIP.iter().map(|s| s.strip_prefix("/*").unwrap_or(s).to_string()).collect();
    v.extend(CHOSEN_NOW.iter().map(|s| format!("/{s}")));
    v.push(format!("/{TEMP}/"));
    v
}

/// Does one of those name this path? ("*" stands for one name.)
fn is_left_out(rel: &Path, rules: &[String]) -> bool {
    let have: Vec<_> = rel.iter().map(|x| x.to_string_lossy()).collect();
    rules.iter().any(|r| match r.strip_prefix('/') {
        Some(r) => {
            let want: Vec<&str> = r.trim_end_matches('/').split('/').collect();
            want.len() == have.len() && want.iter().zip(&have).all(|(w, h)| *w == "*" || *w == h)
        }
        None => have.last().is_some_and(|h| h == r),
    })
}

/// The home folder in pieces, each copied (and written down as done) by
/// itself: settings and app data first, app by app.
fn pieces(from: &Path, rules: &[String]) -> Vec<PathBuf> {
    const DEEPER: [&str; 6] = [".config", ".local", ".local/share", ".local/state", ".var", ".var/app"];
    fn add(from: &Path, rel: &Path, rules: &[String], out: &mut Vec<PathBuf>) {
        let mut names: Vec<OsString> = fs::read_dir(from.join(rel)).map(|d| d.flatten().map(|e| e.file_name()).collect()).unwrap_or_default();
        names.sort();
        for n in names {
            let r = rel.join(&n);
            if is_left_out(&r, rules) {
                continue;
            }
            if DEEPER.iter().any(|d| Path::new(d) == r) && real_folder(&from.join(&r)) {
                add(from, &r, rules, out);
            } else {
                out.push(r);
            }
        }
    }
    let mut all = Vec::new();
    add(from, Path::new(""), rules, &mut all);
    let (mut out, seen): (Vec<PathBuf>, Vec<PathBuf>) = all.into_iter().partition(|p| hidden(p));
    let names = in_order(seen.iter().map(|p| p.to_string_lossy().into_owned()).collect());
    let mut seen: Vec<PathBuf> = seen;
    seen.sort_by_key(|p| names.iter().position(|n| *n == p.to_string_lossy()));
    out.extend(seen);
    out
}

fn hidden(p: &Path) -> bool {
    p.to_string_lossy().starts_with('.')
}

/// How much of `from/rel` is not in `to` yet.
fn to_copy(from: &Path, rel: &Path, to: Option<&Path>, rules: &[String], stop: &dyn Fn() -> bool) -> u64 {
    let mut sum = 0u64;
    let mut todo = vec![rel.to_path_buf()];
    while let Some(r) = todo.pop() {
        if is_left_out(&r, rules) {
            continue;
        }
        let Ok(m) = fs::symlink_metadata(from.join(&r)) else { continue };
        if m.is_dir() {
            if stop() {
                return sum;
            }
            sum = sum.saturating_add(4096);
            todo.extend(fs::read_dir(from.join(&r)).into_iter().flatten().flatten().map(|e| r.join(e.file_name())));
        } else if m.is_file() && !to.is_some_and(|t| fs::symlink_metadata(t.join(&r)).is_ok_and(|x| x.len() == m.len())) {
            sum = sum.saturating_add(m.len()).saturating_add(4096);
        }
    }
    sum
}

/// How much one person's files are, for showing.
pub fn size(p: &Pick, system: &Drives) -> Result<u64> {
    let d = backup::drives(system).into_iter().find(|d| d.uuid == p.uuid && !d.closed).ok_or_else(|| util::Error("the drive is not there".into()))?;
    let o = Opened::open(&d)?;
    let (from, rules) = (p.on(&o.dir), left_out());
    Ok(pieces(&from, &rules).iter().fold(0u64, |s, r| s.saturating_add(to_copy(&from, r, None, &rules, &|| false))))
}

/// Room that stays free: for the apps that are still to come, and more than
/// an update asks for (health::UPDATE_ROOM), or this computer would never
/// get one.
fn reserve(total: u64) -> u64 {
    (2 * crate::health::UPDATE_ROOM).min(total / 6)
}

/// Files that are exactly as every new account starts with make way for the
/// person's own, where the backup has them. What the backup has is looked at
/// as root: its folders can be private to another number than the account's.
fn make_way(from: &Path, rel: &Path, to: &To, rules: &[String]) -> Result<()> {
    let mut both = Vec::new();
    let mut todo = vec![rel.to_path_buf()];
    while let Some(r) = todo.pop() {
        let s = to.skel.join(&r);
        if is_left_out(&r, rules) {
            continue;
        }
        if real_folder(&s) {
            todo.extend(fs::read_dir(&s).into_iter().flatten().flatten().map(|e| r.join(e.file_name())));
        } else if fs::symlink_metadata(from.join(&r)).is_ok_and(|m| m.is_file()) {
            both.push((to.home.join(&r), s));
        }
    }
    let _as = AsUser::enter(to.uid, to.gid)?;
    for (here, skel) in both {
        if as_new(&here, &skel) {
            let _ = fs::remove_file(here);
        }
    }
    Ok(())
}

/// A power cut can leave a file under its name that is not whole. It has the
/// backup's own time and is shorter: that one goes, to be copied afresh.
/// Anything else that is here was here before, or was changed since, and
/// stays, however old it is.
fn drop_cut_short(from: &Path, rel: &Path, to: &To, rules: &[String]) -> Result<()> {
    let mut both = Vec::new();
    let mut todo = vec![rel.to_path_buf()];
    while let Some(r) = todo.pop() {
        if is_left_out(&r, rules) {
            continue;
        }
        let Ok(m) = fs::symlink_metadata(from.join(&r)) else { continue };
        if m.is_dir() {
            todo.extend(fs::read_dir(from.join(&r)).into_iter().flatten().flatten().map(|e| r.join(e.file_name())));
        } else if m.is_file() {
            both.push((to.home.join(&r), m.len(), m.mtime()));
        }
    }
    let _as = AsUser::enter(to.uid, to.gid)?;
    for (here, len, time) in both {
        // (FAT keeps times to two seconds.)
        if fs::symlink_metadata(&here).is_ok_and(|h| h.is_file() && h.len() < len && (h.mtime() - time).abs() <= 2) {
            let _ = fs::remove_file(here);
        }
    }
    Ok(())
}

/// Folders of the backup that are links in the home folder here (a big folder
/// moved to another drive, say). Nothing is copied through them: older rsyncs
/// follow such a link (3.2.7 does, 3.2.8 does not).
fn linked(from: &Path, rel: &Path, home: &Path, rules: &[String]) -> Vec<PathBuf> {
    let (mut found, mut todo) = (Vec::new(), vec![rel.to_path_buf()]);
    // A link on the way to it counts for all of it.
    let mut at = PathBuf::new();
    for n in rel.parent().into_iter().flat_map(|p| p.iter()) {
        at.push(n);
        if fs::symlink_metadata(home.join(&at)).is_ok_and(|m| m.is_symlink()) {
            return vec![rel.to_path_buf()];
        }
    }
    while let Some(r) = todo.pop() {
        if is_left_out(&r, rules) || !real_folder(&from.join(&r)) {
            continue;
        }
        match fs::symlink_metadata(home.join(&r)) {
            Ok(m) if m.is_symlink() => found.push(r),
            Ok(m) if m.is_dir() => todo.extend(fs::read_dir(from.join(&r)).into_iter().flatten().flatten().map(|e| r.join(e.file_name()))),
            _ => {}
        }
    }
    found
}

/// An rsync rule for exactly this path and what is in it.
fn exactly(rel: &Path) -> OsString {
    use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
    let b = rel.as_os_str().as_bytes();
    let mut v = b"--exclude=/".to_vec();
    // A backslash only means something in a rule that has one of the others.
    let special = b.iter().any(|c| b"*?[".contains(c));
    for c in b {
        if special && b"*?[\\".contains(c) {
            v.push(b'\\');
        }
        v.push(*c);
    }
    OsString::from_vec(v)
}

/// The very file every new account starts with, unchanged.
fn as_new(file: &Path, skel: &Path) -> bool {
    let plain = |p: &Path| fs::symlink_metadata(p).is_ok_and(|m| m.is_file());
    plain(file) && plain(skel) && util::same_bytes(file, skel)
}

/// Nobody has used this yet: not there, or as every new account starts, but
/// for what the installer itself sets.
fn untouched(rel: &Path, to: &To, rules: &[String]) -> bool {
    if is_left_out(rel, rules) {
        return true;
    }
    let at = to.home.join(rel);
    let Ok(m) = fs::symlink_metadata(&at) else { return true };
    if m.is_dir() {
        return fs::read_dir(at).is_ok_and(|d| d.flatten().all(|e| untouched(&rel.join(e.file_name()), to, rules)));
    }
    as_new(&at, &to.skel.join(rel))
}

fn gone(p: &Pick, from: &Path) -> bool {
    // A test's drive is a folder, never one of this computer's drives.
    if !cfg!(test) && Path::new("/dev/disk/by-uuid").is_dir() && !p.uuid.is_empty() { backup::pulled_out(&p.uuid, &p.luks_uuid) } else { fs::read_dir(from).is_err() }
}

/// Write down that `key` is tried now, with `need` bytes of it still to come;
/// true when it was begun before. A big folder takes many evenings, each cut
/// short by a shutdown or a drive pulled out: only a try after one that
/// brought nothing new counts, or Videos was given up after the fifth.
fn another_try(job: &mut Job, key: &str, need: u64) -> bool {
    let again = job.current == key;
    if again && (job.still == 0 || need >= job.still) {
        job.tries += 1;
    } else {
        (job.current, job.tries) = (key.into(), 1);
    }
    job.still = need;
    again
}

/// Copy what is left of `job` from an opened drive. Split from `carry_on`
/// so it can be tried on any two folders.
pub fn copy(l: &Layout, job: Job, drive: &Path, to: &To, stop: &dyn Fn() -> bool, say: &mut dyn FnMut(u64, u64)) -> Result<End> {
    copy_with_flush(l, job, drive, to, stop, say, &backup::flushed)
}

fn copy_with_flush(l: &Layout, mut job: Job, drive: &Path, to: &To, stop: &dyn Fn() -> bool, say: &mut dyn FnMut(u64, u64), flush: &dyn Fn(&Path) -> bool) -> Result<End> {
    let from = job.pick.on(drive);
    // Every folder on the way must be a real one.
    let mut at = drive.to_path_buf();
    for n in [backup::FOLDER, &job.pick.computer, &job.pick.snapshot, &job.pick.person] {
        at.push(n);
        if !real_folder(&at) {
            if gone(&job.pick, drive) {
                return Ok(End::Unplugged);
            }
            // Deleted from the drive: nothing to wait for.
            let job = Job { lost: true, ..job.clone() };
            finish(l, job.clone())?;
            return Ok(End::Done(job));
        }
    }
    // Links, owners and permissions mean something on a Linux drive only.
    let linux = util::run(&["stat", "-f", "-c", "%T", util::path_str(drive)]).is_ok_and(|o| !matches!(o.out.trim(), "msdos" | "exfat" | "ntfs" | "ntfs3" | "fuseblk") && !o.out.trim().starts_with("UNKNOWN"));
    let linux = linux && job.pick.snapshot != "latest";
    let rules = left_out();
    let list = pieces(&from, &rules);
    let computer = drive.join(backup::FOLDER).join(&job.pick.computer);
    // A newer backup may have been made after this copy was picked. Use the
    // selected home files, never settings from a different snapshot.
    let info = about::read(&computer)
        .filter(|_| newest_snapshot(&computer, &folders_in(&computer)) == Some(&job.pick.snapshot));
    let temp = to.home.join(TEMP);
    {
        let _as = AsUser::enter(to.uid, to.gid)?;
        let _ = fs::remove_dir_all(&temp);
        fs::create_dir_all(&temp).ctx("the home folder can't be written to")?;
    }
    let name = |r: &Path| r.to_string_lossy().into_owned();
    let mut sizes = Vec::new();
    for r in &list {
        sizes.push(if job.done.contains(&name(r)) { 0 } else { to_copy(&from, r, Some(to.home), &rules, stop) });
        if stop() {
            return Ok(End::Later);
        }
    }
    let total = sizes.iter().fold(0u64, |a, b| a.saturating_add(*b));
    let mut done_bytes = 0u64;
    say(0, total);
    let mut looked = false;
    for (r, need) in list.iter().zip(&sizes) {
        let key = name(r);
        if !hidden(r) && !looked {
            looked = true;
            settings(&job, info.as_ref(), to);
        }
        if job.done.contains(&key) {
            continue;
        }
        let again = another_try(&mut job, &key, *need);
        save(l, &job)?;
        let left_before = job.left.len();
        let leave = |job: &mut Job, no_room: bool| job.left.push(Left { name: key.clone(), bytes: *need, no_room });
        let (free, all) = util::avail_and_total(to.home).unwrap_or((0, 0));
        if job.tries > 5 {
            // Whatever is wrong with it, the rest must not wait for it for ever.
            leave(&mut job, false);
        } else if free < need.saturating_add(reserve(all)) {
            util::log(&format!("bring back: no room for {key} ({}, {} free)", util::human_size(*need), util::human_size(free)));
            leave(&mut job, true);
        } else if to.in_use && hidden(r) && !again && !{
            let _as = AsUser::enter(to.uid, to.gid)?;
            untouched(r, to, &rules)
        } {
            // An app that has been used here since: two sets of its files
            // must not be mixed.
            util::log(&format!("bring back: {key} is in use here already and stays as it is"));
            // The old app data was deliberately not restored. Keep its
            // backup source and tell the person it stayed on the drive.
            leave(&mut job, false);
        } else {
            let links = linked(&from, r, to.home, &rules);
            for x in &links {
                util::log(&format!("bring back: {} is a link here and is left as it is", x.display()));
                job.left.push(Left { name: name(x), bytes: to_copy(&from, x, None, &rules, stop), no_room: false });
            }
            if links.contains(r) {
                job.done.push(key);
                job.current.clear();
                job.tries = 0;
                done_bytes = done_bytes.saturating_add(*need);
                save(l, &job)?;
                continue;
            }
            make_way(&from, r, to, &rules)?;
            if again {
                drop_cut_short(&from, r, to, &rules)?;
            }
            let mut hear = |n: u64| say(done_bytes.saturating_add(n.min(*need)), total);
            let (code, said) = rsync(&from, r, to, &temp, linux, again, &rules, &links, stop, &mut hear)?;
            if stop() && code != 0 {
                // Stopped from outside: that says nothing about this folder.
                job.tries = job.tries.saturating_sub(1);
                save(l, &job)?;
                return Ok(End::Later);
            }
            // (Its name can stay listed for a moment after it was pulled out.)
            if code == 23 && !cfg!(test) && !gone(&job.pick, &from) {
                std::thread::sleep(std::time::Duration::from_secs(2));
            }
            if code != 0 && gone(&job.pick, &from) {
                return Ok(End::Unplugged);
            }
            match code {
                0 | 24 => {}
                _ if said.contains("No space left on device") => leave(&mut job, true),
                23 => {
                    util::log(&format!("bring back: some files in {key} could not be copied: {}", said.lines().take(8).collect::<Vec<_>>().join(" | ")));
                    leave(&mut job, false);
                }
                c => crate::bail!("copying {key} stopped with an error (rsync {c}: {})", said.lines().last().unwrap_or("").trim()),
            }
        }
        // Written down as done only once it is on the drive for good.
        if !flush(to.home) {
            // A failing destination is not a failed attempt to read this
            // particular folder. Keep the pending job and don't give up on
            // the folder merely because a writeback failed repeatedly.
            job.tries = job.tries.saturating_sub(1);
            job.left.truncate(left_before);
            save(l, &job)?;
            crate::bail!("the restored files could not be saved to the new drive; the restore is still pending");
        }
        done_bytes = done_bytes.saturating_add(*need);
        job.done.push(key);
        job.current.clear();
        job.tries = 0;
        save(l, &job)?;
        say(done_bytes, total);
    }
    // Again: the wallpaper may have been among the last.
    settings(&job, info.as_ref(), to);
    {
        let _as = AsUser::enter(to.uid, to.gid)?;
        let _ = fs::remove_dir_all(&temp);
    }
    if !flush(to.home) {
        crate::bail!("the restored files could not be saved to the new drive; the restore is still pending");
    }
    finish(l, job.clone())?;
    Ok(End::Done(job))
}

/// rsync, as the new account. The one right it has on top is to read any
/// file: the backup's belong to whatever numbers the old computer used.
fn argv(from: &Path, rel: &Path, to: &To, temp: &Path, linux: bool, rules: &[String], links: &[PathBuf]) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    if util::is_root() && to.uid != 0 {
        let caps = "-all,+dac_read_search";
        a.extend(["setpriv", &format!("--reuid={}", to.uid), &format!("--regid={}", to.gid), "--clear-groups", "--no-new-privs", &format!("--inh-caps={caps}"), &format!("--ambient-caps={caps}"), &format!("--bounding-set={caps}"), "--"].map(OsString::from));
    }
    a.extend(["rsync", "-rltpR", "--no-inc-recursive", "--info=progress2", "--one-file-system"].map(OsString::from));
    if linux {
        a.push("--chmod=ug-s,o-t,go-w,Du+rwx,Fu+r".into());
    } else {
        // No permissions there: private for settings and keys, usual for the rest.
        a.push("--modify-window=2".into());
        a.push(if hidden(rel) { "--chmod=D700,F600" } else { "--chmod=D755,F644" }.into());
    }
    a.push("--ignore-existing".into());
    for r in rules {
        a.push(format!("--exclude={r}").into());
    }
    a.extend(links.iter().map(|x| exactly(x)));
    let mut t = OsString::from("--temp-dir=");
    t.push(temp);
    a.push(t);
    a.push("--".into());
    let mut src = from.as_os_str().to_os_string();
    src.push("/./");
    src.push(rel);
    a.push(src);
    let mut dest = to.home.as_os_str().to_os_string();
    dest.push("/");
    a.push(dest);
    a
}

#[allow(clippy::too_many_arguments)]
fn rsync(from: &Path, rel: &Path, to: &To, temp: &Path, linux: bool, again: bool, rules: &[String], links: &[PathBuf], stop: &dyn Fn() -> bool, hear: &mut dyn FnMut(u64)) -> Result<(i32, String)> {
    use std::io::{BufRead as _, Read as _};
    use std::process::{Command, Stdio};
    let a = argv(from, rel, to, temp, linux, rules, links);
    util::log(&format!("bring back: copying {}{}", rel.display(), if again { " (carrying on)" } else { "" }));
    let mut c = Command::new(&a[0]);
    c.args(&a[1..]).env("LC_ALL", "C").current_dir("/").stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().ctx("could not start the copy")?;
    let so_far = Arc::new(AtomicU64::new(0));
    let (out, err, seen) = (child.stdout.take(), child.stderr.take(), so_far.clone());
    let reader = std::thread::spawn(move || {
        for part in std::io::BufReader::new(out.into_iter().next().unwrap()).split(b'\r').map_while(std::result::Result::ok) {
            // "  1,234,567  12%  95.30MB/s  0:00:12"
            let t = String::from_utf8_lossy(&part).into_owned();
            let mut w = t.split_whitespace();
            if let (Some(n), Some(p)) = (w.next(), w.next()) {
                if p.ends_with('%') {
                    seen.store(n.replace(',', "").parse().unwrap_or(0), Relaxed);
                }
            }
        }
    });
    let complaints = std::thread::spawn(move || {
        let (mut said, mut buf) = (Vec::new(), [0u8; 4096]);
        let Some(mut e) = err else { return String::new() };
        while let Ok(n) = e.read(&mut buf) {
            if n == 0 {
                break;
            }
            // The first ones say what went wrong; the rest is only read.
            if said.len() < 64 << 10 {
                said.extend_from_slice(&buf[..n]);
            } else if buf[..n].windows(8).any(|w| w == b"No space") {
                said.extend_from_slice(b"\nNo space left on device");
            }
        }
        String::from_utf8_lossy(&said).into_owned()
    });
    let mut told = false;
    let code = loop {
        if let Some(s) = child.try_wait()? {
            break s.code().unwrap_or(-1);
        }
        if !told && stop() {
            // Asked to stop: rsync tidies up after itself.
            unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
            told = true;
        }
        hear(so_far.load(Relaxed));
        std::thread::sleep(std::time::Duration::from_millis(120));
    };
    let _ = reader.join();
    Ok((code, complaints.join().unwrap_or_default()))
}

// ---------------------------------------------------------------- settings

/// The picture a wallpaper setting names, when it is one.
pub fn wallpaper_file(setting: &str) -> Option<String> {
    let t = setting.split_once("Path(\"")?.1;
    Some(t.split_once('"')?.0.to_string()).filter(|p| p.starts_with('/') && !p.split('/').any(|x| x == ".."))
}

/// The settings that came in the description (about.rs), where the account
/// still has the ones it started with, and the wallpaper under its new place.
fn settings(job: &Job, info: Option<&About>, to: &To) {
    let Ok(_as) = AsUser::enter(to.uid, to.gid) else { return };
    let own = info.and_then(|a| a.people.get(&job.pick.person)).map(|p| p.settings.clone()).unwrap_or_default();
    let (old, new) = (format!("\"/home/{}/", job.pick.person), format!("\"/home/{}/", job.user));
    let there = |text: &str| -> bool {
        let Some(p) = wallpaper_file(text) else { return true }; // a plain colour
        match p.strip_prefix(&new[1..]) {
            Some(rel) => fs::symlink_metadata(to.home.join(rel)).is_ok(),
            // A file of the system: the installer's own system has the same ones.
            None => Path::new(&p).is_file(),
        }
    };
    // Copied with everything else, but it names the old account.
    let paper = to.home.join(about::WALLPAPER);
    if let Some(t) = about::small_file(&paper, 64 << 10).filter(|t| old != new && t.contains(&old)) {
        let _ = util::write_atomic(&paper, t.replace(&old, &new).as_bytes(), 0o644);
    }
    for (rel, text) in &own {
        if !about::kept(rel) || CHOSEN_NOW.contains(&rel.as_str()) {
            continue;
        }
        let text = match rel.as_str() {
            crate::mouse::CONF => crate::mouse::Conf::parse(text).render(),
            about::WALLPAPER => {
                let t = text.replace(&old, &new);
                if !there(&t) {
                    continue;
                }
                t
            }
            ".config/discovery/backup.json" => match serde_json::from_str::<backup::Choice>(text).ok().and_then(|c| serde_json::to_string_pretty(&c).ok()) {
                Some(t) => t,
                None => continue,
            },
            _ => text.clone(),
        };
        let f = to.home.join(rel);
        if fs::symlink_metadata(&f).is_ok() && !as_new(&f, &to.skel.join(rel)) {
            continue;
        }
        let made = f.parent().map(fs::create_dir_all).transpose().map_err(util::Error::from).and_then(|_| util::write_atomic(&f, text.as_bytes(), 0o644));
        if let Err(e) = made {
            util::log(&format!("bring back: {rel} was not written: {e}"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt as _};

    struct Rig {
        l: Layout,
        base: PathBuf,
    }
    impl Rig {
        fn new(name: &str) -> Rig {
            let base = std::env::temp_dir().join(format!("discovery-bringback-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&base);
            for d in ["drive", "home", "skel", "state", "run"] {
                fs::create_dir_all(base.join(d)).unwrap();
            }
            let l = Layout { state: base.join("state"), run: base.join("run"), logdir: base.join("log"), ..Layout::from_env() };
            Rig { l, base }
        }
        fn old(&self, rel: &str, text: &str) -> PathBuf {
            let p = self.base.join("drive").join(backup::FOLDER).join("study/2026-12-07_2145/al").join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, text).unwrap();
            p
        }
        fn home(&self, rel: &str) -> Option<String> {
            fs::read_to_string(self.base.join("home").join(rel)).ok()
        }
        fn pick(&self) -> Pick {
            Pick { computer: "study".into(), snapshot: "2026-12-07_2145".into(), person: "al".into(), uuid: "ABCD-1234".into(), ..Default::default() }
        }
        fn go(&self, in_use: bool, stop: &dyn Fn() -> bool) -> Result<End> {
            let (home, skel) = (self.base.join("home"), self.base.join("skel"));
            let me = unsafe { (libc::getuid(), libc::getgid()) };
            let to = To { home: &home, skel: &skel, uid: me.0, gid: me.1, in_use };
            let mut last = 0;
            let e = copy(&self.l, pending(&self.l).unwrap(), &self.base.join("drive"), &to, stop, &mut |n, of| {
                assert!(n >= last && n <= of, "progress went from {last} to {n} of {of}");
                last = n;
            });
            e
        }
    }
    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    #[test]
    fn a_failed_flush_does_not_mark_a_restore_piece_done() {
        let r = Rig::new("failed-flush-piece");
        r.old("Documents/letter", "keep this");
        begin(&r.l, &r.pick(), "al").unwrap();
        let (home, skel) = (r.base.join("home"), r.base.join("skel"));
        let me = unsafe { (libc::getuid(), libc::getgid()) };
        let to = To { home: &home, skel: &skel, uid: me.0, gid: me.1, in_use: false };
        for _ in 0..7 {
            let result = copy_with_flush(&r.l, pending(&r.l).unwrap(), &r.base.join("drive"),
                &to, &|| false, &mut |_, _| {}, &|_| false);
            assert!(result.is_err(), "the failed writeback must not be success");
            let job = pending(&r.l).expect("it must still be waiting");
            assert_eq!(job.current, "Documents");
            assert!(job.done.is_empty());
            assert!(job.left.is_empty());
            assert_eq!(job.tries, 0);
            assert!(record(&r.l).is_none());
        }
        assert!(matches!(r.go(false, &|| false).unwrap(), End::Done(_)));
        assert_eq!(r.home("Documents/letter").as_deref(), Some("keep this"));
    }

    #[test]
    fn a_failed_final_flush_does_not_finish_the_restore() {
        let r = Rig::new("failed-flush-final");
        r.old("Documents/letter", "keep this");
        begin(&r.l, &r.pick(), "al").unwrap();
        let (home, skel) = (r.base.join("home"), r.base.join("skel"));
        let me = unsafe { (libc::getuid(), libc::getgid()) };
        let to = To { home: &home, skel: &skel, uid: me.0, gid: me.1, in_use: false };
        let calls = std::cell::Cell::new(0);
        let result = copy_with_flush(&r.l, pending(&r.l).unwrap(), &r.base.join("drive"),
            &to, &|| false, &mut |_, _| {}, &|_| { calls.set(calls.get() + 1); calls.get() == 1 });
        assert_eq!(calls.get(), 2);
        assert!(result.is_err());
        assert_eq!(pending(&r.l).unwrap().done, vec!["Documents"]);
        assert!(record(&r.l).is_none());
        assert!(matches!(r.go(false, &|| false).unwrap(), End::Done(_)));
        assert_eq!(r.home("Documents/letter").as_deref(), Some("keep this"));
    }

    #[test]
    fn a_folder_cut_short_many_times_is_not_given_up() {
        let mut j = Job::default();
        assert!(!another_try(&mut j, "Videos", 9000));
        // Twenty evenings, a little further each time.
        for n in 1..20 {
            assert!(another_try(&mut j, "Videos", 9000 - n * 100));
            assert_eq!(j.tries, 1, "evening {n}");
        }
        // Nothing new five times: something is wrong with it.
        for _ in 0..5 {
            another_try(&mut j, "Videos", 7100);
        }
        assert_eq!(j.tries, 6);
        assert!(!another_try(&mut j, "Music", 7100));
        assert_eq!(j.tries, 1);
        // Stopped by the person, or for a shutdown: that never counts.
        let r = Rig::new("stopped");
        r.old("Videos/film", "whole");
        begin(&r.l, &r.pick(), "al").unwrap();
        let mut j = pending(&r.l).unwrap();
        (j.current, j.tries, j.still) = ("Videos".into(), 5, 1);
        save(&r.l, &j).unwrap();
        assert!(matches!(r.go(false, &|| false).unwrap(), End::Done(j) if j.left.iter().any(|x| x.name == "Videos")), "a sixth try without anything new is the last");
    }

    #[test]
    fn a_home_comes_back_and_nothing_in_it_is_overwritten() {
        let r = Rig::new("home");
        r.old("Documents/letter.txt", "old letter");
        r.old("Documents/both.txt", "from the backup");
        r.old(".bashrc", "mine");
        r.old(".config/app/set", "1");
        r.old(".cache/x", "junk");
        r.old(".config/cosmic/com.system76.CosmicComp/v1/xkb_config", "old keyboard");
        fs::create_dir_all(r.base.join("home/Documents")).unwrap();
        fs::write(r.base.join("home/Documents/both.txt"), "newer, and mine").unwrap();
        for d in ["skel", "home"] {
            fs::write(r.base.join(d).join(".bashrc"), "as every new account").unwrap();
        }
        begin(&r.l, &r.pick(), "al").unwrap();
        let End::Done(j) = r.go(false, &|| false).unwrap() else { panic!() };
        assert!(j.left.is_empty(), "{:?}", j.left);
        assert_eq!(r.home("Documents/letter.txt").unwrap(), "old letter");
        assert_eq!(r.home("Documents/both.txt").unwrap(), "newer, and mine");
        assert_eq!(r.home(".bashrc").unwrap(), "mine");
        assert_eq!(r.home(".config/app/set").unwrap(), "1");
        assert!(r.home(".cache/x").is_none());
        assert!(r.home(".config/cosmic/com.system76.CosmicComp/v1/xkb_config").is_none());
        assert!(!r.base.join("home").join(TEMP).exists());
        assert!(pending(&r.l).is_none());
        assert_eq!(record(&r.l).unwrap().pick, r.pick());
    }

    /// The backup's folders are private to a number that is someone else's
    /// here: what is in them must still take the place of the new account's
    /// untouched files.
    #[test]
    fn files_of_an_account_with_another_number_come_back_too() {
        if !util::is_root() {
            return;
        }
        let r = Rig::new("numbers");
        let home = r.old(".bashrc", "mine").parent().unwrap().to_path_buf();
        fs::set_permissions(&home, fs::Permissions::from_mode(0o700)).unwrap();
        std::os::unix::fs::chown(&home, Some(4001), Some(4001)).unwrap();
        for d in ["skel", "home"] {
            fs::write(r.base.join(d).join(".bashrc"), "as every new account").unwrap();
        }
        for f in ["home", "home/.bashrc"] {
            std::os::unix::fs::chown(r.base.join(f), Some(4002), Some(4002)).unwrap();
        }
        begin(&r.l, &r.pick(), "bea").unwrap();
        let (home, skel) = (r.base.join("home"), r.base.join("skel"));
        let to = To { home: &home, skel: &skel, uid: 4002, gid: 4002, in_use: false };
        assert!(matches!(copy(&r.l, pending(&r.l).unwrap(), &r.base.join("drive"), &to, &|| false, &mut |_, _| ()).unwrap(), End::Done(_)));
        assert_eq!(r.home(".bashrc").unwrap(), "mine");
    }

    /// Files must not take the room the first update asks for: a computer
    /// filled up to there would never be updated again.
    #[test]
    fn room_for_updates_stays_free() {
        for gib in [48u64, 64, 128, 256, 1024] {
            assert!(reserve(gib << 30) > crate::health::UPDATE_ROOM + (2 << 30), "{gib} GiB");
        }
    }

    #[test]
    fn what_a_stranger_put_on_the_drive_does_no_harm() {
        let r = Rig::new("hostile");
        let f = r.old("Documents/tool", "x");
        fs::set_permissions(&f, fs::Permissions::from_mode(0o6777)).unwrap();
        let docs = f.parent().unwrap().to_path_buf();
        symlink("/etc/shadow", docs.join("shadow")).unwrap();
        let outside = r.base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        // A folder here that is a link: the person's own, or left by an app.
        symlink(&outside, r.base.join("home/Pictures")).unwrap();
        r.old("Pictures/evil", "x");
        // And one further down, with a name that means something to rsync.
        r.old("Documents/a [b]\\c*/evil", "x");
        fs::create_dir_all(r.base.join("home/Documents")).unwrap();
        symlink(&outside, r.base.join("home/Documents/a [b]\\c*")).unwrap();
        r.old("Documents/a b/fine", "x");
        // A link in the backup where a folder is expected later.
        let old = docs.parent().unwrap().to_path_buf();
        symlink(&outside, old.join("Music")).unwrap();
        assert!(std::process::Command::new("mkfifo").arg(docs.join("pipe")).status().unwrap().success());
        begin(&r.l, &r.pick(), "al").unwrap();
        let End::Done(j) = r.go(false, &|| false).unwrap() else { panic!() };
        let mut left: Vec<&str> = j.left.iter().map(|x| x.name.as_str()).collect();
        left.sort();
        assert_eq!(left, ["Documents/a [b]\\c*", "Pictures"]);
        assert_eq!(r.home("Documents/a b/fine").unwrap(), "x");
        let home = r.base.join("home");
        let m = fs::symlink_metadata(home.join("Documents/tool")).unwrap();
        assert_eq!(m.permissions().mode() & 0o7022, 0);
        assert!(fs::symlink_metadata(home.join("Documents/shadow")).unwrap().file_type().is_symlink());
        assert!(fs::symlink_metadata(home.join("Documents/pipe")).is_err());
        assert!(fs::read_dir(&outside).unwrap().next().is_none(), "written outside the home folder");
    }

    #[test]
    fn links_in_place_of_the_folders_are_not_followed() {
        let r = Rig::new("links");
        r.old("Documents/a", "x");
        let b = r.base.join("drive").join(backup::FOLDER);
        symlink("study", b.join("other")).unwrap();
        symlink("al", b.join("study/2026-12-07_2145/bea")).unwrap();
        assert_eq!(look(&r.base.join("drive")).len(), 1);
        for (computer, person) in [("other", "al"), ("study", "bea")] {
            begin(&r.l, &Pick { computer: computer.into(), person: person.into(), ..r.pick() }, "al").unwrap();
            let End::Done(j) = r.go(false, &|| false).unwrap() else { panic!() };
            assert!(j.lost && r.home("Documents/a").is_none());
        }
        for bad in ["../x", "", ".hid", "a/b", "-rf"] {
            assert!(begin(&r.l, &Pick { computer: bad.into(), ..r.pick() }, "al").is_err(), "{bad}");
            assert!(begin(&r.l, &Pick { person: bad.into(), ..r.pick() }, "al").is_err(), "{bad}");
            assert!(begin(&r.l, &Pick { snapshot: bad.into(), ..r.pick() }, "al").is_err(), "{bad}");
        }
    }

    #[test]
    fn it_carries_on_where_it_stopped() {
        let r = Rig::new("resume");
        r.old(".config/a/x", "1");
        r.old("Documents/one", "1");
        let whole = r.old("Pictures/two", "2 whole");
        r.old("Pictures/three", "from the backup");
        begin(&r.l, &r.pick(), "al").unwrap();
        // The power went in the middle of Pictures: a file is there, not whole.
        let mut j = pending(&r.l).unwrap();
        j.done = vec![".config/a".into(), "Documents".into()];
        (j.current, j.tries) = ("Pictures".into(), 1);
        save(&r.l, &j).unwrap();
        fs::create_dir_all(r.base.join("home/Pictures")).unwrap();
        fs::write(r.base.join("home/Pictures/two"), "2 w").unwrap();
        let old = fs::File::options().write(true).open(r.base.join("home/Pictures/two")).unwrap();
        old.set_modified(fs::metadata(&whole).unwrap().modified().unwrap()).unwrap();
        // An old file of the person's own, with the name of one in the backup.
        fs::write(r.base.join("home/Pictures/three"), "mine").unwrap();
        let mine = fs::File::options().write(true).open(r.base.join("home/Pictures/three")).unwrap();
        mine.set_modified(std::time::UNIX_EPOCH).unwrap();
        assert_eq!(r.go(true, &|| true).unwrap(), End::Later);
        assert!(pending(&r.l).is_some());
        assert!(matches!(r.go(true, &|| false).unwrap(), End::Done(_)));
        assert_eq!(r.home("Pictures/two").unwrap(), "2 whole");
        assert_eq!(r.home("Pictures/three").unwrap(), "mine", "never overwritten, also after an interruption");
        // Done is done: deleted since, it does not come back by itself.
        assert!(r.home("Documents/one").is_none());
    }

    #[test]
    fn an_app_in_use_here_keeps_its_own_files() {
        let r = Rig::new("inuse");
        r.old(".config/used/x", "old");
        r.old(".config/new/x", "old");
        fs::create_dir_all(r.base.join("home/.config/used")).unwrap();
        fs::write(r.base.join("home/.config/used/y"), "here").unwrap();
        begin(&r.l, &r.pick(), "al").unwrap();
        r.go(true, &|| false).unwrap();
        assert!(r.home(".config/used/x").is_none());
        assert_eq!(r.home(".config/used/y").unwrap(), "here");
        assert_eq!(r.home(".config/new/x").unwrap(), "old");
        let job = record(&r.l).unwrap();
        assert!(job.left.iter().any(|x| x.name == ".config/used" && !x.no_room));
        assert_eq!(job.keep().stamp, r.pick().snapshot);
        assert!(job.keep().paths.contains(&"al/.config/used".to_string()));
        // A subsequent backup on the same day would ordinarily prune this copy.
        let source = r.base.join("next");
        fs::create_dir_all(&source).unwrap();
        fs::rename(r.base.join("home"), source.join("al")).unwrap();
        let day = util::Day { y: 2026, m: 12, d: 7 }.to_days() * 86400;
        let now = (day..day + 3 * 86400).step_by(900)
            .find(|&t| backup::stamp(t) == "2026-12-07_2300").unwrap();
        backup::copy_to(&source, &r.base.join("drive"), "study", "ext4", &[], &[], now, false, &job.keep()).unwrap();
        assert_eq!(fs::read_to_string(r.pick().on(&r.base.join("drive")).join(".config/used/x")).unwrap(), "old");
    }

    #[test]
    fn settings_come_from_the_description_under_the_new_name() {
        let r = Rig::new("settings");
        r.old("Pictures/lake.jpg", "jpg");
        let dir = r.base.join("drive").join(backup::FOLDER).join("study");
        let mut a = About { version: about::VERSION, id: "0123456789abcdef0123456789abcdef".into(), made: 1, ..Default::default() };
        let mut p = about::Person { name: "Al".into(), ..Default::default() };
        p.settings.insert(about::WALLPAPER.into(), "(source: Path(\"/home/al/Pictures/lake.jpg\"))".into());
        p.settings.insert(crate::mouse::CONF.into(), "junk\n".into());
        p.settings.insert(".bashrc".into(), "evil".into());
        a.people.insert("al".into(), p);
        fs::write(dir.join(about::FILE), serde_json::to_string(&a).unwrap()).unwrap();
        let s = look(&r.base.join("drive"));
        assert_eq!((s[0].name.as_str(), s[0].when.as_str(), s[0].look, s[0].described), ("Al", "7 December 2026", true, true));
        begin(&r.l, &r.pick(), "bea").unwrap();
        r.go(false, &|| false).unwrap();
        assert!(r.home(about::WALLPAPER).unwrap().contains("\"/home/bea/Pictures/lake.jpg\""));
        assert!(r.home(".bashrc").is_none());
        assert_eq!(record(&r.l).unwrap().keep().renamed, Some(("al".into(), "bea".into())));
    }

    #[test]
    fn restored_from_a_moved_aside_backup_keeps_the_uncopied_files() {
        let r = Rig::new("replaced-restore");
        r.old("Videos/movie", "old movie");
        r.old("Documents/letter", "old letter");
        let drive = r.base.join("drive");
        let root = drive.join(backup::FOLDER).join("study");
        let stamp = r.pick().snapshot;
        let aside = format!("{stamp}.replaced");
        fs::rename(root.join(&stamp), root.join(&aside)).unwrap();
        let found = look(&drive);
        assert_eq!(found[0].snapshot, aside);
        let pick = Source { uuid: r.pick().uuid, ..Default::default() }.pick(&found[0], false);
        let outside = r.base.join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, r.base.join("home/Videos")).unwrap();
        begin(&r.l, &pick, "al").unwrap();
        let End::Done(j) = r.go(false, &|| false).unwrap() else { panic!() };
        assert_eq!(r.home("Documents/letter").as_deref(), Some("old letter"));
        assert!(j.left.iter().any(|x| x.name == "Videos"));
        let source = r.base.join("next");
        fs::create_dir_all(&source).unwrap();
        fs::rename(r.base.join("home"), source.join("al")).unwrap();
        let day = util::Day { y: 2026, m: 12, d: 7 }.to_days() * 86400;
        let now = (day..day + 3 * 86400).step_by(900)
            .find(|&t| backup::stamp(t) == "2026-12-07_2300").unwrap();
        // The interrupted backup is first repaired back to its dated name.
        backup::copy_to(&source, &drive, "study", "ext4", &[], &[], now, false, &j.keep()).unwrap();
        assert_eq!(fs::read_to_string(root.join(&stamp).join("al/Videos/movie")).unwrap(), "old movie");
        assert!(!root.join(&aside).exists());
        assert_eq!(j.keep().stamp, stamp);
    }

    #[test]
    fn a_backup_without_a_description_still_offers_the_files() {
        let r = Rig::new("plain");
        r.old("Music/a", "x");
        r.old("Documents/a", "x");
        let s = look(&r.base.join("drive"));
        assert_eq!(s[0].folders, ["Documents", "Music"]);
        assert!(!s[0].described && s[0].apps.is_empty());
        // The exFAT kind.
        let dir = r.base.join("drive").join(backup::FOLDER);
        fs::create_dir_all(dir.join("usb/latest/bea/Music")).unwrap();
        fs::create_dir_all(dir.join("usb/changed/2026-12-01_0100/bea")).unwrap();
        assert!(look(&r.base.join("drive")).iter().any(|s| s.snapshot == "latest" && s.person == "bea"));
    }

    #[test]
    fn a_backup_named_by_a_clock_far_ahead_is_not_the_newest_for_years() {
        let r = Rig::new("ahead");
        let dir = r.base.join("drive").join(backup::FOLDER).join("study");
        for n in ["2026-12-05_0100", "2026-12-07_2145", "2039-01-01_0100"] {
            fs::create_dir_all(dir.join(n).join("al/Documents")).unwrap();
        }
        let newest = || look(&r.base.join("drive")).into_iter().find(|s| s.computer == "study").unwrap().snapshot;
        assert_eq!(newest(), "2039-01-01_0100");
        std::os::unix::fs::symlink("2026-12-07_2145", dir.join("latest")).unwrap();
        assert_eq!(newest(), "2026-12-07_2145");
    }

    #[test]
    fn someone_who_is_only_in_an_older_backup_is_still_offered() {
        if !util::is_root() {
            return;
        }
        let r = Rig::new("older");
        let dir = r.base.join("drive").join(backup::FOLDER).join("study");
        for (path, uid) in [("2026-12-05_0100/al", 4001), ("2026-12-05_0100/bea", 4002), ("2026-12-06_0100/bea", 4002), ("2026-12-06_0100/cyrus", 4003), ("2026-12-07_2145/al", 4001), ("2026-12-07_2145/cy", 4003)] {
            fs::create_dir_all(dir.join(path).join("Documents")).unwrap();
            std::os::unix::fs::chown(dir.join(path), Some(uid), Some(uid)).unwrap();
        }
        let s = look(&r.base.join("drive"));
        let got: Vec<(&str, &str)> = s.iter().map(|s| (s.person.as_str(), s.snapshot.as_str())).collect();
        // cyrus only has another name now.
        assert_eq!(got, [("al", "2026-12-07_2145"), ("cy", "2026-12-07_2145"), ("bea", "2026-12-06_0100")]);
        assert_eq!(s[2].when, "6 December 2026");
    }

    #[test]
    fn an_older_pick_does_not_get_the_newest_description() {
        let r = Rig::new("older-description");
        r.old("Documents/letter", "older files");
        let dir = r.base.join("drive").join(backup::FOLDER).join("study");
        // The person picked the earlier copy before a subsequent backup.
        let pick = r.pick();
        fs::create_dir_all(dir.join("2026-12-08_2145/al/Documents")).unwrap();
        let mut a = About { version: about::VERSION, id: "0123456789abcdef0123456789abcdef".into(), made: 1, packages: vec!["newest-app".into()], ..Default::default() };
        let mut p = about::Person { name: "Al".into(), ..Default::default() };
        p.settings.insert(about::WALLPAPER.into(), "(source: 1)".into());
        a.people.insert("al".into(), p);
        fs::write(dir.join(about::FILE), serde_json::to_string(&a).unwrap()).unwrap();
        let newest = look(&r.base.join("drive"));
        assert_eq!(newest[0].snapshot, "2026-12-08_2145");
        assert!(newest[0].described);
        begin(&r.l, &pick, "al").unwrap();
        assert!(matches!(r.go(false, &|| false).unwrap(), End::Done(_)));
        assert_eq!(r.home("Documents/letter").as_deref(), Some("older files"));
        assert!(r.home(about::WALLPAPER).is_none(), "newest settings were applied to an older snapshot");
        // An account absent from the latest copy is still offered its files,
        // but the computer-wide description must not be shown as its own.
        fs::remove_dir_all(dir.join("2026-12-08_2145/al")).unwrap();
        let older = look(&r.base.join("drive"));
        assert_eq!(older[0].snapshot, pick.snapshot);
        assert_eq!(older[0].id, "0123456789abcdef0123456789abcdef");
        assert!(!older[0].described && !older[0].look && older[0].packages.is_empty());
    }

    #[test]
    fn words() {
        let left = |names: &[&str]| Job { left: names.iter().map(|n| Left { name: n.to_string(), ..Default::default() }).collect(), ..Default::default() }.left_words();
        assert_eq!(left(&[]), "");
        assert_eq!(left(&["Videos"]), "Videos");
        assert_eq!(left(&["Videos", "Music", ".steam"]), "Videos, Music and some app data");
        assert_eq!(left(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
        assert_eq!(wallpaper_file("Path(\"/home/a/../b\")"), None);
    }

    #[test]
    fn a_drive_key_stays_in_memory_on_a_computer_without_a_lock() {
        let top = std::env::temp_dir().join(format!("discovery-bring-key-{}", std::process::id()));
        let l = Layout { top: top.clone(), esp: top.join("efi"), state: top.join("state"), logdir: top.join("log"), run: top.join("run") };
        let locked = util::read_opt(Path::new("/proc/cmdline")).is_some_and(|c| c.contains("rd.luks.name="));
        assert_eq!(key_file(&l).starts_with(&l.state), locked);
        // One the installer kept beside the record is found again.
        fs::create_dir_all(&l.state).unwrap();
        fs::write(l.state.join("bring-back.key"), "k").unwrap();
        assert!(key_file(&l).starts_with(&l.state));
        fs::remove_dir_all(&top).unwrap();
    }
}
