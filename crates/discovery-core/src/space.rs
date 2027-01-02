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
    util::avail_and_total(path)
}

/// Size of everything under a folder, staying on its filesystem.
pub fn folder_size(p: &Path) -> u64 {
    if !p.exists() {
        return 0;
    }
    util::run(&["du", "-sxB1", util::path_str(p)]).ok().and_then(|o| o.out.split_whitespace().next().and_then(|n| n.parse().ok())).unwrap_or(0)
}

/// Empty a folder. Gives the bytes freed and how many entries could not be
/// removed (each is logged with why).
fn empty_folder(p: &Path) -> (u64, usize) {
    let before = folder_size(p);
    let mut failed = 0;
    match fs::read_dir(p) {
        Ok(rd) => {
            for e in rd {
                let e = match e {
                    Ok(e) => e,
                    Err(err) => {
                        util::log(&format!("space: could not read {}: {err}", p.display()));
                        failed += 1;
                        continue;
                    }
                };
                let path = e.path();
                let is_dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                let r = if is_dir { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
                match r {
                    Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                        util::log(&format!("space: could not remove {}: {err}", path.display()));
                        failed += 1;
                    }
                    _ => {}
                }
            }
        }
        // Nothing there is nothing to clear.
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => {
            util::log(&format!("space: could not open {}: {err}", p.display()));
            failed += 1;
        }
    }
    (before.saturating_sub(folder_size(p)), failed)
}

// ------------------------------------------------------------------ room that cannot be used

/// How Btrfs has dealt out the drive, in bytes. It hands out the drive in
/// pieces of about 1 GB, for file contents or for its own lists (which also
/// hold small files whole). A drive that was once full has every piece dealt
/// out to contents, and stays so after much is deleted: each piece is half
/// empty, none is free for the lists, and saving a small file fails with "no
/// space left" while half the drive is free (5.188; tests/year.sh).
#[derive(Debug, PartialEq, Clone, Copy, Default)]
pub struct Pieces {
    pub total: u64,
    /// Not dealt out yet.
    pub left: u64,
    /// Dealt out to contents, and free there.
    pub loose: u64,
    /// Free in the pieces that hold the lists.
    pub lists: u64,
}

impl Pieces {
    /// From `btrfs filesystem usage -b`.
    pub fn parse(usage: &str) -> Option<Pieces> {
        let after = |line: &str, what: &str| line.split_once(what)?.1.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse::<u64>().ok();
        let of = |what: &str| usage.lines().find_map(|l| after(l.trim(), what));
        // "Data,single: Size:12330205184, Used:6354370560 (51.53%)"
        let free_in = |kind: &str| -> u64 { usage.lines().filter(|l| l.starts_with(kind)).filter_map(|l| Some(after(l, "Size:")?.saturating_sub(after(l, "Used:")?))).sum() };
        Some(Pieces { total: of("Device size:")?, left: of("Device unallocated:")?, loose: free_in("Data,"), lists: free_in("Metadata,") })
    }
    /// What should be left over for the lists to grow into.
    fn enough(&self) -> u64 {
        (self.total / 16).clamp(GB, 4 * GB)
    }
    /// Worth evening out at a quiet moment.
    pub fn uneven(&self) -> bool {
        self.left < self.enough() && self.loose > 2 * self.enough()
    }
    /// Small files may fail soon: now, whatever else goes on.
    pub fn urgent(&self) -> bool {
        self.uneven() && self.left < GB && self.lists < GB / 4
    }
}

pub fn pieces(path: &Path) -> Option<Pieces> {
    Pieces::parse(&util::run(&["btrfs", "filesystem", "usage", "-b", util::path_str(path)]).ok().filter(|o| o.code == 0)?.out)
}

/// Put the contents of a few nearly empty pieces together until enough of
/// them are free again. The emptiest first, so as little as possible is
/// written. Nothing is done on a drive that has enough. True: it was needed.
pub fn even_out(l: &Layout) -> bool {
    let Some(before) = pieces(&l.top).filter(Pieces::uneven) else { return false };
    let mut now = before;
    for full in ["5", "15", "30", "50", "75"] {
        // A few at a time, so that it ends as soon as it is enough.
        for _ in 0..4 {
            let filter = format!("-dusage={full},limit=2");
            let Ok(o) = util::run(&["btrfs", "balance", "start", &filter, util::path_str(&l.top)]) else { return true };
            if o.code != 0 {
                util::log(&format!("space: the drive could not be evened out: {}", o.err.trim()));
                return true;
            }
            let Some(after) = pieces(&l.top) else { return true };
            let more = after.left > now.left;
            now = after;
            if !now.uneven() {
                break;
            }
            if !more {
                break; // none as empty as this any more
            }
        }
        if !now.uneven() {
            break;
        }
    }
    util::log(&format!("space: evened out the drive: {} not dealt out, {} before", util::human_size(now.left), util::human_size(before.left)));
    true
}

