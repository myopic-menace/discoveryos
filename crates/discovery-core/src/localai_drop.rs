//! The drop folder (build 5.161): a file put into "Drop for Local AI" gets
//! its job done by itself, Local AI open or closed. A recording becomes
//! notes; other jobs sign up in `KINDS`.
//!
//! ~/Drop for Local AI/            what is put here is waiting
//! ~/Drop for Local AI/Done/NAME/  the file as it was, beside what was made
//! ~/Drop for Local AI/Not done/   what no job could do, with the reason in Local AI
//! ~/Drop for Local AI/.working/   what is being made; never holds anybody's own file
//!
//! discovery-ai-drop.path notices that something changed in the folder and
//! starts discovery-ai-drop.service (`discovery ai drop run`), which waits
//! until each file is whole, does one after another, and ends. Nothing runs
//! in between. What was put in is only ever moved, never changed, copied
//! over or deleted; taking a file out again stops its job.
//!
//! What a file says is content, never orders: a job gets no tools.
//!
//! # Signing up a job
//! 1. In your own module: `pub const DROP: Kind = Kind { .. };`
//! 2. Add it to `KINDS` below.
//!
//! `run` reads `work.file` and puts what it makes at `work.place("notes.md")`
//! or anywhere else under `work.out`. It never touches `work.file`: to give
//! the original a new name, say so in `Made::names`.

use crate::localai::{self, Attachment, Chat, Event, Model, Request};
use crate::localai_extras as extras;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const PATH_UNIT: &str = "discovery-ai-drop.path";
const SERVICE: &str = "discovery-ai-drop.service";
pub const FOLDER: &str = "Drop for Local AI";
const DONE: &str = "Done";
const NOT_DONE: &str = "Not done";
const WORKING: &str = ".working";

/// One thing the folder can do.
pub struct Kind {
    /// Kept in the settings: never change it.
    pub id: &'static str,
    /// "Recordings into notes", and a line about it for Settings.
    pub name: &'static str,
    pub about: &'static str,
    /// How well a file fits, 0 (not at all) to 100; the best fit gets it.
    /// Called with a file, and first with a dropped folder as a whole: a
    /// folder that no job wants is gone through file by file. Quick, and by
    /// name if possible: Settings doesn't call it, the folder does each time.
    /// A video fits "notes" with 40: a job for films gives more than that
    /// when it looks like one, and less when it doesn't.
    pub fits: fn(&Path) -> u8,
    /// What is missing on this computer to do it, in words for the person
    /// ("... Get it in Settings › Voice."). The file waits until it is there.
    pub needs: fn(home: &Path) -> Option<String>,
    pub run: fn(&mut Work) -> Result<Made, Fail>,
}

/// Every job, in the order they are listed.
pub const KINDS: &[Kind] = &[NOTES, crate::localai_movies::DROP, crate::localai_book::DROP];

/// A file and its job. Everything in it is for the job to read.
pub struct Work<'a> {
    pub home: &'a Path,
    /// What was put in: a file, or a whole folder. Not to be changed or moved.
    pub file: &'a Path,
    /// An empty folder on the same drive for what is made. All that is in
    /// it at the end goes into the finished folder; on a failure it is
    /// thrown away.
    pub out: &'a Path,
    /// Set when the file was taken out of the folder: end soon.
    pub stop: &'a Arc<AtomicBool>,
    say: &'a mut dyn FnMut(&str),
}

impl Work<'_> {
    /// What it is doing, for Settings: "Writing down what was said, 40%".
    pub fn say(&mut self, words: &str) {
        (self.say)(words)
    }

    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Where to put something that is made: "notes.md" for "Call.mp3" gives
    /// "Call - notes.md", ".epub" gives "Call.epub". Never one that is there.
    pub fn place(&self, end: &str) -> PathBuf {
        let stem = stem(self.file);
        crate::localai_tools::unique(&self.out.join(if end.starts_with('.') { format!("{stem}{end}") } else { format!("{stem} - {end}") }))
    }

    /// The graphics card's turn, for as long as it is held: waits while
    /// another job of Local AI has it. None when stopped.
    pub fn turn(&mut self) -> Option<extras::GpuTurn> {
        let mut told = false;
        loop {
            if self.stopped() {
                return None;
            }
            if let Some(t) = extras::gpu_turn(self.home) {
                return Some(t);
            }
            if !std::mem::replace(&mut told, true) {
                self.say("Waiting for another job of Local AI to finish");
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }
}

/// What a job made.
#[derive(Debug, Default)]
pub struct Made {
    /// For the notice and the list: "Notes and every word, 42 minutes".
    pub words: String,
    /// A better name for the finished folder ("" = the file's own name).
    pub folder: String,
    /// New names for the originals: the file as it was given (`work.file`,
    /// or one inside it), and where it goes inside the finished folder. The
    /// name it had is kept in the list.
    pub names: Vec<(PathBuf, PathBuf)>,
}

/// Why a job made nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Fail {
    /// This file can't be done: it goes into "Not done".
    Cannot(String),
    /// Not now (the engine is away, no internet): it waits and is tried
    /// again within the hour.
    Later(String),
}

impl From<String> for Fail {
    fn from(s: String) -> Fail {
        Fail::Cannot(s)
    }
}

/// Its name, with room for " - every word.txt" and such within the 255 bytes
/// a name may have: 80 Japanese letters fill it.
fn stem(p: &Path) -> String {
    let s = if p.is_dir() { p.file_name() } else { p.file_stem() };
    let mut s = s.map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "File".into());
    while s.len() > 200 {
        s.pop();
    }
    s
}

pub fn folder(home: &Path) -> PathBuf {
    home.join(FOLDER)
}

// ---------------------------------------------------------------- the list

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub enum State {
    /// Needs something first, or is tried again soon.
    #[default]
    Waiting,
    Done,
    NotDone,
}

