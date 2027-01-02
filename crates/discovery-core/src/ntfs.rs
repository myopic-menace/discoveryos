//! Was this Windows drive (NTFS) pulled out without being ejected?
//!
//! Such a drive carries a mark, and the driver drives are opened with (ntfs3)
//! then refuses to open it at all: Files said "wrong fs type". A rule for
//! plugged-in drives (95-discovery-ntfs.rules) asks this and notes how to
//! open it all the same:
//!   - marked by Windows: with the older driver (ntfs-3g), which looks whether
//!     Windows is only asleep on it, and then keeps to reading;
//!   - marked here: ntfs3 writes the mark in one of its two places only, which
//!     ntfs-3g takes for damage. ntfs3 itself opens it when told to, after it
//!     has finished what was left undone in the drive's own log.
//!
//! And is Windows only asleep on it (Fast Startup: what "Shut down" does
//! unless it was switched off)? Then Windows goes on from what it remembers of
//! the drive, and whatever was written in between is overwritten or mixed up.
//! ntfs3 never asks, so until 5.187 a drive shared with Windows was opened for
//! writing at every start. Its log says so: Windows keeps it in a newer form
//! (2.0) while it holds on to a drive, and puts the old one back (1.1) when it
//! lets go. Such a drive is opened to read only, however it is opened
//! (mount-ntfs3).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// "In use, or never closed properly", in the volume's own record.
const DIRTY: u16 = 0x0001;
const VOLUME_INFORMATION: u32 = 0x70;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

/// The marks in a volume record (file record 3, "$Volume").
fn marks(rec: &[u8]) -> Option<u16> {
    let mut at = u16_at(rec, 20)? as usize;
    loop {
        let (kind, len) = (u32_at(rec, at)?, u32_at(rec, at + 4)? as usize);
        if kind == u32::MAX || len < 24 {
            return None;
        }
        if kind == VOLUME_INFORMATION && *rec.get(at + 8)? == 0 {
            return u16_at(rec, at + u16_at(rec, at + 20)? as usize + 10);
        }
        at = at.checked_add(len)?;
    }
}

/// A file record as it was before it was written down.
fn put_back(rec: &mut [u8]) -> Option<()> {
    if rec.get(..4)? != b"FILE" {
        return None;
    }
    // The last two bytes of each 512 are kept elsewhere in the record; put them back.
    let (list, n) = (u16_at(rec, 4)? as usize, u16_at(rec, 6)? as usize);
    for i in 1..n {
        let (from, to) = (list + i * 2, i * 512 - 2);
        if from + 2 > rec.len() || to + 2 > rec.len() {
            break;
        }
        rec.copy_within(from..from + 2, to);
    }
    Some(())
}

/// How a drive was left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Left {
    /// Ejected, or shut down with the computer it was in.
    Closed,
    /// Pulled out of Windows, or not shut down by it.
    ByWindows,
    /// Windows still remembers it and will go on from there.
    Asleep,
    /// Pulled out of this computer, or another with Linux.
    ByLinux,
}

impl Left {
    /// For mount-ntfs3.
    pub fn how(self) -> &'static str {
        match self {
            Left::Closed => "closed",
            Left::ByWindows => "windows",
            Left::Asleep => "asleep",
            Left::ByLinux => "linux",
        }
    }
    /// What udisks is to do differently (its own names, as notes for udev).
    pub fn note(self) -> Option<&'static str> {
        match self {
            Left::Closed => None,
            Left::ByWindows | Left::Asleep => Some("UDISKS_MOUNT_OPTIONS_NTFS_DRIVERS=ntfs"),
            // For any driver, as a note can't name one of them (udev refuses the ":").
            // The list of what is allowed is udisks' own, and "force".
            Left::ByLinux => Some("UDISKS_MOUNT_OPTIONS_DEFAULTS=force\nUDISKS_MOUNT_OPTIONS_ALLOW=force,exec,noexec,nodev,nosuid,atime,noatime,nodiratime,relatime,strictatime,lazytime,ro,rw,sync,dirsync,noload,acl,nosymfollow"),
        }
    }
}