/// Downloaded packages of earlier updates, except the newest of each.
pub fn clear_old_packages() {
    if let Ok(o) = util::run(&["paccache", "-rk1", "-q"]) {
        util::log(&format!("space: older downloaded packages were cleared (exit {})", o.code));
    }
}

/// One thing that can be cleared safely.
#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub key: &'static str,
    pub title: &'static str,
    /// What it holds now; None when that cannot be told beforehand.
    pub bytes: Option<u64>,
}

impl Item {
    /// What it is, in the middle of a sentence.
    pub fn short(&self) -> &'static str {
        match self.key {
            "versions" => "old system versions",
            "packages" => "downloaded packages",
            "logs" => "old system logs",
            "crashes" => "crash reports",
            "aur" => "left-over AUR build files",
            "app-parts" => "parts of store apps",
            "trash" => "the wastebasket",
            "history" => "earlier copies of files",
            _ => self.title,
        }
    }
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
/// wastebasket folder of the person asking, when known; `short`: room is
/// short, so the earlier copies of files are offered as well.
pub fn items(trash: Option<&Path>, short: bool) -> Vec<Item> {
    let journal = util::run(&["journalctl", "--disk-usage"]).ok().and_then(|o| journal_bytes(&format!("{}{}", o.out, o.err)));
    let mut v = vec![
        Item { key: "versions", title: "System versions that are no longer needed", bytes: None },
        Item { key: "packages", title: "Downloaded packages that are already installed", bytes: Some(folder_size(Path::new(PKG_CACHE))) },
        Item { key: "logs", title: "Old system logs (the newest 100 MB are kept)", bytes: journal.map(|b| b.saturating_sub(100 << 20)) },
        Item { key: "crashes", title: "Crash reports", bytes: Some(folder_size(Path::new(COREDUMPS))) },
        Item { key: "aur", title: "Left-over AUR build files", bytes: Some(folder_size(Path::new(AUR_WORK))) },
        Item { key: "app-parts", title: "Parts of store apps that nothing uses any more", bytes: None },
    ];
    if short {
        v.push(Item { key: "history", title: "Earlier copies of files you changed or deleted", bytes: None });
    }
    if let Some(t) = trash {
        v.push(Item { key: "trash", title: "The wastebasket (only with --trash)", bytes: Some(folder_size(t)) });
    }
    v
}

/// How clearing one item went.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cleared {
    /// Bytes freed, when they can be told.
    pub bytes: Option<u64>,
    /// What went wrong, in a few plain words; None when it all worked (or
    /// there was nothing to do).
    pub problem: Option<String>,
}

impl Cleared {
    fn from_folder((bytes, failed): (u64, usize)) -> Cleared {
        let problem = (failed > 0).then(|| if failed == 1 { "1 item could not be removed".to_string() } else { format!("{failed} items could not be removed") });
        Cleared { bytes: Some(bytes), problem }
    }

    fn from_command(what: &str, r: Result<util::Output>) -> Cleared {
        let problem = match r {
            Ok(o) if o.code == 0 => None,
            Ok(o) => {
                util::log(&format!("space: {what} stopped with exit {}: {}", o.code, o.err.trim()));
                Some(format!("{what} did not finish"))
            }
            Err(e) => {
                util::log(&format!("space: {what} could not start: {}", e.0));
                Some(format!("{what} could not start"))
            }
        };
        Cleared { bytes: None, problem }
    }
}

