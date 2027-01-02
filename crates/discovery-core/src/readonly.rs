//! Read-only system files (build 5).
//!
//! The running version's own files are mounted read-only, so a script, an
//! installer or a mistyped command cannot quietly change them. Settings in
//! /etc stay writable (a writable bind mount of /etc onto itself), so does the
//! package database in /usr/lib/discovery/pacman (build 5.5), and /var,
//! /home and /root are separate and writable as always.
//!
//! Only two things unlock the system, each for as long as it needs:
//! - `discovery` commands that run as administrator (and take an undo copy
//!   first where they change packages), and
//! - pacman, through two hooks: one unlocks after the undo copy is taken,
//!   one locks again when the change has finished.
//!
//! Only the mount point's own flag changes (`remount,bind`), never the file
//! system's, so the other parts of the drive are never affected. If locking
//! ever fails, the system simply stays writable (as before build 5) and the
//! health check says so.
//!
//! The startup partition (build 5.28) is protected the same way: once a
//! start has been recorded as good it is read-only too, so a stray `rm` or a
//! script cannot remove what the computer starts from. The same two things
//! unlock it, and it stays open for as long as the firmware updater (fwupd)
//! runs, so firmware updates work as before.
//!
//! Off switch: the file /etc/discovery/read-write (`discovery read-only off`).

use crate::util::{self, Result};
use std::fs::{self, OpenOptions};
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

const OFF_SWITCH: &str = "etc/discovery/read-write";
const UNTIL_RESTART: &str = "/run/discovery/read-write-until-restart";
const HOLDERS: &str = "/run/discovery/read-write.lock";
/// Where the installer moves the package database (/var/lib/pacman links here).
pub const PACMAN_DB: &str = "/usr/lib/discovery/pacman";

static HELD_HERE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True when this very program unlocked the files for itself (a health check
/// run from inside a fix should not report its own unlock as a problem).
pub fn held_here() -> bool {
    HELD_HERE.load(std::sync::atomic::Ordering::Relaxed)
}

fn root() -> PathBuf {
    std::env::var_os("DISCOVERY_ROOT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Read-only applies to installed systems (not the USB session), unless switched off.
pub fn wanted() -> bool {
    let r = root();
    r.join("etc/discovery/version").is_file() && !r.join(OFF_SWITCH).exists()
}

/// Inside an update being prepared or the installer, nothing here applies.
fn elsewhere() -> bool {
    std::env::var_os("DISCOVERY_STAGING").is_some() || std::env::var_os("DISCOVERY_INSTALLING").is_some() || crate::layout::scratch_mode()
}

/// The mount options of a mount point, from /proc/self/mountinfo.
pub fn mount_opts(mountinfo: &str, at: &str) -> Option<String> {
    // id parent major:minor root mountpoint options ... ; the last match wins (the top mount).
    mountinfo
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            (f.len() > 5 && f[4] == at).then(|| f[5].to_string())
        })
        .last()
}

fn is_ro(at: &str) -> Option<bool> {
    let info = fs::read_to_string("/proc/self/mountinfo").ok()?;
    mount_opts(&info, at).map(|o| o.split(',').any(|x| x == "ro"))
}

pub fn root_is_ro() -> bool {
    is_ro("/").unwrap_or(false)
}

pub fn unlocked_until_restart() -> bool {
    Path::new(UNTIL_RESTART).exists()
}

fn remount_at(at: &str, ro: bool) -> Result<()> {
    util::run_ok(&["mount", "-o", if ro { "remount,bind,ro" } else { "remount,bind,rw" }, at]).map(|_| ())
}

fn remount(ro: bool) -> Result<()> {
    remount_at("/", ro)
}

// ---------------------------------------------------------------- startup partition

/// Set once this start has been recorded (see `settle_esp`). Before that the
/// boot loader's own services still write to the startup partition.
const ESP_SETTLED: &str = "/run/discovery/startup-partition-settled";

fn esp() -> PathBuf {
    crate::layout::Layout::from_env().esp
}

pub fn esp_is_ro() -> bool {
    is_ro(util::path_str(&esp())).unwrap_or(false)
}

/// Services that need the startup partition writable for as long as they
/// run leave a marker here (the firmware updater, through a drop-in for
/// fwupd.service). /run is emptied at every start.
const ESP_HOLDS: &str = "/run/discovery/startup-partition-holds";

fn hold_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn esp_holders() -> Vec<String> {
    esp_holders_in(Path::new(ESP_HOLDS), Path::new("/proc"))
}

/// The holds in `dir`. A hold that names the process it belongs to (see
/// `hold_esp_while_running`) ends with that process: one left behind by a
/// command that was closed or crashed is removed here, so the startup
/// partition does not stay open until the next restart (build 5.48).
pub fn esp_holders_in(dir: &Path, proc: &Path) -> Vec<String> {
    let mut v = Vec::new();
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let owner = fs::read_to_string(e.path()).ok().and_then(|t| t.trim().parse::<u32>().ok());
        if let Some(pid) = owner {
            if !proc.join(pid.to_string()).exists() {
                let _ = fs::remove_file(e.path());
                continue;
            }
        }
        v.push(e.file_name().to_string_lossy().to_string());
    }
    v.sort();
    v
}

