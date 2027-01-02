//! Earlier versions of files: read-only snapshots of /home, taken hourly.

use crate::layout::Layout;
use crate::util::{self, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

const KEEP_HOURLY: i64 = 12 * 3600;
const KEEP_DAILY_DAYS: i64 = 7;
/// Older copies make room when less than this much of the drive is free, and
/// never because of more than MIN_FREE_MOST: until 5.188 it was the fraction
/// alone, and a 2 TB drive lost its file history with 160 GB still free.
const MIN_FREE_FRACTION: f64 = 0.08;
const MIN_FREE_MOST: u64 = 16 << 30;

/// Less free than this, and older copies make room. On a drive of 40 GB and
/// more always above what an update needs: with 8 % alone, a deleted film
/// stayed held at 4.5 GB free, where updates no longer come (seen by the
/// virtual computer `year`).
fn min_free(total: u64) -> u64 {
    let least = (crate::health::UPDATE_ROOM + (1 << 30)).min(total / 20 * 3);
    ((total as f64 * MIN_FREE_FRACTION) as u64).min(MIN_FREE_MOST).max(least)
}

pub fn snapshot_name(unix: i64) -> String {
    util::fmt_time(unix, "%Y%m%d-%H%M%S", false)
}

pub fn parse_name(name: &str) -> Option<i64> {
    if name.len() != 15 || name.as_bytes()[8] != b'-' {
        return None;
    }
    let n = |a: usize, b: usize| name.get(a..b)?.parse::<i64>().ok();
    let day = util::Day { y: n(0, 4)? as i32, m: n(4, 6)? as u32, d: n(6, 8)? as u32 };
    Some(day.to_days() * 86_400 + n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15)?)
}

/// Decide which snapshots to drop: keep everything from the last 12 hours,
/// then the newest of each day for the last seven days that have one.
/// Days are counted, not the calendar (5.55): by the calendar, the first
/// hour back from ten days away dropped every earlier copy at once, just
/// when a file changed before leaving might be wanted back.
pub fn to_drop(mut times: Vec<i64>, now: i64) -> Vec<i64> {
    times.sort();
    times.reverse();
    let mut drop = Vec::new();
    let mut last_day = None;
    let mut days_kept = 0;
    for t in times {
        let age = now - t;
        if age <= KEEP_HOURLY {
            continue;
        }
        let day = t.div_euclid(86_400);
        if last_day == Some(day) || days_kept >= KEEP_DAILY_DAYS {
            drop.push(t);
        } else {
            last_day = Some(day);
            days_kept += 1;
        }
    }
    drop
}

/// The snapshots `to_drop` lets go of, by where they are. Never the one a
/// backup is copying from.
fn paths_to_drop(have: &[(i64, PathBuf)], now: i64, checked: bool, in_use: Option<&Path>) -> Vec<PathBuf> {
    // Named by a clock that was far ahead: they never grew old, and held on
    // to their room for years. They go once a week of others is there.
    let (ahead, mut times): (Vec<i64>, Vec<i64>) = have.iter().map(|x| x.0).partition(|t| *t > now + 86_400);
    let days = times.iter().map(|t| t.div_euclid(86_400)).collect::<std::collections::BTreeSet<_>>().len() as i64;
    let mut drop = Vec::new();
    if checked && days >= KEEP_DAILY_DAYS {
        drop = ahead;
    } else {
        times.extend(ahead);
    }
    drop.extend(to_drop(times, now));
    have.iter().filter(|(t, p)| drop.contains(t) && Some(p.as_path()) != in_use).map(|(_, p)| p.clone()).collect()
}