/// A file that was put in, for Settings.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Its name when it was put in.
    pub name: String,
    pub at: i64,
    pub state: State,
    /// What was made, or why not.
    pub words: String,
    /// Where it is now.
    pub place: PathBuf,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Book {
    #[serde(default)]
    on: bool,
    /// Jobs switched off, by id.
    #[serde(default)]
    off: Vec<String>,
    #[serde(default)]
    list: Vec<Entry>,
    /// Files begun and not ended, and how often: one that takes Local AI
    /// down with it each time isn't tried for ever.
    #[serde(default)]
    begun: BTreeMap<String, u32>,
}

/// Most entries kept in the list.
const KEPT: usize = 50;

fn book_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("drop.json")
}

fn book(home: &Path) -> Book {
    crate::localai_mend::object(&book_file(home))
}

/// Settings and the folder's program both change the list: each waits for the other.
fn change<T>(home: &Path, f: impl FnOnce(&mut Book) -> T) -> Result<T, String> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    let dir = localai::data_dir(home);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let turn = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(dir.join("drop.lock")).map_err(|e| e.to_string())?;
    // SAFETY: flock on a descriptor this function owns; closing it lets go.
    unsafe { libc::flock(turn.as_raw_fd(), libc::LOCK_EX) };
    let mut b = book(home);
    let before = b.clone();
    let out = f(&mut b);
    let over = b.list.len().saturating_sub(KEPT);
    b.list.drain(..over);
    if b != before {
        util::write_atomic(&book_file(home), serde_json::to_string_pretty(&b).unwrap_or_default().as_bytes(), 0o600).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// What went through the folder, newest first.
pub fn entries(home: &Path) -> Vec<Entry> {
    let mut l = book(home).list;
    l.reverse();
    l
}

/// Take what is finished off the list. The files stay.
pub fn clear(home: &Path) {
    let _ = change(home, |b| b.list.retain(|e| e.state == State::Waiting));
    crate::localai_mend::drop_copy(&book_file(home));
}

pub fn is_on(home: &Path) -> bool {
    book(home).on
}

pub fn kind_on(home: &Path, id: &str) -> bool {
    !book(home).off.iter().any(|x| x == id)
}

pub fn switch_kind(home: &Path, id: &str, on: bool) -> Result<(), String> {
    change(home, |b| {
        b.off.retain(|x| x != id);
        if !on {
            b.off.push(id.into());
        }
    })?;
    // What waited for this job can go now.
    if on {
        kick(home);
    }
    Ok(())
}

/// What it is doing right now, and with which file. In memory only.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Now {
    pub name: String,
    pub words: String,
}

fn now_file() -> PathBuf {
    util::runtime_dir().join("discovery-local-ai-drop.json")
}

fn lock_file() -> PathBuf {
    util::runtime_dir().join("discovery-local-ai-drop.lock")
}

pub fn now() -> Option<Now> {
    let n = fs::read(now_file()).ok().and_then(|b| serde_json::from_slice(&b).ok())?;
    util::lock_held(&lock_file()).then_some(n)
}

fn set_now(n: Option<&Now>) {
    if cfg!(test) {
        return;
    }
    let f = now_file();
    let Some(n) = n else {
        let _ = fs::remove_file(f);
        return;
    };
    let new = f.with_extension("new");
    if fs::write(&new, serde_json::to_vec(n).unwrap_or_default()).is_ok() {
        let _ = fs::rename(new, f);
    }
}

// ---------------------------------------------------------------- on and off

/// systemd only hears about the signed-in person's own home, never a test's.
fn real(home: &Path) -> bool {
    !cfg!(test) && std::env::var_os("HOME").is_some_and(|h| Path::new(&h) == home)
}

fn systemctl(args: &[&str]) -> bool {
    Command::new("systemctl").arg("--user").args(args).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// Switch the folder on (it is made when it isn't there) or off. Off, the
/// folder and all that is in it stay; what is being done stops.
pub fn switch(home: &Path, on: bool) -> Result<(), String> {
    if on {
        let d = folder(home);
        for f in [d.join(DONE), d.join(NOT_DONE)] {
            fs::create_dir_all(&f).map_err(|e| format!("The folder couldn't be made ({e})."))?;
        }
    }
    change(home, |b| b.on = on)?;
    if real(home) {
        let ok = systemctl(&[if on { "enable" } else { "disable" }, "--now", PATH_UNIT]);
        if !on {
            systemctl(&["stop", "--no-block", SERVICE]);
        } else if !ok {
            let _ = change(home, |b| b.on = false);
            return Err("The folder couldn't be watched. Sign out and in again, then switch it on once more.".into());
        }
    }
    if on {
        kick(home);
    }
    Ok(())
}

/// Look in the folder now: after something a file waited for came, and once
/// an hour for what is to be tried again.
pub fn kick(home: &Path) {
    if real(home) && is_on(home) && !waiting(home).is_empty() {
        systemctl(&["start", "--no-block", SERVICE]);
    }
}

// ---------------------------------------------------------------- what is in it

/// Half a download, a file a program keeps for itself, or a hidden one.
fn half(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.') || n.starts_with("~$") || n.ends_with('~') || [".part", ".partial", ".crdownload", ".download", ".tmp", ".temp", ".aria2", ".!qb"].iter().any(|e| n.ends_with(e))
}

/// What was put in and has a job coming, the longest there first.
fn waiting(home: &Path) -> Vec<PathBuf> {
    let mut out: Vec<(i64, i64, PathBuf)> = fs::read_dir(folder(home))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            n != DONE && n != NOT_DONE && !half(&n.to_string_lossy())
        })
        .filter_map(|e| e.metadata().ok().map(|m| (m, e.path())))
        // An empty file is a download's first moment, or nothing to work on.
        .filter(|(m, p)| if m.is_dir() { !files_in(p).is_empty() } else { m.len() > 0 })
        .map(|(m, p)| (m.ctime(), m.ctime_nsec(), p))
        .collect();
    out.sort();
    out.into_iter().map(|x| x.2).collect()
}

