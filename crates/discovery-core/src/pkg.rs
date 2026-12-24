//! One package change at a time (build 5.42).
//!
//! pacman refuses to start while another pacman holds its database lock
//! (db.lck), and fails with "unable to lock database". Several parts of
//! DiscoveryOS install packages (app set-up after installing, Android's
//! shared folders, mouse buttons, dev boxes), and the person may run pacman
//! by hand at the same moment. On 5.37 that made six apps fail on a fresh
//! desktop. Every package change Discovery makes now goes through here:
//!
//! - Discovery's own changes take turns (a lock file in /run).
//! - Before starting, it waits for any other pacman to finish.
//! - A db.lck with no pacman running at all is left over from a run that was
//!   stopped (a power cut, a killed process). It is removed, but only after
//!   no pacman has been seen for half a minute.
//! - If pacman still says the database is locked, it waits and tries again.

use crate::readonly::PACMAN_DB;
use crate::util::{self, Output, Result};
use std::path::{Path, PathBuf};
use std::time::Duration;

const TURN: &str = "/run/discovery/pacman-turn.lock";
/// How long to wait for another package change before giving up for now.
const WAIT_SECS: u64 = 30 * 60;
/// No pacman seen for this long: the lock file is left over.
const STALE_SECS: u64 = 30;
const POLL_SECS: u64 = 5;

pub fn db_lock() -> PathBuf {
    Path::new(PACMAN_DB).join("db.lck")
}

/// Whether a system package is installed, read from pacman's own list (one
/// folder per package, named name-version-release) without starting pacman
/// for it (5.50): asked each time Ground Control's Android page is drawn.
pub fn installed_in(db: &Path, name: &str) -> bool {
    let Ok(rd) = std::fs::read_dir(db.join("local")) else { return false };
    // The name is what stands before the last two dashes.
    rd.flatten().any(|e| e.file_name().to_string_lossy().rsplitn(3, '-').nth(2) == Some(name))
}

pub fn installed(name: &str) -> bool {
    // The USB session keeps the list in pacman's usual place.
    let db = [Path::new(PACMAN_DB), Path::new("/var/lib/pacman")].into_iter().find(|d| d.join("local").is_dir());
    db.is_some_and(|d| installed_in(d, name))
}

/// True when pacman says its database is locked by someone else.
pub fn is_lock_error(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("unable to lock database") || t.contains("could not lock database")
}

/// True when a process called pacman is running (in any root, so a pacman
/// inside an update being prepared counts too: better to wait than to guess).
pub fn pacman_running_in(proc_dir: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(proc_dir) else { return false };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .any(|e| std::fs::read_to_string(e.path().join("comm")).map(|c| c.trim() == "pacman").unwrap_or(false))
}

pub fn pacman_running() -> bool {
    pacman_running_in(Path::new("/proc"))
}

/// True while a package change is under way (for the health check, which
/// should not call files "writable" while one is running).
/// A lock file alone is not one (5.56): without a pacman it is left over
/// from a run that was stopped, and the files it "explained" as writable
/// would go unmentioned until the next restart.
pub fn busy() -> bool {
    pacman_running()
}

/// Wait until `lock` is free. Removes it when no pacman has run for
/// STALE_SECS. `running` is asked each round whether a pacman exists.
pub fn wait_free_with(lock: &Path, max: Duration, poll: Duration, stale_after: Duration, running: &dyn Fn() -> bool, say: &mut dyn FnMut(&str)) -> Result<()> {
    let start = std::time::Instant::now();
    let mut quiet_since: Option<std::time::Instant> = None;
    let mut told = false;
    while lock.exists() {
        if running() {
            quiet_since = None;
        } else {
            let since = *quiet_since.get_or_insert_with(std::time::Instant::now);
            if since.elapsed() >= stale_after {
                util::log(&format!("{} was left over from a package change that was stopped; removed it", lock.display()));
                let _ = std::fs::remove_file(lock);
                break;
            }
        }
        if start.elapsed() >= max {
            return Err("another app is still being installed. It is tried again by itself".into());
        }
        if !told {
            say("Waiting for another install to finish");
            told = true;
        }
        std::thread::sleep(poll);
    }
    Ok(())
}

pub fn wait_free(say: &mut dyn FnMut(&str)) -> Result<()> {
    wait_free_with(&db_lock(), Duration::from_secs(WAIT_SECS), Duration::from_secs(POLL_SECS), Duration::from_secs(STALE_SECS), &pacman_running, say)
}

/// Discovery's turn at changing packages, held while it lives.
pub struct Turn {
    _lock: Option<util::Lock>,
}

pub fn take_turn() -> Turn {
    // Without /run (tests, the installer) there is nobody to take turns with.
    Turn { _lock: util::Lock::take_wait(Path::new(TURN), WAIT_SECS).ok() }
}

