//! Apps on a USB drive, to install where there is no internet (5.149).
//!
//! The drive holds a Flatpak repository in `.ostree/repo`, made by Flatpak's
//! own `flatpak create-usb`, so any computer with Flatpak can use it. It is
//! an ordinary folder beside whatever else is on the drive: nothing is
//! formatted, and nothing outside `.ostree` is ever written or read.
//!
//! Three things Flatpak leaves to whoever calls it, each found by trying:
//! - `create-usb` wants Flathub's collection ID in the settings of the app
//!   store, and it also copies the store's whole listing (thousands of small
//!   icons, most of a gigabyte on a stick with large blocks). So it is given
//!   a look-alike of the app store (`View`): the same files, its own settings
//!   and no listing. The computer's own app store is not changed.
//! - `flatpak install --sideload-repo`, run by the system itself, checks the
//!   signature of what it installs but not that the files on the drive still
//!   match it: a program swapped on the drive was installed. So everything
//!   is first copied off the drive by ostree, which checks the signature AND
//!   every file (`stage`), and Flatpak installs from that checked copy.
//! - Without the internet Flatpak does not look for the graphics driver a
//!   runtime needs ("no summary, no sub-refs"), so that is named to it.

use crate::backup::{self, Drive, FAT_MOST};
use crate::careful::Drives;
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use crate::window::Room;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Flathub's collection ID: it is part of what Flathub signs in every app.
pub const COLLECTION: &str = "org.flathub.Stable";
const REMOTE: &str = "flathub";
const REPO: &str = ".ostree/repo";
/// The apps' names, beside the repository (which only knows their IDs).
const NAMES: &str = ".ostree/discovery-names.json";
pub(crate) const MOUNT_AT: &str = "/run/discovery/app-drive";
/// Left free on the drive, and the least ostree is told to leave.
const SPARE: u64 = 64 << 20;
/// How errors about the drive itself start, so the app set-up can tell them
/// from an app's own trouble.
pub const CHANGED: &str = "the files on the USB drive are damaged or were changed, so nothing was installed from them. Take the app off the drive and add it again";
pub const UNPLUGGED: &str = "the USB drive was unplugged before it was finished";
/// Stop was pressed.
pub const STOPPED: &str = "stopped";

fn arch() -> &'static str {
    std::env::consts::ARCH
}

/// The system's app store folder (Flatpak's own setting moves it in tests).
pub fn store() -> PathBuf {
    std::env::var_os("FLATPAK_SYSTEM_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/var/lib/flatpak"))
}

pub fn have_tools() -> bool {
    ["flatpak", "ostree", "unshare"].iter().all(|t| util::have(t))
}

/// Where apps wait on this computer on their way to a drive, and from one.
const FETCHED: &str = "app-drive-fetch";
const CHECKED: &str = "app-drive-in";

/// At a start: what a copy that the power cut short left on this computer.
/// It can be gigabytes, and only the next copy would have cleared it.
pub fn clear_leftovers(l: &Layout) {
    let Ok(_lock) = util::Lock::take(&lock_file(l)) else { return };
    for d in [FETCHED, CHECKED].map(|n| l.state.join(n)) {
        if fs::symlink_metadata(&d).is_ok() {
            util::log(&format!("app drive: {} was left by a copy that was cut short; removed", d.display()));
            let _ = fs::remove_dir_all(&d);
        }
    }
}

/// Taken by everything that writes to or reads from a drive for long.
fn lock_file(l: &Layout) -> PathBuf {
    l.run.join("app-drive.lock")
}

// ---------------------------------------------------------------- what is in a repository

/// One thing in a repository or in the app store: an app, or a part apps need.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ref {
    pub app: bool,
    pub id: String,
    pub arch: String,
    pub branch: String,
}

impl Ref {
    /// "app/org.gimp.GIMP/x86_64/stable", or None when any part is odd. A
    /// drive can hold anything: these become file names and arguments.
    pub fn parse(s: &str) -> Option<Ref> {
        let p: Vec<&str> = s.split('/').collect();
        let [kind, id, arch, branch] = p[..] else { return None };
        let plain = |t: &str| !t.is_empty() && t.len() < 100 && !t.starts_with(['.', '-']) && t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
        (matches!(kind, "app" | "runtime") && crate::perms::valid_id(id) && !id.starts_with('-') && plain(arch) && plain(branch))
            .then(|| Ref { app: kind == "app", id: id.into(), arch: arch.into(), branch: branch.into() })
    }

    /// Without the kind: "org.gimp.GIMP/x86_64/stable".
    fn short(&self) -> String {
        format!("{}/{}/{}", self.id, self.arch, self.branch)
    }
}

impl std::fmt::Display for Ref {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", if self.app { "app" } else { "runtime" }, self.short())
    }
}

/// One group of an app's or runtime's metadata file, as (key, value).
fn group<'a>(meta: &'a str, name: &str) -> Option<Vec<(&'a str, &'a str)>> {
    let mut on = false;
    let mut out = None;
    for line in meta.lines().map(str::trim) {
        if let Some(g) = line.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            on = g == name;
            if on {
                out.get_or_insert_with(Vec::new);
            }
        } else if let (true, Some((k, v)), Some(o)) = (on, line.split_once('='), out.as_mut()) {
            o.push((k.trim(), v.trim()));
        }
    }
    out
}

fn key<'a>(g: &[(&str, &'a str)], name: &str) -> Option<&'a str> {
    g.iter().find(|(k, _)| *k == name).map(|(_, v)| *v)
}

/// Its program itself is fetched from its maker's site when it is installed
/// (Spotify, Zoom), so it can't be installed without the internet.
pub fn needs_internet(meta: &str) -> bool {
    group(meta, "Extra Data").is_some_and(|g| g.iter().any(|(k, _)| k.starts_with("uri")))
}

/// The runtime an app runs on.
fn runtime_of(meta: &str) -> Option<Ref> {
    Ref::parse(&format!("runtime/{}", key(&group(meta, "Application")?, "runtime")?))
}

/// A place in an app or runtime that another part can fill in.
#[derive(Debug, PartialEq)]
struct Slot {
    name: String,
    branches: Vec<String>,
    /// Filled by parts whose name goes on from this one's (".GL.default").
    many: bool,
    only_if: Vec<String>,
}

fn slots(meta: &str, branch: &str) -> Vec<Slot> {
    let mut out = Vec::new();
    for line in meta.lines().map(str::trim) {
        let Some(title) = line.strip_prefix('[').and_then(|x| x.strip_suffix(']')) else { continue };
        let Some(name) = title.strip_prefix("Extension ") else { continue };
        let g = group(meta, title).unwrap_or_default();
        let list = |k: &str| -> Vec<String> { key(&g, k).map(|v| v.split(';').map(str::trim).filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default() };
        let mut branches = list("versions");
        if branches.is_empty() {
            branches = list("version");
        }
        if branches.is_empty() {
            branches.push(branch.to_string());
        }
        out.push(Slot {
            // "org.x.GL@tag" names the same part twice.
            name: name.split('@').next().unwrap_or(name).trim().to_string(),
            branches,
            many: key(&g, "subdirectories") == Some("true"),
            only_if: list("download-if"),
        });
    }
    out
}

impl Slot {
    fn takes(&self, r: &Ref) -> bool {
        !r.app && self.branches.contains(&r.branch) && (r.id == self.name || self.many && r.id.strip_prefix(&self.name).is_some_and(|x| x.starts_with('.')))
    }
}

/// Everything in `all` that `app` needs: itself, its runtime, and the parts
/// that fill in either of them. The same choice `flatpak create-usb` makes.
fn needs(app: &Ref, meta: &dyn Fn(&Ref) -> Option<String>, all: &[Ref]) -> Vec<Ref> {
    let mut out = vec![app.clone()];
    let Some(own) = meta(app) else { return out };
    let mut on = vec![(own.clone(), app.branch.clone())];
    if let Some(rt) = runtime_of(&own) {
        if let Some(m) = all.contains(&rt).then(|| meta(&rt)).flatten() {
            on.push((m, rt.branch.clone()));
        }
        out.push(rt);
    }
    for (m, branch) in on {
        for s in slots(&m, &branch) {
            for r in all.iter().filter(|r| r.arch == app.arch && s.takes(r)) {
                if !out.contains(r) {
                    out.push(r.clone());
                }
            }
        }
    }
    out
}

/// What a commit says about itself.
#[derive(Debug, Clone, Default, PartialEq)]
struct Info {
    meta: String,
    when: i64,
    download: u64,
    installed: u64,
}

/// `ostree show --raw` of a commit: ({'xa.metadata': <'...'>, 'xa.download-size':
/// <uint64 N>, ...}, parent, related, 'subject', 'body', uint64 WHEN, tree, meta).
fn parse_commit(raw: &str) -> Info {
    let number = |k: &str| raw.split_once(&format!("'{k}': <uint64 ")).and_then(|(_, r)| r.split('>').next()?.parse().ok()).unwrap_or(0);
    let meta = raw.split_once("'xa.metadata': <").map(|(_, r)| quoted(r)).unwrap_or_default();
    let when = raw.rmatch_indices(", uint64 ").find_map(|(at, m)| raw[at + m.len()..].split(',').next()?.trim().parse().ok()).unwrap_or(0);
    Info { meta, when, download: number("xa.download-size"), installed: number("xa.installed-size") }
}

/// A text as GLib prints it: in ' or " with \ before what needs it.
fn quoted(t: &str) -> String {
    let mut it = t.chars();
    let Some(q @ ('\'' | '"')) = it.next() else { return String::new() };
    let mut out = String::new();
    while let Some(c) = it.next() {
        match c {
            _ if c == q => break,
            '\\' => match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => break,
            },
            _ => out.push(c),
        }
    }
    out
}

/// The repository on a drive.
pub struct Repo {
    dir: PathBuf,
    known: RefCell<HashMap<String, Info>>,
}

