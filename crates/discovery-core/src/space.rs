//! Room on the system drive (build 5.28).
//!
//! A full drive is one of the few things that can stop a healthy system:
//! nobody can sign in, and on Btrfs even deleting a file can fail. So:
//! - a notice appears when room runs low, and again when it is nearly gone;
//! - `discovery space free` clears what is safe to clear (old system
//!   versions, downloaded packages, old logs, crash reports, unused app
//!   parts, and the wastebasket when asked);
//! - 1 GB is held back in a reserve file. When the drive fills up anyway the
//!   reserve is let go, so there is room to sign in and tidy up, and it is
//!   set aside again once there is plenty of room.

use crate::layout::Layout;
use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};

const GB: u64 = 1 << 30;
/// Held back for a full drive.
pub const RESERVE: u64 = GB;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Fine,
    /// Worth tidying up soon.
    Low,
    /// Nearly nothing left.
    Full,
}

impl Level {
    pub fn word(self) -> &'static str {
        match self {
            Level::Fine => "fine",
            Level::Low => "low",
            Level::Full => "full",
        }
    }
    pub fn from_word(w: &str) -> Level {
        match w.trim() {
            "low" => Level::Low,
            "full" => Level::Full,
            _ => Level::Fine,
        }
    }
}

/// How tight things are. Small drives get smaller limits (a tenth and a
/// fortieth of the drive), large ones 8 GB and 2 GB.
pub fn level(free: u64, total: u64) -> Level {
    let low = (8 * GB).min(total / 10).max(GB);
    let full = (2 * GB).min(total / 40).max(GB / 4);
    if free < full {
        Level::Full
    } else if free < low {
        Level::Low
    } else {
        Level::Fine
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum ReserveStep {
    Keep,
    /// The drive is full: give the reserve back.
    Release,
    /// Plenty of room again: set it aside.
    Make,
}

pub fn reserve_step(free: u64, has_reserve: bool) -> ReserveStep {
    if has_reserve && free < GB / 2 {
        ReserveStep::Release
    } else if !has_reserve && free > 6 * GB {
        ReserveStep::Make
    } else {
        ReserveStep::Keep
    }
}

pub fn reserve_file(l: &Layout) -> PathBuf {
    l.state.join("reserve")
}

/// Bytes really set aside by the reserve file (0 when there is none).
pub fn reserve_size(l: &Layout) -> u64 {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(reserve_file(l)).map(|m| m.blocks() * 512).unwrap_or(0)
}

pub fn make_reserve(l: &Layout) -> Result<()> {
    let f = reserve_file(l);
    fs::create_dir_all(&l.state)?;
    let size = RESERVE.to_string();
    if let Err(e) = util::run_ok(&["fallocate", "-l", &size, util::path_str(&f)]) {
        let _ = fs::remove_file(&f);
        return Err(e);
    }
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&f, fs::Permissions::from_mode(0o600));
    Ok(())
}

pub fn release_reserve(l: &Layout) -> bool {
    let f = reserve_file(l);
    if !f.exists() {
        return false;
    }
    // Emptied first: on a completely full drive that succeeds where removing can fail.
    let _ = fs::OpenOptions::new().write(true).truncate(true).open(&f);
    fs::remove_file(&f).is_ok()
}

/// Free and total bytes of the filesystem holding `path`.
pub fn free_and_total(path: &Path) -> Option<(u64, u64)> {
    let o = util::run(&["df", "--output=avail,size", "-B1", util::path_str(path)]).ok()?;
    let n: Vec<u64> = o.out.lines().nth(1)?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    (n.len() == 2 && n[1] > 0).then(|| (n[0], n[1]))
}

/// Size of everything under a folder, staying on its filesystem.
pub fn folder_size(p: &Path) -> u64 {
    if !p.exists() {
        return 0;
    }
    util::run(&["du", "-sxB1", util::path_str(p)]).ok().and_then(|o| o.out.split_whitespace().next().and_then(|n| n.parse().ok())).unwrap_or(0)
}

fn empty_folder(p: &Path) -> u64 {
    let before = folder_size(p);
    if let Ok(rd) = fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
            let _ = if is_dir { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        }
    }
    before.saturating_sub(folder_size(p))
}

/// One thing that can be cleared safely.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub key: &'static str,
    pub title: &'static str,
    /// What it holds now; None when that cannot be told beforehand.
    pub bytes: Option<u64>,
}

pub const PKG_CACHE: &str = "/var/cache/pacman/pkg";
pub const COREDUMPS: &str = "/var/lib/systemd/coredump";
pub const AUR_WORK: &str = "/var/cache/discovery-aur";

