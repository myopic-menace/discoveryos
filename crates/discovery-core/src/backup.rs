//! A copy of your files on another drive (build 5.28).
//!
//! File history keeps earlier copies on the system drive itself, so it does
//! not survive that drive dying, being lost or being overwritten. This keeps
//! a second copy on a USB or second drive that the owner picks once:
//! - a drive with a Linux file system (ext4, Btrfs, XFS, F2FS) gets one dated
//!   folder per backup. Unchanged files are shared between them (hard
//!   links), so each one is a complete copy that costs only what changed;
//! - a drive formatted for other systems (exFAT, FAT, NTFS) gets one folder
//!   `latest`, and files that changed or were deleted since move to
//!   `changed/<date>` instead of being lost.
//! Either way the copy is plain folders and files that any computer can
//! read: Discovery backup/<computer>/….
//!
//! A backup runs about once a day when the drive is plugged in (a timer
//! looks hourly, and plugging the drive in looks at once). It copies from
//! the newest file-history snapshot, so files changing meanwhile cannot
//! leave it half-and-half.

use crate::careful::Drives;
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "Discovery backup";
const MOUNT_AT: &str = "/run/discovery/backup-drive";
/// A backup is due when the last good one is older than this (20 hours).
pub const EVERY: i64 = 20 * 3600;

/// Never worth a place on the backup drive: caches, the wastebasket, and
/// large things that download again by themselves. Patterns are rsync's,
/// counted from the folder that holds everyone's home.
pub const DEFAULT_SKIP: &[&str] = &[
    "/*/.cache/",
    "/*/.local/share/Trash/",
    "/*/.local/share/containers/",
    "/*/.local/share/Steam/steamapps/",
    "/*/.var/app/*/cache/",
    "/*/.var/app/com.valvesoftware.Steam/.local/share/Steam/steamapps/",
    "/*/.ollama/models/",
    "lost+found",
];

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    /// The chosen drive's file system id.
    pub uuid: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub fstype: String,
    /// Extra folders to leave out, as paths under /home ("al/Videos/raw").
    #[serde(default)]
    pub skip: Vec<String>,
    #[serde(default)]
    pub last_ok: i64,
    #[serde(default)]
    pub last_try: i64,
    #[serde(default)]
    pub last_error: String,
    /// Something worth knowing about the last good backup ("3 files could not be copied").
    #[serde(default)]
    pub last_note: String,
}

impl Config {
    pub fn name(&self) -> String {
        if self.label.is_empty() { "the backup drive".to_string() } else { format!("\u{201c}{}\u{201d}", self.label) }
    }
}

pub fn file(l: &Layout) -> PathBuf {
    l.state.join("backup.json")
}

pub fn load(l: &Layout) -> Option<Config> {
    serde_json::from_str::<Config>(&util::read_opt(&file(l))?).ok().filter(|c| !c.uuid.is_empty())
}

pub fn save(l: &Layout, c: &Config) -> Result<()> {
    fs::create_dir_all(&l.state)?;
    util::write_atomic(&file(l), serde_json::to_string_pretty(c)?.as_bytes(), 0o644)
}

pub fn forget(l: &Layout) {
    let _ = fs::remove_file(file(l));
}

#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub path: String,
    pub uuid: String,
    pub label: String,
    pub fstype: String,
    pub size: u64,
    pub mountpoint: Option<String>,
    pub model: String,
    /// Behind a drive lock (LUKS), so the copy cannot be read without its password.
    pub locked: bool,
}

impl Drive {
    pub fn title(&self) -> String {
        let name = if !self.label.is_empty() {
            self.label.clone()
        } else if !self.model.is_empty() {
            self.model.clone()
        } else {
            self.path.clone()
        };
        format!("{name} ({}, {})", util::human_size(self.size), self.fstype)
    }
}

/// Keeps permissions, owners and links, so dated folders can share files.
pub fn posix(fstype: &str) -> bool {
    matches!(fstype, "ext4" | "ext3" | "btrfs" | "xfs" | "f2fs")
}

fn usable(fstype: &str) -> bool {
    posix(fstype) || matches!(fstype, "exfat" | "vfat" | "ntfs")
}

