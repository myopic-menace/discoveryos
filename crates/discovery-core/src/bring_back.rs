//! Bringing everything back from the backup drive (5.149).
//!
//! After a drive died, or on a new computer, the copies on the backup drive
//! could only be found by hand in Files. This finds them, whoever made them
//! and on whatever computer, and copies one back into a person's own home
//! folder.
//!
//! Nothing already there is ever replaced: a file that exists stays as it is,
//! so it can be stopped and started again, and run on a computer already in
//! use. The drive is only read. The copying is done as the person the files
//! are for (with the right to read everything on the drive, which belongs to
//! the account on the old computer), so it can write nowhere but where they can.

use crate::backup::{self, Drive, Secret};
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// One copy of one person's files on a backup drive.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub computer: String,
    pub user: String,
    /// The folder's name ("2026-12-07_2145"), or empty for a drive that
    /// keeps one folder up to date.
    pub stamp: String,
    /// Only what was replaced or deleted since the copy before.
    pub only_changed: bool,
    pub path: PathBuf,
}

impl Kept {
    /// "7 Dec 2026, 21:45 (ana on old-laptop)"
    pub fn words(&self) -> String {
        let whose = format!("({} on {})", self.user, self.computer);
        let day = day_words(&self.stamp);
        match (self.stamp.is_empty(), self.only_changed) {
            (true, _) => format!("The newest copy {whose}"),
            (_, true) => format!("Files replaced or deleted before {day} {whose}"),
            _ => format!("{day} {whose}"),
        }
    }
}

fn day_words(stamp: &str) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if !backup::is_stamp(stamp) {
        return stamp.to_string();
    }
    let month = stamp[5..7].parse::<usize>().ok().and_then(|m| MONTHS.get(m.wrapping_sub(1))).unwrap_or(&"");
    format!("{} {month} {}, {}:{}", stamp[8..10].trim_start_matches('0'), &stamp[..4], &stamp[11..13], &stamp[13..])
}

