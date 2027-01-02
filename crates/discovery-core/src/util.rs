//! Small shared helpers: errors, running commands, time, files, logging.

use std::ffi::CString;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

#[derive(Debug)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error(e.to_string())
    }
}
impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error(format!("bad JSON: {e}"))
    }
}
impl From<String> for Error {
    fn from(s: String) -> Self {
        Error(s)
    }
}
impl From<&str> for Error {
    fn from(s: &str) -> Self {
        Error(s.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[macro_export]
macro_rules! bail {
    ($($a:tt)*) => { return Err($crate::util::Error(format!($($a)*))) };
}

/// Adds a short explanation in front of an error.
pub trait Context<T> {
    fn ctx<S: Into<String>>(self, what: S) -> Result<T>;
}
impl<T, E: fmt::Display> Context<T> for std::result::Result<T, E> {
    fn ctx<S: Into<String>>(self, what: S) -> Result<T> {
        self.map_err(|e| Error(format!("{}: {}", what.into(), e)))
    }
}

// ---------------------------------------------------------------- logging

static LOG: Mutex<Option<File>> = Mutex::new(None);

/// Send detailed log lines to this file from now on.
pub fn log_to(path: &Path) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    set_aside_big_log(path, LOG_LIMIT);
    let f = OpenOptions::new().create(true).append(true).mode(0o640).open(path)?;
    // Like `log`: a lock left behind by a thread that stopped is still usable.
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    Ok(())
}

/// How big the log may grow. It was added to for ever (about a line every
/// ten minutes the computer is on, more with each update); from 5.56 a log
/// past this size becomes NAME.1, replacing the one before, and a new one
/// starts. A program still writing to the old one simply finishes there.
const LOG_LIMIT: u64 = 4 << 20;

fn set_aside_big_log(path: &Path, limit: u64) {
    if fs::metadata(path).map(|m| m.is_file() && m.len() > limit).unwrap_or(false) {
        let mut old = path.as_os_str().to_owned();
        old.push(".1");
        let _ = fs::rename(path, PathBuf::from(old));
    }
}

pub fn log(msg: &str) {
    if let Ok(mut g) = LOG.lock() {
        if let Some(f) = g.as_mut() {
            let _ = writeln!(f, "[{}] {}", fmt_time(now_unix(), "%Y-%m-%d %H:%M:%S", true), msg);
        } else if !msg.starts_with("run: ") && std::env::var_os("JOURNAL_STREAM").is_some() {
            // A background service without a log file of its own: the system's
            // log has it then. These lines used to go nowhere, and a fault at
            // every start went unnoticed for months (AppArmor, 5.46 to 5.178).
            eprintln!("{msg}");
        }
    }
}

// ---------------------------------------------------------------- commands

pub struct Output {
    pub code: i32,
    pub out: String,
    pub err: String,
}

/// The command as written in logs and error messages. Whatever follows the
/// word "password" (a Wi-Fi password given to nmcli) is never written out.
fn describe(argv: &[&str]) -> String {
    let mut out: Vec<&str> = Vec::with_capacity(argv.len());
    let mut hide = false;
    for a in argv {
        out.push(if hide { "[hidden]" } else { a });
        hide = matches!(*a, "password" | "--password" | "passphrase" | "--passphrase" | "802-11-wireless-security.psk");
    }
    out.join(" ")
}

/// Run a command and capture its output. Only fails if it cannot start.
pub fn run(argv: &[&str]) -> Result<Output> {
    run_env(argv, &[], None)
}

/// A program whose output is read, not shown, says it in English whatever
/// language the computer was set up in (5.54). Its messages are recognised
/// by their wording ("unable to lock database", "failed retrieving file",
/// pacman's progress lines); in German or Japanese none of that matched, so
/// an install that only had to wait its turn counted as failed and the
/// update screen's bar stood still. Only the wording changes: letters,
/// number formats and the languages that apps are installed in stay as the
/// person chose them.
pub fn plain_words(c: &mut Command) {
    // LC_ALL would win over LC_MESSAGES: hand its choice to LANG instead.
    if let Some(all) = std::env::var_os("LC_ALL").filter(|v| !v.is_empty()) {
        c.env_remove("LC_ALL").env("LANG", all);
    }
    c.env("LC_MESSAGES", "C").env_remove("LANGUAGE");
}

pub fn run_env(argv: &[&str], env: &[(&str, &str)], input: Option<&[u8]>) -> Result<Output> {
    if argv.is_empty() {
        bail!("empty command");
    }
    log(&format!("run: {}", describe(argv)));
    step(&format!("before {}", argv[0]));
    let mut c = Command::new(argv[0]);
    plain_words(&mut c);
    c.args(&argv[1..]).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
    for (k, v) in env {
        c.env(k, v);
    }
    let mut child = c.spawn().ctx(format!("could not start '{}'", argv[0]))?;
    if let Some(bytes) = input {
        if let Some(mut stdin) = child.stdin.take() {
            // A closed pipe just means the command did not want the input.
            let _ = stdin.write_all(bytes);
        }
    }
    let o = child.wait_with_output()?;
    step(&format!("after {}", describe(argv)));
    let out = Output {
        code: o.status.code().unwrap_or(-1),
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
    };
    if out.code != 0 {
        match out.err.trim() {
            // Said nothing: most often just its answer ("no, it is not running").
            "" => log(&format!("run: that gave {}", out.code)),
            err => log(&format!("'{}' gave {}: {err}", describe(argv), out.code)),
        }
    }
    Ok(out)
}

/// Run a command that must succeed; returns its standard output.
pub fn run_ok(argv: &[&str]) -> Result<String> {
    let o = run(argv)?;
    check(argv, o)
}

pub fn run_ok_env(argv: &[&str], env: &[(&str, &str)]) -> Result<String> {
    let o = run_env(argv, env, None)?;
    check(argv, o)
}

/// Run a command that must succeed, feeding it bytes on standard input.
pub fn run_ok_input(argv: &[&str], input: &[u8]) -> Result<String> {
    let o = run_env(argv, &[], Some(input))?;
    check(argv, o)
}

fn check(argv: &[&str], o: Output) -> Result<String> {
    if o.code != 0 {
        let detail = if o.err.trim().is_empty() { o.out.trim() } else { o.err.trim() };
        let last: Vec<&str> = detail.lines().rev().take(6).collect();
        let tail: Vec<&str> = last.into_iter().rev().collect();
        bail!("'{}' failed (exit {}): {}", describe(argv), o.code, tail.join(" | "));
    }
    Ok(o.out)
}

/// Every byte in the files under a folder, a few levels deep.
pub fn tree_bytes(p: &Path, depth: u32) -> u64 {
    let Ok(rd) = fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => tree_bytes(&e.path(), depth - 1),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// Run a program that downloads by itself and has no time limit of its own.
/// It must succeed, like `run_ok`. While it runs, the size of everything
/// under `watch` is looked at every `poll`; when that has not changed for
/// `quiet`, the program is stopped and the error says the download timed
/// out (5.53: such a program used to wait for ever on a connection that
/// went silent, and everything queued behind it waited too).
pub fn run_ok_while_moving(argv: &[&str], watch: &Path, quiet: std::time::Duration, poll: std::time::Duration) -> Result<()> {
    use std::io::Read;
    use std::process::Stdio;
    log(&format!("run (watched): {}", describe(argv)));
    let mut c = Command::new(argv[0]);
    plain_words(&mut c);
    let mut child = c.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| Error(format!("could not start '{}': {e}", argv[0])))?;
    // Read as it goes, so a talkative program never waits on a full pipe.
    let reader = |pipe: Option<Box<dyn Read + Send>>| {
        pipe.map(|mut p| {
            std::thread::spawn(move || {
                let mut s = Vec::new();
                let _ = p.read_to_end(&mut s);
                String::from_utf8_lossy(&s).into_owned()
            })
        })
    };
    let out = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let (mut last, mut since) = (tree_bytes(watch, 4), std::time::Instant::now());
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        std::thread::sleep(poll);
        let now = tree_bytes(watch, 4);
        if now != last {
            last = now;
            since = std::time::Instant::now();
        } else if since.elapsed() >= quiet {
            let _ = child.kill();
            let _ = child.wait();
            // Its helpers may still hold the pipes: what it said is not waited for.
            log(&format!("  stopped: nothing new under {} for {} s", watch.display(), quiet.as_secs()));
            bail!("'{}' stalled: its download timed out", describe(argv));
        }
    };
    let (out, err) = (out.and_then(|h| h.join().ok()).unwrap_or_default(), err.and_then(|h| h.join().ok()).unwrap_or_default());
    check(argv, Output { code: status.code().unwrap_or(-1), out, err }).map(|_| ())
}

/// Run a command attached to the terminal. Returns its exit code.
/// Inside Ground Control there is no terminal: what it says goes to the log.
pub fn run_tty(argv: &[&str], env: &[(&str, &str)]) -> Result<i32> {
    if crate::window::on() {
        let mut said: Vec<String> = Vec::new();
        let mut far = 0.0;
        let code = run_lines(argv, env, |l| {
            // Told once in a hundred, not for each of thousands of files.
            if let Some(f) = crate::window::counted(l).filter(|f| *f >= far + 0.01) {
                far = f;
                crate::window::within(f);
            }
            if !l.trim().is_empty() {
                said.push(l.trim().to_string());
            }
        })?;
        let from = if code == 0 { said.len().saturating_sub(3) } else { said.len().saturating_sub(40) };
        log(&format!("{} returned {code}: {}", argv[0], said[from..].join(" | ")));
        if code != 0 && crate::window::in_step() {
            // Under Details, for when it is the reason the whole did not work.
            println!("What {} said:", argv[0]);
            for l in &said[said.len().saturating_sub(12)..] {
                println!("  {l}");
            }
        }
        return Ok(code);
    }
    run_live(argv, env)
}

/// Run a command and hand over what it says (output and errors) line by line
/// as it says it. A line redrawn in place comes as one line each time.
pub fn run_lines(argv: &[&str], env: &[(&str, &str)], mut each: impl FnMut(&str)) -> Result<i32> {
    use std::io::Read;
    log(&format!("run (lines): {}", describe(argv)));
    let (mut from, to) = std::io::pipe().ctx("could not make a pipe")?;
    let mut child = {
        let mut c = Command::new(argv[0]);
        c.args(&argv[1..]).envs(env.iter().copied()).stdin(std::process::Stdio::null());
        c.stdout(to.try_clone().ctx("could not make a pipe")?).stderr(to);
        c.spawn().ctx(format!("could not start '{}'", argv[0]))?
        // The writing ends held here close with `c`, so reading ends when the command does.
    };
    let (mut line, mut buf) = (Vec::new(), [0u8; 4096]);
    while let Ok(n @ 1..) = from.read(&mut buf) {
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                each(&String::from_utf8_lossy(&line));
                line.clear();
            } else {
                line.push(b);
            }
        }
    }
    if !line.is_empty() {
        each(&String::from_utf8_lossy(&line));
    }
    Ok(child.wait().ctx(format!("could not wait for '{}'", argv[0]))?.code().unwrap_or(-1))
}