/// Drives a backup could go to, from `lsblk -J -b -l -o
/// PATH,KNAME,PKNAME,UUID,LABEL,FSTYPE,SIZE,MOUNTPOINT,TYPE,MODEL`. Anything
/// on the drive the system itself is on is left out: a copy there is lost
/// together with the original.
pub fn parse_drives(lsblk_json: &str, system: &Drives) -> Vec<Drive> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else {
        return Vec::new();
    };
    let rows: Vec<&Value> = v["blockdevices"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let s = |r: &Value, k: &str| r[k].as_str().unwrap_or("").to_string();
    let parent = |kname: &str| rows.iter().find(|r| r["kname"].as_str() == Some(kname)).map(|r| (*r).clone());
    let mut out = Vec::new();
    for r in &rows {
        let (path, fstype) = (s(r, "path"), s(r, "fstype"));
        let size = r["size"].as_u64().or_else(|| r["size"].as_str().and_then(|x| x.parse().ok())).unwrap_or(0);
        if !usable(&fstype) || s(r, "uuid").is_empty() || size < (2u64 << 30) {
            continue;
        }
        // Walk up to the whole drive.
        let (mut on_system, mut model, mut locked) = (system.disks.contains(&path) || system.parts.contains(&path), s(r, "model"), s(r, "type") == "crypt");
        let mut up = s(r, "pkname");
        for _ in 0..6 {
            if up.is_empty() {
                break;
            }
            let dev = format!("/dev/{up}");
            if system.disks.contains(&dev) || system.parts.contains(&dev) {
                on_system = true;
            }
            let Some(p) = parent(&up) else { break };
            if model.is_empty() {
                model = s(&p, "model");
            }
            locked = locked || s(&p, "type") == "crypt" || s(&p, "fstype") == "crypto_LUKS";
            up = s(&p, "pkname");
        }
        let mp = s(r, "mountpoint");
        if on_system || mp == "/" || mp == "[SWAP]" || out.iter().any(|d: &Drive| d.uuid == s(r, "uuid")) {
            continue;
        }
        out.push(Drive { path, uuid: s(r, "uuid"), label: s(r, "label"), fstype, size, mountpoint: (!mp.is_empty()).then_some(mp), model: model.trim().to_string(), locked });
    }
    out
}

pub fn drives(system: &Drives) -> Vec<Drive> {
    let Ok(o) = util::run(&["lsblk", "-J", "-b", "-l", "-o", "PATH,KNAME,PKNAME,UUID,LABEL,FSTYPE,SIZE,MOUNTPOINT,TYPE,MODEL"]) else {
        return Vec::new();
    };
    // lsblk reads what the system noted when the drive appeared. Where that
    // is missing (a drive plugged in this very second), ask the drive itself.
    let Ok(mut v) = serde_json::from_str::<Value>(&o.out) else {
        return Vec::new();
    };
    if let Some(rows) = v["blockdevices"].as_array_mut() {
        for r in rows.iter_mut().filter(|r| r["fstype"].as_str().unwrap_or("").is_empty() && r["path"].as_str().is_some()) {
            let path = r["path"].as_str().unwrap_or("").to_string();
            let Ok(b) = util::run(&["blkid", "-o", "export", &path]) else { continue };
            for line in b.out.lines() {
                match line.split_once('=') {
                    Some(("TYPE", t)) => r["fstype"] = Value::String(t.to_string()),
                    Some(("UUID", u)) => r["uuid"] = Value::String(u.to_string()),
                    Some(("LABEL", l)) => r["label"] = Value::String(l.to_string()),
                    _ => {}
                }
            }
        }
    }
    parse_drives(&v.to_string(), system)
}

/// "2026-12-07_2145", in local time. Sorts by age.
pub fn stamp(unix: i64) -> String {
    util::fmt_time(unix, "%Y-%m-%d_%H%M", true)
}

pub fn is_stamp(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 15 && b.iter().enumerate().all(|(i, c)| match i {
        4 | 7 => *c == b'-',
        10 => *c == b'_',
        _ => c.is_ascii_digit(),
    })
}