impl Repo {
    /// The one on this drive, if it holds one.
    pub fn on(mount: &Path) -> Option<Repo> {
        let dir = mount.join(REPO);
        // Not followed out of the drive: a link here could point anywhere,
        // and files are deleted in these.
        let kind = |p: &Path| fs::symlink_metadata(p).map(|m| m.file_type());
        let plain = [mount.join(".ostree"), dir.clone(), dir.join("objects"), dir.join("refs")].iter().all(|p| kind(p).is_ok_and(|t| t.is_dir()));
        let refs = Path::new("refs/mirrors").join(COLLECTION);
        let more = [PathBuf::from("tmp"), "state".into(), "refs/mirrors".into(), refs.join("app"), refs.join("runtime"), refs].iter().all(|p| kind(&dir.join(p)).map_or(true, |t| t.is_dir()));
        (plain && more && kind(&dir.join("config")).is_ok_and(|t| t.is_file())).then(|| Repo { dir, known: RefCell::default() })
    }

    fn at(&self) -> String {
        format!("--repo={}", self.dir.display())
    }

    fn ref_file(&self, r: &Ref) -> PathBuf {
        self.dir.join("refs/mirrors").join(COLLECTION).join(r.to_string())
    }

    fn commit(&self, r: &Ref) -> Option<String> {
        let c = util::read_opt(&self.ref_file(r))?.trim().to_string();
        (c.len() == 64 && c.chars().all(|x| x.is_ascii_hexdigit())).then_some(c)
    }