/// Run a command that speaks to whoever started this program directly.
pub fn run_live(argv: &[&str], env: &[(&str, &str)]) -> Result<i32> {
    log(&format!("run (terminal): {}", describe(argv)));
    let mut c = Command::new(argv[0]);
    c.args(&argv[1..]);
    for (k, v) in env {
        c.env(k, v);
    }
    step(&format!("before {}", describe(argv)));
    let st = c.status().ctx(format!("could not start '{}'", argv[0]))?;
    step(&format!("after {}", describe(argv)));
    Ok(st.code().unwrap_or(-1))
}

/// What a program says, line by line, up to its end. One letter that isn't
/// valid text (an old file's name) must not end the reading: the program
/// would stop at its next word, with nobody there to hear it.
pub fn lines_of(from: impl Read) -> impl Iterator<Item = String> {
    use std::io::BufRead;
    io::BufReader::new(from).split(b'\n').map_while(|l| l.ok()).map(|l| String::from_utf8_lossy(&l).trim_end_matches('\r').to_string())
}

/// All a program says, whatever letters are in it.
pub fn all_of(mut from: impl Read) -> String {
    let mut all = Vec::new();
    let _ = from.read_to_end(&mut all);
    String::from_utf8_lossy(&all).into_owned()
}

/// Start a program that then goes its own way (opening a link, a notice). It
/// is waited for on the side: without that, each one stays in the list of
/// processes until this program ends, and a window can be open for weeks.
pub fn let_go(c: &mut Command) -> Option<u32> {
    let mut child = c.spawn().ok()?;
    let id = child.id();
    std::thread::spawn(move || child.wait());
    Some(id)
}

/// Do work that may trip over something nobody thought of. None when it did:
/// that piece of work is lost, and the program carries on.
pub fn caught<T>(work: impl FnOnce() -> T) -> Option<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok()
}

/// Have a program end when the thread that starts it ends, also when this
/// program is killed: for one that only works for it, out of sight.
pub fn die_with_us(c: &mut Command) {
    use std::os::unix::process::CommandExt;
    let us = std::process::id() as i32;
    // SAFETY: only system calls that may be made between fork and exec.
    unsafe {
        c.pre_exec(move || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            // Gone already, before that was set.
            if libc::getppid() != us {
                libc::_exit(1);
            }
            Ok(())
        });
    }
}

/// A lock, whatever happened to whoever held it last: work that tripped with
/// it in hand must not keep everyone after it out.
pub fn held<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The same for work the main thread waits for: done on a thread of its own,
/// since a fault on the main one ends the program (`end_at_a_fault`).
pub fn caught_apart<T: Send>(work: impl FnOnce() -> T + Send) -> Option<T> {
    std::thread::scope(|s| s.spawn(work).join().ok())
}

/// End the program at a fault, with the record the crash catcher reads:
/// wherever it happens, or (`main_only`) only on the main thread, where the
/// window is. Work on other threads is then lost alone.
pub fn end_at_a_fault(main_only: bool) {
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        usual(info);
        if !main_only || std::thread::current().name() == Some("main") {
            std::process::abort();
        }
    }));
}

/// Copy a file over another so that a copy that fails (the drive is full, it
/// was pulled out) leaves what was there, and no half of the new one.
pub fn copy_over(src: &Path, dst: &Path) -> std::io::Result<()> {
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dst.with_file_name(format!(".copying-{}-{seq}.part", std::process::id()));
    // On the drive before it has its name: see copy_whole.
    let r = fs::copy(src, &tmp).and_then(|_| File::open(&tmp)?.sync_all()).and_then(|_| fs::rename(&tmp, dst));
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

pub fn have(program: &str) -> bool {
    if program.contains('/') {
        return Path::new(program).exists();
    }
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
        .unwrap_or(false)
}

/// Whether a service or timer is switched on to start by itself, read
/// straight from the folders systemd keeps that in (what `systemctl
/// is-enabled` answers with "enabled"), without starting a program to ask.
pub fn unit_enabled_in(root: &Path, unit: &str) -> bool {
    let dir = root.join("etc/systemd/system");
    // Masked (a link to /dev/null): never starts, whatever else is there.
    if fs::read_link(dir.join(unit)).map(|t| t == Path::new("/dev/null")).unwrap_or(false) {
        return false;
    }
    let Ok(rd) = fs::read_dir(&dir) else { return false };
    rd.flatten().any(|e| {
        let name = e.file_name();
        let name = name.to_string_lossy();
        (name.ends_with(".wants") || name.ends_with(".requires")) && fs::symlink_metadata(e.path().join(unit)).is_ok()
    })
}

pub fn unit_enabled(unit: &str) -> bool {
    unit_enabled_in(Path::new("/"), unit)
}

/// Whether a Flatpak app is installed, for everyone or for the account whose
/// home this is, read from Flatpak's own folders (asking `flatpak` takes a
/// good part of a second).
pub fn flatpak_app_installed(root: &Path, home: Option<&Path>, id: &str) -> bool {
    let at = |base: PathBuf| base.join("app").join(id).join("current").exists();
    at(root.join("var/lib/flatpak")) || home.is_some_and(|h| at(h.join(".local/share/flatpak")))
}

// ---------------------------------------------------------------- time

pub fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Was the time fetched from the internet since the computer started?
pub fn clock_checked() -> bool {
    Path::new("/run/systemd/timesync/synchronized").exists()
}

/// May things be thrown away for their age? A clock that woke up years ahead
/// (an empty clock battery) finds everything too old. `times` are those of
/// the things themselves.
pub fn may_age(now: i64, times: &[i64]) -> bool {
    use std::os::unix::fs::MetadataExt;
    // Touched only when the time was fetched.
    let known = fs::metadata("/var/lib/systemd/timesync/clock").ok().map(|m| m.mtime());
    may_age_when(now, times, clock_checked(), known)
}

/// `known`: when the time was last known to be right.
pub fn may_age_when(now: i64, times: &[i64], checked: bool, known: Option<i64>) -> bool {
    let near = |t: &i64| (now - t).abs() < 60 * 86_400;
    checked || known.as_ref().map_or_else(|| times.iter().any(near), near)
}

/// Milliseconds since 1970, for names that must not clash within a second.
pub fn now_unix_ms() -> u128 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}