pub fn journal_bytes(disk_usage: &str) -> Option<u64> {
    // "Archived and active journals take up 1.2G in the file system."
    let w = disk_usage.split("take up ").nth(1)?.split_whitespace().next()?;
    let (num, unit) = w.split_at(w.find(|c: char| c.is_ascii_alphabetic())?);
    let n: f64 = num.parse().ok()?;
    let mult = match unit.chars().next()? {
        'B' => 1.0,
        'K' => 1024.0,
        'M' => 1024.0 * 1024.0,
        'G' => 1024.0 * 1024.0 * 1024.0,
        'T' => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult) as u64)
}

/// What `discovery space free` would clear, with sizes. `trash` is the
/// wastebasket folder of the person asking, when known.
pub fn items(trash: Option<&Path>) -> Vec<Item> {
    let journal = util::run(&["journalctl", "--disk-usage"]).ok().and_then(|o| journal_bytes(&format!("{}{}", o.out, o.err)));
    let mut v = vec![
        Item { key: "versions", title: "System versions that are no longer needed", bytes: None },
        Item { key: "packages", title: "Downloaded packages that are already installed", bytes: Some(folder_size(Path::new(PKG_CACHE))) },
        Item { key: "logs", title: "Old system logs (the newest 100 MB are kept)", bytes: journal.map(|b| b.saturating_sub(100 << 20)) },
        Item { key: "crashes", title: "Crash reports", bytes: Some(folder_size(Path::new(COREDUMPS))) },
        Item { key: "aur", title: "Left-over AUR build files", bytes: Some(folder_size(Path::new(AUR_WORK))) },
        Item { key: "app-parts", title: "Parts of store apps that nothing uses any more", bytes: None },
    ];
    if let Some(t) = trash {
        v.push(Item { key: "trash", title: "The wastebasket (only with --trash)", bytes: Some(folder_size(t)) });
    }
    v
}

/// Clear one item. Returns the bytes freed when they can be told.
pub fn clear(key: &str, trash: Option<&Path>) -> Option<u64> {
    match key {
        "packages" => Some(empty_folder(Path::new(PKG_CACHE))),
        "crashes" => Some(empty_folder(Path::new(COREDUMPS))),
        "aur" => Some(empty_folder(Path::new(AUR_WORK))),
        "logs" => {
            let _ = util::run(&["journalctl", "--vacuum-size=100M"]);
            None
        }
        "app-parts" => {
            if util::have("flatpak") {
                let _ = util::run(&["flatpak", "uninstall", "--system", "--unused", "-y", "--noninteractive"]);
            }
            None
        }
        "trash" => trash.map(|t| empty_folder(&t.join("files")) + empty_folder(&t.join("info"))),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_fit_the_size_of_the_drive() {
        let big = 256 * GB;
        assert_eq!(level(40 * GB, big), Level::Fine);
        assert_eq!(level(7 * GB, big), Level::Low);
        assert_eq!(level(GB, big), Level::Full);
        // A 32 GB drive: low under 3.2 GB, full under 0.8 GB.
        let small = 32 * GB;
        assert_eq!(level(4 * GB, small), Level::Fine);
        assert_eq!(level(2 * GB, small), Level::Low);
        assert_eq!(level(GB / 2, small), Level::Full);
        assert!(Level::Full > Level::Low && Level::Low > Level::Fine);
        assert_eq!(Level::from_word(Level::Low.word()), Level::Low);
    }

    #[test]
    fn the_reserve_is_let_go_when_full_and_set_aside_when_roomy() {
        assert_eq!(reserve_step(100 << 20, true), ReserveStep::Release);
        assert_eq!(reserve_step(100 << 20, false), ReserveStep::Keep, "nothing left to give");
        assert_eq!(reserve_step(3 * GB, false), ReserveStep::Keep, "not until there is plenty of room");
        assert_eq!(reserve_step(20 * GB, false), ReserveStep::Make);
        assert_eq!(reserve_step(20 * GB, true), ReserveStep::Keep);
    }

    #[test]
    fn reads_the_size_of_the_logs() {
        assert_eq!(journal_bytes("Archived and active journals take up 1.5G in the file system.\n"), Some(1_610_612_736));
        assert_eq!(journal_bytes("Archived and active journals take up 88.0M in the file system."), Some(92_274_688));
        assert_eq!(journal_bytes("no journal"), None);
    }

    #[test]
    fn a_reserve_can_be_made_and_let_go() {
        let base = std::env::temp_dir().join(format!("discovery-space-{}", std::process::id()));
        let l = Layout { top: base.join("top"), esp: base.join("efi"), state: base.join("state"), logdir: base.join("log"), run: base.join("run") };
        assert_eq!(reserve_size(&l), 0);
        assert!(!release_reserve(&l));
        fs::create_dir_all(&l.state).unwrap();
        fs::write(reserve_file(&l), vec![0u8; 8192]).unwrap();
        assert!(reserve_size(&l) > 0 || cfg!(not(target_os = "linux")));
        assert!(release_reserve(&l));
        assert!(!reserve_file(&l).exists());
        let _ = fs::remove_dir_all(&base);
    }
}