/// Keep the startup partition writable until `release_esp(name)`.
pub fn hold_esp(name: &str) -> Result<()> {
    hold_esp_as(name, b"")
}

/// The same, for a hold that belongs to the command now running: if that
/// command ends without releasing it, the hold ends with it.
pub fn hold_esp_while_running(name: &str) -> Result<()> {
    hold_esp_as(name, std::process::id().to_string().as_bytes())
}

fn hold_esp_as(name: &str, owner: &[u8]) -> Result<()> {
    if !hold_name_ok(name) {
        crate::bail!("'{name}' is not a usable name");
    }
    if elsewhere() {
        return Ok(());
    }
    fs::create_dir_all(ESP_HOLDS)?;
    // Shared with `relock_inner`, which holds this lock while it locks the
    // partition and looks at the holds again once it has it: a lock-again at
    // the same instant either sees this hold, or finishes first and is undone
    // by the unlock below. (Without it, the partition could be locked under
    // the firmware updater.)
    let guard = open_holders().ok();
    if let Some(f) = &guard {
        // SAFETY: the descriptor is valid for the lifetime of `f`.
        unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH) };
    }
    fs::write(Path::new(ESP_HOLDS).join(name), owner)?;
    unlock_esp();
    Ok(())
}

pub fn release_esp(name: &str) {
    if hold_name_ok(name) {
        let _ = fs::remove_file(Path::new(ESP_HOLDS).join(name));
    }
    relock();
}

/// True while the boot loader is still counting attempts for the running
/// version ("discovery-ID+2-1.efi"): marking the start as good renames that
/// file, so the startup partition must stay writable until then.
fn esp_counting() -> bool {
    let Ok(booted) = crate::deploy::booted_id() else {
        return false;
    };
    let l = crate::layout::Layout::from_env();
    crate::deploy::entries(&l).iter().any(|e| e.id == booted && e.tries_left.is_some())
}

/// May the startup partition be locked right now?
fn esp_lockable() -> bool {
    Path::new(ESP_SETTLED).exists() && esp_holders().is_empty() && util::is_mountpoint(&esp()) && !esp_counting()
}

/// Lock the startup partition (the mount point's own flag only, as for "/").
fn lock_esp() -> Result<()> {
    let esp = esp();
    if !util::is_mountpoint(&esp) || esp_is_ro() {
        return Ok(());
    }
    remount_at(util::path_str(&esp), true)
}

fn unlock_esp() {
    if esp_is_ro() {
        if let Err(e) = remount_at(util::path_str(&esp()), false) {
            util::log(&format!("read-only: could not unlock the startup partition: {e}"));
        }
    }
}

