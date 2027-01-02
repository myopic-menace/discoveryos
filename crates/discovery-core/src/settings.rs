//! Undo for settings (build 5.28).
//!
//! System files are read-only, but the settings in /etc stay writable, and a
//! mistyped line there (fstab, sudoers, the sign-in screen) can stop the
//! computer starting or lock its owner out. So a copy of /etc is kept from
//! each start: taken early, before anyone has edited anything, and marked
//! good once that start has proven itself. `discovery undo settings` (and
//! the recovery menu) compares the settings now with such a copy and puts
//! back all of the differences, or only the ones picked.
//!
//! Copies live in /var/lib/discovery/settings-history/<version>/<time>/etc,
//! readable by the administrator only (they hold the password file). They
//! share their data with /etc on the drive, so they cost almost nothing.
//! Each system version has its own /etc and so its own copies.

use crate::layout::Layout;
use crate::util::{self, Context, Result};
use std::fs;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Good copies kept per system version.
pub const KEEP: usize = 6;
/// The copy that stands for the start in progress.
const THIS_START: &str = "settings-copy";

/// Files that change by themselves, or must never go back.
const SKIP: &[&str] = &[
    "ld.so.cache",
    ".updated",
    "adjtime",
    "mtab",
    ".pwd.lock",
    "resolv.conf",
    "machine-id",
    "pacman.d/gnupg",
    // The print service's own bookkeeping (5.56): who is listening for
    // printer news, and its previous copy of each list. It rewrites these
    // by itself, so every start looked like "settings changed": a fresh
    // copy of everything each time, and the six kept copies went back six
    // starts instead of six changes.
    "cups/subscriptions.conf",
    "cups/subscriptions.conf.O",
    "cups/printers.conf.O",
    "cups/classes.conf.O",
    // The previous copy the system keeps of each list of accounts.
    "passwd-",
    "shadow-",
    "group-",
    "gshadow-",
    "subuid-",
    "subgid-",
];

/// The lists of accounts, with how many fields a whole line has. They are
/// put back line by line (5.164). Put back whole, a password changed since
/// went back to the old one, and an account made since (a person's, or one a
/// program brought) was gone, while someone only wanted fstab mended.
const ACCOUNTS: &[(&str, usize)] = &[("passwd", 7), ("shadow", 9), ("group", 4), ("gshadow", 4), ("subuid", 3), ("subgid", 3)];

/// What a list of accounts becomes when it is put back: as in the copy, but
/// with the passwords of today and everyone who was added since.
fn accounts_mended(rel: &str, copy: &str, live: &str) -> Option<String> {
    let fields = ACCOUNTS.iter().find(|a| a.0 == rel)?.1;
    let whole = |l: &&str| l.split(':').count() == fields && !l.starts_with(':');
    let name = |l: &str| l.split(':').next().unwrap_or("").to_string();
    let now: Vec<&str> = live.lines().filter(whole).collect();
    let mut out: Vec<String> = Vec::new();
    for then in copy.lines() {
        let today = now.iter().find(|l| name(l) == name(then));
        out.push(match (rel, today) {
            ("shadow" | "gshadow", Some(l)) => l.to_string(),
            // Whoever joined a group since stays in it.
            ("group", Some(l)) => {
                let (head, members) = then.rsplit_once(':').unwrap_or((then, ""));
                let mut all: Vec<&str> = members.split(',').filter(|m| !m.is_empty()).collect();
                for m in l.rsplit(':').next().unwrap_or("").split(',').filter(|m| !m.is_empty()) {
                    if !all.contains(&m) {
                        all.push(m);
                    }
                }
                format!("{head}:{}", all.join(","))
            }
            _ => then.to_string(),
        });
    }
    let known: Vec<String> = copy.lines().map(name).collect();
    out.extend(now.iter().filter(|l| !known.contains(&name(l))).map(|l| l.to_string()));
    Some(out.iter().map(|l| format!("{l}\n")).collect())
}

/// The print service's lists of printers also hold each printer's state
/// of the moment (idle or printing, since when, ink levels), rewritten as
/// it changes. Those lines are not settings.
const PRINTER_LISTS: &[&str] = &["cups/printers.conf", "cups/classes.conf"];
const PRINTER_STATE: &[&str] = &["State ", "StateTime ", "StateMessage", "Reason ", "Attribute marker-", "# Written by cupsd"];