/// Clear one item. Says what was freed and what could not be done: an item
/// that failed is never reported as done, and the others still go ahead.
pub fn clear(key: &str, trash: Option<&Path>) -> Cleared {
    match key {
        "packages" => Cleared::from_folder(empty_folder(Path::new(PKG_CACHE))),
        "crashes" => Cleared::from_folder(empty_folder(Path::new(COREDUMPS))),
        "aur" => Cleared::from_folder(empty_folder(Path::new(AUR_WORK))),
        "logs" => Cleared::from_command("the log tidy-up", util::run(&["journalctl", "--vacuum-size=100M"])),
        "app-parts" => {
            // No Flatpak on this computer: nothing to clear, not a failure.
            if !util::have("flatpak") {
                return Cleared::default();
            }
            Cleared::from_command("the store app tidy-up", util::run(&["flatpak", "uninstall", "--system", "--unused", "-y", "--noninteractive"]))
        }
        "trash" => match trash {
            Some(t) => {
                let files = empty_folder(&t.join("files"));
                // A file that could not be removed still needs its original
                // location in order to be restored. Leave the information
                // alone after a partial cleanup; a later retry clears it.
                if files.1 > 0 {
                    return Cleared::from_folder(files);
                }
                let info = empty_folder(&t.join("info"));
                Cleared::from_folder((files.0 + info.0, info.1))
            }
            None => Cleared::default(),
        },
        _ => Cleared::default(),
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
    fn a_folder_that_cannot_be_emptied_is_not_called_done() {
        let base = std::env::temp_dir().join(format!("discovery-space-empty-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("sub")).unwrap();
        fs::write(base.join("a"), vec![1u8; 8192]).unwrap();
        fs::write(base.join("sub/b"), b"b").unwrap();
        let c = Cleared::from_folder(empty_folder(&base));
        assert_eq!(c.problem, None);
        assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
        // Nothing there: nothing to clear, and not a failure.
        assert_eq!(empty_folder(&base.join("missing")), (0, 0));
        assert_eq!(Cleared::from_folder((0, 2)).problem.as_deref(), Some("2 items could not be removed"));
        // A cleanup command that fails, or cannot start, is a problem.
        let fails = util::Output { code: 1, out: String::new(), err: "nope".into() };
        assert_eq!(Cleared::from_command("the log tidy-up", Ok(fails)).problem.as_deref(), Some("the log tidy-up did not finish"));
        let ok = util::Output { code: 0, out: String::new(), err: String::new() };
        assert_eq!(Cleared::from_command("the log tidy-up", Ok(ok)).problem, None);
        assert!(Cleared::from_command("x", Err(util::Error("no such program".into()))).problem.is_some());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_failed_trash_cleanup_keeps_restore_information() {
        let base = std::env::temp_dir().join(format!("discovery-trash-partial-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("info")).unwrap();
        let info = base.join("info/one.trashinfo");
        fs::write(&info, "[Trash Info]\nPath=/home/guest/one\n").unwrap();
        // A data folder that cannot be opened. This is reproducible even
        // when the suite runs as root, unlike permission-bit failures.
        fs::write(base.join("files"), "not a directory").unwrap();
        assert!(clear("trash", Some(&base)).problem.is_some());
        assert!(info.is_file(), "restore metadata must survive a failed data cleanup");
        fs::remove_file(base.join("files")).unwrap();
        fs::create_dir_all(base.join("files")).unwrap();
        fs::write(base.join("files/one"), "data").unwrap();
        assert!(clear("trash", Some(&base)).problem.is_none());
        assert!(!info.exists() && !base.join("files/one").exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_drive_that_was_once_full_is_seen() {
        // As printed by btrfs-progs on a drive where small files no longer fit.
        let t = "Overall:\n    Device size:\t\t         12884901888\n    Device allocated:\t\t         12883853312\n    Device unallocated:\t\t             1048576\n    Used:\t\t\t          6355255296\n\nData,single: Size:12330205184, Used:6354370560 (51.53%)\n   /dev/loop0\t12330205184\n\nMetadata,DUP: Size:268435456, Used:258682880 (96.37%)\n\nSystem,DUP: Size:8388608, Used:16384 (0.20%)\n";
        let p = Pieces::parse(t).unwrap();
        assert_eq!(p, Pieces { total: 12884901888, left: 1048576, loose: 5975834624, lists: 9752576 });
        assert!(p.uneven() && p.urgent());
        // Full for real: there is nothing to put together.
        assert!(!Pieces { loose: GB, ..p }.uneven());
        // A drive in use for a while, and a large one.
        assert!(!Pieces { left: 3 * GB, ..p }.uneven());
        assert!(!Pieces { total: 2000 * GB, left: 5 * GB, loose: 600 * GB, lists: GB }.uneven());
        assert!(Pieces { total: 2000 * GB, left: 3 * GB, loose: 600 * GB, lists: GB }.uneven());
        assert_eq!(Pieces::parse("ERROR: not a btrfs filesystem"), None);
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