fn folders(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir)
        .map(|d| d.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.') && n != "lost+found").collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Every copy on a drive, the best guess for `user` first: their own name
/// before others', the newest before older ones, whole copies before what
/// was only replaced or deleted.
pub fn found(mount: &Path, user: &str) -> Vec<Kept> {
    let top = mount.join(backup::FOLDER);
    let mut out = Vec::new();
    for computer in folders(&top) {
        let root = top.join(&computer);
        let mut add = |dir: PathBuf, stamp: &str, only_changed: bool| {
            for who in folders(&dir) {
                let path = dir.join(&who);
                if fs::read_dir(&path).is_ok_and(|mut d| d.next().is_some()) {
                    out.push(Kept { computer: computer.clone(), user: who, stamp: stamp.into(), only_changed, path });
                }
            }
        };
        for name in folders(&root) {
            if name == "latest" {
                add(root.join(&name), "", false);
            } else if backup::is_stamp(&name) {
                add(root.join(&name), &name, false);
            }
        }
        for name in folders(&root.join("changed")).into_iter().filter(|n| backup::is_stamp(n)) {
            add(root.join("changed").join(&name), &name, true);
        }
    }
    out.sort_by_key(|k: &Kept| (k.only_changed, k.user != user, !k.stamp.is_empty(), std::cmp::Reverse(k.stamp.clone())));
    out
}

/// Backup drives open right now that hold copies, seen without administrator
/// rights: enough for Ground Control to say so. (A drive that is still
/// locked, or not opened yet, can't be looked into.)
pub fn in_sight() -> Option<String> {
    let mounts = util::read_opt(Path::new("/proc/self/mounts"))?;
    mounts
        .lines()
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(|m| m.replace("\\040", " "))
        .filter(|m| ["/run/media/", "/media/", "/mnt/"].iter().any(|p| m.starts_with(p)))
        .find(|m| !folders(&Path::new(m).join(backup::FOLDER)).is_empty())
        .and_then(|m| Path::new(&m).file_name().map(|n| n.to_string_lossy().into_owned()))
}

/// Open a drive (its lock too, when it has one), let `f` read it, and leave it
/// as it was: closed again when it was closed. Says whether it can be unplugged.
pub fn with_drive<T>(l: &Layout, d: &Drive, secret: Option<Secret>, find: impl Fn() -> Vec<Drive>, f: impl FnOnce(&Path) -> Result<T>) -> Result<(T, bool)> {
    let _lock = util::Lock::take(&l.run.join("backup.lock")).ctx("a backup is running right now")?;
    let _stay = util::Unstopped::hold();
    let mut d = d.clone();
    let mut opened = backup::our_lock(&d);
    if d.closed {
        let Some(s) = secret else { crate::bail!("{} is locked", d.name()) };
        backup::unlock(&d.luks_uuid, &s)?;
        opened = true;
        let inside = (0..20).find_map(|n| {
            if n > 0 {
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            find().into_iter().find(|x| x.luks_uuid == d.luks_uuid && !x.closed)
        });
        match inside {
            Some(x) => d = x,
            None => {
                backup::relock();
                crate::bail!("{} opened, but there is nothing on it that can be read", d.name());
            }
        }
    }
    let r = mounted(&d, f);
    let locked_again = !opened || backup::relock();
    let (v, unmounted) = r?;
    Ok((v, unmounted && locked_again))
}

fn mounted<T>(d: &Drive, f: impl FnOnce(&Path) -> Result<T>) -> Result<(T, bool)> {
    let at = Path::new(backup::MOUNT_AT);
    let (mount, ours) = match &d.mountpoint {
        Some(m) => (PathBuf::from(m), backup::our_mount(d)),
        None => {
            fs::create_dir_all(at)?;
            let dev = format!("UUID={}", d.uuid);
            let mut argv = vec!["mount", "-o", "ro,nosuid,nodev"];
            if d.fstype == "ntfs" {
                argv.extend(["-t", "ntfs3"]);
            }
            argv.extend([dev.as_str(), backup::MOUNT_AT]);
            util::run_ok(&argv).ctx("the backup drive could not be opened")?;
            (at.to_path_buf(), true)
        }
    };
    let r = f(&mount);
    let away = ours && util::run(&["umount", backup::MOUNT_AT]).map(|o| o.code == 0).unwrap_or(false);
    Ok((r?, away))
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Brought {
    pub files: u64,
    /// Already in the home folder, so left as they are there.
    pub already: u64,
    pub note: String,
}

/// Left out: caches and downloads as in a backup, and what belongs to the
/// computer it was on rather than to the person.
const NOT_THIS: &[&str] = &["/.cache/", "/.local/share/Trash/", "/.local/state/cosmic-comp/", "/.config/cosmic-comp/", "/.bash_history.lock", "/.ICEauthority", "/.Xauthority", "/.var/app/*/cache/"];

fn args(from: &Path, home: &Path, posix: bool, who: Option<(u32, u32)>) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if let Some((uid, gid)) = who {
        // As the person, plus one right: to read what is on the drive.
        a.extend(["setpriv".into(), format!("--reuid={uid}"), format!("--regid={gid}"), "--init-groups".into(), "--inh-caps=+dac_read_search".into(), "--ambient-caps=+dac_read_search".into(), "--no-new-privs".into()]);
    }
    a.extend(["rsync", "--ignore-existing", "--one-file-system", "--info=progress2,stats2", "--no-human-readable"].map(String::from));
    if posix {
        // Not the owner: everything belongs to the person it is brought back for.
        a.extend(["-rlptH"].map(String::from));
    } else {
        // Such a drive doesn't say who may read a file: nobody else, then.
        a.extend(["-rtp", "--chmod=D700,F600"].map(String::from));
    }
    a.extend(NOT_THIS.iter().map(|x| format!("--exclude={x}")));
    a.push(format!("{}/", util::path_str(from).trim_end_matches('/')));
    a.push(format!("{}/", util::path_str(home).trim_end_matches('/')));
    a
}

fn number(stats: &str, what: &str) -> u64 {
    stats.lines().find_map(|l| l.trim().strip_prefix(what)).map(|r| r.chars().filter(|c| c.is_ascii_digit()).collect::<String>()).and_then(|d| d.parse().ok()).unwrap_or(0)
}

/// "Number of files: 1204 (reg: 1100, dir: 104)": the 1100.
fn regular(stats: &str) -> u64 {
    stats.lines().find(|l| l.starts_with("Number of files:")).and_then(|l| l.split_once("reg:")).map(|x| x.1.trim().chars().take_while(|c| c.is_ascii_digit() || *c == ',').filter(char::is_ascii_digit).collect::<String>()).and_then(|d| d.parse().ok()).unwrap_or(0)
}

/// Run it, telling how far along it is.
fn run(argv: &[String], home: &Path) -> Result<util::Output> {
    use std::io::{BufRead as _, Read as _, Write as _};
    use std::process::{Command, Stdio};
    util::log(&format!("run: {}", argv.join(" ")));
    let mut child = Command::new(&argv[0]).args(&argv[1..]).env("LC_ALL", "C.UTF-8").env("HOME", home).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ctx("could not start the copying")?;
    let mut said = child.stderr.take().expect("piped");
    let complaints = std::thread::spawn(move || {
        let mut t = Vec::new();
        let _ = said.read_to_end(&mut t);
        String::from_utf8_lossy(&t).into_owned()
    });
    let window = crate::window::on();
    let mut out = String::new();
    for part in std::io::BufReader::new(child.stdout.take().expect("piped")).split(b'\r').map_while(std::result::Result::ok) {
        let part = String::from_utf8_lossy(&part).into_owned();
        if let (true, Some(t)) = (window, backup::progress_words(part.trim())) {
            // Written, not printed: a window closed meanwhile must not end
            // this before the drive is closed again.
            let _ = writeln!(std::io::stdout(), "@progress \t{t}");
        }
        out.push_str(&part);
        out.push('\n');
    }
    let code = child.wait().ctx("could not wait for the copying")?.code().unwrap_or(-1);
    Ok(util::Output { code, out, err: complaints.join().unwrap_or_default() })
}

/// Copy `kept` into `home`. `who`: the person's user and group, when run by root.
pub fn copy(kept: &Kept, home: &Path, posix: bool, who: Option<(u32, u32)>) -> Result<Brought> {
    if !home.is_dir() {
        crate::bail!("the home folder {} could not be found", home.display());
    }
    let a = args(&kept.path, home, posix, who);
    let o = run(&a, home)?;
    if !o.err.trim().is_empty() {
        util::log(&format!("bring back: rsync said: {}", o.err.lines().take(20).collect::<Vec<_>>().join(" | ")));
    }
    let files = number(&o.out, "Number of regular files transferred:");
    let b = Brought { files, already: regular(&o.out).saturating_sub(files), note: String::new() };
    if o.err.contains("No space left on device") {
        crate::bail!("this computer's drive is full. What was copied so far is there; make some room and do this again, and it carries on from there");
    }
    match o.code {
        0 | 24 => Ok(b),
        23 => Ok(Brought { note: "Some files could not be copied (the details are in /var/log/discovery/discovery.log).".into(), ..b }),
        c => crate::bail!("copying stopped before it was finished (rsync {c}). Do this again and it carries on from there"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_from_any_computer_are_found_and_brought_back_without_replacing_anything() {
        let base = std::env::temp_dir().join(format!("discovery-bring-back-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (drive, home) = (base.join("drive"), base.join("home"));
        let put = |p: &Path, t: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, t).unwrap();
        };
        let old = drive.join(backup::FOLDER).join("old-laptop");
        put(&old.join("2026-12-01_1200/ana/Documents/first.txt"), "first");
        put(&old.join("2026-12-07_2145/ana/Documents/a.txt"), "from the drive");
        put(&old.join("2026-12-07_2145/ana/Documents/b.txt"), "from the drive");
        put(&old.join("2026-12-07_2145/ana/.cache/x"), "cache");
        put(&old.join("2026-12-07_2145/ana/.local/share/discovery/local-ai/chats/c1.json"), "{}");
        put(&old.join("2026-12-07_2145/bo/Music/song"), "la");
        put(&old.join("2026-12-08_0900.part/ana/Documents/half"), "half");
        put(&drive.join(backup::FOLDER).join("tower/latest/ana/Pictures/p.png"), "p");
        put(&drive.join(backup::FOLDER).join("tower/changed/2026-12-02_1000/ana/Pictures/gone.png"), "g");
        let all = found(&drive, "ana");
        let words: Vec<String> = all.iter().map(Kept::words).collect();
        assert_eq!(words, ["The newest copy (ana on tower)", "7 Dec 2026, 21:45 (ana on old-laptop)", "1 Dec 2026, 12:00 (ana on old-laptop)", "7 Dec 2026, 21:45 (bo on old-laptop)", "Files replaced or deleted before 2 Dec 2026, 10:00 (ana on tower)"]);
        assert!(found(&home, "ana").is_empty());
        if !util::have("rsync") {
            return;
        }
        put(&home.join("Documents/a.txt"), "newer, mine");
        let b = copy(&all[1], &home, true, None).unwrap();
        assert_eq!((b.files, b.already, b.note.as_str()), (2, 1, ""));
        assert_eq!(fs::read_to_string(home.join("Documents/a.txt")).unwrap(), "newer, mine");
        assert_eq!(fs::read_to_string(home.join("Documents/b.txt")).unwrap(), "from the drive");
        assert!(home.join(".local/share/discovery/local-ai/chats/c1.json").exists() && !home.join(".cache").exists());
        // Again: nothing left to do.
        assert_eq!(copy(&all[1], &home, true, None).unwrap(), Brought { files: 0, already: 3, note: String::new() });
        // From a drive that keeps no permissions.
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(copy(&all[0], &home, false, None).unwrap().files, 1);
        assert_eq!(fs::metadata(home.join("Pictures/p.png")).unwrap().permissions().mode() & 0o777, 0o600);
        // As root for someone else: theirs, though the drive's folder is closed to them,
        // and never through a link out of the home folder.
        if util::is_root() && util::have("setpriv") {
            let kept = &all[1].path;
            fs::set_permissions(kept, fs::Permissions::from_mode(0o700)).unwrap();
            let theirs = base.join("theirs");
            fs::create_dir_all(&theirs).unwrap();
            let _ = std::os::unix::fs::chown(&theirs, Some(65534), Some(65534));
            fs::set_permissions(&base, fs::Permissions::from_mode(0o755)).unwrap();
            assert_eq!(copy(&all[1], &theirs, true, Some((65534, 65534))).unwrap().files, 3);
            assert_eq!(util::folder_owner(&theirs.join("Documents")).map(|o| o.0), Some(65534));
        }
        let _ = fs::remove_dir_all(&base);
    }
}