    /// Every app and part on the drive, by name.
    pub fn refs(&self) -> Vec<Ref> {
        let names = |d: &Path| -> Vec<String> { fs::read_dir(d).map(|x| x.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default() };
        let top = self.dir.join("refs/mirrors").join(COLLECTION);
        let mut out = Vec::new();
        for kind in ["app", "runtime"] {
            for id in names(&top.join(kind)) {
                for arch in names(&top.join(kind).join(&id)) {
                    for branch in names(&top.join(kind).join(&id).join(&arch)) {
                        out.extend(Ref::parse(&format!("{kind}/{id}/{arch}/{branch}")).filter(|r| self.commit(r).is_some()));
                    }
                }
            }
        }
        out.sort();
        out
    }

    fn info(&self, r: &Ref) -> Info {
        let Some(c) = self.commit(r) else { return Info::default() };
        if let Some(i) = self.known.borrow().get(&c) {
            return i.clone();
        }
        let i = util::run(&["ostree", &self.at(), "show", "--raw", &c]).ok().filter(|o| o.code == 0).map(|o| parse_commit(&o.out)).unwrap_or_default();
        self.known.borrow_mut().insert(c, i.clone());
        i
    }

    fn needs(&self, app: &Ref, all: &[Ref]) -> Vec<Ref> {
        needs(app, &|r| Some(self.info(r).meta), all)
    }

    /// The apps for this kind of computer, one per ID (its usual version
    /// when there are several).
    fn apps(&self) -> Vec<Ref> {
        let mut out: Vec<Ref> = Vec::new();
        for r in self.refs().into_iter().filter(|r| r.app && r.arch == arch()) {
            match out.iter_mut().find(|o| o.id == r.id) {
                Some(o) if r.branch == "stable" => *o = r,
                Some(_) => {}
                None => out.push(r),
            }
        }
        out
    }

    /// Take out whatever `gone` were needed for and nothing left on the drive
    /// needs, then the files only they used.
    fn drop_refs(&self, gone: &[Ref]) -> Result<()> {
        let all = self.refs();
        let mut keep: HashSet<Ref> = HashSet::new();
        // Every kind of computer's apps count, not only this one's.
        for a in all.iter().filter(|r| r.app && !gone.contains(r)) {
            keep.extend(self.needs(a, &all));
        }
        for r in gone.iter().filter(|r| !keep.contains(r)) {
            let f = self.ref_file(r);
            let _ = fs::remove_file(&f);
            // Its folders, when empty (remove_dir leaves any that are not).
            let mut up = f.parent();
            for _ in 0..2 {
                if let Some(d) = up {
                    let _ = fs::remove_dir(d);
                    up = d.parent();
                }
            }
        }
        self.tidy()
    }

    /// Files no app on the drive uses: old versions, and what a copy that was
    /// cut short left behind. Then the list other computers read.
    fn tidy(&self) -> Result<()> {
        for e in fs::read_dir(self.dir.join("tmp")).into_iter().flatten().flatten().filter(|e| e.file_name() != "cache") {
            let _ = match e.file_type() {
                Ok(t) if t.is_dir() => fs::remove_dir_all(e.path()),
                _ => fs::remove_file(e.path()),
            };
        }
        util::run_ok(&["ostree", &self.at(), "prune", "--refs-only", "--depth=0"])?;
        util::run_ok(&["ostree", &self.at(), "summary", "-u"]).map(|_| ())
    }
}

/// Make the repository on a drive ready to be written to.
fn prepare(mount: &Path) -> Result<Repo> {
    if Repo::on(mount).is_none() {
        let dir = mount.join(REPO);
        fs::create_dir_all(dir.parent().unwrap_or(mount))?;
        util::run_ok(&["ostree", &format!("--repo={}", dir.display()), "init", "--mode=archive"])?;
    }
    let Some(r) = Repo::on(mount) else { crate::bail!("the drive already has something in the way of the apps (its .ostree folder)") };
    // By itself ostree stops with 3% of the drive still free (15 GB of a
    // large one); the room is counted before each app here. Written once
    // only, and whole: a drive pulled out while this file is being written
    // would lose it, and every app on it could no longer be read.
    let config = util::read_opt(&r.dir.join("config")).unwrap_or_default();
    if let Some(c) = repo_config(&config) {
        util::write_atomic(&r.dir.join("config"), c.as_bytes(), 0o644)?;
    }
    Ok(r)
}

/// What the settings of the repository on a drive should be, when they are
/// not that already (new, or lost when the drive was pulled out).
fn repo_config(now: &str) -> Option<String> {
    const FREE: &str = "min-free-space-size=32MB";
    if !(now.contains("[core]") && now.contains("repo_version=1") && now.contains("mode=archive")) {
        return Some(format!("[core]\nrepo_version=1\nmode=archive-z2\n{FREE}\n"));
    }
    if now.lines().any(|l| l.trim() == FREE) {
        return None;
    }
    let rest: Vec<&str> = now.lines().filter(|l| !l.trim().starts_with("min-free-space")).collect();
    Some(rest.join("\n").replacen("[core]", &format!("[core]\n{FREE}"), 1) + "\n")
}

// ---------------------------------------------------------------- drives

/// What is known of a drive: written down each time one is looked at, for
/// Ground Control, Change your apps and the installer (no password needed).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Seen {
    pub uuid: String,
    pub name: String,
    /// Which plug-in this was (see backup::plug_mark).
    #[serde(default)]
    pub mark: String,
    #[serde(default)]
    pub apps: Vec<OnDrive>,
    #[serde(default)]
    pub free: u64,
    #[serde(default)]
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OnDrive {
    pub id: String,
    pub name: String,
    /// When its maker published this version.
    #[serde(default)]
    pub when: i64,
    #[serde(default)]
    pub branch: String,
}

/// How long ago a version was published, in words.
pub fn age(when: i64) -> String {
    match (util::now_unix() - when).max(0) / 86_400 {
        _ if when <= 0 => String::new(),
        0..=1 => "new".into(),
        d @ 2..=13 => format!("{d} days old"),
        d @ 14..=59 => format!("{} weeks old", d / 7),
        d @ 60..=729 => format!("{} months old", d / 30),
        d => format!("{} years old", d / 365),
    }
}

fn seen_file(l: &Layout) -> PathBuf {
    l.run.join("app-drives.json")
}

/// Every drive looked at that is still plugged in, with or without apps.
fn looked_at(l: &Layout) -> Vec<Seen> {
    let all: Vec<Seen> = util::read_opt(&seen_file(l)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    // In a test's or demonstration's own folders no drive is really there.
    all.into_iter().filter(|s| crate::layout::scratch_mode() || backup::present(&s.uuid)).collect()
}

/// The plugged-in drives with apps on them.
pub fn plugged(l: &Layout) -> Vec<Seen> {
    looked_at(l).into_iter().filter(|s| !s.apps.is_empty()).collect()
}

/// The names of the drives that have this app, by app ID.
pub fn ids_on(drives: &[Seen]) -> BTreeSet<String> {
    drives.iter().flat_map(|d| d.apps.iter().map(|a| a.id.clone())).collect()
}

fn note(l: &Layout, s: Seen) {
    if s.uuid.is_empty() {
        return;
    }
    let mut all: Vec<Seen> = looked_at(l).into_iter().filter(|x| x.uuid != s.uuid).collect();
    all.push(s);
    all.sort_by(|a, b| a.name.cmp(&b.name));
    let _ = fs::create_dir_all(&l.run);
    if let Ok(t) = serde_json::to_vec(&all) {
        let _ = util::write_atomic(&seen_file(l), &t, 0o644);
    }
}

/// The drives apps could be on or go to: those that are plugged in from
/// outside. A second drive inside the computer goes nowhere, so it is left
/// out. Drives with a lock are in the list, locked or not.
pub fn drives(system: &Drives) -> Vec<Drive> {
    backup::drives(system).into_iter().filter(|d| from_outside(&d.path)).collect()
}

fn from_outside(dev: &str) -> bool {
    // -s: this part, then what it is on, up to the drive itself.
    util::run(&["lsblk", "-s", "-l", "-n", "-o", "HOTPLUG,TRAN,TYPE", dev]).map(|o| outside_words(&o.out)).unwrap_or(false)
}

fn outside_words(lsblk: &str) -> bool {
    lsblk.lines().any(|l| l.split_whitespace().next() == Some("1") || l.split_whitespace().any(|w| w == "usb"))
}

/// Why a drive can't hold apps, in words, or None when it can.
pub fn unfit(d: &Drive) -> Option<String> {
    if d.closed {
        return Some(format!("{} is locked. Open it in Files with its password, then try again", d.name()));
    }
    if d.fstype == "ntfs" {
        return Some(format!("{} is formatted for Windows (NTFS), which can't hold apps. A drive formatted as exFAT, FAT32 or ext4 works", d.name()));
    }
    None
}

/// How a drive is opened.
#[derive(Clone, Copy, PartialEq)]
pub enum For {
    /// A short look: read-only, and without the clean-up a file system does
    /// when it was unplugged without warning, so not a byte is written.
    Look,
    /// Installing or copying. Not read-only for installing either: while a
    /// drive is open read-only, Files can't open it.
    Work,
}

/// A drive that is open. Closed again when this goes, if it was opened here.
pub struct Mounted {
    pub dir: PathBuf,
    pub uuid: String,
    pub fstype: String,
    pub name: String,
    ours: bool,
    /// Its lock was opened in Files, which closes it again.
    unlocked: bool,
    /// Files has it open too, and closes it again.
    elsewhere: bool,
}

/// How a drive is mounted here. No link on it is ever followed: its folders
/// belong to the person, so any of their programs could put a link in a
/// folder's place while the system writes to and deletes in it.
const HELD: &str = "nosuid,nodev,noexec,nosymfollow";

/// A second way into a drive (or folder) that is open already, held as above.
fn hold_open(at: &Path, own: &Path, why: For) -> Result<()> {
    fs::create_dir_all(own)?;
    let ro = if why == For::Look { "ro," } else { "" };
    util::run_ok(&["mount", "-o", &format!("bind,{ro}{HELD}"), util::path_str(at), util::path_str(own)]).map(|_| ())
}

/// Open a drive at `own` for reading only, without the clean-up a file
/// system does when it was unplugged without warning: not a byte on it
/// changes. `elsewhere`: where it is open already, if it is.
pub(crate) fn open_quietly(uuid: &str, dev: &str, fstype: &str, elsewhere: Option<&str>, own: &Path) -> Result<()> {
    if let Some(at) = elsewhere {
        return hold_open(Path::new(at), own, For::Look);
    }
    fs::create_dir_all(own)?;
    let still = match fstype {
        "ext4" | "ext3" => ",noload",
        "xfs" => ",norecovery",
        // "nologreplay" by itself is no longer known to newer kernels.
        "btrfs" => ",rescue=nologreplay",
        _ => "",
    };
    let by_id = format!("UUID={uuid}");
    let from = if fstype == "ntfs" || !Path::new("/dev/disk/by-uuid").is_dir() { dev } else { &by_id };
    let how = format!("ro{still},{HELD}");
    let mut argv = vec!["mount", "-o", &how];
    if fstype == "ntfs" {
        argv.extend(["-t", "ntfs3"]);
    }
    argv.extend([from, util::path_str(own)]);
    util::run_ok(&argv).map(|_| ())
}

impl Mounted {
    pub fn open(d: &Drive, why: For) -> Result<Mounted> {
        if let Some(e) = unfit(d) {
            crate::bail!("{e}");
        }
        let own = Path::new(MOUNT_AT).join(d.uuid.replace(['/', '.'], ""));
        let mut m = Mounted { dir: own.clone(), uuid: d.uuid.clone(), fstype: d.fstype.clone(), name: d.name(), ours: false, unlocked: d.locked, elsewhere: false };
        if let Some(at) = &d.mountpoint {
            if at.starts_with("/run/discovery/backup") {
                crate::bail!("a backup is being made on {} right now. Try again when it is done", d.name());
            }
            // Unless it was left open here by one that was stopped halfway:
            // that is used as it is, and closed after this.
            if Path::new(at) != own {
                hold_open(Path::new(at), &own, why).ctx(format!("{} could not be opened", d.name()))?;
                m.elsewhere = true;
            }
            m.ours = true;
            return Ok(m);
        }
        match why {
            For::Look => open_quietly(&d.uuid, &d.path, &d.fstype, None, &own),
            For::Work => fs::create_dir_all(&own).map_err(util::Error::from).and_then(|_| util::run_ok(&["mount", "-o", &format!("rw,{HELD}"), &format!("UUID={}", d.uuid), util::path_str(&own)]).map(|_| ())),
        }
        .ctx(format!("{} could not be opened", d.name()))?;
        m.ours = true;
        Ok(m)
    }

    /// A folder, as if it were a drive ('discovery app-drive --at FOLDER').
    pub fn folder(dir: &Path) -> Result<Mounted> {
        let dir = fs::canonicalize(dir).ctx(format!("'{}' could not be opened", dir.display()))?;
        // Held like a drive, outside of tests.
        let own = Path::new(MOUNT_AT).join(format!("folder-{}", std::process::id()));
        let held = util::is_root() && !crate::layout::scratch_mode();
        if held {
            hold_open(&dir, &own, For::Work).ctx(format!("'{}' could not be opened", dir.display()))?;
        }
        let fstype = util::run(&["stat", "-f", "-c", "%T", util::path_str(&dir)]).map(|o| o.out.trim().to_string()).unwrap_or_default();
        Ok(Mounted { uuid: String::new(), fstype: if fstype == "msdos" { "vfat".into() } else { fstype }, name: dir.display().to_string(), dir: if held { own } else { dir }, ours: held, unlocked: false, elsewhere: held })
    }

    fn gone(&self) -> bool {
        !self.uuid.is_empty() && !backup::present(&self.uuid)
    }

    /// Look at what is on it now, and write that down.
    pub fn look(&self, l: &Layout) -> Seen {
        let (free, total) = util::avail_and_total(&self.dir).unwrap_or_default();
        let s = Seen { uuid: self.uuid.clone(), name: self.name.clone(), mark: backup::plug_mark(&self.uuid), apps: list(&self.dir), free, total };
        // Of one that was pulled out only leftovers in memory can be read.
        if !self.gone() {
            note(l, s.clone());
        }
        s
    }

    /// Everything on its way to the drive is on it. True: it can be unplugged.
    pub fn finish(mut self) -> Result<bool> {
        if !backup::flushed(&self.dir) {
            crate::bail!("{UNPLUGGED}");
        }
        Ok(self.close() && !self.unlocked && !self.elsewhere)
    }

    fn close(&mut self) -> bool {
        if !self.ours {
            return false;
        }
        for _ in 0..10 {
            if util::run(&["umount", util::path_str(&self.dir)]).map(|o| o.code == 0).unwrap_or(false) {
                self.ours = false;
                let _ = fs::remove_dir(&self.dir);
                return true;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        false
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        // The drive was pulled out: let go of what is left of it.
        if self.ours && !self.close() {
            let _ = util::run(&["umount", "-l", util::path_str(&self.dir)]);
        }
    }
}

/// The apps on an opened drive, by name.
pub fn list(mount: &Path) -> Vec<OnDrive> {
    let Some(r) = Repo::on(mount) else { return Vec::new() };
    let kept: BTreeMap<String, String> = read_names(mount);
    let known = crate::catalog::Catalog::load();
    let mut out: Vec<OnDrive> = r
        .apps()
        .into_iter()
        .map(|a| OnDrive { name: name_of(&a.id, &known, &kept), when: r.info(&a).when, branch: a.branch.clone(), id: a.id })
        .collect();
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

fn read_names(mount: &Path) -> BTreeMap<String, String> {
    let f = mount.join(NAMES);
    let small = fs::symlink_metadata(&f).is_ok_and(|m| m.is_file() && m.len() < 1 << 20);
    small.then(|| util::read_opt(&f)).flatten().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// What to call an app: DiscoveryOS's own name for it, the name it has on
/// this computer, the one kept on the drive, or the end of its ID.
fn name_of(id: &str, known: &crate::catalog::Catalog, kept: &BTreeMap<String, String>) -> String {
    if let Some(a) = known.apps().find(|a| a.flatpak == id && a.pacman.is_empty()) {
        return a.name.clone();
    }
    let clean = |n: String| -> String { n.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string() };
    let last = || id.rsplit('.').next().unwrap_or(id).to_string();
    installed_name(id).or_else(|| kept.get(id).cloned()).map(clean).filter(|n| !n.is_empty()).unwrap_or_else(last)
}

/// The name in the app's own menu entry, when it is installed here.
fn installed_name(id: &str) -> Option<String> {
    let t = util::read_opt(&store().join("app").join(id).join("current/active/export/share/applications").join(format!("{id}.desktop")))?;
    t.lines().skip_while(|l| l.trim() != "[Desktop Entry]").find_map(|l| l.strip_prefix("Name=")).map(str::to_string)
}

fn keep_names(mount: &Path, add: &[(String, String)]) {
    let mut n = read_names(mount);
    n.extend(add.iter().cloned());
    let on: BTreeSet<String> = Repo::on(mount).map(|r| r.refs().into_iter().filter(|r| r.app).map(|r| r.id).collect()).unwrap_or_default();
    n.retain(|id, _| on.contains(id));
    if let Ok(t) = serde_json::to_vec(&n) {
        // Put in place whole: never written through a link that is there.
        let _ = util::write_atomic(&mount.join(NAMES), &t, 0o644);
    }
}

/// Look at every drive that is plugged in and was not looked at since. One
/// that is already open is read where it is.
pub fn find(l: &Layout, system: &Drives) -> Vec<Seen> {
    if !have_tools() {
        return Vec::new();
    }
    let Ok(_lock) = util::Lock::take_wait(&lock_file(l), 30) else { return plugged(l) };
    let before = looked_at(l);
    for d in drives(system) {
        let mark = backup::plug_mark(&d.uuid);
        if unfit(&d).is_some() || (!mark.is_empty() && before.iter().any(|s| s.uuid == d.uuid && s.mark == mark)) {
            continue;
        }
        match Mounted::open(&d, For::Look) {
            Ok(m) => {
                m.look(l);
            }
            Err(e) => util::log(&format!("app drive: {} was not looked at: {e}", d.name())),
        }
    }
    plugged(l)
}

// ---------------------------------------------------------------- the apps on this computer

/// An app on this computer, or one that could be fetched.
#[derive(Debug, Clone, PartialEq)]
pub struct Local {
    pub id: String,
    pub name: String,
}

fn deployed(r: &Ref) -> PathBuf {
    store().join(if r.app { "app" } else { "runtime" }).join(&r.id).join(&r.arch).join(&r.branch).join("active")
}

fn local_meta(r: &Ref) -> Option<String> {
    util::read_opt(&deployed(r).join("metadata"))
}

/// The version of it that is installed here.
fn local_commit(r: &Ref) -> Option<String> {
    let to = fs::read_link(deployed(r)).ok()?;
    Some(to.file_name()?.to_str()?.split('-').next()?.to_string())
}

fn local_refs() -> Vec<Ref> {
    let names = |d: &Path| -> Vec<String> { fs::read_dir(d).map(|x| x.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default() };
    let mut out = Vec::new();
    for kind in ["app", "runtime"] {
        let top = store().join(kind);
        for id in names(&top) {
            for arch in names(&top.join(&id)).into_iter().filter(|a| a != "current") {
                for branch in names(&top.join(&id).join(&arch)) {
                    out.extend(Ref::parse(&format!("{kind}/{id}/{arch}/{branch}")).filter(|r| deployed(r).join("metadata").is_file() && from_flathub(r)));
                }
            }
        }
    }
    out.sort();
    out
}

/// Only what came from Flathub can be checked against Flathub's signature.
fn from_flathub(r: &Ref) -> bool {
    store().join("repo/refs/remotes").join(REMOTE).join(r.to_string()).is_file()
}

/// The installed version of an app that opens by itself (its "current" one).
fn local_app(id: &str) -> Option<Ref> {
    let to = fs::read_link(store().join("app").join(id).join("current")).ok()?;
    Ref::parse(&format!("app/{id}/{}", to.to_str()?)).filter(|r| deployed(r).join("metadata").is_file() && from_flathub(r))
}

/// It is on this computer already.
pub fn is_here(id: &str) -> bool {
    local_app(id).is_some()
}

/// Installed for everyone, from Flathub, and able to go on a drive; then the
/// names of those that can't, as they fetch their program from its maker.
pub fn installed() -> (Vec<Local>, Vec<String>) {
    let known = crate::catalog::Catalog::load();
    let (mut can, mut cannot) = (Vec::new(), Vec::new());
    let mut ids: Vec<String> = local_refs().into_iter().filter(|r| r.app && r.arch == arch()).map(|r| r.id).collect();
    ids.dedup();
    for id in ids {
        let Some(r) = local_app(&id) else { continue };
        let name = name_of(&id, &known, &BTreeMap::new());
        if local_meta(&r).is_some_and(|m| needs_internet(&m)) {
            cannot.push(name);
        } else {
            can.push(Local { id, name });
        }
    }
    can.sort_by_key(|a| a.name.to_lowercase());
    cannot.sort_by_key(|a| a.to_lowercase());
    (can, cannot)
}

// ---------------------------------------------------------------- how much room

/// What one part takes on a drive with blocks of `block` bytes. A drive's
/// smallest unit matters: on a large exFAT stick every file takes at least
/// 128 KB, and a runtime has tens of thousands of small ones.
fn cost_of(files: impl Iterator<Item = (u64, bool)>, ratio: f64, block: u64) -> u64 {
    let block = block.max(512);
    files.map(|(size, dir)| if dir { block } else { ((size as f64 * ratio) as u64 + 100).div_ceil(block) * block }).sum()
}

fn block_of(dir: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    let c = std::ffi::CString::new(util::path_str(dir)).unwrap_or_default();
    // SAFETY: c is a valid C string and st a valid out-pointer.
    let st = unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(c.as_ptr(), &mut st) == 0).then_some(st)
    };
    let b = st.map(|s| (s.f_frsize as u64).max(if s.f_bsize as u64 <= 1 << 20 { s.f_bsize as u64 } else { 0 })).unwrap_or(4096);
    b.max(fs::metadata(dir).map(|m| if m.blksize() <= 1 << 17 { m.blksize() } else { 0 }).unwrap_or(0)).clamp(512, 1 << 20)
}

/// Every different file under a deployed app or runtime: (size, is a folder).
/// The same file twice is one file to ostree, and here one inode.
fn files_under(top: &Path) -> Vec<(u64, bool)> {
    use std::os::unix::fs::MetadataExt;
    let (mut out, mut seen, mut todo) = (Vec::new(), HashSet::new(), vec![top.to_path_buf()]);
    while let Some(d) = todo.pop() {
        out.push((0, true));
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                todo.push(e.path());
            } else if seen.insert(m.ino()) {
                out.push((m.len(), false));
            }
        }
    }
    out
}

/// How much each of these apps would take on the drive. What is already
/// there, in the same version, takes nothing more.
pub fn sizes(ids: &[String], m: &Mounted) -> Room {
    let (repo, block) = (Repo::on(&m.dir), block_of(&m.dir));
    let all = local_refs();
    let listed = remote_sizes(ids.iter().any(|i| local_app(i).is_none()));
    let mut by: BTreeMap<Ref, (u64, Vec<usize>)> = BTreeMap::new();
    let free = util::avail_and_total(&m.dir).map(|x| x.0.saturating_sub(SPARE)).unwrap_or(0);
    let mut out = Room { free, ..Default::default() };
    for (n, id) in ids.iter().enumerate() {
        out.own.push(0);
        let there = |r: &Ref, c: Option<String>| c.is_some() && repo.as_ref().and_then(|x| x.commit(r)) == c;
        if let Some(app) = local_app(id) {
            for r in needs(&app, &local_meta, &all) {
                let e = by.entry(r.clone()).or_insert_with(|| {
                    let skip = there(&r, local_commit(&r)) || local_meta(&r).is_some_and(|x| needs_internet(&x));
                    (if skip { 0 } else { local_cost(&r, block) }, Vec::new())
                });
                e.1.push(n);
            }
        } else if repo.as_ref().is_some_and(|x| x.apps().iter().any(|a| a.id == *id)) {
            // On the drive already, and not on this computer.
        } else if let Some((download, inst, rt)) = listed.get(&format!("app/{id}")) {
            out.own[n] = guess(*download, *inst, block);
            // Its runtime, when neither side has it.
            if let Some(r) = rt.as_ref().filter(|r| !by.contains_key(r) || by[*r].1.contains(&n)) {
                let known = repo.as_ref().is_some_and(|x| x.commit(r).is_some());
                let c = if known { 0 } else if all.contains(r) { local_cost(r, block) } else { listed.get(&format!("runtime/{}/{}", r.id, r.branch)).map(|(d, i, _)| guess(*d, *i, block)).unwrap_or(0) };
                by.entry(r.clone()).or_insert((c, Vec::new())).1.push(n);
            } else if let Some(r) = rt {
                if let Some(e) = by.get_mut(r) {
                    e.1.push(n);
                }
            }
        }
    }
    for (b, who) in by.into_values().filter(|(b, _)| *b > 0) {
        if let [one] = who[..] {
            out.own[one] += b;
        } else {
            out.shared.push((b, who));
        }
    }
    out
}

fn local_cost(r: &Ref, block: u64) -> u64 {
    let i = local_commit(r).and_then(|c| util::run(&["ostree", &format!("--repo={}", store().join("repo").display()), "show", "--raw", &c]).ok()).filter(|o| o.code == 0).map(|o| parse_commit(&o.out)).unwrap_or_default();
    let ratio = if i.installed > 0 && i.download > 0 { (i.download as f64 / i.installed as f64).clamp(0.1, 1.0) } else { 0.6 };
    cost_of(files_under(&deployed(r)).into_iter(), ratio, block)
}

/// Something that is not here to be counted: files of 45 KB, half of each
/// first block wasted.
fn guess(download: u64, installed: u64, block: u64) -> u64 {
    download + installed / 45_000 * block * 3 / 4
}

/// Flathub's list as this computer last read it: (download, installed,
/// runtime) by "app/ID" and "runtime/ID/BRANCH".
fn remote_sizes(wanted: bool) -> HashMap<String, (u64, u64, Option<Ref>)> {
    if !wanted {
        return HashMap::new();
    }
    let ask = |cached: bool| {
        let mut a = vec!["flatpak", "remote-ls", "--system", "--all", "--columns=ref,download-size,installed-size,runtime"];
        if cached {
            a.push("--cached");
        }
        a.push(REMOTE);
        util::run(&a).ok().filter(|o| o.code == 0 && !o.out.trim().is_empty()).map(|o| o.out)
    };
    ask(true).or_else(|| ask(false)).map(|t| parse_remote_ls(&t)).unwrap_or_default()
}

fn parse_remote_ls(t: &str) -> HashMap<String, (u64, u64, Option<Ref>)> {
    let mut out = HashMap::new();
    for l in t.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let (Some(r), Some(d), Some(i)) = (f.first(), f.get(1), f.get(2)) else { continue };
        let p: Vec<&str> = r.trim_start_matches("app/").trim_start_matches("runtime/").split('/').collect();
        let [id, a, branch] = p[..] else { continue };
        if a != arch() {
            continue;
        }
        let rt = f.get(3).map(|x| x.trim()).filter(|x| !x.is_empty()).and_then(|x| Ref::parse(&format!("runtime/{x}")));
        let v = (size_words(d), size_words(i), rt);
        if v.2.is_some() {
            out.insert(format!("app/{id}"), v);
        } else {
            out.insert(format!("runtime/{id}/{branch}"), v);
        }
    }
    out
}

/// "1.1 MB" as Flatpak writes it (with a space that does not break).
fn size_words(t: &str) -> u64 {
    let n: String = t.trim().chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).map(|c| if c == ',' { '.' } else { c }).collect();
    let unit = t.trim().trim_start_matches(|c: char| !c.is_ascii_alphabetic());
    let by = match unit.chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('K') => 1e3,
        Some('M') => 1e6,
        Some('G') => 1e9,
        _ => 1.0,
    };
    (n.parse::<f64>().unwrap_or(0.0) * by) as u64
}

