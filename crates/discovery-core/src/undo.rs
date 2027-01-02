//! Undo for changes made with the package manager directly. Before every
//! such change a read-only copy of the running system is taken (it costs
//! almost no space). "discovery undo" builds a new system version from that
//! copy and switches to it at the next restart, like an update does.

use crate::deploy::{self, EtcBase, Plan, Work};
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use crate::bail;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// How many copies to keep, and for how long.
pub const KEEP: usize = 10;
pub const KEEP_DAYS: i64 = 14;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Point {
    /// Named like a version: 20261203.141502.
    pub id: String,
    /// The system version the copy was taken from.
    pub version: String,
    /// The command that was about to run, for the list shown to the person.
    pub what: String,
    pub time: i64,
}

fn record(l: &Layout, id: &str) -> PathBuf {
    l.undo_records().join(format!("{id}.json"))
}

/// /etc as it was right after the change, used to tell the package
/// manager's edits from the person's own later ones.
fn etc_after(l: &Layout, id: &str) -> PathBuf {
    l.undo_records().join(format!("{id}.etc"))
}

pub fn list(l: &Layout) -> Vec<Point> {
    let mut v: Vec<Point> = fs::read_dir(l.undo_records())
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".json"))
                .filter_map(|e| fs::read_to_string(e.path()).ok())
                .filter_map(|t| serde_json::from_str::<Point>(&t).ok())
                .filter(|p| deploy::valid_id(&p.id) && l.undo_dir().join(&p.id).is_dir())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.id.cmp(&a.id));
    v
}

fn drop_point(l: &Layout, id: &str) {
    let snap = l.undo_dir().join(id);
    if snap.exists() {
        if let Err(e) = deploy::delete_subvolume(l, &snap) {
            util::log(&format!("could not remove the undo copy {id}: {e}"));
            return;
        }
    }
    let _ = fs::remove_file(record(l, id));
    let _ = fs::remove_dir_all(etc_after(l, id));
    let _ = fs::remove_dir_all(etc_after(l, id).with_extension("etc.part"));
}

/// Which copies to remove: beyond the newest KEEP, older than KEEP_DAYS, or
/// belonging to a version that no longer exists. The newest one does not
/// go by age (5.55): after two weeks away, the last change made before
/// leaving can still be undone for as long as its system version is kept.
pub fn expired(points: &[Point], versions: &[String], now: i64) -> Vec<String> {
    if versions.is_empty() {
        return Vec::new();
    }
    points
        .iter()
        .enumerate()
        .filter(|(n, p)| *n >= KEEP || (*n > 0 && now - p.time > KEEP_DAYS * 86_400) || !versions.contains(&p.version))
        .map(|(_, p)| p.id.clone())
        .collect()
}

pub fn prune(l: &Layout) {
    let points = list(l);
    let versions = deploy::list_ids(l);
    if versions.is_empty() {
        util::log("undo: skipped pruning because the system version inventory is unavailable");
        return;
    }
    // With a clock that may be years ahead, none goes for its age.
    let times: Vec<i64> = points.iter().map(|p| p.time).collect();
    let now = Some(util::now_unix()).filter(|n| util::may_age(*n, &times)).or(times.first().copied()).unwrap_or(0);
    for id in expired(&points, &versions, now) {
        drop_point(l, &id);
    }
    // Copies without a note (an interrupted run) are of no use. One made in
    // the last hour may be about to get its note: the package manager's hook
    // takes a copy whenever a change starts, also during a clean-up.
    if let Ok(rd) = fs::read_dir(l.undo_dir()) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if deploy::valid_id(&name) && !record(l, &name).is_file() && util::now_unix() - deploy::id_unix(&name) > 3600 {
                drop_point(l, &name);
            }
        }
    }
}

/// Take a copy of the running system. Called just before the package
/// manager changes anything.
pub fn take(l: &Layout, what: &str) -> Result<Point> {
    deploy::ensure_top(l)?;
    let booted = deploy::booted_id()?;
    fs::create_dir_all(l.undo_records())?;
    if !l.undo_dir().is_dir() {
        util::run_ok(&["btrfs", "subvolume", "create", util::path_str(&l.undo_dir())])?;
    }
    let mut id = deploy::new_id();
    while l.undo_dir().join(&id).exists() {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        id = deploy::new_id();
    }
    util::run_ok(&[
        "btrfs", "subvolume", "snapshot", "-r",
        util::path_str(&l.version_root(&booted)),
        util::path_str(&l.undo_dir().join(&id)),
    ])
    .ctx("could not take a copy of the system")?;
    let p = Point { id: id.clone(), version: booted, what: what.to_string(), time: util::now_unix() };
    util::write_atomic(&record(l, &id), serde_json::to_string_pretty(&p)?.as_bytes(), 0o644)?;
    prune(l);
    Ok(p)
}