pub fn list(l: &Layout) -> Vec<(i64, PathBuf)> {
    let mut v: Vec<(i64, PathBuf)> = fs::read_dir(l.home_history())
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let name = e.file_name().into_string().ok()?;
                    Some((parse_name(&name)?, e.path()))
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Free and total bytes, or None when that cannot be told (the space check
/// failed): never taken to mean an empty drive.
fn measured(path: &Path) -> Option<(u64, u64)> {
    // statvfs on Btrfs is an estimate, which is good enough for a safety margin.
    util::avail_and_total(path).filter(|(_, total)| *total > 0)
}

/// What `take` does about room on the drive this round.
#[derive(Debug, PartialEq)]
enum Room {
    Plenty,
    /// Give room back, oldest first.
    Short,
    /// Room could not be measured: neither take a copy nor delete any for
    /// room, and look again next hour.
    Unknown,
}

fn room(measured: Option<(u64, u64)>) -> Room {
    match measured {
        None => Room::Unknown,
        Some((free, total)) if free < min_free(total) => Room::Short,
        Some(_) => Room::Plenty,
    }
}

/// True when the drive is so full that only one copy is kept (see `take`).
/// Unknown room is not "full": that would say so for no reason.
pub fn short_of_room(l: &Layout) -> bool {
    room(measured(&l.home_subvol())) == Room::Short
}

fn delete(path: &Path) -> bool {
    match util::run_ok(&["btrfs", "subvolume", "delete", util::path_str(path)]) {
        Ok(_) => true,
        Err(e) => {
            util::log(&format!("could not remove file-history snapshot {}: {e}", path.display()));
            false
        }
    }
}

/// Take one snapshot and drop the ones that are no longer needed.
pub fn take(l: &Layout) -> Result<Option<PathBuf>> {
    crate::deploy::ensure_top(l)?;
    let home = l.home_subvol();
    let hist = l.home_history();
    if !home.is_dir() || !hist.is_dir() {
        return Ok(None);
    }
    let now = crate::deploy::clock();
    let have = list(l);
    // A backup to another drive may be copying from one of them right now
    // (for hours, the first time): that one stays until it is done.
    let in_use = crate::backup::copying_from(l);
    for p in paths_to_drop(&have, now, util::clock_checked(), in_use.as_deref()) {
        delete(&p);
    }
    match room(measured(&home)) {
        Room::Plenty => {}
        Room::Unknown => {
            util::log("file history: the room left on the drive could not be measured, so no snapshot was taken or removed for room this hour");
            return Ok(None);
        }
        Room::Short => {
            // Oldest first, and no more than it takes.
            let mut removed = 0;
            while let Some(oldest) = oldest_but_one(&list(l), in_use.as_deref()) {
                if !delete(&oldest) {
                    break;
                }
                removed += 1;
                crate::deploy::wait_cleaned(l);
                if room(measured(&home)) != Room::Short {
                    break;
                }
            }
            if removed > 0 {
                util::log(&format!("drive nearly full: removed {removed} older file-history snapshots"));
            }
            if room(measured(&home)) == Room::Short {
                // The newest copy stays for a while: a full drive must not
                // take the last way back to an earlier file with it. But not
                // for good (5.188): it holds on to everything deleted since,
                // so the drive stayed full however much was deleted, and no
                // new copy was ever taken.
                let Some((t, newest)) = list(l).pop() else { return Ok(None) };
                if !outlived(t, now) || Some(newest.as_path()) == in_use.as_deref() {
                    return Ok(None);
                }
                return renew(l, now);
            }
        }
    }
    snapshot(l, now)
}

/// The oldest copy that may go: never the newest, nor one a backup copies from.
fn oldest_but_one(have: &[(i64, PathBuf)], in_use: Option<&Path>) -> Option<PathBuf> {
    have[..have.len().saturating_sub(1)].iter().map(|x| &x.1).find(|p| Some(p.as_path()) != in_use).cloned()
}

/// On a drive short of room: has the one copy left been there long enough?
/// (One named by a clock that was far ahead has, too.)
fn outlived(taken: i64, now: i64) -> bool {
    (now - taken).abs() >= KEEP_HOURLY
}

fn snapshot(l: &Layout, now: i64) -> Result<Option<PathBuf>> {
    let dest = l.home_history().join(snapshot_name(now));
    if dest.exists() {
        return Ok(None);
    }
    util::run_ok(&["btrfs", "subvolume", "snapshot", "-r", util::path_str(&l.home_subvol()), util::path_str(&dest)])
        .ctx("could not take a file-history snapshot")?;
    Ok(Some(dest))
}

/// A copy could not be made because there is no room to note it down, and for
/// no other reason.
fn no_room(error: &str, measured: Option<(u64, u64)>) -> bool {
    error.contains("No space left on device") || measured.is_some_and(|(free, _)| free < 16 << 20)
}

/// Make a copy. Only when there is no room even for that do the earlier ones
/// go first (the second answer: they did). After any other failure they are
/// all there is, and they stay.
fn made_or_cleared(
    make: &mut dyn FnMut() -> Result<Option<PathBuf>>,
    no_room: &dyn Fn(&str) -> bool,
    clear: &mut dyn FnMut(),
) -> Result<(Option<PathBuf>, bool)> {
    match make() {
        Ok(made) => Ok((made, false)),
        Err(e) if no_room(&e.to_string()) => {
            util::log(&format!("file history: {e}; the earlier copies go first"));
            clear();
            Ok((make()?, true))
        }
        Err(e) => Err(e),
    }
}

/// One copy of the files as they are now in place of all earlier ones: the
/// room held by what was changed or deleted since comes back. Every hour when
/// room is short (`take`, only the last one left), and when the person asks
/// for room (`discovery space free`).
pub fn renew(l: &Layout, now: i64) -> Result<Option<PathBuf>> {
    crate::deploy::ensure_top(l)?;
    let in_use = crate::backup::copying_from(l);
    let before = list(l);
    let (made, cleared) = made_or_cleared(
        &mut || snapshot(l, now),
        &|e| no_room(e, measured(&l.home_subvol())),
        &mut || {
            for (_, p) in before.iter().filter(|x| Some(x.1.as_path()) != in_use.as_deref()) {
                delete(p);
            }
            crate::deploy::wait_cleaned(l);
        },
    )?;
    let before = if cleared { list(l) } else { before };
    let mut gone = 0;
    for (_, p) in before.iter().filter(|x| Some(x.1.as_path()) != in_use.as_deref() && Some(&x.1) != made.as_ref()) {
        // Nothing new was taken (one of this very second): that one stays.
        if made.is_none() && Some(p) == before.last().map(|x| &x.1) {
            continue;
        }
        gone += delete(p) as usize;
    }
    if gone > 0 {
        crate::deploy::wait_cleaned(l);
        util::log(&format!("file history: one fresh copy in place of {gone} earlier ones, to make room"));
    }
    Ok(made)
}

/// Whether `p` really lies in the snapshot `snap`. A folder on the way that
/// is a link out of it (a second drive opened in the home folder) leads to
/// the file as it is today, which must not be offered as an earlier copy.
fn inside(snap: &Path, p: &Path) -> bool {
    if p == snap {
        return true;
    }
    match (fs::canonicalize(snap), p.parent().map(fs::canonicalize)) {
        (Ok(root), Some(Ok(dir))) => dir.starts_with(root),
        _ => false,
    }
}

type FileSignature = (u64, u64, i64, i64, i64, i64);

/// Keep distinct file versions even if an editor preserves modification
/// time or replaces a file with one of the same size. Inode and change time
/// catch those edits without reading or hashing the contents of every copy.
fn file_signature(m: &fs::Metadata) -> FileSignature {
    use std::os::unix::fs::MetadataExt;
    (m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec())
}

/// Earlier copies of one file or folder, newest first. `path` is under /home.
pub fn versions_of(l: &Layout, path: &Path) -> Result<Vec<(i64, PathBuf)>> {
    crate::deploy::ensure_top(l)?;
    let rel = path.strip_prefix("/home").map_err(|_| "file history covers /home only")?;
    let mut out: Vec<(i64, PathBuf)> = Vec::new();
    let mut last: Option<FileSignature> = None;
    for (t, snap) in list(l) {
        let p = snap.join(rel);
        let Ok(m) = fs::symlink_metadata(&p) else { continue };
        if !inside(&snap, &p) {
            continue;
        }
        let sig = file_signature(&m);
        if m.is_file() && last == Some(sig) {
            continue; // same content as the previous snapshot
        }
        last = Some(sig);
        out.push((t, p));
    }
    out.reverse();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_room_is_neither_empty_nor_full() {
        assert_eq!(room(None), Room::Unknown);
        const GB: u64 = 1 << 30;
        assert_eq!(room(Some((50 * GB, 100 * GB))), Room::Plenty);
        assert_eq!(room(Some((2 * GB, 100 * GB))), Room::Short);
        // A large drive keeps its history while there is room in plain numbers.
        assert_eq!(room(Some((60 * GB, 2000 * GB))), Room::Plenty);
        assert_eq!(room(Some((15 * GB, 2000 * GB))), Room::Short);
        // While a deleted file is held, updates must not be what waits for it.
        for total in [40, 64, 256] {
            assert_eq!(room(Some((crate::health::UPDATE_ROOM, total * GB))), Room::Short, "{total}");
        }
        assert_eq!(room(Some((7 * GB, 64 * GB))), Room::Plenty);
        // It gives way before the "getting full" notice comes (space::level).
        for total in [64, 128, 500, 2000, 8000] {
            let low = (0..200 * 4).map(|q| q * GB / 4).find(|f| room(Some((*f, total * GB))) == Room::Plenty).unwrap();
            assert!(total < 100 || crate::space::level(low, total * GB) == crate::space::Level::Fine, "{total}");
        }
        assert_eq!(measured(Path::new("/nonexistent/discovery-homesnap")), None);
        assert!(measured(&std::env::temp_dir()).is_some());
    }

    #[test]
    fn earlier_copies_go_first_only_for_lack_of_room() {
        const GB: u64 = 1 << 30;
        let room = Some((9 * GB, 100 * GB));
        assert!(no_room("ERROR: Could not create subvolume: No space left on device", room));
        assert!(no_room("anything", Some((0, 100 * GB))));
        assert!(!no_room("ERROR: Could not create subvolume: Read-only file system", room));
        assert!(!no_room("ERROR: Could not create subvolume: Input/output error", None));
        for (why, goes) in [("No space left on device", true), ("Read-only file system", false)] {
            let (mut tries, mut cleared) = (0, 0);
            let r = made_or_cleared(
                &mut || {
                    tries += 1;
                    if tries == 1 { Err(util::Error(why.into())) } else { Ok(Some(PathBuf::from("new"))) }
                },
                &|e| no_room(e, room),
                &mut || cleared += 1,
            );
            assert_eq!((r.is_ok(), tries, cleared), if goes { (true, 2, 1) } else { (false, 1, 0) }, "{why}");
        }
    }

    #[test]
    fn what_goes_first_when_room_is_short() {
        let p = |n: &str| PathBuf::from(n);
        let have = vec![(1, p("a")), (2, p("b")), (3, p("c"))];
        assert_eq!(oldest_but_one(&have, None), Some(p("a")));
        assert_eq!(oldest_but_one(&have, Some(Path::new("a"))), Some(p("b")), "a backup copies from it");
        assert_eq!(oldest_but_one(&have[2..], None), None, "the newest stays");
        assert_eq!(oldest_but_one(&[], None), None);
        let now = 1_796_307_302;
        assert!(!outlived(now - 3600, now) && outlived(now - KEEP_HOURLY, now));
        assert!(outlived(now + 400 * 86_400, now), "named by a clock that was ahead");
    }

    #[test]
    fn names() {
        let t = 1_796_307_302; // 2026-12-03 14:15:02 UTC
        let n = snapshot_name(t);
        assert_eq!(n, "20261203-141502");
        assert_eq!(parse_name(&n), Some(t));
        assert_eq!(parse_name("garbage"), None);
    }

    #[test]
    fn an_edit_with_the_same_size_and_preserved_timestamp_is_not_hidden() {
        let base = std::env::temp_dir().join(format!("discovery-homesnap-signature-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let p = base.join("notes.txt");
        fs::write(&p, "old").unwrap();
        let a = fs::metadata(&p).unwrap();
        let modified = a.modified().unwrap();
        let first = file_signature(&a);
        assert_eq!(first, file_signature(&fs::metadata(&p).unwrap()));
        // An editor or a restore can preserve mtime even when content changes.
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&p, "new").unwrap();
        fs::File::options().write(true).open(&p).unwrap()
            .set_times(fs::FileTimes::new().set_modified(modified)).unwrap();
        let b = fs::metadata(&p).unwrap();
        assert_eq!(a.len(), b.len());
        assert_eq!(modified, b.modified().unwrap());
        assert_ne!(first, file_signature(&b), "the changed copy must still be offered in history");
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_link_out_of_the_snapshot_is_not_an_earlier_copy() {
        let base = std::env::temp_dir().join(format!("discovery-homesnap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let snap = base.join("@home-history/20261203-141502");
        fs::create_dir_all(snap.join("guest/Documents")).unwrap();
        fs::write(snap.join("guest/Documents/notes.md"), "then").unwrap();
        // A second drive, opened in the home folder through a link.
        fs::create_dir_all(base.join("drive")).unwrap();
        fs::write(base.join("drive/notes.md"), "now").unwrap();
        std::os::unix::fs::symlink(base.join("drive"), snap.join("guest/Data")).unwrap();
        // A link that stays inside the snapshot is still history.
        std::os::unix::fs::symlink("Documents", snap.join("guest/Papers")).unwrap();
        assert!(inside(&snap, &snap.join("guest/Documents/notes.md")));
        assert!(inside(&snap, &snap.join("guest/Papers/notes.md")));
        assert!(inside(&snap, &snap.join("guest/Data")), "the link itself was in the home folder then");
        assert!(!inside(&snap, &snap.join("guest/Data/notes.md")), "today's file on the other drive");
        assert!(inside(&snap, &snap));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn retention() {
        let now = 1_796_307_302;
        let h = 3600;
        // one snapshot per hour for 10 days
        let times: Vec<i64> = (0..240).map(|i| now - i * h).collect();
        let drop = to_drop(times.clone(), now);
        let kept: Vec<i64> = times.iter().copied().filter(|t| !drop.contains(t)).collect();
        // all 13 from the last 12 hours
        assert_eq!(kept.iter().filter(|t| now - **t <= 12 * h).count(), 13);
        // used every day, that is nothing older than a week or so
        assert!(kept.iter().all(|t| now - *t <= 8 * 86_400));
        // at most one per day beyond the hourly window
        let mut days: Vec<i64> = kept.iter().filter(|t| now - **t > 12 * h).map(|t| t.div_euclid(86_400)).collect();
        let n = days.len();
        days.dedup();
        assert_eq!(n, days.len());
        assert_eq!(n, 7);
    }

    #[test]
    fn the_snapshot_a_backup_copies_from_stays() {
        let (h, now) = (3600, 1_796_307_302);
        // One an hour for a day. A backup began 14 hours ago from the newest
        // one of then, and is still copying (or slept through the night).
        let have: Vec<(i64, PathBuf)> = (0..24).rev().map(|i| (now - i * h, PathBuf::from(format!("/top/@home-history/{}", snapshot_name(now - i * h))))).collect();
        let source = have.iter().find(|x| x.0 == now - 14 * h).unwrap().1.clone();
        let usual = paths_to_drop(&have, now, true, None);
        assert!(usual.contains(&source), "with no backup running it would go: {usual:?}");
        let during = paths_to_drop(&have, now, true, Some(&source));
        assert!(!during.contains(&source));
        assert_eq!(during.len(), usual.len() - 1, "everything else is thinned out as always");
        assert_eq!(usual.len(), to_drop(have.iter().map(|x| x.0).collect(), now).len());
    }

    #[test]
    fn copies_from_a_clock_far_ahead_do_not_stay_for_years() {
        let now = 1_796_307_302;
        let at = |t: i64| (t, PathBuf::from(snapshot_name(t)));
        let ahead = at(now + 5 * 365 * 86_400);
        let with = |days: i64| (0..days).map(|d| at(now - d * 86_400)).chain([ahead.clone()]).collect::<Vec<_>>();
        assert_eq!(paths_to_drop(&with(7), now, true, None), vec![ahead.1.clone()]);
        assert!(paths_to_drop(&with(3), now, true, None).is_empty(), "little else is there");
        assert!(paths_to_drop(&with(7), now, false, None).is_empty(), "or is it the clock of now?");
    }

    #[test]
    fn time_away_does_not_clear_the_copies() {
        let (h, d) = (3600, 86_400);
        // Used for five days (a copy every hour), then switched off for a month.
        let left = 1_796_307_302;
        let before: Vec<i64> = (0..120).map(|i| left - i * h).collect();
        let back = left + 30 * d;
        let drop = to_drop(before.clone(), back);
        let kept: Vec<i64> = before.iter().copied().filter(|t| !drop.contains(t)).collect();
        // One for each day before leaving, the last one taken among them.
        assert!(kept.contains(&left));
        assert!((5..=6).contains(&kept.len()), "{}", kept.len());
        // A week of use later, the days before the time away have made room.
        let mut all = before.clone();
        all.extend((0..8 * 24).map(|i| back + i * h));
        let now = back + 8 * d;
        let drop = to_drop(all.clone(), now);
        assert!(all.iter().filter(|t| !drop.contains(t)).all(|t| *t >= back));
    }
}