// ---------------------------------------------------------------- copying to a drive

/// Told how it goes: how much is done (0 to 1) and a few words.
pub type Say<'a> = &'a mut dyn FnMut(f64, &str);

/// A look-alike of an app store for `create-usb` (see the top of this file).
struct View {
    dir: PathBuf,
}

impl View {
    fn make(l: &Layout, of: &Path) -> Result<View> {
        let v = View { dir: l.run.join("app-drive-view") };
        let _ = fs::remove_dir_all(&v.dir);
        let (from, to) = (of.join("repo"), v.dir.join("repo"));
        for d in ["refs/heads", "refs/mirrors", "tmp"] {
            fs::create_dir_all(to.join(d))?;
        }
        let link = |a: PathBuf, b: PathBuf| std::os::unix::fs::symlink(a, b);
        for d in ["app", "runtime"] {
            fs::create_dir_all(of.join(d))?;
            link(of.join(d), v.dir.join(d))?;
        }
        for d in ["objects", "state", "extensions"] {
            if from.join(d).is_dir() {
                link(from.join(d), to.join(d))?;
            }
        }
        for e in fs::read_dir(&from)?.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".gpg")) {
            fs::copy(e.path(), to.join(e.file_name()))?;
        }
        fs::write(to.join("config"), with_collection(&fs::read_to_string(from.join("config"))?))?;
        for kind in ["app", "runtime"] {
            copy_tree(&from.join("refs/remotes").join(REMOTE).join(kind), &to.join("refs/remotes").join(REMOTE).join(kind))?;
        }
        Ok(v)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // Links and small files only: links are removed, never followed.
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if !from.is_dir() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => copy_tree(&e.path(), &to.join(e.file_name()))?,
            Ok(t) if t.is_file() => {
                fs::copy(e.path(), to.join(e.file_name()))?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// The app store's settings with Flathub's collection ID in them.
fn with_collection(config: &str) -> String {
    let head = format!("[remote \"{REMOTE}\"]");
    let mut out = String::new();
    let mut on = false;
    for l in config.lines() {
        if l.trim().starts_with('[') {
            on = l.trim() == head;
        } else if on && l.trim().starts_with("collection-id") {
            continue;
        }
        out.push_str(l);
        out.push('\n');
        if l.trim() == head {
            out.push_str(&format!("collection-id={COLLECTION}\n"));
        }
    }
    out
}

/// The drive itself refuses to be written to (a switch on it).
fn write_locked(uuid: &str) -> bool {
    let Ok(dev) = fs::canonicalize(Path::new("/dev/disk/by-uuid").join(uuid)) else { return false };
    let Some(name) = dev.file_name() else { return false };
    util::read_opt(&Path::new("/sys/class/block").join(name).join("ro")).is_some_and(|t| t.trim() == "1")
}

/// Run something that writes to (or reads from) a drive, saying how far it
/// is while it goes: `far` looks at how much is there now.
fn watched(argv: &[&str], env: &[(&str, &str)], far: &mut dyn FnMut()) -> Result<()> {
    use std::io::{Read, Seek};
    if util::Unstopped::told() {
        crate::bail!("{STOPPED}");
    }
    let mut file = temp_file()?;
    let mut c = std::process::Command::new(argv[0]);
    util::plain_words(&mut c);
    util::log(&format!("run (watched): {}", argv.join(" ")));
    let mut child = c
        .args(&argv[1..])
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(file.try_clone()?)
        .spawn()
        .map_err(|e| util::Error(format!("could not start '{}': {e}", argv[0])))?;
    let mut beat = 0u32;
    let st = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        std::thread::sleep(Duration::from_millis(100));
        beat += 1;
        if beat % 5 == 0 {
            far();
        }
    };
    if st.success() {
        return Ok(());
    }
    use std::os::unix::process::ExitStatusExt;
    // Flatpak answers a stop with an ordinary failure.
    if util::Unstopped::told() || matches!(st.signal(), Some(libc::SIGINT | libc::SIGHUP | libc::SIGTERM)) {
        crate::bail!("{STOPPED}");
    }
    let mut said = String::new();
    let _ = file.rewind();
    let _ = file.read_to_string(&mut said);
    let last: Vec<&str> = said.lines().map(str::trim).filter(|l| !l.is_empty()).rev().take(4).collect();
    let last: Vec<&str> = last.into_iter().rev().collect();
    util::log(&format!("  exit {}: {}", st.code().unwrap_or(-1), last.join(" | ")));
    crate::bail!("{}", last.join(" | "))
}