fn printer_settings(text: &[u8]) -> Vec<&[u8]> {
    text.split(|b| *b == b'\n').filter(|l| !PRINTER_STATE.iter().any(|p| l.starts_with(p.as_bytes()))).collect()
}

/// Do two files (the copy's, and today's) hold the same settings? Byte for
/// byte, except for the printer lists, where only the lines that are settings
/// count, and the lists of accounts, where only what would be put back does.
fn same_file(rel: &str, a: &Path, b: &Path, same_len: bool) -> bool {
    if PRINTER_LISTS.contains(&rel) {
        if let (Ok(x), Ok(y)) = (fs::read(a), fs::read(b)) {
            return printer_settings(&x) == printer_settings(&y);
        }
    }
    if ACCOUNTS.iter().any(|x| x.0 == rel) {
        if let (Ok(copy), Ok(live)) = (fs::read_to_string(a), fs::read_to_string(b)) {
            // The order of the lines says nothing.
            let lines = |t: &str| {
                let mut v: Vec<String> = t.lines().map(str::to_string).collect();
                v.sort();
                v
            };
            return accounts_mended(rel, &copy, &live).is_some_and(|m| lines(&m) == lines(&live));
        }
    }
    same_len && util::same_bytes(a, b)
}

fn skipped(rel: &str) -> bool {
    SKIP.iter().any(|s| rel == *s || rel.starts_with(&format!("{s}/")))
}