/// Which dated folders to remove: the newest of each of the 14 most recent
/// days with a backup stays, then the newest of each of the 6 months before.
pub fn to_prune(names: &[String]) -> Vec<String> {
    let mut all: Vec<&String> = names.iter().filter(|n| is_stamp(n)).collect();
    all.sort();
    all.reverse();
    let (mut days, mut months, mut keep): (Vec<&str>, Vec<&str>, Vec<&String>) = (Vec::new(), Vec::new(), Vec::new());
    for n in &all {
        let (day, month) = (&n[..10], &n[..7]);
        if days.contains(&day) {
            continue; // an older one from a day already kept
        }
        if days.len() < 14 {
            days.push(day);
            keep.push(n);
        } else if !months.contains(&month) && !days.iter().any(|d| d.starts_with(month)) && months.len() < 6 {
            months.push(month);
            keep.push(n);
        }
    }
    all.into_iter().filter(|n| !keep.contains(n)).cloned().collect()
}

/// rsync's arguments. `link_dest`: the previous dated folder (Linux file
/// systems). `changed`: where replaced and deleted files go (other drives).
pub fn rsync_args(posix: bool, src: &str, dest: &str, link_dest: Option<&str>, changed: Option<&str>, skip: &[String], progress: bool) -> Vec<String> {
    let mut a: Vec<String> = vec!["rsync".into()];
    if posix {
        a.extend(["-aHAX", "--numeric-ids"].map(String::from));
        if let Some(l) = link_dest {
            a.push(format!("--link-dest={l}"));
        }
    } else {
        // No owners, permissions or links there; times are kept, to the 2 seconds FAT can store.
        a.extend(["-rt", "--modify-window=2", "--delete", "--delete-excluded"].map(String::from));
        if let Some(c) = changed {
            a.push("--backup".into());
            a.push(format!("--backup-dir={c}"));
        }
    }
    a.push("--one-file-system".into());
    if progress {
        a.push("--info=progress2".into());
    }
    for s in DEFAULT_SKIP {
        a.push(format!("--exclude={s}"));
    }
    for s in skip {
        let s = s.trim().trim_matches('/');
        if !s.is_empty() {
            a.push(format!("--exclude=/{s}/"));
        }
    }
    a.push(format!("{}/", src.trim_end_matches('/')));
    a.push(format!("{}/", dest.trim_end_matches('/')));
    a
}

/// A path under /home as kept in the skip list ("al/Videos"), or None when
/// it is not under /home.
pub fn skip_entry(path: &str, cwd: &Path) -> Option<String> {
    let abs = crate::careful::tidy(path, cwd);
    let rel = abs.strip_prefix("/home/")?.trim_matches('/').to_string();
    (!rel.is_empty()).then_some(rel)
}

pub fn host() -> String {
    let h = util::read_opt(Path::new("/etc/hostname")).unwrap_or_default();
    let h: String = h.trim().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == '.').collect();
    if h.is_empty() || h.starts_with('.') { "this-computer".to_string() } else { h }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    /// Where the copy is, as the person finds it on the drive.
    pub folder: String,
    /// Empty, or something worth knowing.
    pub note: String,
    /// The drive was mounted for the backup and is safe to unplug again.
    pub unplug_ok: bool,
}