fn temp_file() -> Result<fs::File> {
    // SAFETY: a plain call; the descriptor it gives is owned by the File.
    let fd = unsafe { libc::memfd_create(c"app-drive".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    use std::os::fd::FromRawFd;
    // SAFETY: fd was just made and belongs to nothing else.
    Ok(unsafe { fs::File::from_raw_fd(fd) })
}

fn is_full(e: &str) -> bool {
    e.contains("No space left") || e.contains("min-free-space")
}

/// The drive itself is the trouble, so there is no use going on.
fn ends_it(e: &str) -> bool {
    pulled_out(e) || e == STOPPED || e.contains("Read-only file system")
}

fn pulled_out(e: &str) -> bool {
    ["Input/output error", "No such device", "Transport endpoint", "Stale file handle"].iter().any(|w| e.contains(w))
}

/// What went wrong with a copy, in words.
fn copy_words(e: util::Error, m: &Mounted, doing: &str) -> util::Error {
    if m.gone() || pulled_out(&e.0) {
        return util::Error(format!("{UNPLUGGED}. What was on it before still works; plug it in and try again to finish"));
    }
    if e.0 == STOPPED {
        return e;
    }
    if is_full(&e.0) {
        return util::Error(format!("{} is full, so {doing} did not fit", m.name));
    }
    if e.0.contains("Read-only file system") {
        return util::Error(if write_locked(&m.uuid) {
            format!("{} is locked against writing. Some drives and cards have a small switch for that", m.name)
        } else {
            // The kernel stops writing to one that was pulled out mid-way.
            format!("{} was unplugged once while it was being written to, and has to be checked first. Open Disks, choose it, and pick Repair Filesystem in its menu, then try again. If this comes back, repair it once more", m.name)
        });
    }
    util::Error(format!("{doing} could not be copied: {}", e.0))
}

/// Put one app from an app store folder on the drive.
fn create_usb(from: &Path, m: &Mounted, r: &Ref, far: &mut dyn FnMut()) -> Result<()> {
    // Without the network: it would first try to fetch the store's listing.
    let from = format!("FLATPAK_SYSTEM_DIR={}", from.display());
    let kind = if r.app { "--app" } else { "--runtime" };
    watched(&["unshare", "-n", "env", &from, "flatpak", "create-usb", "--system", kind, "--allow-partial", util::path_str(&m.dir), &r.short()], &[], far)
}

/// How a change to a drive went.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    pub done: Vec<String>,
    /// Name, and why it is not on the drive.
    pub left: Vec<(String, String)>,
}

/// Copy apps to the drive: those installed here from here, the rest from
/// Flathub. Each app is complete before the next one begins, so stopping or
/// running out of room halfway leaves a drive that works.
pub fn put(l: &Layout, m: &Mounted, apps: &[Local], say: Say) -> Result<Outcome> {
    let _lock = util::Lock::take(&lock_file(l)).ctx("the app drive is already being used")?;
    let _awake = util::KeepAwake::new("DiscoveryOS", "Copying apps to a USB drive");
    if fs::symlink_metadata(m.dir.join(".ostree")).is_err() {
        // Room for nothing at all, or no writing: said before anything starts.
        fs::create_dir_all(m.dir.join(REPO)).map_err(|e| copy_words(e.into(), m, "the apps"))?;
        let _ = fs::remove_dir(m.dir.join(REPO));
    }
    let repo = prepare(&m.dir).map_err(|e| copy_words(e, m, "the apps"))?;
    let _ = repo.tidy();
    // From here on, pulling it out costs only what is being copied.
    if !backup::flushed(&m.dir) {
        crate::bail!("{UNPLUGGED}");
    }
    put_on(l, m, &repo, apps, say)
}

fn put_on(l: &Layout, m: &Mounted, repo: &Repo, apps: &[Local], say: Say) -> Result<Outcome> {
    let mut out = Outcome::default();
    let block = block_of(&m.dir);
    // Those installed here first: a runtime they bring is then not fetched
    // again for the others.
    let (here, away): (Vec<&Local>, Vec<&Local>) = apps.iter().partition(|a| local_app(&a.id).is_some());
    let count = apps.len().max(1) as f64;
    let all = local_refs();
    let mut n = 0.0;
    let one = |out: &mut Outcome, a: &Local, from: &Path, app: &Ref, need: u64, say: &mut dyn FnMut(f64, &str), n: f64| -> Result<bool> {
        let free = util::avail_and_total(&m.dir).map(|x| x.0).unwrap_or(0);
        if need + SPARE > free {
            out.left.push((a.name.clone(), format!("it needs about {} and {} has room for {}", util::human_size(need), m.name, util::human_size(free.saturating_sub(SPARE)))));
            return Ok(false);
        }
        let old = repo.commit(app).map(|_| repo.needs(app, &repo.refs()));
        let words = format!("Copying {}", a.name);
        say(n / count, &words);
        let r = create_usb(from, m, app, &mut || {
            let used = free.saturating_sub(util::avail_and_total(&m.dir).map(|x| x.0).unwrap_or(free));
            say((n + (used as f64 / need.max(1) as f64).min(0.98)) / count, &words);
        });
        match r {
            Ok(()) => {
                keep_names(&m.dir, &[(a.id.clone(), a.name.clone())]);
                // A runtime only the older version needed.
                if let Some(old) = old {
                    let now = repo.needs(app, &repo.refs());
                    let gone: Vec<Ref> = old.into_iter().filter(|r| !now.contains(r)).collect();
                    repo.drop_refs(&gone).map_err(|e| copy_words(e, m, &a.name))?;
                }
                out.done.push(a.name.clone());
                Ok(true)
            }
            Err(e) => {
                let stop = !m.dir.join(REPO).join("config").is_file() || ends_it(&e.0) || m.gone();
                let why = if is_full(&e.0) { format!("{} is full", m.name) } else { "it could not be copied".to_string() };
                let stopped = e.0 == STOPPED;
                let w = copy_words(e, m, &a.name);
                if !stop || stopped {
                    let _ = repo.tidy();
                }
                if stop {
                    return Err(w);
                }
                out.left.push((a.name.clone(), why));
                Ok(false)
            }
        }
    };
    if !here.is_empty() {
        let v = View::make(l, &store()).ctx("the app store could not be read")?;
        for a in here {
            let Some(app) = local_app(&a.id) else { continue };
            if local_meta(&app).is_some_and(|x| needs_internet(&x)) {
                out.left.push((a.name.clone(), "it is always fetched from its maker's site, so it can't be installed without the internet".into()));
                n += 1.0;
                continue;
            }
            let mut need = 0;
            for r in needs(&app, &local_meta, &all).iter().filter(|r| local_commit(r) != repo.commit(r)) {
                if m.fstype == "vfat" && files_under(&deployed(r)).iter().any(|(s, _)| *s > FAT_MOST) {
                    need = u64::MAX;
                    break;
                }
                need += local_cost(r, block);
            }
            if need == u64::MAX {
                out.left.push((a.name.clone(), format!("it has a file over 4 GB, and {} is formatted as FAT32, which can't hold one (exFAT and ext4 can)", m.name)));
            } else {
                one(&mut out, a, &v.dir, &app, need, say, n)?;
            }
            n += 1.0;
        }
    }
    if away.is_empty() {
        return Ok(out);
    }
    let s = Fetched::start(l)?;
    let listed = remote_sizes(true);
    for a in away {
        let (download, inst) = listed.get(&format!("app/{}", a.id)).map(|x| (x.0, x.1)).unwrap_or((200 << 20, 400 << 20));
        say(n / count, &format!("Downloading {}", a.name));
        match s.fetch(&a.id, m, &mut || say(n / count, &format!("Downloading {}", a.name))) {
            Ok(app) => {
                one(&mut out, a, &s.dir, &app, guess(download, inst, block), say, n + 0.5)?;
            }
            Err(e) if e.0 == STOPPED => return Err(e),
            Err(e) => out.left.push((a.name.clone(), e.0)),
        }
        n += 1.0;
    }
    Ok(out)
}

/// A separate app store for a moment, for apps that go on the drive and not
/// on this computer. Nothing in it can be opened or is seen anywhere.
struct Fetched {
    dir: PathBuf,
}

impl Fetched {
    fn start(l: &Layout) -> Result<Fetched> {
        let s = Fetched { dir: l.state.join(FETCHED) };
        let _ = fs::remove_dir_all(&s.dir);
        let (from, to) = (store().join("repo"), s.dir.join("repo"));
        fs::create_dir_all(&s.dir)?;
        util::run_ok(&["ostree", &format!("--repo={}", to.display()), "init", "--mode=bare-user-only"])?;
        for e in fs::read_dir(&from)?.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".gpg")) {
            fs::copy(e.path(), to.join(e.file_name()))?;
        }
        fs::write(to.join("config"), with_collection(&fs::read_to_string(from.join("config"))?))?;
        Ok(s)
    }

    /// Download an app and what it needs. Parts already on the drive are
    /// taken from there.
    fn fetch(&self, id: &str, m: &Mounted, far: &mut dyn FnMut()) -> Result<Ref> {
        let dir = format!("FLATPAK_SYSTEM_DIR={}", self.dir.display());
        let info = util::run(&["env", &dir, "flatpak", "remote-info", "--system", "--show-metadata", REMOTE, id])?;
        if info.code != 0 {
            crate::bail!("it could not be downloaded (is the computer online?)");
        }
        if needs_internet(&info.out) {
            crate::bail!("it is always fetched from its maker's site, so it can't be installed without the internet");
        }
        let side = format!("--sideload-repo={}", m.dir.join(REPO).display());
        watched(&["env", &dir, "flatpak", "install", "--system", "--noninteractive", "--or-update", &side, REMOTE, id], &[], far).map_err(|e| {
            if e.0 == STOPPED {
                e
            } else if is_full(&e.0) {
                util::Error("this computer's drive is too full to download it".into())
            } else {
                util::Error("it could not be downloaded. Try again when the computer is online".into())
            }
        })?;
        let to = fs::read_link(self.dir.join("app").join(id).join("current"))?;
        Ref::parse(&format!("app/{id}/{}", util::path_str(&to))).ok_or_else(|| util::Error("it was not downloaded".into()))
    }
}

