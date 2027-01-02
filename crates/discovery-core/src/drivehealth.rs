//! Is the drive itself wearing out? (build 5.28)
//!
//! Three things are read, none of which writes to the drive:
//! - what the drive says about itself (SMART, through `smartctl`),
//! - the errors Btrfs has counted on it (`btrfs device stats`),
//! - a monthly read-through of everything on it that compares each block
//!   with its checksum (`btrfs scrub`), on mains power only.
//! The health check turns them into plain lines; a failing drive also
//! raises a notice, because that is the moment to make a backup.

use crate::health::Check;
use crate::layout::Layout;
use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// What a drive reports about itself. Every field may be missing: USB
/// adapters often pass nothing through.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Smart {
    pub passed: Option<bool>,
    /// A current pre-failure attribute is at or below its threshold.
    pub prefail_threshold: bool,
    /// NVMe: percent of the rated life used (can pass 100).
    pub used_percent: Option<u64>,
    pub spare: Option<u64>,
    pub spare_threshold: Option<u64>,
    pub critical_warning: Option<u64>,
    pub media_errors: Option<u64>,
    /// SATA: sectors moved aside, and sectors waiting to be.
    pub reallocated: Option<u64>,
    pub pending: Option<u64>,
}

impl Smart {
    pub fn knows_anything(&self) -> bool {
        *self != Smart::default()
    }
}

/// Read `smartctl --json -H -A DEVICE` output.
pub fn parse_smart(json: &str) -> Smart {
    let Ok(v) = serde_json::from_str::<Value>(json) else {
        return Smart::default();
    };
    let n = |x: &Value| x.as_u64();
    let nv = &v["nvme_smart_health_information_log"];
    let attr = |id: u64| v["ata_smart_attributes"]["table"].as_array().and_then(|t| t.iter().find(|a| a["id"].as_u64() == Some(id))).and_then(|a| a["raw"]["value"].as_u64());
    // smartctl's exit status is a bitmask: bit 3 is failed overall status,
    // bit 4 is a current pre-failure attribute at/below threshold.
    // https://www.smartmontools.org/static/doxygen/smartctl_8h_source.html
    let flags = v["smartctl"]["exit_status"].as_u64().unwrap_or(0);
    Smart {
        passed: if flags & 8 != 0 { Some(false) } else { v["smart_status"]["passed"].as_bool() },
        prefail_threshold: flags & 16 != 0,
        used_percent: n(&nv["percentage_used"]),
        spare: n(&nv["available_spare"]),
        spare_threshold: n(&nv["available_spare_threshold"]),
        critical_warning: n(&nv["critical_warning"]),
        media_errors: n(&nv["media_errors"]),
        reallocated: attr(5),
        pending: attr(197),
    }
}

/// A plain health-check line for what the drive reports, or None when it
/// reports nothing.
pub fn smart_check(s: &Smart) -> Option<Check> {
    if !s.knows_anything() {
        return None;
    }
    let backup = "Copy what matters to another drive now (Ground Control \u{203a} Back up your files), then plan to replace this one.";
    // An NVMe drive's warning is a set of flags, and smartctl says "failed"
    // for any of them. On its own, 2 means too hot (or too cold) right now,
    // which passes by itself and says nothing about wear.
    let only_temperature = s.critical_warning == Some(2);
    if s.prefail_threshold {
        return Some(Check::problem("The drive says it may fail soon", backup));
    }
    if s.passed == Some(false) && !only_temperature {
        return Some(Check::problem("The drive reports that it is failing", backup));
    }
    if s.critical_warning.unwrap_or(0) != 0 && !only_temperature {
        return Some(Check::problem("The drive is raising a warning about itself", backup));
    }
    if let (Some(a), Some(t)) = (s.spare, s.spare_threshold) {
        // Zero of a needed zero: the drive does not report it (some cheap
        // drives, virtual computers). One that ran out also warns above.
        if a <= t && t > 0 {
            return Some(Check::problem(format!("The drive has almost no spare room left for worn-out parts ({a}% left)"), backup));
        }
    }
    if s.pending.unwrap_or(0) > 0 {
        return Some(Check::problem(format!("The drive has {} spots it can no longer read reliably", s.pending.unwrap_or(0)), backup));
    }
    if s.media_errors.unwrap_or(0) > 0 {
        return Some(Check::problem(format!("The drive has reported {} errors reading or writing data", s.media_errors.unwrap_or(0)), backup));
    }
    if s.reallocated.unwrap_or(0) > 100 {
        return Some(Check::problem(format!("The drive has set aside {} worn-out spots", s.reallocated.unwrap_or(0)), backup));
    }
    if only_temperature {
        return Some(Check::note("The drive was too hot or too cold when it was checked", "It slows down to protect itself and nothing is lost. If this keeps coming back, make sure air can get to the computer."));
    }
    if let Some(u) = s.used_percent.filter(|u| *u >= 90) {
        return Some(Check::note(format!("The drive has used {u}% of the writing it was built for"), "It can keep working for a long time yet, but keep a backup on another drive (Ground Control \u{203a} Back up your files)."));
    }
    if s.reallocated.unwrap_or(0) > 0 {
        return Some(Check::note(format!("The drive has set aside {} worn-out spots", s.reallocated.unwrap_or(0)), "A few are normal on an older drive. If the number grows, keep a backup and plan to replace it."));
    }
    // Ordinary attributes alone do not establish overall health. An
    // explicitly clear NVMe critical-warning field is a health assessment.
    if s.passed.is_none() && s.critical_warning != Some(0) {
        let detail = match s.used_percent {
            Some(u) => format!("It reports {u}% of its rated life used, but did not report an overall health result."),
            None => "Some measurements were available, but the drive did not report an overall health result.".into(),
        };
        return Some(Check::note("The drive's overall health could not be checked", detail));
    }
    Some(Check::good(match s.used_percent {
        Some(u) => format!("The drive reports that it is healthy ({u}% of its rated life used)"),
        None => "The drive reports that it is healthy".to_string(),
    }))
}