/// Run once per start, after the start has been recorded as good and the
/// boot loader's own services have finished: from here on the startup
/// partition is locked whenever nothing of Discovery's is writing to it.
pub fn settle_esp() {
    if elsewhere() {
        return;
    }
    let _ = fs::create_dir_all("/run/discovery");
    let _ = fs::write(ESP_SETTLED, b"");
    relock();
}

/// pacman refuses to start a change on a read-only mount before its hooks can
/// unlock it, so its own space check is turned off (Discovery checks instead).
/// Returns the new text when the file needs changing.
pub fn without_checkspace(conf: &str) -> Option<String> {
    let mut changed = false;
    let out: Vec<String> = conf
        .lines()
        .map(|l| {
            if l.trim() == "CheckSpace" {
                changed = true;
                "#CheckSpace  # DiscoveryOS: off while system files are read-only; Discovery checks the space itself".to_string()
            } else {
                l.to_string()
            }
        })
        .collect();
    changed.then(|| out.join("\n") + "\n")
}

/// At least this much must be free before a package change starts.
const MIN_FREE: u64 = 1 << 30;

/// Before pacman changes anything: enough space, then unlock.
pub fn unlock_for_pacman() -> Result<()> {
    if elsewhere() {
        return Ok(());
    }
    if let Ok(free) = util::free_bytes(Path::new("/")) {
        if free < MIN_FREE {
            crate::bail!("less than 1 GB is free on the system drive ({}), so nothing was changed. Ground Control \u{203a} Fix a problem \u{203a} Free up space makes room", util::human_size(free));
        }
    }
    unlock()
}

/// Remove pacman's lock file when no pacman is running. True when one was removed.
pub fn clear_stale_package_lock(lock: &Path, pacman_running: bool) -> bool {
    if pacman_running || !lock.exists() {
        return false;
    }
    let gone = fs::remove_file(lock).is_ok();
    if gone {
        util::log(&format!("{} was left over from a package change that was stopped; removed it at startup", lock.display()));
    }
    gone
}

/// At startup: keep /etc writable, then make the rest of the system read-only.
pub fn at_boot() -> Result<()> {
    if elsewhere() {
        return Ok(());
    }
    // A package lock found at startup was left by a pacman that a power cut
    // or a frozen computer stopped: nothing can be holding it this early.
    // Cleared here (5.56), so the next `pacman` typed by hand does not stop
    // at "unable to lock database" and ask for a file to be deleted.
    clear_stale_package_lock(&root().join(PACMAN_DB.trim_start_matches('/')).join("db.lck"), crate::pkg::pacman_running());
    if !wanted() {
        return Ok(());
    }
    let conf = root().join("etc/pacman.conf");
    if let Some(new) = util::read_opt(&conf).and_then(|c| without_checkspace(&c)) {
        util::write_atomic(&conf, new.as_bytes(), 0o644)?;
    }
    // (A bind mount on the same drive has the same device, so ask mountinfo.)
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    if mount_opts(&info, "/etc").is_none() {
        util::run_ok(&["mount", "--bind", "/etc", "/etc"])?;
    }
    util::run_ok(&["mount", "-o", "remount,bind,rw", "/etc"])?;
    if is_ro("/etc") != Some(false) {
        crate::bail!("/etc could not be kept writable, so the system stays writable");
    }
    // The package database lives in the version itself. pacman locks it and
    // refreshes its package lists before any hook can unlock, so it stays
    // writable too (like /etc), or plain pacman would fail on its lock file.
    let db = root().join(PACMAN_DB.trim_start_matches('/'));
    if db.is_dir() {
        if mount_opts(&info, PACMAN_DB).is_none() {
            util::run_ok(&["mount", "--bind", PACMAN_DB, PACMAN_DB])?;
        }
        util::run_ok(&["mount", "-o", "remount,bind,rw", PACMAN_DB])?;
        if is_ro(PACMAN_DB) != Some(false) {
            crate::bail!("the package database could not be kept writable, so the system stays writable");
        }
    }
    remount(true)
}