/// Did Windows keep its log in the form it has while in use? The start of the
/// log holds two pages that are written in turn; the one written last counts.
fn asleep(log: &[u8]) -> bool {
    let page = |at: usize| -> Option<(u64, bool)> {
        let p = log.get(at..)?;
        if p.get(..4)? != b"RSTR" {
            return None;
        }
        let area = u16_at(p, 24)? as usize;
        let written = u64::from_le_bytes(p.get(area..area + 8)?.try_into().ok()?);
        Some((written, u16_at(p, 26)? == 0 && u16_at(p, 28)? == 2))
    };
    let second = u32_at(log, 16).filter(|n| (512..=65536).contains(n)).unwrap_or(4096) as usize;
    [page(0), page(second)].into_iter().flatten().max_by_key(|(written, _)| *written).is_some_and(|(_, v2)| v2)
}

/// Where the log begins (in clusters), and how many follow each other there.
fn log_at(rec: &[u8]) -> Option<(u64, u64)> {
    let mut at = u16_at(rec, 20)? as usize;
    loop {
        let (kind, len) = (u32_at(rec, at)?, u32_at(rec, at + 4)? as usize);
        if kind == u32::MAX || len < 24 {
            return None;
        }
        // Its contents, without a name, kept outside of the record.
        if kind == 0x80 && *rec.get(at + 9)? == 0 && *rec.get(at + 8)? == 1 {
            let run = at + u16_at(rec, at + 32)? as usize;
            let sizes = *rec.get(run)? as usize;
            let number = |from: usize, n: usize| -> Option<u64> {
                let b = rec.get(from..from + n).filter(|b| !b.is_empty() && b.len() <= 8)?;
                Some(b.iter().rev().fold(0u64, |v, b| v << 8 | *b as u64))
            };
            let (n, m) = (sizes & 15, sizes >> 4);
            return Some((number(run + 1 + n, m)?, number(run + 1, n)?));
        }
        at = at.checked_add(len)?;
    }
}