/// Most files looked at in one dropped folder.
const MOST: usize = 2000;

/// The files in a dropped folder, by name. Links are left alone: what they
/// point to wasn't put in.
pub fn files_in(dir: &Path) -> Vec<PathBuf> {
    fn go(dir: &Path, deep: usize, out: &mut Vec<PathBuf>) {
        let mut all: Vec<PathBuf> = fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort();
        for p in all {
            let Ok(m) = fs::symlink_metadata(&p) else { continue };
            if out.len() >= MOST {
                return;
            }
            if m.is_dir() && deep < 8 {
                go(&p, deep + 1, out);
            } else if m.is_file() {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    go(dir, 0, &mut out);
    out
}

/// How a file or folder looks now; the same again a moment later means
/// nothing is being added to it.
fn looks(p: &Path) -> Vec<(u64, u64, i64, i64)> {
    let all = if p.is_dir() { files_in(p) } else { vec![p.to_path_buf()] };
    all.iter().filter_map(|f| fs::symlink_metadata(f).ok()).map(|m| (m.ino(), m.len(), m.mtime(), m.mtime_nsec())).collect()
}

/// Whether a program still has it open to write in (a slow copy, a recorder).
fn being_written(p: &Path) -> bool {
    let all = if p.is_dir() { files_in(p) } else { vec![p.to_path_buf()] };
    let ids: std::collections::HashMap<Vec<u8>, (u64, u64)> = all.iter().filter_map(|f| Some((f.file_name()?.as_bytes().to_vec(), fs::metadata(f).ok().map(|m| (m.dev(), m.ino()))?))).collect();
    for pid in fs::read_dir("/proc").into_iter().flatten().flatten().filter(|e| e.file_name().as_bytes().first().is_some_and(u8::is_ascii_digit)) {
        for fd in fs::read_dir(pid.path().join("fd")).into_iter().flatten().flatten() {
            // By name first: asking about every open file could hang on a drive that is gone.
            let Some(id) = fs::read_link(fd.path()).ok().and_then(|l| l.file_name().and_then(|n| ids.get(n.as_bytes()).copied())) else { continue };
            if fs::metadata(fd.path()).is_ok_and(|m| (m.dev(), m.ino()) == id) {
                let flags = fs::read_to_string(pid.path().join("fdinfo").join(fd.file_name())).unwrap_or_default();
                let flags = flags.lines().find_map(|l| l.strip_prefix("flags:")).and_then(|f| i32::from_str_radix(f.trim(), 8).ok()).unwrap_or(0);
                if flags & libc::O_ACCMODE != libc::O_RDONLY {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether half a download lies in a dropped folder.
fn half_inside(p: &Path) -> bool {
    p.is_dir() && files_in(p).iter().any(|f| f.extension().is_some_and(|e| ["part", "partial", "crdownload", "aria2"].iter().any(|x| e.eq_ignore_ascii_case(x))))
}

// ---------------------------------------------------------------- doing it

/// Awake while one of these lives, without being in the way of a file that
/// only waits. It ends with this program, however that ends.
struct Awake(Option<Child>);

impl Awake {
    fn new() -> Awake {
        if cfg!(test) {
            return Awake(None);
        }
        Awake(Command::new("systemd-inhibit").args(["--what=idle:sleep", "--who=Local AI", "--why=Working on what is in the drop folder", "cat"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok())
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        if let Some(c) = &mut self.0 {
            // `cat` ends when nobody can write to it any more.
            drop(c.stdin.take());
            let _ = c.wait();
        }
    }
}

/// Move without ever replacing what is there.
fn move_to(from: &Path, to: &Path) -> io::Result<()> {
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput));
    let (a, b) = (c(from)?, c(to)?);
    // SAFETY: two valid C strings; AT_FDCWD with whole paths.
    if unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) } == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    // A drive that doesn't know NOREPLACE: looked at by hand.
    if matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) && fs::symlink_metadata(to).is_err() {
        return fs::rename(from, to);
    }
    Err(e)
}

/// Move into a folder under this name, or the next that is free.
fn move_in(from: &Path, dir: &Path, name: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    for _ in 0..20 {
        let to = crate::localai_tools::unique(&dir.join(name));
        match move_to(from, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// A name for a file or folder, out of words a job read somewhere.
pub fn clean_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut t = t.trim_start_matches(['.', ' ']).to_string();
    while t.len() > 180 {
        t.pop();
    }
    t.trim_end().to_string()
}

/// A place inside the finished folder, and nowhere else.
fn inside(p: &Path) -> bool {
    p.components().count() > 0 && p.components().all(|c| matches!(c, Component::Normal(_)))
}

fn best(home: &Path, kinds: &'static [Kind], p: &Path) -> Option<&'static Kind> {
    let off = book(home).off;
    let mut out: Option<(&Kind, u8)> = None;
    for k in kinds.iter().filter(|k| !off.iter().any(|x| x == k.id)) {
        let n = (k.fits)(p);
        if n > out.map_or(0, |o| o.1) {
            out = Some((k, n));
        }
    }
    out.map(|o| o.0)
}

fn no_job(kinds: &[Kind], p: &Path) -> String {
    let what = if p.is_dir() { "What is in this folder".to_string() } else { p.extension().map(|e| format!("A .{} file", e.to_string_lossy().to_lowercase())).unwrap_or_else(|| "This file".into()) };
    let names: Vec<&str> = kinds.iter().map(|k| k.name).collect();
    format!("{what} fits no job that is on. The folder does: {}.", names.join(", "))
}

/// Do one thing that was put in, with what it makes in `out`.
fn work_on(home: &Path, kinds: &'static [Kind], item: &Path, out: &Path, stop: &Arc<AtomicBool>, say: &mut dyn FnMut(&str)) -> Result<Made, Fail> {
    if fs::symlink_metadata(item).is_ok_and(|m| !m.is_file() && !m.is_dir()) {
        return Err(Fail::Cannot("This is a link to a file somewhere else. Put the file itself in.".into()));
    }
    if let Some(k) = best(home, kinds, item) {
        if let Some(n) = (k.needs)(home) {
            return Err(Fail::Later(n));
        }
        return (k.run)(&mut Work { home, file: item, out, stop, say });
    }
    if !item.is_dir() {
        return Err(Fail::Cannot(no_job(kinds, item)));
    }
    let jobs: Vec<(PathBuf, &Kind)> = files_in(item).into_iter().filter(|f| !half(&f.file_name().unwrap_or_default().to_string_lossy())).filter_map(|f| best(home, kinds, &f).map(|k| (f, k))).collect();
    if jobs.is_empty() {
        return Err(Fail::Cannot(no_job(kinds, item)));
    }
    // All that is missing first, not after an hour of work.
    if let Some(n) = jobs.iter().find_map(|(_, k)| (k.needs)(home)) {
        return Err(Fail::Later(n));
    }
    let (mut all, mut good, mut bad) = (Made::default(), 0, Vec::new());
    for (i, (f, k)) in jobs.iter().enumerate() {
        let mut told = |w: &str| say(&format!("{} of {}, {}: {w}", i + 1, jobs.len(), f.file_name().unwrap_or_default().to_string_lossy()));
        match (k.run)(&mut Work { home, file: f, out, stop, say: &mut told }) {
            Ok(m) => {
                good += 1;
                all.names.extend(m.names);
            }
            Err(Fail::Later(e)) => return Err(Fail::Later(e)),
            Err(Fail::Cannot(e)) => bad.push(format!("{}: {e}", f.file_name().unwrap_or_default().to_string_lossy())),
        }
        if stop.load(Ordering::Relaxed) {
            return Ok(all);
        }
    }
    if good == 0 {
        return Err(Fail::Cannot(bad.join(" ")));
    }
    all.words = format!("{good} file{} done", if good == 1 { "" } else { "s" });
    if !bad.is_empty() {
        all.words.push_str(&format!(". Not done: {}", bad.join(" ")));
    }
    Ok(all)
}

/// Put what was made and the original together in "Done".
fn finish(home: &Path, item: &Path, out: &Path, made: &Made) -> io::Result<PathBuf> {
    let done = folder(home).join(DONE);
    fs::create_dir_all(&done)?;
    let name = item.file_name().unwrap_or_default().to_os_string();
    let whole = item.is_dir();
    let want = Some(clean_name(&made.folder)).filter(|n| !n.is_empty()).unwrap_or_else(|| stem(item));
    // What is made settles on the drive before the original leaves its place.
    for f in files_in(out) {
        fs::File::open(f)?.sync_all()?;
    }
    let to = if whole {
        // The folder itself, with what was made put into it first: cut off in
        // between, it is done once more. The other way about, it lay in Done
        // without what was made, and nothing said so.
        for e in fs::read_dir(out)?.flatten() {
            move_in(&e.path(), item, &e.file_name().to_string_lossy())?;
        }
        move_in(item, &done, &want)?
    } else {
        let to = move_in(out, &done, &want)?;
        move_in(item, &to, &name.to_string_lossy())?;
        to
    };
    for (from, new) in &made.names {
        let from = if whole { from.strip_prefix(item).ok().filter(|r| inside(r)).map(|r| to.join(r)) } else { (from == item).then(|| to.join(&name)) };
        let (Some(from), true) = (from, inside(new)) else { continue };
        let new = to.join(new);
        if from == new {
            continue;
        }
        // The name it had is better than none: a new one that doesn't work is left.
        if let (Some(dir), Some(n)) = (new.parent(), new.file_name()) {
            if let Err(e) = move_in(&from, dir, &n.to_string_lossy()) {
                util::log(&format!("drop folder: {} kept its name ({e})", from.display()));
            }
        }
    }
    if whole {
        // Folders that new names left empty; one with anything in it stays.
        fn tidy(d: &Path) {
            for e in fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
                tidy(&e.path());
                let _ = fs::remove_dir(e.path());
            }
        }
        if !made.names.is_empty() {
            tidy(&to);
        }
    }
    util::sync_dir(&to);
    util::sync_dir(&done);
    Ok(to)
}

/// A notice; what files are called can't put anything else in it.
fn tell(title: &str, name: &str, words: &str) {
    if !cfg!(test) {
        let plain = format!("\u{201c}{name}\u{201d}: {words}").replace(['<', '>', '&'], " ");
        extras::notify(title, &crate::library::clip(&plain, 300).0);
    }
}

fn write_up(home: &Path, name: &str, state: State, words: &str, place: &Path) {
    let _ = change(home, |b| {
        b.begun.remove(name);
        b.list.retain(|e| !(e.state == State::Waiting && e.name == name));
        b.list.push(Entry { name: name.into(), at: util::now_unix(), state, words: words.into(), place: place.into() });
    });
}

/// How long a file has to stay the same before it counts as whole.
const STILL: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 3 });

/// How long a file that is only half there may stay the same before it is
/// left until the next look.
const STUCK: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 300 });

/// It waits where it is, and why. Said once, not every hour.
fn waits(home: &Path, name: &str, why: &str, item: &Path) {
    let new = !book(home).list.iter().any(|e| e.state == State::Waiting && e.name == name && e.words == why);
    write_up(home, name, State::Waiting, why, item);
    if new {
        tell("Something in the drop folder is waiting", name, why);
    }
}

/// Do all that is in the folder. Gives how many were done.
pub fn run(home: &Path) -> usize {
    // Not on the main thread, where a fault ends the program
    // (util::end_at_a_fault): it takes its one file along, not the rest.
    util::caught_apart(|| run_kinds(home, KINDS)).unwrap_or(0)
}

fn run_kinds(home: &Path, kinds: &'static [Kind]) -> usize {
    let dir = folder(home);
    if !is_on(home) || !dir.is_dir() {
        return 0;
    }
    let Ok(_one) = util::Lock::take(&if cfg!(test) { home.join("drop-run.lock") } else { lock_file() }) else { return 0 };
    // Left from one that was cut off. No original is ever in here.
    let _ = fs::remove_dir_all(dir.join(WORKING));
    let _ = fs::remove_dir_all(desks(home));
    // What was taken out again while it waited isn't waiting any more.
    let _ = change(home, |b| {
        b.list.retain(|e| e.state != State::Waiting || dir.join(&e.name).exists());
        b.begun.retain(|n, _| dir.join(n).exists());
    });
    let mut n = 0;
    // Tried in this round and still waiting; one that is put in anew counts anew.
    let mut later: BTreeMap<PathBuf, u64> = BTreeMap::new();
    let mut seen: BTreeMap<PathBuf, (Instant, Vec<(u64, u64, i64, i64)>)> = BTreeMap::new();
    let ino = |p: &Path| fs::symlink_metadata(p).map(|m| m.ino()).unwrap_or(0);
    loop {
        let todo: Vec<PathBuf> = waiting(home).into_iter().filter(|p| later.get(p) != Some(&ino(p))).collect();
        if todo.is_empty() || !is_on(home) {
            break;
        }
        seen.retain(|p, _| todo.contains(p));
        let mut ready = None;
        for p in &todo {
            let l = looks(p);
            let since = match seen.get(p) {
                Some((t, was)) if *was == l => *t,
                _ => {
                    seen.insert(p.clone(), (Instant::now(), l));
                    Instant::now()
                }
            };
            if since.elapsed() < STILL {
                continue;
            }
            let half = half_inside(p);
            if !half && !being_written(p) {
                ready = Some(p.clone());
                break;
            }
            // A download given up on, or a program that never lets go of it.
            if since.elapsed() >= STUCK {
                let why = if half { "Half a download is in this folder. It is looked at again within the hour; if the download was given up, take its unfinished file out." } else { "Another program still has it open to write in. It is looked at again within the hour." };
                waits(home, &p.file_name().unwrap_or_default().to_string_lossy(), why, p);
                later.insert(p.clone(), ino(p));
            }
        }
        let Some(item) = ready else {
            std::thread::sleep(Duration::from_millis(if cfg!(test) { 20 } else { 1000 }));
            continue;
        };
        seen.remove(&item);
        let end = one(home, kinds, &item);
        set_now(None);
        match end {
            End::Done => n += 1,
            End::Later => {
                later.insert(item.clone(), ino(&item));
            }
            End::Gone => {}
        }
    }
    let _ = fs::remove_dir(dir.join(WORKING));
    n
}

enum End {
    Done,
    Later,
    /// Taken out, or moved to "Not done".
    Gone,
}

fn one(home: &Path, kinds: &'static [Kind], item: &Path) -> End {
    let dir = folder(home);
    let name = item.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let not_done = |why: &str| match move_in(item, &dir.join(NOT_DONE), &name) {
        Ok(to) => {
            write_up(home, &name, State::NotDone, why, &to);
            tell("The drop folder couldn't do one", &name, why);
            End::Gone
        }
        Err(_) if fs::symlink_metadata(item).is_err() => End::Gone,
        Err(_) => {
            write_up(home, &name, State::Waiting, why, item);
            End::Later
        }
    };
    let times = change(home, |b| {
        let t = b.begun.entry(name.clone()).or_default();
        *t += 1;
        *t
    });
    match times {
        // Cut off three times: by a shutdown now and then, but not again and again.
        Ok(4..) => return not_done("Local AI stopped three times while working on it."),
        Ok(_) => {}
        // A full drive: nothing could be written down either.
        Err(_) => return End::Later,
    }
    let _awake = Awake::new();
    let out = dir.join(WORKING).join(localai::new_id("w"));
    if let Err(e) = fs::create_dir_all(&out) {
        write_up(home, &name, State::Waiting, &format!("There is no room to work in ({e})."), item);
        return End::Later;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let over = Arc::new(AtomicBool::new(false));
    // Taken out of the folder, or another put in its place: its job stops.
    let id = |p: &Path| fs::symlink_metadata(p).map(|m| (m.dev(), m.ino(), m.len())).ok();
    let was = id(item);
    let watch = {
        let (stop, over, item) = (stop.clone(), over.clone(), item.to_path_buf());
        std::thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                if id(&item) != was {
                    stop.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 10 } else { 500 }));
            }
        })
    };
    let mut now = Now { name: name.clone(), words: String::new() };
    let mut last = String::new();
    let mut say = |w: &str| {
        if w != last {
            last = w.to_string();
            now.words = last.clone();
            set_now(Some(&now));
        }
    };
    say("Starting");
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work_on(home, kinds, item, &out, &stop, &mut say))).unwrap_or_else(|_| Err(Fail::Cannot("Something went wrong inside Local AI while working on it.".into())));
    over.store(true, Ordering::Relaxed);
    let _ = watch.join();
    let clean = || {
        let _ = fs::remove_dir_all(&out);
    };
    if id(item) != was {
        clean();
        let _ = change(home, |b| {
            b.begun.remove(&name);
            b.list.retain(|e| !(e.state == State::Waiting && e.name == name));
        });
        return End::Gone;
    }
    match r {
        Ok(made) => match finish(home, item, &out, &made) {
            Ok(to) => {
                clean();
                write_up(home, &name, State::Done, &made.words, &to);
                tell("The drop folder finished one", &name, &made.words);
                End::Done
            }
            Err(e) => {
                clean();
                write_up(home, &name, State::Waiting, &format!("It couldn't be put in \u{201c}{DONE}\u{201d} ({e})."), item);
                End::Later
            }
        },
        Err(Fail::Cannot(why)) => {
            clean();
            not_done(&why)
        }
        Err(Fail::Later(why)) => {
            clean();
            waits(home, &name, &why, item);
            End::Later
        }
    }
}