pub fn dir(l: &Layout) -> PathBuf {
    l.state.join("settings-history")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Copy {
    pub time: i64,
    /// The folder holding `etc`.
    pub path: PathBuf,
    pub good: bool,
    /// Why it was taken, when not at a start.
    pub why: String,
}

impl Copy {
    pub fn etc(&self) -> PathBuf {
        self.path.join("etc")
    }
    pub fn when(&self) -> String {
        util::fmt_time(self.time, "%a %-d %b, %H:%M", true)
    }
    pub fn label(&self) -> String {
        if self.why.is_empty() { format!("the start on {}", self.when()) } else { format!("{} ({})", self.when(), self.why) }
    }
}

/// Every copy for one version, newest first.
pub fn all(l: &Layout, version: &str) -> Vec<Copy> {
    let mut v: Vec<Copy> = fs::read_dir(dir(l).join(version))
        .map(|d| {
            d.flatten()
                .filter_map(|e| {
                    let time: i64 = e.file_name().to_str()?.parse().ok()?;
                    let path = e.path();
                    path.join("etc").is_dir().then(|| Copy { time, good: path.join("good").exists(), why: util::read_opt(&path.join("why")).unwrap_or_default().trim().to_string(), path })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.time.cmp(&a.time));
    v
}

/// The copies worth offering: starts that proved good, newest first.
pub fn list(l: &Layout, version: &str) -> Vec<Copy> {
    all(l, version).into_iter().filter(|c| c.good).collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    /// Differs from the copy.
    Changed,
    /// Only its permissions or owner differ (a folder).
    Access,
    /// In the copy, gone now.
    Removed,
    /// Not in the copy: added since.
    New,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub rel: String,
    pub kind: Kind,
}

impl Change {
    pub fn word(&self) -> &'static str {
        match self.kind {
            Kind::Changed => "changed",
            Kind::Access => "access ",
            Kind::Removed => "removed",
            Kind::New => "new    ",
        }
    }
}

fn same_access(a: &fs::Metadata, b: &fs::Metadata) -> bool {
    a.mode() == b.mode() && a.uid() == b.uid() && a.gid() == b.gid()
}

fn names(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(d).map(|r| r.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn walk(copy: &Path, live: &Path, rel: &str, out: &mut Vec<Change>) {
    let mut all = names(copy);
    all.extend(names(live));
    all.sort_unstable();
    all.dedup();
    for n in all {
        let r = if rel.is_empty() { n.clone() } else { format!("{rel}/{n}") };
        if skipped(&r) {
            continue;
        }
        let (c, v) = (copy.join(&n), live.join(&n));
        let (mc, mv) = (fs::symlink_metadata(&c).ok(), fs::symlink_metadata(&v).ok());
        let special = |m: &fs::Metadata| {
            let t = m.file_type();
            t.is_socket() || t.is_fifo() || t.is_block_device() || t.is_char_device()
        };
        if mc.as_ref().map(special).unwrap_or(false) || mv.as_ref().map(special).unwrap_or(false) {
            continue;
        }
        match (mc, mv) {
            (Some(_), None) => out.push(Change { rel: r, kind: Kind::Removed }),
            (None, Some(_)) => out.push(Change { rel: r, kind: Kind::New }),
            (None, None) => {}
            (Some(a), Some(b)) => {
                let (ta, tb) = (a.file_type(), b.file_type());
                if ta.is_dir() && tb.is_dir() {
                    if !same_access(&a, &b) {
                        out.push(Change { rel: r.clone(), kind: Kind::Access });
                    }
                    walk(&c, &v, &r, out);
                } else if ta.is_symlink() && tb.is_symlink() {
                    if fs::read_link(&c).ok() != fs::read_link(&v).ok() {
                        out.push(Change { rel: r, kind: Kind::Changed });
                    }
                } else if ta.is_file() && tb.is_file() {
                    if !same_access(&a, &b) || !same_file(&r, &c, &v, a.len() == b.len()) {
                        out.push(Change { rel: r, kind: Kind::Changed });
                    }
                } else {
                    out.push(Change { rel: r, kind: Kind::Changed });
                }
            }
        }
    }
}

/// How the settings in `live` differ from the copy in `copy_etc`.
pub fn changes(copy_etc: &Path, live: &Path) -> Vec<Change> {
    let mut out = Vec::new();
    walk(copy_etc, live, "", &mut out);
    out
}

/// Every folder below can be listed; if not, which one can't.
fn readable(d: &Path) -> Result<()> {
    for e in fs::read_dir(d).ctx(&format!("{} could not be read, so nothing was changed", d.display()))? {
        let e = e.ctx(&format!("{} could not be read, so nothing was changed", d.display()))?;
        if e.file_type().ctx(&format!("{} could not be read, so nothing was changed", e.path().display()))?.is_dir() {
            readable(&e.path())?;
        }
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    util::run_ok(&["cp", "-a", "--reflink=auto", util::path_str(from), util::path_str(to)]).map(|_| ())
}

/// Copy a folder others still write to. Early in a start a file can go while
/// it is being copied (one written beside and renamed), which ended the copy.
fn copy_living(from: &Path, to: &Path) -> Result<()> {
    for _ in 0..2 {
        match copy_tree(from, to) {
            Ok(()) => return Ok(()),
            Err(e) => util::log(&format!("copying {} again: {e}", from.display())),
        }
        let _ = fs::remove_dir_all(to);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    copy_tree(from, to)
}

fn new_copy(l: &Layout, version: &str, live: &Path, why: &str, good: bool) -> Result<Copy> {
    let base = dir(l);
    fs::create_dir_all(&base)?;
    fs::set_permissions(&base, fs::Permissions::from_mode(0o700))?;
    let vdir = base.join(version);
    fs::create_dir_all(&vdir)?;
    let mut time = util::now_unix();
    while vdir.join(time.to_string()).exists() {
        time += 1;
    }
    let path = vdir.join(time.to_string());
    let tmp = vdir.join(format!(".{time}.part"));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp)?;
    if let Err(e) = copy_living(live, &tmp.join("etc")) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    if !why.is_empty() {
        fs::write(tmp.join("why"), why)?;
    }
    if good {
        util::settle_on(&tmp);
        fs::write(tmp.join("good"), b"")?;
    }
    fs::rename(&tmp, &path).ctx("could not keep the copy of the settings")?;
    Ok(Copy { time, path, good, why: why.to_string() })
}

/// Early in a start: keep the settings as they are now. When nothing changed
/// since the newest copy, that copy stands for this start too.
pub fn at_start(l: &Layout, version: &str, live: &Path) -> Result<PathBuf> {
    // Copies of starts that never proved good are of no use any more, and
    // neither is a copy that was cut short.
    for c in all(l, version).into_iter().filter(|c| !c.good) {
        let _ = fs::remove_dir_all(&c.path);
    }
    if let Ok(rd) = fs::read_dir(dir(l).join(version)) {
        for e in rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".part")) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let path = match list(l, version).into_iter().next().filter(|c| changes(&c.etc(), live).is_empty()) {
        Some(c) => c.path,
        None => new_copy(l, version, live, "", false)?.path,
    };
    fs::create_dir_all(&l.run)?;
    fs::write(l.run.join(THIS_START), util::path_str(&path))?;
    Ok(path)
}

/// Remove a copy. It stops counting as good before its files go: one cut
/// short here was still offered, and putting it back would have taken away
/// every setting it had already lost.
fn remove_copy(c: &Copy) {
    remove_copy_with(c, |p| fs::remove_dir_all(p));
}

fn remove_copy_with(c: &Copy, remove: impl Fn(&Path) -> std::io::Result<()>) {
    match fs::remove_file(c.path.join("good")) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {}
        _ => {
            let _ = remove(&c.path);
        }
    }
}

/// This start proved good: its copy may be offered from now on. Older copies
/// beyond `KEEP`, and those of versions that are gone, are removed.
pub fn start_was_good(l: &Layout, version: &str, versions: &[String]) {
    if let Some(p) = util::read_opt(&l.run.join(THIS_START)).map(|s| PathBuf::from(s.trim())) {
        if p.starts_with(dir(l)) && p.join("etc").is_dir() {
            // On the drive before it is called good: after a power cut its
            // files could all be there by name, and empty.
            util::settle_on(&p);
            let _ = fs::write(p.join("good"), b"");
        }
    }
    for c in list(l, version).into_iter().skip(KEEP) {
        remove_copy(&c);
    }
    if versions.is_empty() {
        return; // never tidy on a list that could not be read
    }
    if let Ok(rd) = fs::read_dir(dir(l)) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name != version && !versions.contains(&name) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
}

fn remove_any(p: &Path) -> Result<()> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(p).ctx(&format!("could not remove {}", p.display())),
        Ok(_) => fs::remove_file(p).ctx(&format!("could not remove {}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("could not remove {}: {e}", p.display()).into()),
    }
}

fn put_one(copy_etc: &Path, live: &Path, c: &Change) -> Result<()> {
    let (src, dst) = (copy_etc.join(&c.rel), live.join(&c.rel));
    match c.kind {
        Kind::New => remove_any(&dst),
        Kind::Access => {
            let (s, d) = (util::path_str(&src), util::path_str(&dst));
            util::run_ok(&["chown", "--reference", s, d])?;
            util::run_ok(&["chmod", "--reference", s, d]).map(|_| ())
        }
        Kind::Removed | Kind::Changed => {
            let is_dir = fs::symlink_metadata(&src).map(|m| m.is_dir()).unwrap_or(false);
            if is_dir {
                remove_any(&dst)?;
                return copy_tree(&src, &dst);
            }
            // A file is swapped in whole, never left half-written.
            let name = dst.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let tmp = dst.with_file_name(format!(".{name}.discovery-undo"));
            let _ = remove_any(&tmp);
            copy_tree(&src, &tmp)?;
            if c.kind == Kind::Changed {
                if let (Ok(then), Ok(now)) = (fs::read_to_string(&src), fs::read_to_string(&dst)) {
                    if let Some(mended) = accounts_mended(&c.rel, &then, &now) {
                        fs::write(&tmp, mended)?;
                        fs::File::open(&tmp)?.sync_all()?;
                    }
                }
            }
            if fs::symlink_metadata(&dst).map(|m| m.is_dir()).unwrap_or(false) {
                remove_any(&dst)?;
            }
            fs::rename(&tmp, &dst).ctx(&format!("could not put back {}", dst.display()))
        }
    }
}

/// Put settings back from a copy: every difference, or only those in `only`.
/// The settings as they are now are kept first, so this can be undone the
/// same way. Returns what was put back and what could not be.
pub fn put_back(l: &Layout, version: &str, copy: &Copy, live: &Path, only: Option<&[String]>) -> Result<(Vec<Change>, Vec<(Change, String)>)> {
    // What can't be read is not the same as what isn't there: nothing is
    // taken away on the word of a folder that gave no answer (5.135).
    readable(&copy.etc())?;
    readable(live)?;
    let todo: Vec<Change> = changes(&copy.etc(), live).into_iter().filter(|c| only.map(|o| o.iter().any(|r| r == &c.rel)).unwrap_or(true)).collect();
    if todo.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    new_copy(l, version, live, "before settings were put back", true).ctx("the settings as they are now could not be kept first, so nothing was changed")?;
    let (mut done, mut failed) = (Vec::new(), Vec::new());
    for c in todo {
        match put_one(&copy.etc(), live, &c) {
            Ok(()) => done.push(c),
            Err(e) => failed.push((c, e.to_string())),
        }
    }
    let _ = util::run(&["sync", "-f", util::path_str(live)]);
    Ok((done, failed))
}

/// sudo's own words when its settings are broken (so another way to become
/// administrator is needed to repair them).
pub fn sudo_is_broken(sudo_said: &str) -> bool {
    let s = sudo_said.to_lowercase();
    s.contains("sudoers") && (s.contains("syntax error") || s.contains("parse error") || s.contains("no valid sudoers") || s.contains("error initializing") || s.contains("is world writable") || s.contains("is owned by") || s.contains("bad permissions"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> (Layout, PathBuf) {
        let base = std::env::temp_dir().join(format!("discovery-settings-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let live = base.join("live-etc");
        fs::create_dir_all(live.join("sudoers.d")).unwrap();
        fs::write(live.join("fstab"), "UUID=A / btrfs rw 0 0\n").unwrap();
        fs::write(live.join("sudoers"), "%wheel ALL=(ALL:ALL) ALL\n").unwrap();
        fs::write(live.join("ld.so.cache"), "x").unwrap();
        std::os::unix::fs::symlink("/usr/share/zoneinfo/America/Denver", live.join("localtime")).unwrap();
        let l = Layout { top: base.join("top"), esp: base.join("efi"), state: base.join("state"), logdir: base.join("log"), run: base.join("run") };
        (l, live)
    }

    /// The power goes right after a copy was called good. Its names reached
    /// the drive before what is in them: every file in it was empty, and it
    /// was offered to be put back. Needs root, for a drive of its own.
    #[test]
    fn a_good_copy_is_whole_after_a_power_cut() {
        let d = std::env::temp_dir().join(format!("dl-good-copy-{}", std::process::id()));
        let (img, cut, m) = (d.join("drive"), d.join("drive-after"), d.join("m"));
        fs::create_dir_all(&m).unwrap();
        fs::File::create(&img).unwrap().set_len(64 << 20).unwrap();
        let run = |a: &[&str]| util::run(a).is_ok_and(|o| o.code == 0);
        let mount = |i: &Path| run(&["mount", "-o", "loop", util::path_str(i), util::path_str(&m)]);
        if !util::is_root() || !run(&["mkfs.ext4", "-q", util::path_str(&img)]) || !mount(&img) {
            eprintln!("no drive can be made here: not tested");
            let _ = fs::remove_dir_all(&d);
            return;
        }
        struct Unmount<'a>(&'a Path);
        impl Drop for Unmount<'_> {
            fn drop(&mut self) {
                let _ = util::run(&["umount", util::path_str(self.0)]);
            }
        }
        let open = Unmount(&m);
        let live = m.join("etc");
        fs::create_dir_all(&live).unwrap();
        for n in 0..50 {
            fs::write(live.join(format!("setting{n}")), vec![b'a'; 9000]).unwrap();
        }
        util::settle_on(&m);
        let l = Layout { top: m.join("top"), esp: m.join("efi"), state: m.join("state"), logdir: m.join("log"), run: m.join("run") };
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string()]);
        // Anything else that is settled takes the new names along.
        util::write_atomic(&m.join("other"), b"x", 0o644).unwrap();
        fs::copy(&img, &cut).unwrap();
        drop(open);
        assert!(mount(&cut));
        let open = Unmount(&m);
        for c in list(&l, "v1") {
            assert_eq!(changes(&c.etc(), &live), vec![]);
        }
        drop(open);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_copy_that_was_disturbed_is_made_again() {
        let d = std::env::temp_dir().join(format!("dl-living-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let (from, to) = (d.join("live"), d.join("copy"));
        std::thread::scope(|t| {
            t.spawn(|| {
                std::thread::sleep(std::time::Duration::from_millis(400));
                fs::create_dir_all(from.join("sub")).unwrap();
            });
            copy_living(&from, &to).unwrap();
        });
        assert!(to.join("sub").is_dir() && !to.join("live").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_print_service_keeping_its_books_is_not_a_change() {
        let (l, live) = scratch("cups");
        fs::create_dir_all(live.join("cups")).unwrap();
        let list = |state: &str, uri: &str| format!("# Printer configuration file for CUPS v2.4.14\n# Written by cupsd\n<DefaultPrinter Office>\nUUID urn:uuid:1\nInfo Office\nDeviceURI {uri}\nState Idle\nStateTime {state}\nAttribute marker-levels 80,60\nAccepting Yes\n</DefaultPrinter>\n");
        fs::write(live.join("cups/printers.conf"), list("1796300000", "ipp://office.local/ipp/print")).unwrap();
        fs::write(live.join("cups/subscriptions.conf"), "NextSubscriptionId 4\n").unwrap();
        let first = at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string()]);
        // The next start: the service counted on and noted the printer's state.
        fs::write(live.join("cups/subscriptions.conf"), "NextSubscriptionId 5\n").unwrap();
        fs::write(live.join("cups/subscriptions.conf.O"), "NextSubscriptionId 4\n").unwrap();
        fs::write(live.join("cups/printers.conf"), list("1796399999", "ipp://office.local/ipp/print")).unwrap();
        assert_eq!(at_start(&l, "v1", &live).unwrap(), first, "no second copy");
        assert!(changes(&first.join("etc"), &live).is_empty());
        // A printer pointed somewhere else is a change like any other.
        fs::write(live.join("cups/printers.conf"), list("1796399999", "ipp://elsewhere.local/ipp/print")).unwrap();
        let c = changes(&first.join("etc"), &live);
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].rel.as_str(), c[0].kind), ("cups/printers.conf", Kind::Changed));
    }

    #[test]
    fn a_start_keeps_a_copy_and_an_unchanged_start_reuses_it() {
        let (l, live) = scratch("reuse");
        let first = at_start(&l, "v1", &live).unwrap();
        assert!(list(&l, "v1").is_empty(), "not offered until the start proved good");
        start_was_good(&l, "v1", &["v1".to_string()]);
        assert_eq!(list(&l, "v1").len(), 1);
        let second = at_start(&l, "v1", &live).unwrap();
        assert_eq!(first, second, "nothing changed, so no second copy");
        fs::write(live.join("fstab"), "broken\n").unwrap();
        let third = at_start(&l, "v1", &live).unwrap();
        assert_ne!(first, third);
        // That start never proves good: its copy is dropped at the next one.
        at_start(&l, "v1", &live).unwrap();
        assert_eq!(all(&l, "v1").len(), 2, "the good one and this start's");
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn differences_are_found_and_put_back() {
        let (l, live) = scratch("putback");
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string()]);
        let copy = list(&l, "v1").remove(0);
        fs::write(live.join("sudoers"), "%wheel ALL=(ALL:ALL) AL\n").unwrap();
        fs::remove_file(live.join("fstab")).unwrap();
        fs::write(live.join("sudoers.d/90-oops"), "nonsense\n").unwrap();
        fs::write(live.join("ld.so.cache"), "changes by itself").unwrap();
        fs::remove_file(live.join("localtime")).unwrap();
        std::os::unix::fs::symlink("/usr/share/zoneinfo/UTC", live.join("localtime")).unwrap();
        let found: Vec<(String, Kind)> = changes(&copy.etc(), &live).into_iter().map(|c| (c.rel, c.kind)).collect();
        assert_eq!(
            found,
            vec![
                ("fstab".to_string(), Kind::Removed),
                ("localtime".to_string(), Kind::Changed),
                ("sudoers".to_string(), Kind::Changed),
                ("sudoers.d/90-oops".to_string(), Kind::New),
            ]
        );
        // Only one of them first.
        let (done, failed) = put_back(&l, "v1", &copy, &live, Some(&["sudoers".to_string()])).unwrap();
        assert!(failed.is_empty() && done.len() == 1);
        assert_eq!(fs::read_to_string(live.join("sudoers")).unwrap(), "%wheel ALL=(ALL:ALL) ALL\n");
        assert!(live.join("sudoers.d/90-oops").exists());
        // Then the rest.
        let (done, failed) = put_back(&l, "v1", &copy, &live, None).unwrap();
        assert!(failed.is_empty() && done.len() == 3, "{failed:?}");
        assert!(changes(&copy.etc(), &live).is_empty());
        assert_eq!(fs::read_to_string(live.join("ld.so.cache")).unwrap(), "changes by itself", "left alone");
        // The settings from before each undo are offered too.
        let copies = list(&l, "v1");
        assert_eq!(copies.len(), 3);
        assert!(copies.iter().filter(|c| !c.why.is_empty()).count() == 2);
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn putting_settings_back_keeps_passwords_and_new_accounts() {
        let (l, live) = scratch("accounts");
        let put = |f: &str, t: &str| fs::write(live.join(f), t).unwrap();
        let get = |f: &str| fs::read_to_string(live.join(f)).unwrap();
        put("passwd", "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\n");
        put("shadow", "root:!:1::::::\nal:OLD:1:0:99999:7:::\n");
        put("group", "root:x:0:\nwheel:x:998:al\nvideo:x:985:\n");
        fs::set_permissions(live.join("shadow"), fs::Permissions::from_mode(0o600)).unwrap();
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string()]);
        let copy = list(&l, "v1").remove(0);
        // A new password, a second person, a program's own account.
        put("passwd", "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\nsam:x:1001:1001::/home/sam:/bin/bash\n");
        put("shadow", "root:!:1::::::\nal:NEW:2:0:99999:7:::\nsam:SAM:2:0:99999:7:::\n");
        put("shadow-", "root:!:1::::::\nal:OLD:1:0:99999:7:::\n");
        put("group", "root:x:0:\nwheel:x:998:al\nvideo:x:985:sam\nsam:x:1001:\n");
        assert!(changes(&copy.etc(), &live).is_empty(), "nothing there went wrong");
        // Now something did: al is no administrator any more, and a slip of the hand.
        put("group", "root:x:0:\nwheel:x:998:\nvideo:x:985:sam\nsam:x:1001:\n");
        put("shadow", "root:!:1::::::\nal:NEW:2:0:99999:7:::\nsam:SAM:2:0:99999:7:::\n");
        put("passwd", "root:x:0:0::/root:/bin/bash\nal:x:1000:10\nsam:x:1001:1001::/home/sam:/bin/bash\n");
        let (done, failed) = put_back(&l, "v1", &copy, &live, None).unwrap();
        assert!(failed.is_empty(), "{failed:?}");
        assert_eq!(done.iter().map(|c| c.rel.as_str()).collect::<Vec<_>>(), ["group", "passwd"]);
        assert_eq!(get("group"), "root:x:0:\nwheel:x:998:al\nvideo:x:985:sam\nsam:x:1001:\n");
        assert_eq!(get("passwd"), "root:x:0:0::/root:/bin/bash\nal:x:1000:1000:Al:/home/al:/bin/bash\nsam:x:1001:1001::/home/sam:/bin/bash\n");
        assert_eq!(get("shadow"), "root:!:1::::::\nal:NEW:2:0:99999:7:::\nsam:SAM:2:0:99999:7:::\n");
        // A damaged line of the password list is mended, with the rest kept.
        put("shadow", "root:!:1::::::\nal\nsam:SAM:2:0:99999:7:::\n");
        put_back(&l, "v1", &copy, &live, None).unwrap();
        assert_eq!(get("shadow"), "root:!:1::::::\nal:OLD:1:0:99999:7:::\nsam:SAM:2:0:99999:7:::\n");
        assert_eq!(fs::metadata(live.join("shadow")).unwrap().mode() & 0o777, 0o600);
        // Gone altogether: as it was.
        fs::remove_file(live.join("shadow")).unwrap();
        put_back(&l, "v1", &copy, &live, None).unwrap();
        assert!(get("shadow").contains("al:OLD:"));
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn folder_permissions_count_and_go_back() {
        let (l, live) = scratch("access");
        fs::set_permissions(live.join("sudoers.d"), fs::Permissions::from_mode(0o750)).unwrap();
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &[]);
        let copy = list(&l, "v1").remove(0);
        fs::set_permissions(live.join("sudoers.d"), fs::Permissions::from_mode(0o777)).unwrap();
        fs::set_permissions(live.join("sudoers"), fs::Permissions::from_mode(0o666)).unwrap();
        let found: Vec<(String, Kind)> = changes(&copy.etc(), &live).into_iter().map(|c| (c.rel, c.kind)).collect();
        assert_eq!(found, vec![("sudoers".to_string(), Kind::Changed), ("sudoers.d".to_string(), Kind::Access)]);
        put_back(&l, "v1", &copy, &live, None).unwrap();
        assert_eq!(fs::metadata(live.join("sudoers.d")).unwrap().mode() & 0o777, 0o750);
        assert!(changes(&copy.etc(), &live).is_empty());
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn old_copies_and_gone_versions_are_tidied() {
        let (l, live) = scratch("tidy");
        for n in 0..(KEEP + 3) {
            fs::write(live.join("fstab"), format!("{n}\n")).unwrap();
            at_start(&l, "v2", &live).unwrap();
            start_was_good(&l, "v2", &["v2".to_string()]);
        }
        assert_eq!(list(&l, "v2").len(), KEEP);
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string(), "v2".to_string()]);
        assert!(!list(&l, "v2").is_empty());
        start_was_good(&l, "v1", &["v1".to_string()]);
        assert!(list(&l, "v2").is_empty(), "version v2 is gone, so are its copies");
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn a_copy_that_cannot_be_made_leaves_nothing_half_done() {
        let (l, live) = scratch("cut");
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string()]);
        let copy = list(&l, "v1").remove(0);
        // The power went while a later start was taking its copy.
        let vdir = dir(&l).join("v1");
        fs::create_dir_all(vdir.join(".1800000000.part/etc")).unwrap();
        fs::write(vdir.join(".1800000000.part/etc/fstab"), "ha").unwrap();
        assert_eq!(all(&l, "v1").len(), 1, "half a copy is never offered");
        at_start(&l, "v1", &live).unwrap();
        assert!(!vdir.join(".1800000000.part").exists(), "and is cleared at the next start");
        // Settings that cannot be read: an error, and no half copy stays behind.
        assert!(new_copy(&l, "v1", &live.join("not-there"), "", true).is_err());
        assert_eq!(names(&vdir), vec![copy.time.to_string()]);
        // When the settings as they are now cannot be kept first, nothing is put back.
        fs::write(live.join("fstab"), "broken\n").unwrap();
        fs::write(dir(&l).join("v9"), "in the way").unwrap();
        let e = put_back(&l, "v9", &copy, &live, None).unwrap_err();
        assert!(e.to_string().contains("nothing was changed"), "{e}");
        assert_eq!(fs::read_to_string(live.join("fstab")).unwrap(), "broken\n");
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn a_copy_half_removed_is_never_offered() {
        let (l, live) = scratch("half-removed");
        at_start(&l, "v1", &live).unwrap();
        start_was_good(&l, "v1", &["v1".to_string()]);
        let copy = list(&l, "v1").remove(0);
        // Something in it cannot be removed, as when the power goes halfway.
        let stuck = copy.path.join("etc");
        remove_copy_with(&copy, |p| {
            fs::remove_file(p.join("etc/fstab"))?;
            Err(std::io::Error::other("cut"))
        });
        assert!(stuck.is_dir() && !stuck.join("fstab").exists());
        assert!(list(&l, "v1").is_empty(), "putting it back would take fstab away");
        at_start(&l, "v1", &live).unwrap();
        assert!(all(&l, "v1").iter().all(|c| c.etc().join("fstab").exists()), "and the rest of it goes at the next start");
        let _ = fs::remove_dir_all(l.state.parent().unwrap());
    }

    #[test]
    fn knows_when_sudo_itself_is_broken() {
        assert!(sudo_is_broken("/etc/sudoers:12:25: syntax error\nsudo: no valid sudoers sources found, quitting"));
        assert!(sudo_is_broken("sudo: /etc/sudoers is world writable"));
        assert!(!sudo_is_broken("sudo: a password is required"));
    }
}