/// None: not NTFS, or not readable.
pub fn left(dev: &Path) -> Option<Left> {
    let mut f = File::open(dev).ok()?;
    let mut boot = [0u8; 512];
    f.read_exact(&mut boot).ok()?;
    if &boot[3..11] != b"NTFS    " {
        return None;
    }
    // Small numbers are a count, large ones a negative power of two.
    let size = |v: u8, unit: u64| match v {
        1..=128 => Some(unit * v as u64),
        0 => None,
        _ => 1u64.checked_shl(256 - v as u32),
    };
    let sector = u16_at(&boot, 11)? as u64;
    let cluster = size(boot[13], sector)?;
    let record = match boot[64] as i8 {
        n if n > 0 => cluster.checked_mul(n as u64)?,
        n => 1u64.checked_shl(n.unsigned_abs() as u32)?,
    };
    if !(512..=65536).contains(&record) {
        return None;
    }
    let mut read = |at: usize, n: u64| {
        let table = u64::from_le_bytes(boot[at..at + 8].try_into().ok()?).checked_mul(cluster)?;
        f.seek(SeekFrom::Start(table.checked_add(record * n)?)).ok()?;
        let mut rec = vec![0u8; record as usize];
        f.read_exact(&mut rec).ok()?;
        put_back(&mut rec)?;
        Some(rec)
    };
    let (first, second) = (marks(&read(48, 3)?)?, read(56, 3).and_then(|r| marks(&r)));
    if let Some((from, many)) = read(48, 2).and_then(|r| log_at(&r)) {
        let mut log = Vec::new();
        let want = many.saturating_mul(cluster).min(128 << 10);
        if let Some(from) = from.checked_mul(cluster) {
            let _ = f.seek(SeekFrom::Start(from)).and_then(|_| (&mut f).take(want).read_to_end(&mut log));
        }
        if asleep(&log) {
            return Some(Left::Asleep);
        }
    }
    if first & DIRTY == 0 {
        return Some(Left::Closed);
    }
    // `second` is a copy of the table's first lines.
    Some(if second.is_some_and(|m| m & DIRTY != 0) { Left::ByWindows } else { Left::ByLinux })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive as small as this can read: a boot sector and the volume's record.
    fn drive(flags: u16, copy: u16) -> Vec<u8> {
        let mut d = vec![0u8; 4096 * 3];
        d[3..11].copy_from_slice(b"NTFS    ");
        d[11..13].copy_from_slice(&512u16.to_le_bytes());
        d[13] = 8;
        d[48..56].copy_from_slice(&1u64.to_le_bytes());
        d[56..64].copy_from_slice(&2u64.to_le_bytes());
        d[64] = (-10i8) as u8;
        for (table, flags) in [(4096, flags), (8192, copy)] {
            record(&mut d, table + 3 * 1024, flags);
        }
        d
    }

    fn record(d: &mut [u8], r: usize, flags: u16) {
        d[r..r + 4].copy_from_slice(b"FILE");
        d[r + 4..r + 6].copy_from_slice(&48u16.to_le_bytes());
        d[r + 6..r + 8].copy_from_slice(&3u16.to_le_bytes());
        d[r + 20..r + 22].copy_from_slice(&56u16.to_le_bytes());
        // Another part first, then the one with the marks.
        d[r + 56..r + 60].copy_from_slice(&0x60u32.to_le_bytes());
        d[r + 60..r + 64].copy_from_slice(&32u32.to_le_bytes());
        let a = r + 88;
        d[a..a + 4].copy_from_slice(&VOLUME_INFORMATION.to_le_bytes());
        d[a + 4..a + 8].copy_from_slice(&40u32.to_le_bytes());
        d[a + 20..a + 22].copy_from_slice(&24u16.to_le_bytes());
        d[a + 34..a + 36].copy_from_slice(&flags.to_le_bytes());
        d[a + 40..a + 44].copy_from_slice(&u32::MAX.to_le_bytes());
    }

    #[test]
    fn a_drive_that_was_pulled_out_is_told_apart() {
        let dir = std::env::temp_dir().join(format!("ntfs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("d");
        let ask = |d: Vec<u8>| {
            std::fs::write(&f, d).unwrap();
            left(&f)
        };
        assert_eq!(ask(drive(0, 0)), Some(Left::Closed));
        assert_eq!(ask(drive(DIRTY, DIRTY)), Some(Left::ByWindows));
        assert_eq!(ask(drive(DIRTY, 0)), Some(Left::ByLinux));
        assert_eq!(ask(drive(0x8000, 0)), Some(Left::Closed), "other marks don't matter");
        // The log: in clusters 4 and 5, listed in record 2, two pages.
        let with_log = |first: (u64, u16), second: (u64, u16)| {
            let mut d = drive(0, 0);
            d.resize(4096 * 6, 0);
            let r = 4096 + 2 * 1024;
            record(&mut d, r, 0);
            d[r + 56..r + 60].copy_from_slice(&0x80u32.to_le_bytes());
            d[r + 64] = 1;
            d[r + 60..r + 64].copy_from_slice(&72u32.to_le_bytes());
            d[r + 88..r + 90].copy_from_slice(&64u16.to_le_bytes());
            d[r + 120..r + 124].copy_from_slice(&[0x11, 2, 4, 0]);
            for (p, (when, major)) in [(4096 * 4, first), (4096 * 5, second)] {
                d[p..p + 4].copy_from_slice(b"RSTR");
                d[p + 16..p + 20].copy_from_slice(&4096u32.to_le_bytes());
                d[p + 24..p + 26].copy_from_slice(&48u16.to_le_bytes());
                d[p + 26..p + 28].copy_from_slice(&(2 - major).to_le_bytes());
                d[p + 28..p + 30].copy_from_slice(&major.to_le_bytes());
                d[p + 48..p + 56].copy_from_slice(&when.to_le_bytes());
            }
            d
        };
        assert_eq!(ask(with_log((5, 2), (6, 2))), Some(Left::Asleep));
        assert_eq!(ask(with_log((7, 1), (6, 2))), Some(Left::Closed), "the newer page counts: Windows let go");
        assert_eq!(ask(with_log((5, 1), (6, 2))), Some(Left::Asleep));
        assert_eq!(ask(with_log((5, 1), (6, 1))), Some(Left::Closed));
        for at in (4096 + 2048..4096 + 2200).chain(4096 * 4..4096 * 4 + 60) {
            for v in [0, 1, 127, 128, 255] {
                let mut d = with_log((5, 2), (6, 2));
                d[at] = v;
                ask(d);
            }
        }
        // Cut short, damaged, or something else entirely: never a panic.
        assert_eq!(ask(drive(DIRTY, DIRTY)[..7200].to_vec()), None);
        assert_eq!(ask(vec![0; 9000]), None);
        for at in (0..600).chain(7168..7320) {
            for v in [0, 1, 127, 128, 255] {
                let mut d = drive(DIRTY, 0);
                d[at] = v;
                ask(d);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