/// True when a drive is attached through USB (an adapter, a dock or a
/// Framework Storage Expansion Card), from where its /sys entry sits.
pub fn on_usb(disk: &str) -> bool {
    let name = disk.rsplit('/').next().unwrap_or(disk);
    std::fs::canonicalize(format!("/sys/class/block/{name}")).map(|p| sys_path_is_usb(&p.to_string_lossy())).unwrap_or(false)
}

fn sys_path_is_usb(path: &str) -> bool {
    path.split('/').any(|c| c.starts_with("usb") && c[3..].chars().all(|ch| ch.is_ascii_digit()) && c.len() > 3)
}

/// Ask a drive about itself. Never asks a drive on USB (build 5.31): even
/// smartctl's automatic choice sends adapter commands that some USB bridges
/// answer by resetting, and the system may be running from that drive.
/// Never tries vendor-specific USB adapter modes either.
pub fn read_smart(disk: &str) -> Smart {
    if !util::have("smartctl") || on_usb(disk) {
        return Smart::default();
    }
    util::run(&["smartctl", "--json", "-n", "standby", "-H", "-A", disk]).map(|o| parse_smart(&o.out)).unwrap_or_default()
}

/// The sum of the error counters in `btrfs device stats` output.
pub fn btrfs_errors(stats: &str) -> u64 {
    stats.lines().filter(|l| l.contains("_errs")).filter_map(|l| l.split_whitespace().last()?.parse::<u64>().ok()).sum()
}

/// The result of the last read-through.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scrub {
    pub when: i64,
    /// False when it was stopped or could not run.
    pub finished: bool,
    pub corrected: u64,
    pub uncorrectable: u64,
    /// The scrub command explicitly reported uncorrectable errors, even if
    /// the raw counter could not be retrieved.
    #[serde(default)]
    pub reported_uncorrectable: bool,
}

/// Read `btrfs scrub status -R` (raw counters) or the plain summary.
pub fn parse_scrub(status: &str, when: i64) -> Scrub {
    let num = |key: &str| status.lines().find_map(|l| l.trim().strip_prefix(key).map(|v| v.trim_start_matches(':').trim())).and_then(|v| v.split_whitespace().next()).and_then(|v| v.parse::<u64>().ok());
    let finished = status.lines().any(|l| l.trim().starts_with("Status:") && l.contains("finished"));
    Scrub { when, finished, corrected: num("corrected_errors").unwrap_or(0), uncorrectable: num("uncorrectable_errors").unwrap_or(0), reported_uncorrectable: false }
}