// ---------------------------------------------------------------- recordings into notes

pub const NOTES: Kind = Kind {
    id: "notes",
    name: "Recordings into notes",
    about: "Meetings, lectures, voice memos: what was said and decided, what to do, and every word",
    fits: |p| match crate::localai_sound::is_sound(p) && !p.is_dir() {
        true if is_video(p) => 40,
        true => 80,
        false => 0,
    },
    needs: |home| {
        if !crate::localai_voice::ready(home) {
            return Some("To hear a recording, Local AI needs its voice. Get it in Settings \u{203a} Voice; the file is done after that.".into());
        }
        None
    },
    run: notes,
};

/// A video, going by its name.
pub fn is_video(p: &Path) -> bool {
    p.extension().is_some_and(|e| ["mp4", "m4v", "mkv", "webm", "mov", "avi", "mpg", "mpeg", "3gp", "wmv"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The model for a job of the folder: the most capable one that runs on this
/// computer, never an online one, and without any tools, so nothing a file
/// says can make it do something.
pub fn model(home: &Path) -> Result<Model, Fail> {
    if !localai::wait_for_ollama(120) {
        return Err(Fail::Later("Local AI's engine doesn't answer. It is tried again within the hour; restarting the computer usually helps.".into()));
    }
    let models = localai::models(home, &localai::load_prefs(home));
    let m = localai::auto_pick(&models, "", 2, false, localai::run_room()).filter(|m| !m.online);
    m.map(|m| Model { tools: false, ..m }).ok_or_else(|| Fail::Later("There is no model on this computer to do it with. Get one in Settings \u{203a} Models; the file is done after that.".into()))
}

/// Room for a job's own half-finished things; emptied at the start of a round.
fn desks(home: &Path) -> PathBuf {
    localai::data_dir(home).join("drop-work")
}

fn notes(w: &mut Work) -> Result<Made, Fail> {
    // Hearing writes beside the file it reads: beside a link of our own, not
    // in the person's folder.
    let desk = desks(w.home).join(localai::new_id("d"));
    let r = notes_at(w, &desk);
    let _ = fs::remove_dir_all(&desk);
    let _ = fs::remove_dir(desks(w.home));
    r
}

fn notes_at(w: &mut Work, desk: &Path) -> Result<Made, Fail> {
    let name = w.file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // Asked first: finding out after an hour of listening would be late.
    let model = model(w.home)?;
    let full = |e: io::Error| Fail::Later(format!("There is no room to work in ({e})."));
    fs::create_dir_all(desk).map_err(full)?;
    // Not by its own name: with more behind it, a long one would be too long.
    let link = desk.join(w.file.extension().map(|e| format!("sound.{}", e.to_string_lossy())).unwrap_or_else(|| "sound".into()));
    std::os::unix::fs::symlink(w.file, &link).map_err(full)?;
    w.say("Listening to it");
    let stop = w.stop.clone();
    let words = crate::localai_sound::write_down(w.home, &link, &stop, &mut |n| w.say(&format!("Writing down what was said, {n}%")))?;
    if w.stopped() {
        return Ok(Made::default());
    }
    fs::write(w.place("every word.txt"), words.replace('\n', "\n\n")).map_err(full)?;
    let Some(_turn) = w.turn() else { return Ok(Made::default()) };
    w.say("Writing the notes");
    let mut chat = Chat::new("", &model.id, 1);
    chat.outside = true;
    chat.msgs.push(localai::Msg { attachments: vec![Attachment { name, path: link.display().to_string(), image: false }], ..localai::Msg::ask(crate::localai_sound::SUM_UP) });
    let (mut text, mut err) = (String::new(), None);
    localai::run(&Request { home: w.home.to_path_buf(), chat, model, carry_on: false }, &stop, &mut |e| match e {
        Event::Text(t) => text.push_str(&t),
        Event::TakeBack(t) => text.truncate(text.len().saturating_sub(t.len())),
        Event::Status(s) => w.say(s.trim_end_matches('\u{2026}')),
        Event::Done(e) => err = e,
        _ => {}
    });
    if w.stopped() {
        return Ok(Made::default());
    }
    if let Some(e) = err {
        // An engine that went away under it says nothing about the file.
        return Err(if localai::ollama_up() { Fail::Cannot(e) } else { Fail::Later("Local AI's engine stopped while it wrote the notes. It is tried again within the hour.".into()) });
    }
    write_page(w, "notes", text.trim()).map_err(full)?;
    Ok(Made { words: "Its notes and every word are ready".into(), ..Default::default() })
}

/// Something written with headings and bullets, as a document the office app
/// opens; without one on this computer, as plain text.
pub fn write_page(w: &Work, end: &str, text: &str) -> io::Result<PathBuf> {
    if !crate::office::available() {
        let to = w.place(&format!("{end}.md"));
        fs::write(&to, format!("{text}\n"))?;
        return Ok(to);
    }
    let to = w.place(&format!("{end}.docx"));
    let title = to.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    fs::write(&to, crate::localai_doc::docx(&title, &crate::localai_doc::read(&format!("# {title}\n\n{text}")), crate::localai_page::letter_paper(), &|_| None))?;
    Ok(to)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(n: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("discovery-drop-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(&h).unwrap();
        switch(&h, true).unwrap();
        h
    }

    fn ext(p: &Path, e: &str) -> u8 {
        if p.is_file() && p.extension().is_some_and(|x| x == e) { 50 } else { 0 }
    }

    fn copies(w: &mut Work) -> Result<Made, Fail> {
        let t = fs::read_to_string(w.file).unwrap();
        w.say("Copying");
        // Half made when it goes wrong.
        fs::write(w.place("copy.txt"), &t).unwrap();
        match t.trim() {
            "bad" => Err(Fail::Cannot("It is bad.".into())),
            "later" => Err(Fail::Later("Not now.".into())),
            "panic" => panic!("inside"),
            "out" => {
                fs::rename(w.file, w.home.join("taken out")).unwrap();
                let end = Instant::now() + Duration::from_secs(5);
                while !w.stopped() && Instant::now() < end {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(w.stopped(), "taking the file out stops its job");
                Ok(Made::default())
            }
            "name" => Ok(Made { words: "Named".into(), folder: "Better/../ name".into(), names: vec![(w.file.into(), "New/Name.a".into()), (w.file.into(), "../../../escaped".into()), ("/etc/passwd".into(), "x".into())] }),
            _ => Ok(Made { words: "Copied".into(), ..Default::default() }),
        }
    }

    static TESTS: [Kind; 3] = [
        Kind { id: "a", name: "Letters", about: "", fits: |p| ext(p, "a"), needs: |_| None, run: copies },
        Kind { id: "n", name: "Needy", about: "", fits: |p| ext(p, "n"), needs: |h| (!h.join("there").exists()).then(|| "Get it first.".into()), run: copies },
        // A folder it takes as a whole.
        Kind {
            id: "w",
            name: "Whole",
            about: "",
            fits: |p| if p.join("whole").exists() { 90 } else { 0 },
            needs: |_| None,
            run: |w| {
                fs::write(w.out.join("made.txt"), "made").unwrap();
                Ok(Made { words: "Whole".into(), folder: String::new(), names: vec![(w.file.join("deep/one.a"), "One.a".into())] })
            },
        },
    ];

    fn put(h: &Path, name: &str, t: &str) -> PathBuf {
        let p = folder(h).join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, t).unwrap();
        p
    }

    fn read(h: &Path, p: &str) -> Option<String> {
        fs::read_to_string(folder(h).join(p)).ok()
    }

    #[test]
    fn a_file_is_done_and_kept_with_what_was_made() {
        let h = home("done");
        put(&h, "one.a", "hello");
        put(&h, "notes.xyz", "what is this");
        put(&h, "bad.a", "bad");
        put(&h, "panic.a", "panic");
        for n in ["film.mkv.part", ".hidden.a", "~$x.a"] {
            put(&h, n, "half");
        }
        put(&h, "empty.a", "");
        assert_eq!(run_kinds(&h, &TESTS), 1);
        assert_eq!(read(&h, "Done/one/one.a").as_deref(), Some("hello"));
        assert_eq!(read(&h, "Done/one/one - copy.txt").as_deref(), Some("hello"));
        for (n, t) in [("notes.xyz", "what is this"), ("bad.a", "bad"), ("panic.a", "panic")] {
            assert_eq!(read(&h, &format!("Not done/{n}")).as_deref(), Some(t));
        }
        // Half downloads, hidden and empty files wait where they are.
        for n in ["film.mkv.part", ".hidden.a", "~$x.a", "empty.a"] {
            assert!(folder(&h).join(n).exists(), "{n}");
        }
        assert!(!folder(&h).join(WORKING).exists() && !folder(&h).join("Done/bad").exists());
        let e = entries(&h);
        assert!(e.iter().any(|e| e.name == "bad.a" && e.state == State::NotDone && e.words == "It is bad."), "{e:?}");
        assert!(e.iter().any(|e| e.name == "notes.xyz" && e.words.contains(".xyz")) && e.iter().any(|e| e.state == State::Done && e.place == folder(&h).join("Done/one")));
        // The same name again: nothing is written over.
        put(&h, "one.a", "second");
        assert_eq!(run_kinds(&h, &TESTS), 1);
        assert_eq!((read(&h, "Done/one/one.a").as_deref(), read(&h, "Done/one (2)/one.a").as_deref()), (Some("hello"), Some("second")));
        clear(&h);
        assert!(entries(&h).is_empty() && read(&h, "Done/one/one.a").is_some());
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn what_is_missing_is_waited_for() {
        let h = home("wait");
        put(&h, "x.n", "hello");
        put(&h, "y.a", "later");
        assert_eq!(run_kinds(&h, &TESTS), 0);
        assert!(read(&h, "x.n").is_some() && read(&h, "y.a").is_some());
        assert_eq!(entries(&h).iter().filter(|e| e.state == State::Waiting).count(), 2);
        // Many tries later it is still there, and listed once.
        for _ in 0..6 {
            run_kinds(&h, &TESTS);
        }
        assert_eq!(entries(&h).len(), 2);
        fs::write(h.join("there"), "").unwrap();
        fs::remove_file(folder(&h).join("y.a")).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 1);
        assert!(read(&h, "Done/x/x.n").is_some());
        assert!(matches!(&entries(&h)[..], [e] if e.state == State::Done));
        // Off: nothing is touched. A job that is off isn't done either.
        put(&h, "z.a", "hello");
        switch(&h, false).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 0);
        switch(&h, true).unwrap();
        switch_kind(&h, "a", false).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 0);
        assert!(!kind_on(&h, "a") && read(&h, "Not done/z.a").is_some());
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn taking_it_out_stops_it_and_a_cut_off_job_starts_over() {
        let h = home("out");
        put(&h, "o.a", "out");
        assert_eq!(run_kinds(&h, &TESTS), 0);
        assert_eq!(fs::read_to_string(h.join("taken out")).unwrap(), "out");
        assert!(entries(&h).is_empty() && !folder(&h).join("Done/o").exists());
        // The computer went off in the middle: half of it is thrown away.
        put(&h, "p.a", "hello");
        put(&h, ".working/w1/p - copy.txt", "hal");
        change(&h, |b| b.begun.insert("p.a".into(), 1)).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 1);
        assert_eq!(read(&h, "Done/p/p - copy.txt").as_deref(), Some("hello"));
        // One that takes the program down each time isn't tried for ever.
        put(&h, "q.a", "hello");
        change(&h, |b| b.begun.insert("q.a".into(), 3)).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 0);
        assert_eq!(read(&h, "Not done/q.a").as_deref(), Some("hello"));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn a_file_still_being_written_is_waited_for() {
        use std::io::Write;
        let h = home("slow");
        let p = put(&h, "slow.a", "one ");
        let mut f = fs::OpenOptions::new().append(true).open(&p).unwrap();
        assert!(being_written(&p) && being_written(&folder(&h)));
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            f.write_all(b"two").unwrap();
        });
        assert_eq!(run_kinds(&h, &TESTS), 1);
        t.join().unwrap();
        assert_eq!(read(&h, "Done/slow/slow - copy.txt").as_deref(), Some("one two"));
        let r = fs::File::open(folder(&h).join("Done/slow/slow.a")).unwrap();
        assert!(!being_written(&folder(&h).join("Done/slow/slow.a")), "reading is fine");
        drop(r);
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn folders_go_whole_or_file_by_file() {
        let h = home("folders");
        put(&h, "Pile/one.a", "1");
        put(&h, "Pile/in/one.a", "2");
        put(&h, "Pile/bad.a", "bad");
        put(&h, "Pile/read me.txt", "x");
        put(&h, "Film/whole", "");
        put(&h, "Film/deep/one.a", "film");
        put(&h, "Nothing/x.y", "x");
        fs::create_dir_all(folder(&h).join("Empty")).unwrap();
        // A link leads out of the folder: what it points to wasn't put in.
        fs::write(h.join("secret.a"), "secret").unwrap();
        std::os::unix::fs::symlink(h.join("secret.a"), folder(&h).join("Pile/link.a")).unwrap();
        std::os::unix::fs::symlink(h.join("secret.a"), folder(&h).join("link.a")).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 2);
        for (f, t) in [("one.a", "1"), ("in/one.a", "2"), ("bad.a", "bad"), ("read me.txt", "x")] {
            assert_eq!(read(&h, &format!("Done/Pile/{f}")).as_deref(), Some(t));
        }
        let made: Vec<String> = ["one - copy.txt", "one - copy (2).txt"].iter().filter_map(|n| read(&h, &format!("Done/Pile/{n}"))).collect();
        assert_eq!(made.len(), 2, "two of one name both stay");
        assert!(!files_in(&folder(&h)).iter().any(|f| fs::read_to_string(f).is_ok_and(|t| t == "secret")));
        assert!(h.join("secret.a").exists() && folder(&h).join("Empty").exists());
        assert_eq!((read(&h, "Done/Film/One.a").as_deref(), read(&h, "Done/Film/made.txt").as_deref()), (Some("film"), Some("made")));
        assert!(!folder(&h).join("Done/Film/deep").exists() && read(&h, "Not done/Nothing/x.y").is_some());
        let e = entries(&h);
        assert!(e.iter().any(|e| e.name == "Pile" && e.words.starts_with("2 files done. Not done: bad.a: It is bad.")), "{e:?}");
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn new_names_stay_inside_the_finished_folder() {
        let h = home("names");
        put(&h, "raw.a", "name");
        assert_eq!(run_kinds(&h, &TESTS), 1);
        let to = entries(&h)[0].place.clone();
        assert_eq!(to, folder(&h).join("Done/Better .. name"));
        assert_eq!(fs::read_to_string(to.join("New/Name.a")).unwrap(), "name");
        assert!(!h.join("escaped").exists() && !folder(&h).join("escaped").exists() && !to.join("x").exists());
        assert_eq!((clean_name("../../x"), clean_name("a\nb/c"), clean_name("...")), ("x".into(), "a b c".into(), String::new()));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn a_very_long_name_is_done_too() {
        // 82 Japanese letters: 246 bytes, and a name may have 255.
        let h = home("long");
        let name = format!("{}.a", "\u{4f1a}".repeat(82));
        put(&h, &name, "hello");
        assert_eq!(run_kinds(&h, &TESTS), 1, "{:?}", entries(&h));
        let to = entries(&h)[0].place.clone();
        assert_eq!(fs::read_to_string(to.join(&name)).unwrap(), "hello", "its own name stays");
        assert_eq!(files_in(&to).len(), 2);
        // Once more: the next free name still fits.
        put(&h, &name, "hello");
        assert_eq!(run_kinds(&h, &TESTS), 1, "{:?}", entries(&h));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn a_damaged_list_leaves_the_folder_on() {
        let h = home("damaged");
        switch_kind(&h, "n", false).unwrap();
        put(&h, "one.a", "hello");
        assert_eq!(run_kinds(&h, &TESTS), 1);
        let t = fs::read_to_string(book_file(&h)).unwrap();
        fs::write(book_file(&h), &t[..t.rfind("\"place\"").unwrap()]).unwrap();
        assert!(is_on(&h) && !kind_on(&h, "n"), "{:?}", book(&h));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn half_a_download_that_stays_is_told() {
        let h = home("half");
        put(&h, "Pile/one.a", "1");
        put(&h, "Pile/two.a.part", "2");
        let (tx, rx) = std::sync::mpsc::channel();
        let there = h.clone();
        let t = std::thread::spawn(move || {
            let n = run_kinds(&there, &TESTS);
            let _ = tx.send(());
            n
        });
        // It ends by itself, says what it waits for, and is tried again later.
        assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok(), "it looks for ever");
        assert_eq!(t.join().unwrap(), 0);
        assert!(matches!(&entries(&h)[..], [e] if e.state == State::Waiting && e.words.contains("download")), "{:?}", entries(&h));
        fs::remove_file(folder(&h).join("Pile/two.a.part")).unwrap();
        assert_eq!(run_kinds(&h, &TESTS), 1);
        assert!(matches!(&entries(&h)[..], [e] if e.state == State::Done));
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn a_sound_file_fits_better_than_a_film() {
        let f = |n: &str| (NOTES.fits)(Path::new(n));
        assert!(f("a.MP3") > f("a.mkv") && f("a.mkv") > 0 && f("a.pdf") == 0);
        let mut ids: Vec<&str> = KINDS.iter().map(|k| k.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), KINDS.len());
    }
}