/// strftime wrapper. `local` picks the computer's time zone, otherwise UTC.
pub fn fmt_time(unix: i64, format: &str, local: bool) -> String {
    let Ok(cfmt) = CString::new(format) else { return String::new() };
    let t: libc::time_t = unix as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let mut buf = [0u8; 128];
    // SAFETY: tm and buf are valid for the calls; strftime writes at most buf.len() bytes.
    let n = unsafe {
        if local {
            libc::localtime_r(&t, &mut tm);
        } else {
            libc::gmtime_r(&t, &mut tm);
        }
        libc::strftime(buf.as_mut_ptr() as *mut libc::c_char, buf.len(), cfmt.as_ptr(), &tm)
    };
    String::from_utf8_lossy(&buf[..n]).into_owned()
}

/// A calendar day, used for the package date a system is pinned to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl Day {
    pub fn from_unix(unix: i64) -> Day {
        Day::from_days(unix.div_euclid(86_400))
    }
    /// Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    pub fn from_days(z: i64) -> Day {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        Day { y: (if m <= 2 { y + 1 } else { y }) as i32, m, d }
    }
    pub fn to_days(self) -> i64 {
        let y = if self.m <= 2 { self.y as i64 - 1 } else { self.y as i64 };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400);
        let mp = if self.m > 2 { self.m as i64 - 3 } else { self.m as i64 + 9 };
        let doy = (153 * mp + 2) / 5 + self.d as i64 - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }
    pub fn minus(self, days: i64) -> Day {
        Day::from_days(self.to_days() - days)
    }
    /// "2026/12/03", the form the package archive uses in its addresses.
    pub fn slash(self) -> String {
        format!("{:04}/{:02}/{:02}", self.y, self.m, self.d)
    }
    pub fn dash(self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
    pub fn parse(s: &str) -> Option<Day> {
        let parts: Vec<&str> = s.trim().split(|c| c == '/' || c == '-').collect();
        if parts.len() != 3 {
            return None;
        }
        let y: i32 = parts[0].parse().ok()?;
        let m: u32 = parts[1].parse().ok()?;
        let d: u32 = parts[2].parse().ok()?;
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(2000..=2200).contains(&y) {
            return None;
        }
        let day = Day { y, m, d };
        // Reject dates like 31 February.
        if Day::from_days(day.to_days()) != day {
            return None;
        }
        Some(day)
    }
}

// ---------------------------------------------------------------- files

pub fn read_opt(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

static TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Write a file so that readers see either the old or the new content, never half.
pub fn write_atomic(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let dir = path.parent().ok_or_else(|| Error(format!("no parent for {}", path.display())))?;
    fs::create_dir_all(dir)?;
    // The process id and a counter: two threads of one program never share a name.
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(
        ".{}.tmp{}-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id(),
        seq
    ));
    let _ = fs::remove_file(&tmp);
    let res = (|| -> Result<()> {
        {
            let mut f = OpenOptions::new().create_new(true).write(true).mode(mode).open(&tmp)?;
            f.write_all(data)?;
            f.sync_all()?;
        }
        step(&format!("written, not in place: {}", path.display()));
        // The boot partition (FAT) has one fixed mode for every file and
        // answers "not permitted" to any other; that is not a failure.
        if let Err(e) = fs::set_permissions(&tmp, fs::Permissions::from_mode(mode)) {
            if e.raw_os_error() != Some(libc::EPERM) {
                return Err(e.into());
            }
        }
        fs::rename(&tmp, path).ctx(format!("could not replace {}", path.display()))?;
        step(&format!("in place, not settled: {}", path.display()));
        if on_fat(dir) {
            settle(path)?;
        }
        sync_dir(dir);
        step(&format!("saved {}", path.display()));
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    } else {
        drop_stale_tmp(dir, path, Path::new("/proc"));
    }
    res
}

/// A program stopped between writing its temporary copy and putting it in
/// place (a power cut, a kill) leaves ".NAME.tmpPID-N" behind, and nothing
/// ever removed those (5.56; stopping an update at 250 random moments left
/// four beside the update record). After a good write, the ones for the
/// same file whose program is gone are removed. One that belongs to a
/// program still running is its write in progress and is left alone.
fn drop_stale_tmp(dir: &Path, path: &Path, proc: &Path) {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return };
    let prefix = format!(".{name}.tmp");
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let file = e.file_name();
        let Some(rest) = file.to_str().and_then(|f| f.strip_prefix(&prefix)) else { continue };
        let Some((pid, seq)) = rest.split_once('-') else { continue };
        if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) || seq.is_empty() || !seq.bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        if !proc.join(pid).exists() {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Copy a big file onto a FAT partition safely: temp name, flush, then rename.
pub fn copy_flush_rename(src: &Path, dst: &Path) -> Result<()> {
    let dir = dst.parent().ok_or_else(|| Error("no parent".into()))?;
    fs::create_dir_all(dir)?;
    // A name of this program's own. With one shared name ("discovery.tmp"),
    // an update placing its image at the very moment a startup image
    // rebuilt by a package change was being placed (two programs, the same
    // folder) each removed and renamed the other's half-written copy: the
    // running version's startup entry could end up holding the other
    // version's image, and the computer would not start from it.
    let tmp = dir.join(startup_tmp_name(std::process::id()));
    let _ = fs::remove_file(&tmp);
    let res = (|| -> Result<()> {
        let mut input = File::open(src).ctx(format!("cannot read {}", src.display()))?;
        let mut out = File::create(&tmp).ctx(format!("cannot write {}", tmp.display()))?;
        io::copy(&mut input, &mut out).ctx("copy failed (is the boot partition full?)")?;
        step("startup image half copied");
        out.sync_all()?;
        drop(out);
        step("startup image copied under its temporary name");
        move_into_place(&tmp, dst)?;
        Ok(())
    })();
    if res.is_err() {
        // A copy that did not fit must not keep the room it took.
        let _ = fs::remove_file(&tmp);
    }
    sync_dir(dir);
    res
}

/// Give a file on the boot partition (FAT) its name, for good. A rename
/// there writes the new name first as an empty file; what it holds is filled
/// in when the file itself is written back, up to half a minute later, and
/// writing out the folder alone does not do that. A power cut in between
/// (right after a shutdown switched to an update, say) left a startup entry
/// with nothing in it, and the image's old name was gone.
pub fn move_into_place(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to)?;
    step(&format!("moved, not settled: {}", to.display()));
    settle(to)?;
    if let Some(dir) = to.parent() {
        sync_dir(dir);
    }
    Ok(())
}

fn settle(path: &Path) -> Result<()> {
    File::open(path).and_then(|f| f.sync_all()).ctx(format!("could not write {} to the drive", path.display()))?;
    step(&format!("settled: {}", path.display()));
    Ok(())
}

fn on_fat(dir: &Path) -> bool {
    let Ok(c) = CString::new(dir.as_os_str().as_bytes()) else { return false };
    // SAFETY: c is a valid C string and st is a valid out-pointer.
    unsafe {
        let mut st: libc::statfs = std::mem::zeroed();
        libc::statfs(c.as_ptr(), &mut st) == 0 && st.f_type as i64 == 0x4d44
    }
}

/// The name `copy_flush_rename` writes under before the file has its own.
pub fn startup_tmp_name(pid: u32) -> String {
    format!("discovery-{pid}.tmp")
}

/// True for a temporary name of `copy_flush_rename`, this build's or an
/// earlier one's ("discovery.tmp").
pub fn is_startup_tmp_name(name: &str) -> bool {
    name == "discovery.tmp"
        || name.strip_prefix("discovery-").and_then(|r| r.strip_suffix(".tmp")).is_some_and(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
}

/// A place where tests/power-cut.py stops a command, to see what a power cut
/// or a kill right there leaves behind. Only in builds made for testing, and
/// there only on a scratch drive (layout.rs): in a release this is nothing.
#[cfg(not(debug_assertions))]
#[inline(always)]
pub fn step(_what: &str) {}

#[cfg(debug_assertions)]
pub fn step(what: &str) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if !crate::layout::scratch_mode() {
        return;
    }
    let Some(steps) = std::env::var_os("DISCOVERY_CUT_LOG") else { return };
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(steps) {
        let _ = writeln!(f, "{n} {what}");
    }
    if std::env::var("DISCOVERY_CUT_AT").ok().and_then(|v| v.parse::<u32>().ok()) == Some(n) {
        // The test copies the drives as they are now, then ends this program.
        // SAFETY: raising a signal has no preconditions.
        unsafe { libc::raise(libc::SIGSTOP) };
    }
}