/// Unlock without holding it open (pacman's hook: the lock hook runs after).
pub fn unlock() -> Result<()> {
    if elsewhere() {
        return Ok(());
    }
    unlock_esp();
    if !root_is_ro() {
        return Ok(());
    }
    remount(false)
}

/// Lock again, unless someone is still working, it was unlocked until the
/// next restart, or it is switched off. Never fails loudly: a system that
/// stays writable works as before.
pub fn relock() {
    relock_inner(Relock::All);
}

/// The last pacman hook of all (after the Secure Boot signing hook, which
/// writes to the startup partition): lock the startup partition again.
pub fn relock_esp_after_pacman() {
    relock_inner(Relock::EspFromPacman);
}

#[derive(Clone, Copy, PartialEq)]
enum Relock {
    All,
    RootFromPacman,
    EspFromPacman,
}

/// pacman's own lock hook. pacman still holds its database lock while its
/// hooks run, so the check that makes other callers wait for pacman is
/// skipped here (before 5.15 it made this hook do nothing, and the files
/// stayed writable after every pacman run by hand).
pub fn relock_after_pacman() {
    relock_inner(Relock::RootFromPacman);
}

fn open_holders() -> std::io::Result<fs::File> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let f = OpenOptions::new().create(true).write(true).truncate(false).mode(0o600).open(HOLDERS)?;
    // Private to the administrator: anyone able to open it could hold the
    // system files unlocked.
    let _ = fs::set_permissions(HOLDERS, fs::Permissions::from_mode(0o600));
    Ok(f)
}

fn relock_inner(how: Relock) {
    if elsewhere() || !wanted() || unlocked_until_restart() {
        return;
    }
    let root_open = how != Relock::EspFromPacman && !root_is_ro();
    let esp_open = how != Relock::RootFromPacman && !esp_is_ro() && esp_lockable();
    if !root_open && !esp_open {
        return;
    }
    // A package change run by hand holds pacman's lock (its unlock hook holds
    // nothing open); its own lock hooks lock again when it is done.
    // (A lock file with no pacman running is left over from one that was
    // stopped: it holds nothing open. Before 5.56 it kept the files writable
    // after every Discovery command until the next restart.)
    if how == Relock::All && Path::new(PACMAN_DB).join("db.lck").exists() && crate::pkg::pacman_running() {
        return;
    }
    let Ok(f) = open_holders() else {
        return;
    };
    // SAFETY: the descriptor is valid for the lifetime of `f`.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return; // another Discovery task still needs it unlocked
    }
    // Looked at again now that nobody else can change it (see `hold_esp_as`).
    let esp_open = esp_open && esp_lockable();
    if root_open {
        if let Err(e) = remount(true) {
            util::log(&format!("read-only: could not lock the system files again ({e}); they stay writable until the next restart"));
        }
    }
    if esp_open {
        if let Err(e) = lock_esp() {
            util::log(&format!("read-only: could not lock the startup partition ({e}); it stays writable"));
        }
    }
}

/// Keeps the system files writable while it lives (a Discovery command that
/// runs as administrator), then locks them again.
pub struct Unlocked {
    _hold: Option<fs::File>,
}

impl Unlocked {
    pub fn take() -> Unlocked {
        if elsewhere() || !util::is_root() {
            return Unlocked { _hold: None };
        }
        let _ = fs::create_dir_all("/run/discovery");
        let hold = open_holders().ok();
        if let Some(f) = &hold {
            // SAFETY: the descriptor is valid for the lifetime of `f`.
            unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_SH) };
        }
        HELD_HERE.store(true, std::sync::atomic::Ordering::Relaxed);
        if root_is_ro() {
            if let Err(e) = remount(false) {
                util::log(&format!("read-only: could not unlock the system files: {e}"));
            }
        }
        unlock_esp();
        Unlocked { _hold: hold }
    }
}