impl Drop for Fetched {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Take apps off the drive, with whatever only they needed.
pub fn remove(l: &Layout, m: &Mounted, ids: &[String]) -> Result<Vec<String>> {
    let _lock = util::Lock::take(&lock_file(l)).ctx("the app drive is already being used")?;
    let Some(repo) = Repo::on(&m.dir) else { crate::bail!("there are no apps on {}", m.name) };
    let all = repo.refs();
    let mut gone: Vec<Ref> = Vec::new();
    for a in all.iter().filter(|r| r.app && ids.contains(&r.id)) {
        gone.extend(repo.needs(a, &all));
    }
    let names: Vec<String> = list(&m.dir).into_iter().filter(|a| ids.contains(&a.id)).map(|a| a.name).collect();
    if names.is_empty() {
        return Ok(names);
    }
    repo.drop_refs(&gone).map_err(|e| copy_words(e, m, "the change"))?;
    keep_names(&m.dir, &[]);
    Ok(names)
}

/// Bring every app on the drive up to date. Apps that are also on this
/// computer are updated here first and copied from here.
pub fn refresh(l: &Layout, m: &Mounted, say: Say) -> Result<Outcome> {
    let _lock = util::Lock::take(&lock_file(l)).ctx("the app drive is already being used")?;
    let Some(repo) = Repo::on(&m.dir) else { crate::bail!("there are no apps on {}", m.name) };
    let _awake = util::KeepAwake::new("DiscoveryOS", "Updating the apps on a USB drive");
    let _ = repo.tidy();
    let on = list(&m.dir);
    // Asked of any one of them: the first answer is enough.
    if !repo.apps().iter().any(|a| newest(a).is_some()) {
        crate::bail!("the app store could not be reached, so nothing on {} was changed. Try again when this computer is online", m.name);
    }
    let here: Vec<&OnDrive> = on.iter().filter(|a| local_app(&a.id).is_some()).collect();
    if !here.is_empty() {
        say(0.0, "Updating the apps on this computer");
        let mut argv = vec!["flatpak", "update", "--system", "--noninteractive", "-y"];
        argv.extend(here.iter().map(|a| a.id.as_str()));
        // Their versions here may still be newer than the drive's when this fails.
        if let Err(e) = watched(&argv, &[], &mut || say(0.0, "Updating the apps on this computer")) {
            util::log(&format!("app drive: the apps here were not updated first: {e}"));
        }
    }
    let all = repo.refs();
    let mut want = Vec::new();
    let mut current = Vec::new();
    for a in &on {
        let Some(app) = all.iter().find(|r| r.app && r.id == a.id && r.branch == a.branch) else { continue };
        let old = match local_app(&a.id) {
            // Another computer put a newer one there: never set back.
            Some(h) if local_when(&h) < a.when => false,
            Some(h) => needs(&h, &local_meta, &local_refs()).iter().any(|r| local_commit(r) != repo.commit(r) && !local_meta(r).is_some_and(|x| needs_internet(&x))),
            // Its runtime too: that is updated more often than the app.
            None => repo.needs(app, &all).iter().take(2).any(|r| match newest(r) {
                Some(c) => Some(c) != repo.commit(r),
                None => true, // offline, or gone from Flathub: said by the fetch
            }),
        };
        if old {
            want.push(Local { id: a.id.clone(), name: a.name.clone() });
        } else {
            current.push(a.name.clone());
        }
    }
    let mut o = put_on(l, m, &repo, &want, say)?;
    o.done.extend(current);
    repo.tidy().map_err(|e| copy_words(e, m, "the change"))?;
    Ok(o)
}

fn newest(r: &Ref) -> Option<String> {
    let kind = if r.app { "--app" } else { "--runtime" };
    let o = util::run(&["flatpak", "remote-info", "--system", kind, "--show-commit", REMOTE, &r.short()]).ok()?;
    let c = o.out.trim().to_string();
    (o.code == 0 && c.len() == 64).then_some(c)
}

// ---------------------------------------------------------------- installing from a drive

/// The drives with apps, opened, for installing from.
pub struct Source {
    pub from: Vec<Mounted>,
    state: PathBuf,
    _lock: Option<util::Lock>,
}

impl Source {
    /// Open every plugged-in drive that has apps. None when there is none.
    pub fn open(l: &Layout, system: &Drives) -> Option<Source> {
        // A folder stands in for the drive in tests/app-drive.sh.
        if let Some(at) = std::env::var_os("DISCOVERY_TEST_DRIVE").filter(|_| crate::layout::scratch_mode()) {
            return Mounted::folder(Path::new(&at)).ok().filter(|m| Repo::on(&m.dir).is_some()).and_then(|m| Source::of(l, m).ok());
        }
        let seen = find(l, system);
        if seen.is_empty() {
            return None;
        }
        // Being written to right now: left alone this time.
        let lock = util::Lock::take(&lock_file(l)).ok()?;
        let from: Vec<Mounted> = drives(system).iter().filter(|d| seen.iter().any(|s| s.uuid == d.uuid)).filter_map(|d| Mounted::open(d, For::Work).ok()).collect();
        (!from.is_empty()).then(|| Source { from, state: l.state.clone(), _lock: Some(lock) })
    }

    pub fn of(l: &Layout, m: Mounted) -> Result<Source> {
        let lock = util::Lock::take(&lock_file(l)).ctx("the app drive is already being used")?;
        Ok(Source { from: vec![m], state: l.state.clone(), _lock: Some(lock) })
    }

    pub fn has(&self, id: &str) -> bool {
        self.from.iter().any(|m| Repo::on(&m.dir).is_some_and(|r| r.apps().iter().any(|a| a.id == id)))
    }