pub fn sync_dir(dir: &Path) {
    if let Ok(f) = File::open(dir) {
        let _ = f.sync_all();
    }
}

/// Copy a file to a new name so that it is there whole or not at all, also
/// after a power cut. A plain copy that is only renamed into place can come
/// back empty: its name is on the drive before what is in it.
pub fn copy_whole(src: &Path, dst: &Path) -> Result<()> {
    let dir = dst.parent().ok_or_else(|| Error(format!("no parent for {}", dst.display())))?;
    let seq = TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    // Beside the folder, not in it: what is in it may be listed meanwhile.
    let beside = dir.parent().unwrap_or(dir);
    let tmp = beside.join(format!(".copying.tmp{}-{seq}", std::process::id()));
    let res = (|| -> Result<()> {
        fs::copy(src, &tmp)?;
        File::open(&tmp)?.sync_all()?;
        // Something else may have taken the name during the copy: what is
        // there stays, even a link that leads nowhere.
        let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(|e| Error(e.to_string()));
        let (from, to) = (c(&tmp)?, c(dst)?);
        // SAFETY: both are valid strings that outlive the call.
        if unsafe { libc::renameat2(libc::AT_FDCWD, from.as_ptr(), libc::AT_FDCWD, to.as_ptr(), libc::RENAME_NOREPLACE) } != 0 {
            let e = io::Error::last_os_error();
            // Some drives (Windows ones, network ones) don't know that way: looked at by hand.
            if !matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP)) || fs::symlink_metadata(dst).is_ok() {
                return Err(e.into());
            }
            fs::rename(&tmp, dst)?;
        }
        sync_dir(dir);
        Ok(())
    })();
    if res.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    drop_stale_tmp(beside, &beside.join("copying"), Path::new("/proc"));
    res
}

/// Wait until everything written so far is on the drives. After a long
/// download this can be gigabytes that a power cut would still take.
pub fn settle_all() {
    // SAFETY: takes nothing, returns nothing.
    unsafe { libc::sync() }
}

/// The same, for the one drive that `p` is on.
pub fn settle_on(p: &Path) {
    use std::os::fd::AsRawFd;
    if let Ok(f) = File::open(p) {
        // SAFETY: the descriptor is open for as long as `f` is.
        unsafe { libc::syncfs(f.as_raw_fd()) };
    }
}

pub fn same_bytes(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (fs::metadata(a), fs::metadata(b)) else { return false };
    if ma.len() != mb.len() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (File::open(a), File::open(b)) else { return false };
    let mut ba = vec![0u8; 64 * 1024];
    let mut bb = vec![0u8; 64 * 1024];
    loop {
        let na = match read_full(&mut fa, &mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let nb = match read_full(&mut fb, &mut bb) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na != nb || ba[..na] != bb[..nb] {
            return false;
        }
        if na == 0 {
            return true;
        }
    }
}

fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = f.read(&mut buf[filled..])?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

/// What `download_carrying_on` is told when the server is only having a bad
/// moment (it answered 408, 429 or 5xx): the part is kept and it is asked
/// again, instead of taking it for a "no".
const SERVER_BUSY: i32 = 1022;

/// curl's exit code for `download_carrying_on`, with a server that is only
/// busy told apart from one that says no (both are 22). `said`: curl's words
/// ("... The requested URL returned error: 503").
pub fn curl_code(code: i32, said: &str) -> i32 {
    let status = said.rsplit_once("returned error: ").and_then(|(_, r)| r.split(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok());
    if code == 22 && status.is_some_and(|s| matches!(s, 408 | 429) || (500..600).contains(&s)) {
        return SERVER_BUSY;
    }
    code
}

/// Keep a download going until the file is whole (5.50). `once` runs one
/// `curl -C -` (which carries on from what `dest` already holds) and gives
/// its exit code (through `curl_code`); this runs it again, after
/// `pause_secs`, for as long as each run brings more of the file. Offline
/// from the start, it stops after two runs that brought nothing (say so
/// soon). A download that was under way waits about two and a half minutes
/// for the connection to come back: Wi-Fi needs a moment after the computer
/// slept or changed networks (5.148; two tries were over before it did).
/// curl's own --retry is not used for this: it throws away what the run had
/// fetched and starts that over.
/// 22 (the server said no) and 33/36 (it cannot carry on from the middle):
/// with `restart_ok`, the part is dropped and fetched once from the start;
/// otherwise the part is kept and the code given back.
/// Returns 0 when the file is whole, else curl's last exit code.
pub fn download_carrying_on(dest: &Path, pause_secs: u64, restart_ok: bool, mut once: impl FnMut() -> Result<i32>) -> Result<i32> {
    let size = || fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
    let (mut idle, mut from_start, mut under_way, mut last) = (0, false, false, 0);
    for _ in 0..200 {
        let before = size();
        last = once()?;
        if last == 0 {
            return Ok(0);
        }
        // Nothing can be written there (a full drive): waiting doesn't help.
        if last == 23 {
            return Ok(last);
        }
        if matches!(last, 22 | 33 | 36) {
            if !restart_ok || before == 0 || from_start {
                return Ok(last);
            }
            let _ = fs::remove_file(dest);
            from_start = true;
            continue;
        }
        idle = if size() > before { 0 } else { idle + 1 };
        under_way |= idle == 0;
        // Short pauses, so that Stop is noticed soon.
        let pause = if idle > 0 && pause_secs > 0 { pause_secs.max(5) } else { pause_secs };
        if idle >= if under_way { (150 / pause.max(5)).max(2) } else { 2 } {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(pause));
    }
    Ok(if last == SERVER_BUSY { 22 } else { last })
}

/// Keeps the computer from falling asleep by itself while something long is
/// going on, for as long as this is held (5.148). The lock belongs to a small
/// helper that ends with this program, however it ends, so it can never be
/// left behind. Without systemd-inhibit it does nothing.
pub struct KeepAwake(Option<std::process::Child>);

impl KeepAwake {
    pub fn new(who: &str, why: &str) -> KeepAwake {
        if cfg!(test) {
            return KeepAwake(None);
        }
        Self::with("systemd-inhibit", who, why)
    }

    fn with(program: &str, who: &str, why: &str) -> KeepAwake {
        use std::process::{Command, Stdio};
        // `cat` waits for its input to close, which happens when this program ends.
        let child = Command::new(program)
            .args(["--what=idle:sleep", &format!("--who={who}"), &format!("--why={why}"), "cat"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        KeepAwake(child.ok())
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            // Its input closes, `cat` ends and the lock goes with it.
            drop(c.stdin.take());
            std::thread::spawn(move || c.wait());
        }
    }
}

/// The computer's memory in bytes (0: it can't be read).
pub fn ram_bytes() -> u64 {
    read_opt(Path::new("/proc/meminfo")).and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())).unwrap_or(0) << 10
}

/// Free bytes available to root on the filesystem holding `path`.
pub fn free_bytes(path: &Path) -> Result<u64> {
    let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| Error("bad path".into()))?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid C string and st is a valid out-pointer.
    let r = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if r != 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(st.f_bfree as u64 * st.f_frsize as u64)
}

/// Room left for ordinary programs and the size of the filesystem holding
/// `path`, in bytes: what `df` prints as "avail" and "size", asked of the
/// system directly instead of starting df.
pub fn avail_and_total(path: &Path) -> Option<(u64, u64)> {
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: c is a valid C string and st is a valid out-pointer.
    let r = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    let total = st.f_blocks as u64 * st.f_frsize as u64;
    (r == 0 && total > 0).then(|| (st.f_bavail as u64 * st.f_frsize as u64, total))
}

pub fn is_root() -> bool {
    // SAFETY: geteuid has no preconditions.
    unsafe { libc::geteuid() == 0 }
}

/// This account's own folder for short-lived files (locks, request bodies):
/// XDG_RUNTIME_DIR, else /run/user/UID, when it is this account's and only
/// it may enter; else ~/.local/state/discovery/run, made so. Never the shared
/// /tmp, where another account could put a file of the same name first and
/// hold the lock or read what is written (5.84).
pub fn runtime_dir() -> PathBuf {
    // SAFETY: geteuid has no preconditions.
    let me = unsafe { libc::geteuid() };
    let private = |d: &Path| fs::metadata(d).map(|m| m.is_dir() && m.uid() == me && m.mode() & 0o077 == 0).unwrap_or(false);
    let mut tries: Vec<PathBuf> = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).into_iter().collect();
    tries.push(PathBuf::from(format!("/run/user/{me}")));
    if let Some(d) = tries.into_iter().find(|d| private(d)) {
        return d;
    }
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("/run/user/{me}")));
    let d = home.join(".local/state/discovery/run");
    let _ = fs::create_dir_all(&d);
    let _ = fs::set_permissions(&d, fs::Permissions::from_mode(0o700));
    d
}