impl Drop for Unlocked {
    fn drop(&mut self) {
        if let Some(f) = self._hold.take() {
            HELD_HERE.store(false, std::sync::atomic::Ordering::Relaxed);
            drop(f); // lets go of the shared hold first
            relock();
        }
    }
}

/// `discovery read-only unlock`: writable until the next restart.
pub fn unlock_until_restart() -> Result<()> {
    let _ = fs::create_dir_all("/run/discovery");
    fs::write(UNTIL_RESTART, b"")?;
    unlock()
}

/// Turn the feature on or off for good (takes effect now).
pub fn set(on: bool) -> Result<()> {
    let switch = root().join(OFF_SWITCH);
    if on {
        let _ = fs::remove_file(&switch);
        let _ = fs::remove_file(UNTIL_RESTART);
        at_boot()?;
        relock();
        Ok(())
    } else {
        util::write_atomic(&switch, b"# DiscoveryOS: system files stay writable (discovery read-only on undoes this).\n", 0o644)?;
        unlock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_lock_left_at_startup_is_cleared() {
        let d = std::env::temp_dir().join(format!("discovery-dblck-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let lock = d.join("db.lck");
        assert!(!clear_stale_package_lock(&lock, false)); // none there
        fs::write(&lock, "").unwrap();
        assert!(!clear_stale_package_lock(&lock, true)); // a pacman is running: its own
        assert!(lock.exists());
        assert!(clear_stale_package_lock(&lock, false));
        assert!(!lock.exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_hold_ends_with_the_command_it_belongs_to() {
        let d = std::env::temp_dir().join(format!("discovery-holds-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (holds, proc) = (d.join("holds"), d.join("proc"));
        fs::create_dir_all(&holds).unwrap();
        fs::create_dir_all(proc.join("4242")).unwrap();
        fs::write(holds.join("fwupd"), "").unwrap(); // held by a service: until it is released
        fs::write(holds.join("firmware"), "4242").unwrap(); // its command still runs
        fs::write(holds.join("gone"), "4343\n").unwrap(); // its command has ended
        assert_eq!(esp_holders_in(&holds, &proc), vec!["firmware".to_string(), "fwupd".to_string()]);
        assert!(!holds.join("gone").exists(), "the left-over hold is removed");
        fs::remove_dir_all(proc.join("4242")).unwrap();
        assert_eq!(esp_holders_in(&holds, &proc), vec!["fwupd".to_string()]);
        let _ = fs::remove_dir_all(&d);
    }


    #[test]
    fn pacman_space_check_is_turned_off_once() {
        let conf = "[options]\nHoldPkg = pacman\nCheckSpace\nColor\n";
        let new = without_checkspace(conf).unwrap();
        assert!(new.contains("#CheckSpace") && !new.lines().any(|l| l.trim() == "CheckSpace"));
        assert_eq!(without_checkspace(&new), None, "nothing to do the second time");
    }

    #[test]
    fn hold_names_are_plain_words() {
        assert!(hold_name_ok("fwupd"));
        assert!(!hold_name_ok("../x") && !hold_name_ok("") && !hold_name_ok("a b"));
    }

    #[test]
    fn reads_mount_flags() {
        let info = "22 1 0:25 /@sys/20261204.120000 / rw,noatime shared:1 - btrfs /dev/mapper/discovery rw,compress=zstd:1\n\
                    30 22 0:25 /@sys/20261204.120000/etc /etc rw,noatime shared:2 - btrfs /dev/mapper/discovery rw\n\
                    31 22 0:25 /@sys/20261204.120000 / ro,noatime shared:1 - btrfs /dev/mapper/discovery rw\n";
        assert_eq!(mount_opts(info, "/").as_deref(), Some("ro,noatime"), "the last mount on / is the one in use");
        assert_eq!(mount_opts(info, "/etc").as_deref(), Some("rw,noatime"));
        assert_eq!(mount_opts(info, "/home"), None);
    }
}