    /// Apps on the drives that are not on this computer, and those whose
    /// version there is newer than the one here.
    pub fn offers(&self) -> (Vec<OnDrive>, Vec<OnDrive>) {
        let (mut new, mut newer): (Vec<OnDrive>, Vec<OnDrive>) = (Vec::new(), Vec::new());
        for m in &self.from {
            for a in list(&m.dir) {
                if new.iter().chain(&newer).any(|x| x.id == a.id) {
                    continue;
                }
                match local_app(&a.id) {
                    None => new.push(a),
                    Some(h) if local_when(&h) < a.when => newer.push(a),
                    Some(_) => {}
                }
            }
        }
        (new, newer)
    }

    /// Install one app from the first drive that has it (or bring it up to
    /// date), never touching the internet.
    pub fn install(&self, id: &str, say: Say) -> Result<()> {
        if !crate::perms::valid_id(id) {
            crate::bail!("'{id}' is not an app");
        }
        for m in &self.from {
            let Some(repo) = Repo::on(&m.dir) else { continue };
            let Some(app) = repo.apps().into_iter().find(|a| a.id == id) else { continue };
            return install_one(&self.state.join(CHECKED), m, &repo, &app, say);
        }
        crate::bail!("it is not on the USB drive")
    }
}

/// When the installed version was published.
fn local_when(r: &Ref) -> i64 {
    local_commit(r)
        .and_then(|c| util::run(&["ostree", &format!("--repo={}", store().join("repo").display()), "show", "--raw", &c]).ok())
        .filter(|o| o.code == 0)
        .map(|o| parse_commit(&o.out).when)
        .unwrap_or(i64::MAX)
}

/// Copy an app and what it needs off the drive into a folder of our own,
/// checking Flathub's signature and every single file on the way.
fn stage(dir: &Path, m: &Mounted, repo: &Repo, want: &[Ref], say: &mut dyn FnMut()) -> Result<()> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir)?;
    // Only for the system: nobody may change a file between check and use.
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    let at = format!("--repo={}", dir.display());
    util::run_ok(&["ostree", &at, "init", "--mode=bare-user-only"])?;
    let keys = store().join("repo").join(format!("{REMOTE}.trustedkeys.gpg"));
    fs::copy(&keys, dir.join(format!("{REMOTE}.trustedkeys.gpg"))).ctx("Flathub's key is missing on this computer")?;
    let mut config = fs::read_to_string(dir.join("config"))?;
    // The address of the drive: file names in it may hold odd letters.
    let url: String = util::path_str(&repo.dir).bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    config.push_str(&format!("\n[remote \"{REMOTE}\"]\nurl=file://{url}\ngpg-verify=true\ngpg-verify-summary=false\ncollection-id={COLLECTION}\n"));
    fs::write(dir.join("config"), config)?;
    let pull = |sub: &[String], what: &[String], say: &mut dyn FnMut()| {
        // --untrusted: check the files too, not only the signature.
        let mut argv: Vec<&str> = vec!["ostree", &at, "pull", "--mirror", "--untrusted", "--bareuseronly-files", "--disable-static-deltas", "--disable-fsync"];
        argv.extend(sub.iter().map(String::as_str));
        argv.push(REMOTE);
        argv.extend(what.iter().map(String::as_str));
        watched(&argv, &[], say)
    };
    let mut got = Vec::new();
    for r in want {
        let Some(c) = repo.commit(r) else { continue };
        let what = [format!("{r}@{c}")];
        // Languages are copied one by one: a drive has only those of the
        // computer it was made on, and not having one is no fault.
        let done = if repo.dir.join("state").join(format!("{c}.commitpartial")).exists() {
            let mut any = false;
            for sub in partial_folders(repo, &c) {
                any |= pull(&["--subpath=/metadata".into(), format!("--subpath={sub}")], &what, say).is_ok();
            }
            any
        } else {
            pull(&[], &what, say).map_err(|e| staged_words(e, m))?;
            true
        };
        if done {
            let f = dir.join("refs/mirrors").join(COLLECTION).join(r.to_string());
            fs::create_dir_all(f.parent().unwrap_or(dir))?;
            fs::write(&f, format!("{c}\n"))?;
            got.push(r);
        }
    }
    util::run_ok(&["ostree", &at, "summary", "-u"]).map(|_| ())
}

/// The folders of a partly copied part that are really there.
fn partial_folders(repo: &Repo, commit: &str) -> Vec<String> {
    let Ok(o) = util::run(&["ostree", &repo.at(), "ls", "-C", commit, "/files"]) else { return Vec::new() };
    folders_in(&o.out, &|tree| repo.dir.join("objects").join(&tree[..2]).join(format!("{}.dirtree", &tree[2..])).is_file())
}

/// `ostree ls -C`: "d00755 0 0 0 TREE META /files/en".
fn folders_in(ls: &str, there: &dyn Fn(&str) -> bool) -> Vec<String> {
    ls.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            let [kind, _, _, _, tree, _, path] = f[..] else { return None };
            (kind.starts_with('d') && tree.len() == 64 && tree.is_ascii() && path != "/files" && !path.contains("..") && there(tree)).then(|| path.to_string())
        })
        .collect()
}

fn staged_words(e: util::Error, m: &Mounted) -> util::Error {
    if m.gone() || pulled_out(&e.0) {
        return util::Error(UNPLUGGED.into());
    }
    if e.0 == STOPPED {
        return e;
    }
    if is_full(&e.0) {
        return util::Error("no space left on this computer's drive".into());
    }
    util::log(&format!("app drive: refused what is on {}: {e}", m.name));
    util::Error(CHANGED.into())
}

fn install_one(staged: &Path, m: &Mounted, repo: &Repo, app: &Ref, say: Say) -> Result<()> {
    struct Clean<'a>(&'a Path);
    impl Drop for Clean<'_> {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(self.0);
        }
    }
    let _clean = Clean(staged);
    let all = repo.refs();
    // A runtime that is here already is kept as it is, whichever version.
    let want: Vec<Ref> = repo.needs(app, &all).into_iter().filter(|r| r == app || (all.contains(r) && !deployed(r).join("metadata").is_file())).collect();
    say(0.05, "Checking it");
    let mut far = 0.05;
    stage(staged, m, repo, &want, &mut || {
        far += (0.6 - far) * 0.04;
        say(far, "Checking it");
    })?;
    set_collection()?;
    let side = format!("--sideload-repo={}", staged.display());
    let mut argv: Vec<String> = ["unshare", "-n", "flatpak", "install", "--system", "--noninteractive", "--or-update", "--no-auto-pin", &side, REMOTE].iter().map(|s| s.to_string()).collect();
    argv.push(app.to_string());
    argv.extend(drivers_for(repo, app, &want).iter().map(|r| r.to_string()));
    say(0.6, "Installing");
    let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
    watched(&argv, &[], &mut || say(0.8, "Installing"))?;
    Ok(())
}

/// The graphics drivers among `want` that this computer uses. Flatpak finds
/// them by itself only when it can read Flathub's list.
fn drivers_for(repo: &Repo, app: &Ref, want: &[Ref]) -> Vec<Ref> {
    let Some(rt) = runtime_of(&repo.info(app).meta) else { return Vec::new() };
    let drivers: Vec<String> = util::run(&["flatpak", "--gl-drivers"]).map(|o| o.out.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()).unwrap_or_default();
    pick_drivers(&slots(&repo.info(&rt).meta, &rt.branch), &drivers, want)
}

fn pick_drivers(slots: &[Slot], drivers: &[String], want: &[Ref]) -> Vec<Ref> {
    let gl: Vec<&Slot> = slots.iter().filter(|s| s.many && s.only_if.iter().any(|x| x == "active-gl-driver")).collect();
    want.iter().filter(|r| gl.iter().any(|s| s.takes(r) && drivers.iter().any(|d| r.id == format!("{}.{d}", s.name)))).cloned().collect()
}