/// Whose files a folder holds, for root working in it (5.84): its owner, or
/// None when root must not work there at all (a folder of root's that others
/// may write to, such as a shared scratch folder).
pub fn folder_owner(dir: &Path) -> Option<(u32, u32)> {
    let m = fs::metadata(dir).ok()?;
    if m.uid() == 0 && m.mode() & 0o022 != 0 {
        return None;
    }
    Some((m.uid(), m.gid()))
}

/// While this lives, this thread opens, creates, renames and removes files
/// with the rights of another user (Linux's file-system user), so root
/// working in a folder someone owns cannot be led by a link they left there
/// into files only root may change (5.84). New files belong to that user.
/// Programs started meanwhile run as root as usual: start them with
/// `as_user_argv`. Does nothing unless running as root for another user.
pub struct AsUser {
    before: Option<(u32, u32)>,
}

impl AsUser {
    /// Fails, changing nothing, if the rights could not be taken on.
    pub fn enter(uid: u32, gid: u32) -> Result<AsUser> {
        if !is_root() || uid == 0 {
            return Ok(AsUser { before: None });
        }
        // SAFETY: setfsgid/setfsuid only change this thread's file-system ids.
        // Each answers the earlier id; asking twice confirms the change took.
        let (g0, u0) = unsafe { (libc::setfsgid(gid), libc::setfsuid(uid)) };
        let (g1, u1) = unsafe { (libc::setfsgid(gid), libc::setfsuid(uid)) };
        let guard = AsUser { before: Some((u0 as u32, g0 as u32)) };
        if g1 as u32 != gid || u1 as u32 != uid {
            drop(guard);
            return Err(Error(format!("could not take on user {uid}'s file rights")));
        }
        Ok(guard)
    }
}

impl Drop for AsUser {
    fn drop(&mut self) {
        if let Some((u, g)) = self.before {
            // SAFETY: as in enter.
            unsafe {
                libc::setfsuid(u);
                libc::setfsgid(g);
            }
        }
    }
}

/// `argv` started as user `uid` (group `gid`, no other groups) when running
/// as root, through setpriv; unchanged otherwise.
pub fn as_user_argv(uid: u32, gid: u32, argv: &[&str]) -> Vec<String> {
    let mut v = Vec::new();
    if is_root() && uid != 0 {
        v.extend(["setpriv".to_string(), format!("--reuid={uid}"), format!("--regid={gid}"), "--clear-groups".to_string(), "--".to_string()]);
    }
    v.extend(argv.iter().map(|s| s.to_string()));
    v
}

pub fn is_mountpoint(path: &Path) -> bool {
    let Some(parent) = path.parent() else { return false };
    let a = match fs::metadata(path) {
        Ok(a) => a,
        // A mount whose program has died (bindfs, sshfs) is still there, but
        // can't be looked into; the folder around it can.
        Err(e) => return e.raw_os_error() == Some(libc::ENOTCONN) && fs::metadata(parent).is_ok(),
    };
    match fs::metadata(parent) {
        Ok(b) => a.dev() != b.dev() || a.ino() == b.ino(),
        Err(_) => false,
    }
}

pub fn human_size(bytes: u64) -> String {
    const GB: f64 = 1_000_000_000.0;
    let b = bytes as f64;
    if b >= 1000.0 * GB {
        let tb = b / (1000.0 * GB);
        if (tb - tb.round()).abs() < 0.05 { format!("{:.0} TB", tb) } else { format!("{:.1} TB", tb) }
    } else if b >= GB {
        format!("{:.0} GB", b / GB)
    } else {
        format!("{:.0} MB", b / 1_000_000.0)
    }
}

/// A lock file that keeps two Discovery tools from changing the system at once.
pub struct Lock {
    _file: File,
}

impl Lock {
    pub fn take(path: &Path) -> Result<Lock> {
        if let Some(d) = path.parent() {
            fs::create_dir_all(d)?;
        }
        // Private to the administrator: anyone who could open it could hold it.
        let f = OpenOptions::new().create(true).write(true).truncate(false).mode(0o600).open(path)?;
        if is_root() {
            let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
        }
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is valid for the lifetime of `f`.
        let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if r != 0 {
            bail!("another DiscoveryOS task is already running. Try again when it has finished.");
        }
        Ok(Lock { _file: f })
    }

    /// Like `take`, but waits up to `secs` seconds for the other holder.
    pub fn take_wait(path: &Path, secs: u64) -> Result<Lock> {
        let mut waited = 0;
        loop {
            match Self::take(path) {
                Ok(l) => return Ok(l),
                Err(e) if waited >= secs * 10 => return Err(e),
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    waited += 1;
                }
            }
        }
    }
}

/// Closing the file isn't enough: a program just being started by another
/// thread has the file too for a moment, and would go on holding the lock.
impl Drop for Lock {
    fn drop(&mut self) {
        use std::os::fd::AsRawFd;
        // SAFETY: the descriptor is valid until `_file` goes, after this.
        unsafe { libc::flock(self._file.as_raw_fd(), libc::LOCK_UN) };
    }
}

/// While one of these is held, Ctrl-C and a closed terminal window stop the
/// programs this one has started (a long copy), not this one itself: it
/// lives on to finish what must not be left half-done, such as unmounting a
/// drive and locking it again. Programs started meanwhile are stopped by
/// Ctrl-C as always (a handler is not handed on to them).
pub struct Unstopped {
    before: [libc::sighandler_t; 2],
}

const STOPS: [libc::c_int; 2] = [libc::SIGINT, libc::SIGHUP];

/// Whether a stop arrived while one was held.
static TOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

impl Unstopped {
    /// A stop came since the last `hold`. Some programs end on one with an
    /// ordinary failure, which this tells apart from a real one.
    pub fn told() -> bool {
        TOLD.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn hold() -> Unstopped {
        extern "C" fn carry_on(_: libc::c_int) {
            TOLD.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        TOLD.store(false, std::sync::atomic::Ordering::SeqCst);
        let mut before = [libc::SIG_DFL; 2];
        for (n, sig) in STOPS.iter().enumerate() {
            // SAFETY: a handler that only sets an atomic is safe whenever it runs.
            before[n] = unsafe { libc::signal(*sig, carry_on as extern "C" fn(libc::c_int) as libc::sighandler_t) };
            // Told to pay no heed already (nohup): that stays, for the
            // programs started from here too.
            if before[n] == libc::SIG_IGN {
                // SAFETY: puts back what was there a moment ago.
                unsafe { libc::signal(*sig, libc::SIG_IGN) };
            }
        }
        Unstopped { before }
    }
}

impl Drop for Unstopped {
    fn drop(&mut self) {
        for (n, sig) in STOPS.iter().enumerate() {
            if self.before[n] != libc::SIG_ERR {
                // SAFETY: puts back what was there before `hold`.
                unsafe { libc::signal(*sig, self.before[n]) };
            }
        }
    }
}

/// True when some program holds the lock on this lock file right now. Only
/// looks (in the kernel's list of locks); it never takes the lock itself, so
/// asking can't get in the way of a task that is just starting.
pub fn lock_held(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(m) = fs::metadata(path) else { return false };
    let Ok(list) = fs::read_to_string("/proc/locks") else { return false };
    lock_listed(&list, libc::major(m.dev()) as u64, libc::minor(m.dev()) as u64, m.ino())
}

/// One line of /proc/locks: "3: FLOCK  ADVISORY  WRITE 1234 00:1a:1056 0 EOF"
/// (who, then device and file number in hex:hex:decimal).
fn lock_listed(list: &str, major: u64, minor: u64, ino: u64) -> bool {
    list.lines().any(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let Some(at) = f.iter().position(|w| *w == "FLOCK") else { return false };
        let Some(id) = f.get(at + 4) else { return false };
        let p: Vec<&str> = id.split(':').collect();
        p.len() == 3 && u64::from_str_radix(p[0], 16).ok() == Some(major) && u64::from_str_radix(p[1], 16).ok() == Some(minor) && p[2].parse::<u64>().ok() == Some(ino)
    })
}

pub fn path_str(p: &Path) -> &str {
    p.to_str().unwrap_or("")
}

pub fn join(base: &Path, rel: &str) -> PathBuf {
    base.join(rel.trim_start_matches('/'))
}

/// What is left after the power goes, on a drive of the test's own.
#[cfg(test)]
pub(crate) mod power {
    use super::*;