/// Called right after the package manager finished: remember /etc as it
/// left it.
pub fn after_change(l: &Layout) -> Result<()> {
    deploy::ensure_top(l)?;
    let booted = deploy::booted_id()?;
    let Some(p) = list(l).into_iter().find(|p| p.version == booted) else { return Ok(()) };
    let dest = etc_after(l, &p.id);
    if dest.exists() {
        return Ok(());
    }
    let etc = l.version_root(&booted).join("etc");
    copy_after_settings(&etc, &dest)
}

fn copy_after_settings(etc: &std::path::Path, dest: &std::path::Path) -> Result<()> {
    let tmp = dest.with_extension("etc.part");
    match fs::remove_dir_all(&tmp) {
        Ok(()) => {},
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
        Err(e) => return Err(e.into()),
    }
    if let Err(e) = util::run_ok(&["cp", "-a", "--reflink=auto", util::path_str(etc), util::path_str(&tmp)]) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    util::settle_on(&tmp);
    fs::rename(&tmp, dest).ctx("could not publish the settings after the package change")
}

/// The copies that can be returned to from the running version, newest first.
pub fn available(l: &Layout) -> Result<Vec<Point>> {
    deploy::ensure_top(l)?;
    let booted = deploy::booted_id()?;
    Ok(list(l).into_iter().filter(|p| p.version == booted).collect())
}

/// Prepare a version that is the system as it was before a change. `nth` is
/// 1 for the most recent change, 2 for the one before it, and so on.
pub fn stage(l: &Layout, nth: usize, say: &mut dyn FnMut(&str)) -> Result<(Point, String)> {
    let points = available(l)?;
    if points.is_empty() {
        bail!("there is nothing to undo: no packages were installed or removed by hand since this version started being used");
    }
    let Some(p) = points.get(nth.wrapping_sub(1)).cloned() else { bail!("there are only {} changes to undo", points.len()) };
    let source = l.undo_dir().join(&p.id);
    let pin = deploy::pin_of(l, &source, &p.version).ok_or("the saved copy has no package date recorded")?;
    let after = etc_after(l, &p.id);
    // Settings changed since then (a new Wi-Fi network, a new password) are
    // carried over when it is known what the package change itself did.
    let etc_base = if after.is_dir() { EtcBase::Saved(after) } else { EtcBase::Skip };
    let plan = Plan { source, pin, origin: "undo", etc_base, work: Work::Nothing };
    let id = deploy::stage_version(l, &plan, say)?;
    Ok((p, id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(id: &str, version: &str, time: i64) -> Point {
        Point { id: id.into(), version: version.into(), what: "pacman -S x".into(), time }
    }

    #[test]
    fn interrupted_baseline_is_not_published() {
        let base = std::env::temp_dir().join(format!("discovery-undo-baseline-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let src = base.join("source");
        let dest = base.join("saved.etc");
        fs::create_dir_all(dest.with_extension("etc.part")).unwrap();
        fs::write(dest.with_extension("etc.part").join("partial"), "old").unwrap();
        assert!(copy_after_settings(&src, &dest).is_err());
        assert!(!dest.exists());
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("fstab"), "complete").unwrap();
        copy_after_settings(&src, &dest).unwrap();
        assert_eq!(fs::read_to_string(dest.join("fstab")).unwrap(), "complete");
        assert!(!dest.join("partial").exists());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn what_expires() {
        let now = 2_000_000_000;
        let versions = vec!["v1".to_string()];
        let mut points: Vec<Point> = (0..12).map(|n| p(&format!("id{n:02}"), "v1", now - n * 3600)).collect();
        assert_eq!(expired(&points, &versions, now), vec!["id10", "id11"]);
        points.truncate(3);
        points[1].time = now - 15 * 86_400;
        points[2].version = "gone".into();
        assert_eq!(expired(&points, &versions, now), vec!["id01", "id02"]);
        assert!(expired(&points[..1], &versions, now).is_empty());
        // The newest stays however old it is, until its version goes.
        points[0].time = now - 40 * 86_400;
        assert_eq!(expired(&points, &versions, now), vec!["id01", "id02"]);
        points[0].version = "gone".into();
        assert_eq!(expired(&points, &versions, now), vec!["id00", "id01", "id02"]);
        assert!(expired(&points, &[], now).is_empty(), "an unreadable inventory is not proof that every version is gone");
    }

    #[test]
    fn the_settings_kept_are_whole_after_a_power_cut() {
        util::power::cut(
            "undo",
            |m| {
                fs::create_dir_all(m.join("etc")).unwrap();
                fs::write(m.join("etc/fstab"), vec![b'a'; 9000]).unwrap();
            },
            |m| copy_after_settings(&m.join("etc"), &m.join("kept.etc")).unwrap(),
            |m| {
                // Not there at all is known to be missing; empty is not.
                if m.join("kept.etc").exists() {
                    assert_eq!(fs::metadata(m.join("kept.etc/fstab")).unwrap().len(), 9000);
                }
            },
        );
    }
}