/// Flatpak takes apps from a drive only when Flathub's collection ID is in
/// its settings. Flathub hands it out itself; where it has not arrived yet it
/// is set here, for good: it only makes Flatpak check one more thing.
fn set_collection() -> Result<()> {
    if util::read_opt(&store().join("repo/config")).is_some_and(|c| c == with_collection(&c) || c.lines().any(|l| l.trim().replace(' ', "") == format!("collection-id={COLLECTION}"))) {
        return Ok(());
    }
    util::run_ok(&["unshare", "-n", "flatpak", "remote-modify", "--system", &format!("--collection-id={COLLECTION}"), REMOTE]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(t: &str) -> Ref {
        Ref::parse(t).unwrap()
    }

    #[test]
    fn a_link_put_on_an_open_drive_leads_nowhere() {
        if !util::is_root() {
            return;
        }
        let t = std::env::temp_dir().join(format!("discovery-held-{}", std::process::id()));
        let (drive, own, theirs) = (t.join("drive"), t.join("own"), t.join("theirs"));
        fs::create_dir_all(drive.join(".ostree/repo/tmp")).unwrap();
        fs::create_dir_all(&theirs).unwrap();
        fs::write(theirs.join("keep"), "x").unwrap();
        // Where nothing may be mounted (some build machines) there is nothing to try.
        if hold_open(&drive, &own, For::Work).is_ok() {
            fs::write(own.join(".ostree/repo/config"), "x").unwrap();
            // Swapped after the drive was opened and looked over.
            fs::remove_dir(drive.join(".ostree/repo/tmp")).unwrap();
            std::os::unix::fs::symlink(&theirs, drive.join(".ostree/repo/tmp")).unwrap();
            let (in_drive, held) = (drive.join(".ostree/repo/tmp/keep").exists(), fs::read_dir(own.join(".ostree/repo/tmp")).is_err());
            let blocked = fs::remove_file(own.join(".ostree/repo/tmp/keep")).is_err();
            assert!(util::run(&["umount", util::path_str(&own)]).unwrap().code == 0);
            assert!(in_drive && held && blocked && theirs.join("keep").exists());
        }
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn odd_names_on_a_drive_are_not_used() {
        assert_eq!(r("app/org.gimp.GIMP/x86_64/stable").to_string(), "app/org.gimp.GIMP/x86_64/stable");
        assert!(r("runtime/org.gnome.Platform/x86_64/50").branch == "50");
        for bad in [
            "app/org.gimp.GIMP/x86_64",
            "app/org.gimp.GIMP/x86_64/stable/more",
            "exec/org.gimp.GIMP/x86_64/stable",
            "app/../x86_64/stable",
            "app/org.gimp.GIMP/../stable",
            "app/org.gimp.GIMP/x86_64/--user",
            "app/--user/x86_64/stable",
            "app/org.gimp.GIMP/x86_64/a b",
            "app/org.gimp.GIMP/x86_64/a;b",
            "app//x86_64/stable",
        ] {
            assert_eq!(Ref::parse(bad), None, "{bad}");
        }
    }

    const APP: &str = "[Application]\nname=org.a.App\nruntime=org.x.Platform/x86_64/23\n\n[Extension org.a.App.Locale]\nsubdirectories=false\n";
    const PLATFORM: &str = "[Runtime]\nname=org.x.Platform\n\n[Extension org.x.Platform.GL]\nversions=23;1.4\nversion=1.4\nsubdirectories=true\ndownload-if=active-gl-driver\n\n[Extension org.x.Platform.Locale]\ndirectory=share\n";

    fn meta(r: &Ref) -> Option<String> {
        match r.id.as_str() {
            "org.a.App" | "org.b.App" => Some(APP.into()),
            "org.x.Platform" => Some(PLATFORM.into()),
            _ => Some("[Runtime]\nname=part\n".into()),
        }
    }

    #[test]
    fn an_app_brings_its_runtime_drivers_and_languages() {
        let all: Vec<Ref> = [
            "app/org.a.App/x86_64/stable",
            "app/org.b.App/x86_64/stable",
            "runtime/org.a.App.Locale/x86_64/stable",
            "runtime/org.x.Platform/x86_64/23",
            "runtime/org.x.Platform/x86_64/24",
            "runtime/org.x.Platform.Locale/x86_64/23",
            "runtime/org.x.Platform.Locale/x86_64/24",
            "runtime/org.x.Platform.GL.default/x86_64/23",
            "runtime/org.x.Platform.GL.nvidia-1/x86_64/1.4",
            "runtime/org.x.Platform.GLother/x86_64/23",
            "runtime/org.x.Platform.GL.default/aarch64/23",
        ]
        .map(r)
        .to_vec();
        let got: Vec<String> = needs(&all[0], &meta, &all).iter().map(|x| x.to_string()).collect();
        assert_eq!(got, [
            "app/org.a.App/x86_64/stable",
            "runtime/org.x.Platform/x86_64/23",
            "runtime/org.a.App.Locale/x86_64/stable",
            "runtime/org.x.Platform.GL.default/x86_64/23",
            "runtime/org.x.Platform.GL.nvidia-1/x86_64/1.4",
            "runtime/org.x.Platform.Locale/x86_64/23",
        ]);
        // Only the driver this computer uses is named, and only that kind of part.
        let s = slots(PLATFORM, "23");
        assert_eq!(pick_drivers(&s, &["nvidia-1".into(), "host".into()], &all).iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["org.x.Platform.GL.nvidia-1"]);
        assert!(pick_drivers(&s, &[], &all).is_empty());
    }

    #[test]
    fn apps_that_fetch_themselves_are_told_apart() {
        assert!(needs_internet("[Application]\nname=a\n\n[Extra Data]\nname=x.deb\nuri=https://example.org/x.deb\n"));
        // Runtimes and codecs say only this; their files are in the store.
        assert!(!needs_internet("[Runtime]\nname=a\n\n[Extra Data]\nNoRuntime=true\n"));
        assert!(!needs_internet(APP));
    }

    #[test]
    fn what_a_commit_says_is_read() {
        let raw = r#"({'xa.metadata': <"[Application]\nname=org.a.App\ncommand=it's\n">, 'xa.download-size': <uint64 1234>, 'xa.installed-size': <uint64 99999>, 'ostree.ref-binding': <['app/org.a.App/x86_64/stable']>}, @ay [], @a(say) [], 'Export org.a.App', 'Name, uint64 5, x', uint64 1766563200, [byte 0x01], [byte 0x02])"#;
        let i = parse_commit(raw);
        assert_eq!(i, Info { meta: "[Application]\nname=org.a.App\ncommand=it's\n".into(), when: 1766563200, download: 1234, installed: 99999 });
        assert_eq!(parse_commit("nonsense"), Info::default());
        assert_eq!(quoted("'a\\'b\\\\c' more"), "a'b\\c");
        assert_eq!(quoted("'cut off"), "cut off");
    }

    #[test]
    fn the_collection_goes_to_flathub_alone_and_once() {
        let c = "[core]\nrepo_version=1\n\n[remote \"flathub\"]\nurl=https://dl.flathub.org/repo/\ngpg-verify=true\n\n[remote \"other\"]\nurl=x\ncollection-id=org.other\n";
        let w = with_collection(c);
        assert_eq!(w.matches("collection-id=org.flathub.Stable").count(), 1);
        assert!(w.contains("[remote \"flathub\"]\ncollection-id=org.flathub.Stable\nurl="));
        assert!(w.contains("collection-id=org.other"));
        assert!(w.contains("gpg-verify=true"));
        assert_eq!(with_collection(&w), w);
    }

    #[test]
    fn the_stores_list_gives_sizes() {
        let a = arch();
        let t = format!("app/org.a.App/{a}/stable\t1.5\u{a0}MB\t10.0\u{a0}MB\torg.x.Platform/{a}/23\norg.x.Platform/{a}/23\t200.0\u{a0}MB\t1.1\u{a0}GB\t\norg.b.App/other/stable\t1\u{a0}kB\t1\u{a0}kB\t\nshort\n");
        let m = parse_remote_ls(&t);
        assert_eq!(m.len(), 2);
        assert_eq!(m["app/org.a.App"], (1_500_000, 10_000_000, Some(r(&format!("runtime/org.x.Platform/{a}/23")))));
        assert_eq!(m["runtime/org.x.Platform/23"].1, 1_100_000_000);
        assert_eq!(size_words("12 bytes"), 12);
        assert_eq!(size_words("1,5 kB"), 1500);
    }

    #[test]
    fn a_drives_settings_are_written_once_and_mended() {
        let new = "[core]\nrepo_version=1\nmode=archive-z2\nindexed-deltas=true\n";
        let c = repo_config(new).unwrap();
        assert!(c.contains("min-free-space-size=32MB") && c.contains("indexed-deltas=true") && c.contains("mode=archive-z2"));
        assert_eq!(repo_config(&c), None, "not written again");
        // Lost when the drive was pulled out: empty, or full of zeros.
        for lost in ["", "\0\0\0\0"] {
            assert_eq!(repo_config(&repo_config(lost).unwrap()), None);
        }
        assert!(!repo_config("[core]\nrepo_version=1\nmode=archive\nmin-free-space-percent=3\n").unwrap().contains("percent"));
    }

    #[test]
    fn ages_read_well() {
        let now = util::now_unix();
        for (days, words) in [(0, "new"), (3, "3 days old"), (20, "2 weeks old"), (90, "3 months old"), (800, "2 years old")] {
            assert_eq!(age(now - days * 86_400), words);
        }
        assert_eq!(age(0), "");
    }

    #[test]
    fn small_files_count_as_whole_blocks() {
        let f = [(10, false), (10, false), (0, true), (200_000, false)];
        assert_eq!(cost_of(f.into_iter(), 1.0, 131_072), 5 * 131_072);
        assert!(cost_of(f.into_iter(), 1.0, 512) < 203_000);
    }

    #[test]
    fn only_the_languages_that_are_there_are_copied() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let ls = format!("d00755 0 0 0 {b} {b} /files\nd00755 0 0 0 {a} {b} /files/en\nd00755 0 0 0 {b} {b} /files/de\n-00644 0 0 4 {a} /files/x\n");
        assert_eq!(folders_in(&ls, &|t| t.starts_with('a')), ["/files/en"]);
    }

    #[test]
    fn only_drives_from_outside_that_can_hold_apps() {
        assert!(outside_words("1 \u{20} part\n1 usb disk\n"));
        assert!(outside_words("0      crypt\n0      part\n0 usb  disk\n"));
        assert!(!outside_words("0      part\n0 nvme disk\n"));
        let d = |fstype: &str, closed| Drive { fstype: fstype.into(), closed, label: "STICK".into(), ..Default::default() };
        assert_eq!(unfit(&d("exfat", false)), None);
        assert_eq!(unfit(&d("vfat", false)), None);
        assert!(unfit(&d("ntfs", false)).unwrap().contains("Windows"));
        assert!(unfit(&d("crypto_LUKS", true)).unwrap().contains("locked"));
    }

    #[test]
    fn a_link_on_a_drive_is_not_followed() {
        let t = std::env::temp_dir().join(format!("appdrive-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let repo = t.join("stick").join(REPO);
        for d in ["objects", "refs/mirrors", "refs/heads"] {
            fs::create_dir_all(repo.join(d)).unwrap();
        }
        fs::write(repo.join("config"), "[core]\n").unwrap();
        assert!(Repo::on(&t.join("stick")).is_some());
        fs::create_dir_all(t.join("mine")).unwrap();
        fs::write(t.join("mine/letter"), "x").unwrap();
        std::os::unix::fs::symlink(t.join("mine"), repo.join("tmp")).unwrap();
        assert!(Repo::on(&t.join("stick")).is_none());
        // The names file neither.
        fs::remove_file(repo.join("tmp")).unwrap();
        std::os::unix::fs::symlink(t.join("mine/letter"), t.join("stick").join(NAMES)).unwrap();
        keep_names(&t.join("stick"), &[]);
        assert_eq!(fs::read_to_string(t.join("mine/letter")).unwrap(), "x");
        fs::remove_dir_all(&t).unwrap();
    }
}