fn scrub_result(code: i32, status: Option<&str>, when: i64) -> Scrub {
    let status = status.unwrap_or("");
    let mut s = parse_scrub(status, when);
    if code == 3 {
        s.finished = true;
        s.reported_uncorrectable = true;
    } else {
        let has_count = |key: &str| status.lines().any(|l| {
            l.trim().strip_prefix(key).and_then(|v| v.trim_start_matches(':').split_whitespace().next())
                .is_some_and(|v| v.parse::<u64>().is_ok())
        });
        s.finished = code == 0 && s.finished && has_count("corrected_errors") && has_count("uncorrectable_errors");
    }
    s
}

pub fn scrub_file(l: &Layout) -> std::path::PathBuf {
    l.state.join("scrub.json")
}

pub fn last_scrub(l: &Layout) -> Option<Scrub> {
    serde_json::from_str(&util::read_opt(&scrub_file(l))?).ok()
}

/// Is a read-through due? Monthly, and sooner after one that did not finish.
pub fn scrub_due(last: Option<&Scrub>, now: i64) -> bool {
    match last {
        None => true,
        // A corrected clock must not postpone drive checks until the
        // incorrect timestamp catches up with the real date.
        Some(s) if s.when > now => true,
        // Asked once a day, at about the same hour: a full day would often
        // just miss, and the rest would wait for the day after.
        Some(s) if !s.finished => now.saturating_sub(s.when) > 20 * 3600,
        Some(s) => now.saturating_sub(s.when) > 30 * 86_400,
    }
}

/// Where to start the read-through of the filesystem mounted at `at`.
/// A check that also repairs must be started through a place that can be
/// written to. DiscoveryOS keeps "/" itself read-only (the same filesystem
/// stays writable at /home, /var and so on), and started there every check
/// ended at once with "Read-only file system" (seen on a 5.55 desktop), so
/// the drive was never checked. Gives another place the same filesystem is
/// mounted writable, or `at` and true when there is none: then the check
/// only reads (it still finds damage, it can't repair it).
pub fn scrub_place(mountinfo: &str, at: &str) -> (String, bool) {
    // "36 1 0:31 /@sys/5 / ro,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,ssd"
    let mut rows: Vec<(String, bool, String, String)> = mountinfo
        .lines()
        .filter_map(|l| {
            let (left, right) = l.split_once(" - ")?;
            let f: Vec<&str> = left.split_whitespace().collect();
            let mut r = right.split_whitespace();
            let (fstype, source, sb) = (r.next()?, r.next()?, r.next().unwrap_or(""));
            let rw = |opts: &str| opts.split(',').any(|o| o == "rw");
            Some((f.get(4)?.to_string(), rw(f.get(5)?) && rw(sb), fstype.to_string(), source.to_string()))
        })
        .collect();
    // The last row for a place is the one in use. Discard covered mounts
    // for every candidate, not just the original path: otherwise /home
    // could refer to an entirely different drive by the time scrub runs.
    let mut seen = std::collections::HashSet::new();
    rows.reverse();
    rows.retain(|r| seen.insert(r.0.clone()));
    rows.reverse();
    let Some((_, writable, fstype, source)) = rows.iter().rev().find(|r| r.0 == at).cloned() else { return (at.to_string(), false) };
    if writable {
        return (at.to_string(), false);
    }
    let same = |r: &&(String, bool, String, String)| r.1 && r.2 == fstype && r.3 == source && !r.0.contains("\\");
    for want in ["/home", "/var", "/root"] {
        if rows.iter().any(|r| same(&r) && r.0 == want) {
            return (want.to_string(), false);
        }
    }
    match rows.iter().find(same) {
        Some(r) => (r.0.clone(), false),
        None => (at.to_string(), true),
    }
}

/// Read everything on the system drive once and note the result.
pub fn scrub(l: &Layout, at: &str) -> Result<Scrub> {
    let (place, read_only) = scrub_place(&util::read_opt(std::path::Path::new("/proc/self/mountinfo")).unwrap_or_default(), at);
    let at = place.as_str();
    // -B: wait for it; idle I/O so the desktop never notices. One that sleep
    // or a shutdown cut short is carried on from where it stopped (5.54;
    // exit code 2 says there is none to carry on with), so a big, slow drive
    // gets read through over several sittings instead of never.
    let mut run = util::run(&["btrfs", "scrub", "resume", "-B", "-c", "3", at])?;
    if run.code == 2 {
        let mut argv = vec!["btrfs", "scrub", "start", "-B", "-c", "3"];
        if read_only {
            argv.push("-r");
        }
        argv.push(at);
        run = util::run(&argv)?;
    }
    let status = util::run(&["btrfs", "scrub", "status", "-R", at]).ok().filter(|o| o.code == 0);
    let s = scrub_result(run.code, status.as_ref().map(|o| o.out.as_str()), util::now_unix());
    let _ = std::fs::create_dir_all(&l.state);
    util::write_atomic(&scrub_file(l), serde_json::to_string(&s)?.as_bytes(), 0o644)?;
    Ok(s)
}