    struct Open<'a>(&'a Path);
    impl Drop for Open<'_> {
        fn drop(&mut self) {
            let _ = run(&["umount", path_str(self.0)]);
        }
    }

    /// `before` is settled, then `work` is done, and something unrelated is
    /// put on the drive for good, which takes the new names along. Then the
    /// power goes, and `after` looks at what is there. Needs root, and is
    /// left out where no drive can be made.
    pub fn cut(name: &str, before: impl FnOnce(&Path), work: impl FnOnce(&Path), after: impl FnOnce(&Path)) {
        let d = std::env::temp_dir().join(format!("dl-power-{name}-{}", std::process::id()));
        let (img, left, m) = (d.join("drive"), d.join("drive-after"), d.join("m"));
        fs::create_dir_all(&m).unwrap();
        File::create(&img).unwrap().set_len(64 << 20).unwrap();
        let ok = |a: &[&str]| run(a).is_ok_and(|o| o.code == 0);
        let mount = |i: &Path| ok(&["mount", "-o", "loop", path_str(i), path_str(&m)]);
        if !is_root() || !ok(&["mkfs.ext4", "-q", path_str(&img)]) || !mount(&img) {
            eprintln!("no drive can be made here: not tested");
            let _ = fs::remove_dir_all(&d);
            return;
        }
        {
            let _open = Open(&m);
            before(&m);
            settle_on(&m);
            work(&m);
            write_atomic(&m.join("unrelated"), b"x", 0o644).unwrap();
            fs::copy(&img, &left).unwrap();
        }
        assert!(mount(&left));
        {
            let _open = Open(&m);
            after(&m);
        }
        fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn one_odd_letter_does_not_end_the_reading() {
        let said = b"one\r\nt\xe9xt.pdf\nthree";
        assert_eq!(lines_of(&said[..]).collect::<Vec<_>>(), ["one", "t\u{fffd}xt.pdf", "three"]);
        assert!(all_of(&said[..]).ends_with("three"));
    }

    #[test]
    fn a_lock_let_go_is_free_at_once() {
        let f = std::env::temp_dir().join(format!("discovery-lock-{}", std::process::id()));
        let one = Lock::take(&f).unwrap();
        // As a program has it between being split off and started.
        let copy = one._file.try_clone().unwrap();
        assert!(Lock::take(&f).is_err());
        drop(one);
        assert!(Lock::take(&f).is_ok());
        drop(copy);
        let _ = fs::remove_file(f);
    }

    #[test]
    fn a_program_let_go_leaves_nothing_behind() {
        let id = let_go(&mut Command::new("true")).unwrap();
        let there = Path::new("/proc").join(id.to_string());
        for _ in 0..100 {
            if !there.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("it is still in the list: {}", fs::read_to_string(there.join("stat")).unwrap_or_default());
    }

    #[test]
    fn a_copy_that_fails_leaves_the_old_file() {
        let d = std::env::temp_dir().join(format!("discovery-copy-over-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let to = d.join("report.pdf");
        fs::write(&to, "the old one").unwrap();
        // It opens, and can't be read: as from a drive that is failing.
        assert!(copy_over(Path::new("/proc/self/mem"), &to).is_err());
        assert_eq!(fs::read_to_string(&to).unwrap(), "the old one");
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1, "no half copy stays");
        fs::write(d.join("new"), "the new one").unwrap();
        copy_over(&d.join("new"), &to).unwrap();
        assert_eq!(fs::read_to_string(&to).unwrap(), "the new one");
        let _ = fs::remove_dir_all(&d);
    }

    /// Local AI's window and the phone's service go on when one answer trips.
    /// That needs a build that lets a fault be caught.
    #[test]
    fn a_fault_in_one_piece_of_work_can_be_caught() {
        let all = include_str!("../../../Cargo.toml");
        assert!(!all.lines().any(|l| l.split('#').next().unwrap_or("").replace(' ', "") == "panic=\"abort\""), "every fault ends the whole program");
        assert_eq!(caught(|| 1), Some(1));
        assert_eq!(caught(|| -> u8 { panic!("a test") }), None);
        assert_eq!(caught_apart(|| 1), Some(1));
        assert_eq!(caught_apart(|| -> u8 { panic!("a test") }), None);
    }

    #[test]
    fn the_log_starts_afresh_once_it_is_big() {
        let dir = std::env::temp_dir().join(format!("discovery-log-cap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (log, before) = (dir.join("discovery.log"), dir.join("discovery.log.1"));
        set_aside_big_log(&log, 100);
        assert!(!log.exists() && !before.exists(), "no log yet: nothing to do");
        fs::write(&log, vec![b'a'; 100]).unwrap();
        set_aside_big_log(&log, 100);
        assert!(log.is_file() && !before.exists(), "a log within the limit is added to");
        fs::write(&log, vec![b'b'; 101]).unwrap();
        fs::write(&before, b"the one before").unwrap();
        set_aside_big_log(&log, 100);
        assert!(!log.exists(), "a big one makes way for a new one");
        assert_eq!(fs::read(&before).unwrap(), vec![b'b'; 101], "and is kept, in place of the one before");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_startup_image_copy_uses_a_name_of_its_own_and_leaves_nothing_behind() {
        let d = std::env::temp_dir().join(format!("discovery-ukicopy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("esp")).unwrap();
        let (src, esp) = (d.join("image"), d.join("esp"));
        fs::write(&src, b"startup image").unwrap();
        // Two programs copying at once never share a temporary name.
        assert_ne!(startup_tmp_name(100), startup_tmp_name(101));
        assert!(is_startup_tmp_name(&startup_tmp_name(100)) && is_startup_tmp_name("discovery.tmp"));
        assert!(!is_startup_tmp_name("discovery-20261101.090000.efi") && !is_startup_tmp_name("discovery-.tmp") && !is_startup_tmp_name("discovery-x.tmp"));
        // Another program's copy in progress is left alone.
        let theirs = esp.join(startup_tmp_name(std::process::id() + 1));
        fs::write(&theirs, b"half of another image").unwrap();
        copy_flush_rename(&src, &esp.join("a.efi")).unwrap();
        assert_eq!(fs::read(esp.join("a.efi")).unwrap(), b"startup image");
        assert_eq!(fs::read(&theirs).unwrap(), b"half of another image");
        // A copy that cannot be put in place (here: a folder is in the way) is removed.
        fs::create_dir_all(esp.join("b.efi/inner")).unwrap();
        assert!(copy_flush_rename(&src, &esp.join("b.efi")).is_err());
        let mut left: Vec<String> = fs::read_dir(&esp).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, vec!["a.efi".to_string(), "b.efi".to_string(), startup_tmp_name(std::process::id() + 1)]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn temporary_copies_left_by_a_stopped_program_are_removed() {
        let d = std::env::temp_dir().join(format!("discovery-staletmp-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let proc = d.join("proc");
        fs::create_dir_all(proc.join("4242")).unwrap();
        let f = d.join("state.json");
        for left in [".state.json.tmp999999-3", ".state.json.tmp4242-0", ".state.json.tmpx-1", ".other.json.tmp999999-0", "state.json.tmp999999-0"] {
            fs::write(d.join(left), "half").unwrap();
        }
        drop_stale_tmp(&d, &f, &proc);
        let mut names: Vec<String> = fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n != "proc").collect();
        names.sort();
        // Gone: the one whose program (999999) no longer runs. Kept: a running
        // program's, another file's, and names that are not ours.
        assert_eq!(names, [".other.json.tmp999999-0", ".state.json.tmp4242-0", ".state.json.tmpx-1", "state.json.tmp999999-0"]);
        // And a real write tidies up after itself.
        fs::write(d.join(".state.json.tmp4294967295-9"), "half").unwrap();
        write_atomic(&f, b"{}", 0o644).unwrap();
        assert!(!d.join(".state.json.tmp4294967295-9").exists());
        assert_eq!(fs::read_to_string(&f).unwrap(), "{}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn programs_that_are_read_speak_english() {
        let mut c = Command::new("true");
        plain_words(&mut c);
        let set: Vec<(String, Option<String>)> = c.get_envs().map(|(k, v)| (k.to_string_lossy().into_owned(), v.map(|v| v.to_string_lossy().into_owned()))).collect();
        assert!(set.contains(&("LC_MESSAGES".to_string(), Some("C".to_string()))), "{set:?}");
        // LANGUAGE would win over LC_MESSAGES for the wording.
        assert!(set.contains(&("LANGUAGE".to_string(), None)), "{set:?}");
        // The rest of the language choice (letters, app languages) stays.
        if std::env::var_os("LC_ALL").is_none() {
            assert!(!set.iter().any(|(k, _)| k == "LANG"), "{set:?}");
        }
        // And it reaches programs started through run().
        let o = run(&["sh", "-c", "printf '%s|%s' \"$LC_MESSAGES\" \"${LANGUAGE-unset}\""]).unwrap();
        assert_eq!(o.out, "C|unset");
    }

    /// True once `gone` says so, looked at for up to five seconds. A program
    /// that another test starts at this very instant holds a copy of every
    /// open file, a lock among them, for the moment until it takes over; a
    /// lock just let go can therefore still be listed for that moment (this
    /// failed one run in some dozens on GitHub, 2026-12-10).
    pub(crate) fn gone_soon(gone: impl Fn() -> bool) -> bool {
        (0..500).any(|_| {
            let yes = gone();
            if !yes {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            yes
        })
    }

    #[test]
    fn ctrl_c_is_outlived_only_while_asked() {
        use std::os::unix::process::ExitStatusExt as _;
        // SAFETY: only reads what Ctrl-C does now, and puts it straight back.
        let now = || unsafe {
            let h = libc::signal(libc::SIGINT, libc::SIG_DFL);
            libc::signal(libc::SIGINT, h);
            h
        };
        let usual = now();
        {
            let _stay = Unstopped::hold();
            if usual != libc::SIG_IGN {
                assert_ne!(now(), usual);
                // SAFETY: sends this program the signals Ctrl-C and a closed window send.
                unsafe {
                    libc::raise(libc::SIGINT);
                    libc::raise(libc::SIGHUP);
                    libc::raise(libc::SIGINT); // a second Ctrl-C, from someone in a hurry
                }
                // Still here. A program started meanwhile is stopped as always.
                let st = Command::new("sh").args(["-c", "kill -INT $$; sleep 5"]).status().unwrap();
                assert_eq!(st.signal(), Some(libc::SIGINT), "{st:?}");
            }
        }
        assert_eq!(now(), usual, "and afterwards everything is as it was");
    }

    #[test]
    fn a_held_lock_is_seen_without_taking_it() {
        let list = "1: POSIX  ADVISORY  WRITE 812 00:1a:977 0 EOF\n2: FLOCK  ADVISORY  WRITE 4411 00:1a:1056 0 EOF\n3: OFDLCK ADVISORY  READ -1 00:06:1028 0 EOF\n";
        assert!(lock_listed(list, 0, 0x1a, 1056));
        assert!(!lock_listed(list, 0, 0x1a, 977), "another kind of lock on another file");
        assert!(!lock_listed(list, 0, 0x1b, 1056), "the same number on another drive");
        // For real, where the kernel shows its list (it does on any Linux).
        let path = std::env::temp_dir().join(format!("discovery-held-{}.lock", std::process::id()));
        assert!(!lock_held(&path), "no such file");
        let lock = Lock::take(&path).unwrap();
        // (Some layered file systems in build containers number their files
        // differently in that list; there only the made-up list above counts.
        // The real lock files are in /run, a plain memory file system.)
        if lock_held(&path) {
            drop(lock);
            assert!(gone_soon(|| !lock_held(&path)));
        }
        let _ = fs::remove_file(&path);
    }

    #[test]
    fn a_download_that_goes_silent_is_stopped() {
        use std::time::{Duration, Instant};
        let dir = std::env::temp_dir().join(format!("discovery-moving-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("cache")).unwrap();
        let (quiet, poll) = (Duration::from_millis(400), Duration::from_millis(50));
        // Writes nothing: stopped after the quiet time, long before it would end.
        let began = Instant::now();
        let e = run_ok_while_moving(&["sh", "-c", "sleep 30"], &dir, quiet, poll).unwrap_err().to_string();
        assert!(e.contains("timed out"), "{e}");
        assert!(began.elapsed() < Duration::from_secs(10));
        // Keeps writing, then ends well: left alone.
        let f = dir.join("cache/file");
        let script = format!("for i in 1 2 3 4 5 6 7 8; do echo more >> '{}'; sleep 0.1; done", f.display());
        // (A generous quiet time here: a busy test machine must not make this one fail.)
        run_ok_while_moving(&["sh", "-c", &script], &dir, Duration::from_secs(20), poll).unwrap();
        assert_eq!(tree_bytes(&dir, 4), 40);
        // Ends badly by itself: its own words come back, as with run_ok.
        // (It ends at once; the long quiet time only keeps a busy test machine from stopping it first.)
        let e = run_ok_while_moving(&["sh", "-c", "echo no such image >&2; exit 3"], &dir, Duration::from_secs(20), poll).unwrap_err().to_string();
        assert!(e.contains("exit 3") && e.contains("no such image"), "{e}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_download_carries_on_until_it_is_whole() {
        let f = std::env::temp_dir().join(format!("discovery-dl-{}", std::process::id()));
        let _ = fs::remove_file(&f);
        let add = |n: usize| {
            use std::io::Write;
            fs::OpenOptions::new().create(true).append(true).open(&f).unwrap().write_all(&vec![7u8; n]).unwrap();
        };
        // Three runs that each bring some, then the rest: four runs, whole file.
        let mut runs = 0;
        let code = download_carrying_on(&f, 0, false, || {
            runs += 1;
            add(10);
            Ok(if runs < 4 { 18 } else { 0 })
        })
        .unwrap();
        assert_eq!((code, runs, fs::metadata(&f).unwrap().len()), (0, 4, 40));
        // Offline: two runs that bring nothing, and that is the answer. The part stays.
        let mut runs = 0;
        assert_eq!(download_carrying_on(&f, 0, false, || { runs += 1; Ok(6) }).unwrap(), 6);
        assert_eq!((runs, fs::metadata(&f).unwrap().len()), (2, 40));
        // The server says no: a big part is kept (a mirror having a bad day)…
        let mut runs = 0;
        assert_eq!(download_carrying_on(&f, 0, false, || { runs += 1; Ok(22) }).unwrap(), 22);
        assert!(runs == 1 && f.exists());
        // …and where starting over is cheap, it is fetched once from the start.
        let mut runs = 0;
        let code = download_carrying_on(&f, 0, true, || {
            runs += 1;
            if runs == 1 { return Ok(33); }
            add(5);
            Ok(0)
        })
        .unwrap();
        assert_eq!((code, runs, fs::metadata(&f).unwrap().len()), (0, 2, 5));
        // Under way, then the connection is gone for a while (just woken from
        // sleep): it waits, and carries on when it is back…
        let _ = fs::remove_file(&f);
        let mut runs = 0;
        let code = download_carrying_on(&f, 0, false, || {
            runs += 1;
            if runs == 1 || runs == 15 { add(10); }
            Ok(if runs < 15 { 6 } else { 0 })
        })
        .unwrap();
        assert_eq!((code, runs, fs::metadata(&f).unwrap().len()), (0, 15, 20));
        // …but not for ever.
        let mut runs = 0;
        let code = download_carrying_on(&f, 0, false, || {
            runs += 1;
            if runs == 1 { add(10); }
            Ok(6)
        })
        .unwrap();
        assert_eq!((code, runs), (6, 31));
        // A full drive doesn't get emptier by waiting: said at once.
        let mut runs = 0;
        let code = download_carrying_on(&f, 0, true, || {
            runs += 1;
            if runs == 1 { add(10); }
            Ok(23)
        })
        .unwrap();
        assert_eq!((code, runs), (23, 1));
        // A server having a bad moment: asked again, with what is there kept.
        let mut runs = 0;
        let code = download_carrying_on(&f, 0, true, || {
            runs += 1;
            add(10);
            Ok(if runs == 1 { curl_code(22, "curl: (22) The requested URL returned error: 503") } else { 0 })
        })
        .unwrap();
        assert_eq!((code, runs, fs::metadata(&f).unwrap().len()), (0, 2, 60));
        // Busy both times: curl's own code comes back.
        assert_eq!(download_carrying_on(&f, 0, true, || Ok(curl_code(22, "returned error: 429"))).unwrap(), 22);
        assert!(f.exists());
        assert_eq!((curl_code(22, "returned error: 404"), curl_code(22, ""), curl_code(6, "returned error: 503")), (22, 22, 6));
        let _ = fs::remove_file(&f);
    }

    #[test]
    fn keeping_awake_ends_with_its_holder() {
        // A stand-in that marks its start and its end, like systemd-inhibit would.
        let d = std::env::temp_dir().join(format!("discovery-awake-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let p = d.join("inhibit");
        fs::write(&p, format!("#!/bin/sh\n: > '{0}/on'\nfor last; do :; done\n\"$last\"\n: > '{0}/off'\n", d.display())).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        let soon = |f: &str| (0..100).any(|_| d.join(f).exists() || { std::thread::sleep(std::time::Duration::from_millis(50)); false });
        let k = KeepAwake::with(path_str(&p), "Test", "a test");
        assert!(soon("on") && !d.join("off").exists());
        drop(k);
        assert!(soon("off"));
        drop(KeepAwake::with("/nonexistent/inhibit", "Test", "a test"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn room_left_is_what_df_says() {
        let dir = std::env::temp_dir();
        let (avail, total) = avail_and_total(&dir).expect("the temp folder is on a filesystem");
        assert!(total > 0 && avail <= total);
        assert!(avail_and_total(Path::new("/nonexistent/discovery-test")).is_none());
        let Ok(o) = run(&["df", "--output=avail,size", "-B1", path_str(&dir)]) else { return };
        let n: Vec<u64> = o.out.lines().nth(1).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if n.len() == 2 {
            assert_eq!(total, n[1], "the same size df prints");
            // Other programs write meanwhile: within 64 MB of df's answer.
            assert!(avail.abs_diff(n[0]) < (64 << 20), "{avail} against df's {}", n[0]);
        }
    }

    #[test]
    fn enabled_units_and_installed_apps_are_read_from_their_folders() {
        let r = std::env::temp_dir().join(format!("discovery-units-{}", std::process::id()));
        let _ = fs::remove_dir_all(&r);
        let sys = r.join("etc/systemd/system");
        fs::create_dir_all(sys.join("timers.target.wants")).unwrap();
        fs::create_dir_all(sys.join("multi-user.target.wants")).unwrap();
        assert!(!unit_enabled_in(&r, "discovery-auto-update.timer"));
        std::os::unix::fs::symlink("/usr/lib/systemd/system/discovery-auto-update.timer", sys.join("timers.target.wants/discovery-auto-update.timer")).unwrap();
        std::os::unix::fs::symlink("/usr/lib/systemd/system/scx_loader.service", sys.join("multi-user.target.wants/scx_loader.service")).unwrap();
        assert!(unit_enabled_in(&r, "discovery-auto-update.timer"));
        assert!(unit_enabled_in(&r, "scx_loader.service"));
        assert!(!unit_enabled_in(&r, "discovery-home-snapshot.timer"));
        // Masked wins over a link that was left behind.
        std::os::unix::fs::symlink("/dev/null", sys.join("scx_loader.service")).unwrap();
        assert!(!unit_enabled_in(&r, "scx_loader.service"));
        assert!(!unit_enabled_in(&r.join("nowhere"), "x.service"));

        let home = r.join("home/al");
        assert!(!flatpak_app_installed(&r, Some(&home), "com.rustdesk.RustDesk"));
        fs::create_dir_all(home.join(".local/share/flatpak/app/com.rustdesk.RustDesk/current")).unwrap();
        assert!(flatpak_app_installed(&r, Some(&home), "com.rustdesk.RustDesk"));
        assert!(!flatpak_app_installed(&r, None, "com.rustdesk.RustDesk"));
        fs::create_dir_all(r.join("var/lib/flatpak/app/org.example.App/current")).unwrap();
        assert!(flatpak_app_installed(&r, None, "org.example.App"));
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn day_round_trip() {
        let d = Day { y: 2026, m: 12, d: 3 };
        assert_eq!(Day::from_days(d.to_days()), d);
        assert_eq!(d.minus(3), Day { y: 2026, m: 11, d: 30 });
        assert_eq!(Day { y: 2027, m: 1, d: 2 }.minus(3), Day { y: 2026, m: 12, d: 30 });
        assert_eq!(Day { y: 2028, m: 3, d: 1 }.minus(1), Day { y: 2028, m: 2, d: 29 });
        assert_eq!(Day::from_unix(0), Day { y: 1970, m: 1, d: 1 });
        assert_eq!(Day::from_unix(1_796_256_000), Day { y: 2026, m: 12, d: 3 });
    }

    #[test]
    fn day_parse() {
        assert_eq!(Day::parse("2026/11/30"), Some(Day { y: 2026, m: 11, d: 30 }));
        assert_eq!(Day::parse("2026-02-30"), None);
        assert_eq!(Day::parse("yesterday"), None);
        assert!(Day::parse("2026/11/30").unwrap() < Day::parse("2026/12/01").unwrap());
        assert_eq!(Day { y: 2026, m: 1, d: 5 }.slash(), "2026/01/05");
    }

    #[test]
    fn passwords_stay_out_of_logs() {
        assert_eq!(describe(&["nmcli", "device", "wifi", "connect", "Home", "password", "hunter22"]), "nmcli device wifi connect Home password [hidden]");
        assert_eq!(describe(&["ls", "-l"]), "ls -l");
    }

    #[test]
    fn atomic_writes_leave_no_temp_files() {
        let d = std::env::temp_dir().join(format!("discovery-atomic-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        write_atomic(&d.join("a"), b"one", 0o644).unwrap();
        fs::write(d.with_file_name(".copying.tmp4294967295-1"), "half").unwrap();
        copy_whole(&d.join("a"), &d.join("c")).unwrap();
        assert_eq!(fs::read(d.join("c")).unwrap(), b"one");
        assert!(copy_whole(&d.join("none"), &d.join("e")).is_err() && !d.join("e").exists());
        assert!(!d.with_file_name(".copying.tmp4294967295-1").exists(), "a copy cut short is cleared away");
        fs::remove_file(d.join("c")).unwrap();
        write_atomic(&d.join("a"), b"two", 0o600).unwrap();
        assert_eq!(fs::read_to_string(d.join("a")).unwrap(), "two");
        assert_eq!(fs::metadata(d.join("a")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(&d).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn whole_copy_does_not_clobber_a_name_taken_in_the_meantime() {
        let d = std::env::temp_dir().join(format!("discovery-copy-conflict-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let src = d.join("source");
        let dst = d.join("attachment");
        fs::write(&src, b"new copy").unwrap();
        // The name was free when a caller picked it, but another operation
        // has put its own contents there by the time this copy is published.
        assert!(!dst.exists());
        fs::write(&dst, b"first copy").unwrap();
        assert!(copy_whole(&src, &dst).is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"first copy");
        assert_eq!(fs::read(&src).unwrap(), b"new copy");
        // A dangling link also occupies a name, despite Path::exists().
        let link = d.join("link");
        std::os::unix::fs::symlink(d.join("missing"), &link).unwrap();
        assert!(copy_whole(&src, &link).is_err());
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        // Copy into a genuinely free name still works.
        fs::remove_file(&dst).unwrap();
        copy_whole(&src, &dst).unwrap();
        assert_eq!(fs::read(&dst).unwrap(), b"new copy");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(1_000_204_886_016), "1 TB");
        assert_eq!(human_size(4_000_787_030_016), "4 TB");
        assert_eq!(human_size(500_107_862_016), "500 GB");
        assert_eq!(human_size(31_914_983_424), "32 GB");
        assert_eq!(human_size(2_000_398_934_016), "2 TB");
    }

    #[test]
    fn a_helper_out_of_sight_ends_with_who_started_it() {
        let run = |with: bool| {
            std::thread::spawn(move || {
                let mut c = Command::new("sleep");
                c.arg("20");
                if with {
                    die_with_us(&mut c);
                }
                c.spawn().unwrap()
            })
            .join()
            .unwrap()
        };
        let (mut a, mut b) = (run(true), run(false));
        let t = std::time::Instant::now();
        while matches!(a.try_wait(), Ok(None)) && t.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (gone, stays) = (a.try_wait().unwrap().is_some(), b.try_wait().unwrap().is_none());
        let _ = (a.kill(), b.kill(), a.wait(), b.wait());
        assert!(gone && stays);
    }

    #[test]
    fn a_copy_is_whole_after_a_power_cut() {
        power::cut(
            "copy",
            |m| fs::write(m.join("photo"), vec![b'a'; 90_000]).unwrap(),
            |m| copy_over(&m.join("photo"), &m.join("copy")).unwrap(),
            |m| assert!(!m.join("copy").exists() || fs::metadata(m.join("copy")).unwrap().len() == 90_000),
        );
    }
}