/// True for an install that would find nothing: a computer fresh from the
/// installer has no package lists until something fetches them, and pacman
/// then says "target not found" for every name (5.149).
fn lists_missing(argv: &[&str], db: &Path) -> bool {
    let install = argv.first() == Some(&"pacman") && argv.get(1).is_some_and(|a| a.starts_with("-S") && !a.contains('y'));
    install && !std::fs::read_dir(db.join("sync")).is_ok_and(|rd| rd.flatten().any(|e| e.path().extension().is_some_and(|x| x == "db")))
}

fn fetch_lists(argv: &[&str]) {
    if lists_missing(argv, Path::new(PACMAN_DB)) {
        util::log("there are no package lists yet; fetching them first");
        let _ = util::run(&["pacman", "-Sy", "--noconfirm"]);
    }
}

/// Run pacman (captured output), taking turns, waiting for the lock and
/// trying again while the database is locked. Same result as util::run.
pub fn run(argv: &[&str]) -> Result<Output> {
    let _turn = take_turn();
    let mut tries = 0;
    loop {
        wait_free(&mut |m| util::log(m))?;
        fetch_lists(argv);
        let o = util::run(argv)?;
        tries += 1;
        if o.code == 0 || tries >= 6 || !is_lock_error(&format!("{}\n{}", o.err, o.out)) {
            return Ok(o);
        }
        util::log("pacman found its database locked; waiting and trying again");
        std::thread::sleep(Duration::from_secs(10));
    }
}

/// Like util::run_ok, for pacman.
pub fn run_ok(argv: &[&str]) -> Result<String> {
    let o = run(argv)?;
    if o.code != 0 {
        let detail = if o.err.trim().is_empty() { o.out.trim() } else { o.err.trim() };
        let tail: Vec<&str> = detail.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect();
        return Err(format!("'{}' failed (exit {}): {}", argv.join(" "), o.code, tail.join(" | ")).into());
    }
    Ok(o.out)
}

/// Like util::run_tty, for pacman in a terminal: waits for the lock first
/// and says so.
pub fn run_tty(argv: &[&str]) -> Result<i32> {
    let _turn = take_turn();
    wait_free(&mut |m| println!("{m}\u{2026}"))?;
    fetch_lists(argv);
    util::run_tty(argv, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_packages_are_read_from_pacmans_list() {
        let d = std::env::temp_dir().join(format!("discovery-pkgdb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for p in ["python-pyclip-0.7.0-5", "python-3.13.1-1", "wl-clipboard-1:2.2.1-2", "ALPM_DB_VERSION"] {
            std::fs::create_dir_all(d.join("local").join(p)).unwrap();
        }
        assert!(installed_in(&d, "python-pyclip") && installed_in(&d, "python") && installed_in(&d, "wl-clipboard"));
        assert!(!installed_in(&d, "python-py") && !installed_in(&d, "pyclip") && !installed_in(&d, "wl"));
        assert!(!installed_in(&d.join("missing"), "python"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_fresh_computer_fetches_the_lists_first() {
        let d = std::env::temp_dir().join(format!("discovery-pkglists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let install = ["pacman", "-S", "--noconfirm", "tree"];
        assert!(lists_missing(&install, &d));
        std::fs::create_dir_all(d.join("sync")).unwrap();
        assert!(lists_missing(&install, &d));
        assert!(!lists_missing(&["pacman", "-Sy", "tree"], &d) && !lists_missing(&["pacman", "-R", "tree"], &d));
        std::fs::write(d.join("sync/core.db"), "").unwrap();
        assert!(!lists_missing(&install, &d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn lock_errors_are_recognised() {
        assert!(is_lock_error("error: failed to synchronize all databases (unable to lock database)"));
        assert!(is_lock_error("error: could not lock database: File exists"));
        assert!(!is_lock_error("error: target not found: foo"));
    }

    #[test]
    fn a_left_over_lock_is_removed_only_when_no_pacman_runs() {
        let dir = std::env::temp_dir().join(format!("discovery-pkg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("db.lck");
        let ms = Duration::from_millis;
        // pacman is running: it waits and gives up, leaving the lock alone.
        std::fs::write(&lock, "").unwrap();
        assert!(wait_free_with(&lock, ms(60), ms(10), ms(20), &|| true, &mut |_| {}).is_err());
        assert!(lock.exists());
        // No pacman: the lock is old and goes.
        assert!(wait_free_with(&lock, ms(2000), ms(10), ms(20), &|| false, &mut |_| {}).is_ok());
        assert!(!lock.exists());
        // No lock: nothing to wait for.
        assert!(wait_free_with(&lock, ms(10), ms(10), ms(20), &|| true, &mut |_| {}).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_pacman_in_a_process_list() {
        let dir = std::env::temp_dir().join(format!("discovery-proc-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("12")).unwrap();
        std::fs::write(dir.join("12/comm"), "bash\n").unwrap();
        assert!(!pacman_running_in(&dir));
        std::fs::create_dir_all(dir.join("40")).unwrap();
        std::fs::write(dir.join("40/comm"), "pacman\n").unwrap();
        assert!(pacman_running_in(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