/// End the read-through that is going. Where it was is kept, and the next
/// one carries on from there.
pub fn scrub_stop(at: &str) {
    let (place, _) = scrub_place(&util::read_opt(std::path::Path::new("/proc/self/mountinfo")).unwrap_or_default(), at);
    let _ = util::run(&["btrfs", "scrub", "cancel", &place]);
}

pub fn scrub_check(s: &Scrub) -> Option<Check> {
    if !s.finished {
        return None;
    }
    let day = util::fmt_time(s.when, "%-d %B", true);
    Some(if s.uncorrectable > 0 {
        Check::problem(
            format!("{} damaged spots were found in files on the drive ({day})", s.uncorrectable),
            "The damaged files are named in the system log (journalctl -k | grep -i checksum). Bring them back with 'discovery restore FILE' or from a backup. This is often an early sign that the drive is failing.",
        )
    } else if s.reported_uncorrectable {
        Check::problem(format!("The drive reported uncorrectable damage ({day}); the number of damaged spots is unavailable"), "Copy what matters to another drive now. Check the system log for damaged files and run the health check again.")
    } else if s.corrected > 0 {
        Check::note(format!("{} damaged spots on the drive were found and repaired ({day})", s.corrected), "Nothing was lost. If this keeps happening the drive is wearing out: keep a backup on another drive.")
    } else {
        Check::good(format!("Everything on the drive was read and checked on {day}: no errors"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::health::Level;

    #[test]
    fn the_drive_check_starts_where_the_drive_can_be_written() {
        let mi = "36 1 0:31 /@sys/5 / ro,relatime shared:1 - btrfs /dev/nvme0n1p2 rw,ssd,subvol=/@sys/5\n\
40 36 0:33 /@home /home rw,relatime shared:5 - btrfs /dev/nvme0n1p2 rw,ssd,subvol=/@home\n\
41 36 0:34 /@var /var rw,relatime shared:6 - btrfs /dev/nvme0n1p2 rw,ssd\n\
50 36 8:1 / /mnt/Films rw,relatime - ext4 /dev/sda1 rw\n\
51 36 259:1 / /efi ro,relatime - vfat /dev/nvme0n1p1 rw\n";
        assert_eq!(scrub_place(mi, "/"), ("/home".to_string(), false));
        // The original writable /home is hidden under a different mount.
        // Only the topmost entry for a path can be reached by btrfs scrub.
        let covered = format!("{mi}\n60 40 8:5 / /home rw,relatime - ext4 /dev/sdb1 rw\n");
        assert_eq!(scrub_place(&covered, "/"), ("/var".to_string(), false));
        let both_covered = format!("{covered}61 41 8:6 / /var rw,relatime - ext4 /dev/sdb2 rw\n");
        assert_eq!(scrub_place(&both_covered, "/"), ("/".to_string(), true));
        // "/" writable (the protection is off): started there as before.
        assert_eq!(scrub_place(&mi.replace("/ ro,relatime shared:1", "/ rw,relatime shared:1"), "/"), ("/".to_string(), false));
        // Nowhere to write: a check that only reads.
        let only = mi.lines().next().unwrap();
        assert_eq!(scrub_place(only, "/"), ("/".to_string(), true));
        // Another drive's filesystem is never used for this one.
        let other = format!("{only}\n50 36 0:40 / /mnt/x rw - btrfs /dev/sda1 rw\n");
        assert_eq!(scrub_place(&other, "/"), ("/".to_string(), true));
        assert_eq!(scrub_place("", "/"), ("/".to_string(), false));
    }

    #[test]
    fn reads_an_nvme_drive() {
        let j = r#"{"smart_status":{"passed":true},"nvme_smart_health_information_log":{"critical_warning":0,"available_spare":100,"available_spare_threshold":10,"percentage_used":3,"media_errors":0}}"#;
        let s = parse_smart(j);
        assert_eq!((s.passed, s.used_percent, s.spare, s.spare_threshold), (Some(true), Some(3), Some(100), Some(10)));
        let c = smart_check(&s).unwrap();
        assert_eq!(c.level, Level::Good);
        assert!(c.title.contains("3%"));
    }

    #[test]
    fn a_failing_or_worn_drive_is_called_out() {
        let failing = parse_smart(r#"{"smart_status":{"passed":false}}"#);
        assert_eq!(smart_check(&failing).unwrap().level, Level::Problem);
        let no_spare = Smart { passed: Some(true), spare: Some(5), spare_threshold: Some(10), ..Default::default() };
        assert_eq!(smart_check(&no_spare).unwrap().level, Level::Problem);
        let not_told = Smart { passed: Some(true), used_percent: Some(0), spare: Some(0), spare_threshold: Some(0), ..Default::default() };
        assert_ne!(smart_check(&not_told).unwrap().level, Level::Problem);
        let worn = Smart { passed: Some(true), used_percent: Some(96), spare: Some(100), spare_threshold: Some(10), ..Default::default() };
        assert_eq!(smart_check(&worn).unwrap().level, Level::Note);
        let sata = parse_smart(r#"{"smart_status":{"passed":true},"ata_smart_attributes":{"table":[{"id":5,"raw":{"value":8}},{"id":197,"raw":{"value":0}}]}}"#);
        assert_eq!((sata.reallocated, sata.pending), (Some(8), Some(0)));
        assert_eq!(smart_check(&sata).unwrap().level, Level::Note);
        let pending = Smart { passed: Some(true), pending: Some(2), ..Default::default() };
        assert_eq!(smart_check(&pending).unwrap().level, Level::Problem);
    }

    #[test]
    fn smartctl_failure_bits_cannot_be_hidden_by_normal_attributes() {
        // smartctl exit bit 4: a current prefailure attribute at/below its
        // threshold, even if overall SMART status still reports PASSED.
        let s = parse_smart(r#"{"smartctl":{"exit_status":16},"smart_status":{"passed":true},"ata_smart_attributes":{"table":[{"id":5,"raw":{"value":0}},{"id":197,"raw":{"value":0}}]}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Problem);
        // A failed SMART status may be reported via the exit flags even
        // when the JSON health-status object is unavailable.
        let s = parse_smart(r#"{"smartctl":{"exit_status":8}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Problem);
        // Historic attribute failures alone are not current threshold failures.
        let s = parse_smart(r#"{"smartctl":{"exit_status":32},"smart_status":{"passed":true}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Good);
        // An NVMe temperature-only failure is still a temperature note.
        let s = parse_smart(r#"{"smartctl":{"exit_status":8},"smart_status":{"passed":false},"nvme_smart_health_information_log":{"critical_warning":2}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Note);
    }

    #[test]
    fn partial_smart_attributes_are_not_proof_of_health() {
        let s = parse_smart(r#"{"nvme_smart_health_information_log":{"percentage_used":3,"media_errors":0}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Note);
        assert!(!smart_check(&s).unwrap().title.contains("healthy"));
        // Missing overall health does not suppress a genuine error.
        let damaged = parse_smart(r#"{"nvme_smart_health_information_log":{"media_errors":3}}"#);
        assert_eq!(smart_check(&damaged).unwrap().level, Level::Problem);
        let s = parse_smart(r#"{"smart_status":{"passed":true},"nvme_smart_health_information_log":{"percentage_used":3}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Good);
        let s = parse_smart(r#"{"nvme_smart_health_information_log":{"critical_warning":0}}"#);
        assert_eq!(smart_check(&s).unwrap().level, Level::Good);
    }

    #[test]
    fn a_hot_drive_is_not_a_failing_one() {
        // What smartctl gives for an NVMe drive that is only too hot.
        let nvme = |warning: u32, errors: u32| parse_smart(&format!(r#"{{"smart_status":{{"passed":{}}},"nvme_smart_health_information_log":{{"critical_warning":{warning},"available_spare":100,"available_spare_threshold":10,"percentage_used":3,"media_errors":{errors}}}}}"#, warning == 0));
        assert_eq!(smart_check(&nvme(2, 0)).unwrap().level, Level::Note);
        // Hot and something else as well, or another warning: still a problem.
        for s in [nvme(2, 7), nvme(3, 0), nvme(4, 0), nvme(8, 0)] {
            assert_eq!(smart_check(&s).unwrap().level, Level::Problem, "{s:?}");
        }
    }

    #[test]
    fn a_drive_that_says_nothing_gets_no_line() {
        assert!(smart_check(&parse_smart("{}")).is_none());
        assert!(smart_check(&parse_smart("not json")).is_none());
        assert!(smart_check(&parse_smart(r#"{"smartctl":{"exit_status":2}}"#)).is_none());
    }

    #[test]
    fn counts_btrfs_errors() {
        let ok = "[/dev/mapper/discovery].write_io_errs    0\n[/dev/mapper/discovery].read_io_errs     0\n[/dev/mapper/discovery].flush_io_errs    0\n[/dev/mapper/discovery].corruption_errs  0\n[/dev/mapper/discovery].generation_errs  0\n";
        assert_eq!(btrfs_errors(ok), 0);
        assert_eq!(btrfs_errors(&ok.replace("corruption_errs  0", "corruption_errs  4").replace("read_io_errs     0", "read_io_errs     1")), 5);
    }

    #[test]
    fn reads_a_scrub_result() {
        let clean = "UUID:             1\nScrub started:    Mon Dec  7 03:00:00 2026\nStatus:           finished\nDuration:         0:04:10\n\tdata_extents_scrubbed: 100\n\tcsum_errors: 0\n\tcorrected_errors: 0\n\tuncorrectable_errors: 0\n";
        let s = parse_scrub(clean, 1_800_000_000);
        assert!(s.finished && s.corrected == 0 && s.uncorrectable == 0);
        assert_eq!(scrub_check(&s).unwrap().level, Level::Good);
        let bad = clean.replace("uncorrectable_errors: 0", "uncorrectable_errors: 2").replace("corrected_errors: 0\n\tun", "corrected_errors: 1\n\tun");
        let s = parse_scrub(&bad, 1_800_000_000);
        assert_eq!((s.corrected, s.uncorrectable), (1, 2));
        assert_eq!(scrub_check(&s).unwrap().level, Level::Problem);
        let running = parse_scrub("Status:           running\n", 5);
        assert!(scrub_check(&running).is_none());
    }

    #[test]
    fn a_missing_status_cannot_hide_damage_or_prove_a_clean_drive() {
        let damaged = scrub_result(3, None, 1_800_000_000);
        assert_eq!(scrub_check(&damaged).unwrap().level, Level::Problem);
        assert!(!scrub_result(0, None, 1_800_000_000).finished);
        let clean = "Status: finished\ncorrected_errors: 0\nuncorrectable_errors: 0";
        assert!(!scrub_result(1, Some(clean), 1_800_000_000).finished);
        assert_eq!(scrub_check(&scrub_result(0, Some(clean), 1_800_000_000)).unwrap().level, Level::Good);
    }

    #[test]
    fn a_read_through_is_due_monthly() {
        let now = 1_800_000_000;
        assert!(scrub_due(None, now));
        let done = Scrub { when: now - 10 * 86_400, finished: true, ..Default::default() };
        assert!(!scrub_due(Some(&done), now));
        let old = Scrub { when: now - 31 * 86_400, finished: true, ..Default::default() };
        assert!(scrub_due(Some(&old), now));
        let cut_short = Scrub { when: now - 2 * 86_400, finished: false, ..Default::default() };
        assert!(scrub_due(Some(&cut_short), now));
        // Cut short yesterday, and asked again a little earlier in the day
        // than it stopped: carried on today, not the day after.
        let yesterday = Scrub { when: now - 23 * 3600, finished: false, ..Default::default() };
        assert!(scrub_due(Some(&yesterday), now));
        let just_now = Scrub { when: now - 3600, finished: false, ..Default::default() };
        assert!(!scrub_due(Some(&just_now), now));
        // Bad RTC or a clock set far ahead and then corrected: a saved
        // future time must not suspend drive checks for years.
        let future = Scrub { when: now + 400 * 86_400, finished: true, ..Default::default() };
        assert!(scrub_due(Some(&future), now));
        let future_incomplete = Scrub { finished: false, ..future };
        assert!(scrub_due(Some(&future_incomplete), now));
    }

    #[test]
    fn usb_drives_are_recognised() {
        assert!(super::sys_path_is_usb("/sys/devices/pci0000:00/0000:00:14.0/usb2/2-1/2-1:1.0/host0/target0:0:0/0:0:0:0/block/sda"));
        assert!(!super::sys_path_is_usb("/sys/devices/pci0000:00/0000:00:06.0/0000:01:00.0/nvme/nvme0/nvme0n1"));
        assert!(!super::sys_path_is_usb("/sys/devices/virtual/block/usbstick"));
    }
}