fn dated(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir).map(|d| d.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| is_stamp(n) && dir.join(n).is_dir()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn rsync(args: &[String], interactive: bool) -> Result<(i32, String)> {
    let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
    if interactive {
        return Ok((util::run_tty(&argv, &[])?, String::new()));
    }
    let o = util::run(&argv)?;
    Ok((o.code, o.err))
}

/// What rsync's exit code means for a backup: Ok(note) or Err(why).
pub fn rsync_result(code: i32, said: &str) -> std::result::Result<String, String> {
    let full = said.contains("No space left on device");
    match code {
        0 | 24 => Ok(String::new()),
        _ if full => Err("the backup drive is full".to_string()),
        23 => Ok("Some files could not be copied (the details are in /var/log/discovery/discovery.log).".to_string()),
        20 => Err("it was stopped".to_string()),
        c => Err(format!("copying stopped with an error (rsync {c})")),
    }
}

/// Copy `source` (a folder holding everyone's home) to the backup folder at
/// `mount` now. Split from `run` so it can be tried on any two folders.
pub fn copy(source: &Path, mount: &Path, fstype: &str, skip: &[String], now: i64, interactive: bool) -> Result<(String, String)> {
    let root = mount.join(FOLDER).join(host());
    fs::create_dir_all(&root).ctx("the backup folder could not be made on the drive (is it read-only?)")?;
    let src = util::path_str(source).to_string();
    if posix(fstype) {
        let name = stamp(now);
        let part = root.join(format!("{name}.part"));
        for attempt in 0..2 {
            let _ = fs::remove_dir_all(&part);
            let before = dated(&root);
            let link = before.last().map(|p| format!("../{p}"));
            let (code, said) = rsync(&rsync_args(true, &src, util::path_str(&part), link.as_deref(), None, skip, interactive), interactive)?;
            match rsync_result(code, &said) {
                Ok(note) => {
                    let done = root.join(&name);
                    let _ = fs::remove_dir_all(&done);
                    fs::rename(&part, &done).ctx("the finished backup could not be put in place")?;
                    let latest = root.join("latest");
                    let _ = fs::remove_file(&latest);
                    let _ = std::os::unix::fs::symlink(&name, &latest);
                    for old in to_prune(&dated(&root)) {
                        let _ = fs::remove_dir_all(root.join(old));
                    }
                    if !said.trim().is_empty() {
                        util::log(&format!("backup: rsync said: {}", said.lines().take(20).collect::<Vec<_>>().join(" | ")));
                    }
                    return Ok((format!("{FOLDER}/{}/{name}", host()), note));
                }
                Err(why) => {
                    let _ = fs::remove_dir_all(&part);
                    // A full drive: let the oldest backup go and try once more.
                    if why.contains("full") && attempt == 0 && before.len() > 1 {
                        let _ = fs::remove_dir_all(root.join(&before[0]));
                        continue;
                    }
                    crate::bail!("{why}");
                }
            }
        }
        crate::bail!("the backup drive is full");
    }
    let name = stamp(now);
    let latest = root.join("latest");
    fs::create_dir_all(&latest)?;
    let changed = root.join("changed").join(&name);
    let (code, said) = rsync(&rsync_args(false, &src, util::path_str(&latest), None, Some(util::path_str(&changed)), skip, interactive), interactive)?;
    // Earlier versions are kept for about two months.
    let old = stamp(now - 60 * 86_400);
    if let Ok(rd) = fs::read_dir(root.join("changed")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if is_stamp(&n) && n < old {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    match rsync_result(code, &said) {
        Ok(note) => {
            if !said.trim().is_empty() {
                util::log(&format!("backup: rsync said: {}", said.lines().take(20).collect::<Vec<_>>().join(" | ")));
            }
            Ok((format!("{FOLDER}/{}/latest", host()), note))
        }
        Err(why) => crate::bail!("{why}"),
    }
}

/// Back up now to the chosen drive. The drive must be plugged in (and, when
/// it has its own lock, unlocked).
pub fn run(l: &Layout, cfg: &mut Config, system: &Drives, interactive: bool) -> Result<Outcome> {
    let _lock = util::Lock::take(&l.run.join("backup.lock")).ctx("a backup is already running")?;
    let now = util::now_unix();
    cfg.last_try = now;
    let r = run_inner(l, cfg, system, now, interactive);
    match &r {
        Ok(o) => {
            cfg.last_ok = now;
            cfg.last_error.clear();
            cfg.last_note = o.note.clone();
        }
        Err(e) => cfg.last_error = e.to_string(),
    }
    let _ = save(l, cfg);
    r
}

fn run_inner(l: &Layout, cfg: &Config, system: &Drives, now: i64, interactive: bool) -> Result<Outcome> {
    let Some(d) = drives(system).into_iter().find(|d| d.uuid == cfg.uuid) else {
        crate::bail!("{} is not plugged in (or is still locked: open it in Files first)", cfg.name());
    };
    // From the newest file-history snapshot when there is one.
    let _ = crate::deploy::ensure_top(l);
    let source = crate::homesnap::list(l).last().map(|x| x.1.clone()).filter(|p| p.is_dir()).unwrap_or_else(|| PathBuf::from("/home"));
    let (mount, ours) = match &d.mountpoint {
        Some(m) => (PathBuf::from(m), false),
        None => {
            fs::create_dir_all(MOUNT_AT)?;
            let dev = format!("UUID={}", d.uuid);
            let mut argv = vec!["mount", "-o", "rw,nosuid,nodev"];
            if d.fstype == "ntfs" {
                argv.extend(["-t", "ntfs3"]);
            }
            argv.extend([dev.as_str(), MOUNT_AT]);
            util::run_ok(&argv).ctx("the backup drive could not be opened")?;
            (PathBuf::from(MOUNT_AT), true)
        }
    };
    let r = copy(&source, &mount, &d.fstype, &cfg.skip, now, interactive);
    let _ = util::run(&["sync", "-f", util::path_str(&mount)]);
    let mut unplug_ok = false;
    if ours {
        unplug_ok = util::run(&["umount", MOUNT_AT]).map(|o| o.code == 0).unwrap_or(false);
    }
    let (folder, note) = r?;
    Ok(Outcome { folder, note, unplug_ok })
}

/// Should the hourly look start a backup?
pub fn due(cfg: &Config, now: i64) -> bool {
    // After a failure wait an hour before trying again, never a whole day.
    let waited = if cfg.last_try > cfg.last_ok { now - cfg.last_try >= 3600 } else { true };
    now - cfg.last_ok >= EVERY && waited
}

pub fn present(uuid: &str) -> bool {
    !uuid.is_empty() && uuid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && Path::new("/dev/disk/by-uuid").join(uuid).exists()
}

/// "today", "yesterday", "5 days ago".
pub fn ago(then: i64, now: i64) -> String {
    match (now - then).max(0) / 86_400 {
        0 if now - then < 3600 => "just now".to_string(),
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        n => format!("{n} days ago"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSBLK: &str = r#"{"blockdevices":[
      {"path":"/dev/nvme0n1","kname":"nvme0n1","pkname":null,"uuid":null,"label":null,"fstype":null,"size":500107862016,"mountpoint":null,"type":"disk","model":"WD_BLACK SN770"},
      {"path":"/dev/nvme0n1p1","kname":"nvme0n1p1","pkname":"nvme0n1","uuid":"AAAA-BBBB","label":"DISCOVERY","fstype":"vfat","size":4294967296,"mountpoint":"/efi","type":"part","model":null},
      {"path":"/dev/nvme0n1p2","kname":"nvme0n1p2","pkname":"nvme0n1","uuid":"1111","label":"DiscoveryOS (locked)","fstype":"crypto_LUKS","size":400000000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/mapper/discovery","kname":"dm-0","pkname":"nvme0n1p2","uuid":"2222","label":"DiscoveryOS","fstype":"btrfs","size":400000000000,"mountpoint":"/","type":"crypt","model":null},
      {"path":"/dev/nvme0n1p3","kname":"nvme0n1p3","pkname":"nvme0n1","uuid":"3333","label":"Data","fstype":"ext4","size":90000000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/sda","kname":"sda","pkname":null,"uuid":null,"label":null,"fstype":null,"size":1000204886016,"mountpoint":null,"type":"disk","model":"Portable SSD T7 "},
      {"path":"/dev/sda1","kname":"sda1","pkname":"sda","uuid":"4444","label":"Backups","fstype":"ext4","size":1000203837440,"mountpoint":"/run/media/al/Backups","type":"part","model":null},
      {"path":"/dev/sdb","kname":"sdb","pkname":null,"uuid":null,"label":null,"fstype":null,"size":64000000000,"mountpoint":null,"type":"disk","model":"Ultra"},
      {"path":"/dev/sdb1","kname":"sdb1","pkname":"sdb","uuid":"5555-6666","label":"","fstype":"exfat","size":63999000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/sdc","kname":"sdc","pkname":null,"uuid":"2026-12-07-00","label":"DISCOVERY_INSTALL","fstype":"iso9660","size":4000000000,"mountpoint":null,"type":"disk","model":"Stick"},
      {"path":"/dev/sdd1","kname":"sdd1","pkname":"sdd","uuid":"7777","label":"Vault","fstype":"crypto_LUKS","size":500000000000,"mountpoint":null,"type":"part","model":null},
      {"path":"/dev/mapper/luks-7777","kname":"dm-1","pkname":"sdd1","uuid":"8888","label":"Vault","fstype":"btrfs","size":499000000000,"mountpoint":null,"type":"crypt","model":null}
    ]}"#;

    fn system() -> Drives {
        Drives { disks: vec!["/dev/nvme0n1".into()], parts: vec!["/dev/nvme0n1p1".into(), "/dev/nvme0n1p2".into(), "/dev/dm-0".into()] }
    }

    #[test]
    fn offers_other_drives_only() {
        let d = parse_drives(LSBLK, &system());
        let ids: Vec<&str> = d.iter().map(|x| x.uuid.as_str()).collect();
        assert_eq!(ids, vec!["4444", "5555-6666", "8888"], "nothing on the system's own drive, no installer stick, no locked drive itself");
        assert_eq!(d[0].model, "Portable SSD T7");
        assert_eq!(d[0].mountpoint.as_deref(), Some("/run/media/al/Backups"));
        assert!(!d[0].locked && d[2].locked, "the copy on Vault is behind its own lock");
        assert!(d[1].title().starts_with("Ultra ("));
        assert!(parse_drives("nonsense", &system()).is_empty());
    }

    #[test]
    fn dated_folders_thin_out_with_age() {
        assert!(is_stamp("2026-12-07_2145") && !is_stamp("latest") && !is_stamp("2026-12-07_2145.part") && !is_stamp("../../etc/passwd"));
        let mut names: Vec<String> = Vec::new();
        // Two a day for 20 days in December, one a day through November and October.
        for d in 1..=20 {
            names.push(format!("2026-12-{d:02}_0900"));
            names.push(format!("2026-12-{d:02}_1800"));
        }
        for d in 1..=30 {
            names.push(format!("2026-11-{d:02}_0900"));
            names.push(format!("2026-10-{d:02}_0900"));
        }
        names.push("latest".into());
        let gone = to_prune(&names);
        let kept: Vec<&String> = names.iter().filter(|n| is_stamp(n) && !gone.contains(n)).collect();
        assert_eq!(kept.len(), 16, "{kept:?}");
        assert!(kept.contains(&&"2026-12-20_1800".to_string()) && !kept.contains(&&"2026-12-20_0900".to_string()), "the newest of a day");
        assert!(kept.contains(&&"2026-12-07_1800".to_string()) && !kept.contains(&&"2026-12-06_1800".to_string()), "14 days");
        assert!(kept.contains(&&"2026-11-30_0900".to_string()) && kept.contains(&&"2026-10-30_0900".to_string()), "then one a month");
        assert!(!gone.contains(&"latest".to_string()));
        assert!(to_prune(&["2026-12-01_0900".to_string()]).is_empty(), "the only backup always stays");
    }

    #[test]
    fn rsync_is_told_the_right_things() {
        let a = rsync_args(true, "/run/discovery/top/@home-history/x", "/mnt/b/2026.part", Some("../2026-12-06_0900"), None, &["al/Videos/raw/".into()], false);
        assert_eq!(a[0], "rsync");
        assert!(a.contains(&"-aHAX".to_string()) && a.contains(&"--link-dest=../2026-12-06_0900".to_string()));
        assert!(a.contains(&"--exclude=/*/.cache/".to_string()) && a.contains(&"--exclude=/al/Videos/raw/".to_string()));
        assert!(!a.iter().any(|x| x == "--delete"), "a fresh dated folder needs no deleting");
        assert_eq!(&a[a.len() - 2..], &["/run/discovery/top/@home-history/x/".to_string(), "/mnt/b/2026.part/".to_string()]);
        let b = rsync_args(false, "/home", "/mnt/b/latest", None, Some("/mnt/b/changed/2026-12-07_0900"), &[], true);
        assert!(b.contains(&"-rt".to_string()) && b.contains(&"--delete".to_string()) && b.contains(&"--backup-dir=/mnt/b/changed/2026-12-07_0900".to_string()) && b.contains(&"--info=progress2".to_string()));
        assert!(!b.iter().any(|x| x.starts_with("-a")));
    }

    #[test]
    fn rsync_endings_are_read_plainly() {
        assert_eq!(rsync_result(0, ""), Ok(String::new()));
        assert_eq!(rsync_result(24, "file has vanished"), Ok(String::new()));
        assert!(rsync_result(23, "rsync: [sender] read errors").unwrap().contains("could not be copied"));
        assert_eq!(rsync_result(11, "rsync: write failed: No space left on device (28)"), Err("the backup drive is full".to_string()));
        assert_eq!(rsync_result(23, "No space left on device"), Err("the backup drive is full".to_string()));
        assert!(rsync_result(12, "").is_err());
    }

    #[test]
    fn due_once_a_day_and_patient_after_a_failure() {
        let now = 1_800_000_000;
        let never = Config { uuid: "x".into(), ..Default::default() };
        assert!(due(&never, now));
        let fresh = Config { uuid: "x".into(), last_ok: now - 3600, last_try: now - 3600, ..Default::default() };
        assert!(!due(&fresh, now));
        let old = Config { uuid: "x".into(), last_ok: now - 2 * 86_400, last_try: now - 2 * 86_400, ..Default::default() };
        assert!(due(&old, now));
        let just_failed = Config { uuid: "x".into(), last_ok: now - 2 * 86_400, last_try: now - 600, ..Default::default() };
        assert!(!due(&just_failed, now));
        assert_eq!(ago(now - 100, now), "just now");
        assert_eq!(ago(now - 5 * 3600, now), "today");
        assert_eq!(ago(now - 30 * 3600, now), "yesterday");
        assert_eq!(ago(now - 5 * 86_400, now), "5 days ago");
    }

    #[test]
    fn skip_entries_are_paths_under_home() {
        assert_eq!(skip_entry("Videos/raw", Path::new("/home/al")).as_deref(), Some("al/Videos/raw"));
        assert_eq!(skip_entry("/home/al/VMs/", Path::new("/")).as_deref(), Some("al/VMs"));
        assert_eq!(skip_entry("/etc", Path::new("/")), None);
        assert_eq!(skip_entry("/home", Path::new("/")), None);
    }

    #[test]
    fn copies_to_a_folder_twice_and_shares_what_did_not_change() {
        if !util::have("rsync") {
            return;
        }
        let base = std::env::temp_dir().join(format!("discovery-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, drive) = (base.join("home"), base.join("drive"));
        fs::create_dir_all(src.join("al/Documents")).unwrap();
        fs::create_dir_all(src.join("al/.cache/big")).unwrap();
        fs::create_dir_all(src.join("al/Videos/raw")).unwrap();
        fs::create_dir_all(&drive).unwrap();
        fs::write(src.join("al/Documents/a.txt"), "one").unwrap();
        fs::write(src.join("al/Documents/b.txt"), "stays").unwrap();
        fs::write(src.join("al/.cache/big/x"), "cache").unwrap();
        fs::write(src.join("al/Videos/raw/clip"), "huge").unwrap();
        let skip = vec!["al/Videos/raw".to_string()];
        let t0 = 1_800_000_000;
        let (folder, note) = copy(&src, &drive, "ext4", &skip, t0, false).unwrap();
        assert!(note.is_empty(), "{note}");
        let first = drive.join(&folder);
        assert_eq!(fs::read_to_string(first.join("al/Documents/a.txt")).unwrap(), "one");
        assert!(!first.join("al/.cache").exists() && !first.join("al/Videos/raw").exists(), "caches and skipped folders stay behind");
        // A day later one file changed and one was deleted.
        fs::write(src.join("al/Documents/a.txt"), "two!").unwrap();
        fs::remove_file(src.join("al/Documents/b.txt")).unwrap();
        let (folder2, _) = copy(&src, &drive, "ext4", &skip, t0 + 86_400, false).unwrap();
        let second = drive.join(&folder2);
        assert_ne!(first, second);
        assert_eq!(fs::read_to_string(second.join("al/Documents/a.txt")).unwrap(), "two!");
        assert_eq!(fs::read_to_string(first.join("al/Documents/a.txt")).unwrap(), "one", "the earlier backup is untouched");
        assert!(first.join("al/Documents/b.txt").exists() && !second.join("al/Documents/b.txt").exists());
        assert_eq!(fs::read_link(drive.join(FOLDER).join(host()).join("latest")).unwrap(), PathBuf::from(stamp(t0 + 86_400)));
        // The other kind of drive: one folder, and what changed is set aside.
        let plain = base.join("plain");
        fs::create_dir_all(&plain).unwrap();
        copy(&src, &plain, "exfat", &skip, t0, false).unwrap();
        fs::write(src.join("al/Documents/a.txt"), "three").unwrap();
        let (f3, _) = copy(&src, &plain, "exfat", &skip, t0 + 86_400, false).unwrap();
        assert!(f3.ends_with("/latest"));
        let root = plain.join(FOLDER).join(host());
        assert_eq!(fs::read_to_string(root.join("latest/al/Documents/a.txt")).unwrap(), "three");
        assert_eq!(fs::read_to_string(root.join("changed").join(stamp(t0 + 86_400)).join("al/Documents/a.txt")).unwrap(), "two!");
        let _ = fs::remove_dir_all(&base);
    }
}
