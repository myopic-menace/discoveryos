//! The part of the installer that changes the disk. Runs as root, started by
//! the window with `--backend`. It reads one JSON document with the choices
//! on standard input and reports progress as JSON lines on standard output.

use crate::disk::{self, DiskPlan, MIB};
use discovery_core::catalog::Catalog;
use discovery_core::deploy::{self, Meta, State};
use discovery_core::layout::{self, Layout, ENTRY_PREFIX, UKI_IN_ROOT};
use discovery_core::util::{self, Context, Day, Result};
use discovery_core::{bail, bringback, bootcfg, bootentry, keyboard, setup, secure};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const LOG: &str = "/var/log/discovery-install.log";
const MIN_DISK: u64 = 24_000_000_000;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Config {
    pub disk: String,
    /// The size of the drive that was shown on the review step, in bytes.
    /// The drive at `disk` must still be exactly this big when the work
    /// starts, or a different drive has taken its name.
    #[serde(default)]
    pub disk_size: Option<u64>,
    pub full_name: String,
    pub username: String,
    pub hostname: String,
    pub password: String,
    pub encrypt: bool,
    pub autologin: bool,
    /// Turn on Secure Boot with this computer's own keys (during the install
    /// when the firmware allows it, otherwise finished after the first start).
    #[serde(default)]
    pub secure_boot: bool,
    /// Unlock the drive with a short PIN. Finished after the first start.
    #[serde(default)]
    pub pin_unlock: bool,
    pub timezone: String,
    pub locale: String,
    pub kb_layout: String,
    pub kb_variant: String,
    pub kb_name: String,
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub parts: Vec<String>,
    /// What happens to the drive. Left out, the whole drive is erased.
    #[serde(default)]
    pub plan: Option<DiskPlan>,
    /// "zram" (compressed memory, the default), "file" (a swap file) or "none".
    #[serde(default)]
    pub swap: String,
    /// Switches chosen on the hardware and extras steps, kept for first start.
    #[serde(default)]
    pub wishes: Vec<String>,
    /// Show the clock with AM and PM.
    #[serde(default)]
    pub clock12: bool,
    /// Settings for the Local AI extra, when it was switched on.
    #[serde(default)]
    pub ai: Option<discovery_core::ai::Settings>,
    /// Other drives that only hold files, by file system UUID: opened in the
    /// home folder at startup (build 5.32). Shown on the review step.
    #[serde(default)]
    pub open_drives: Vec<String>,
    /// The backup to bring files, settings and apps back from (5.153).
    #[serde(default)]
    pub restore: Option<bringback::Pick>,
    /// For rehearsals on scratch devices: skip partitioning and use these.
    #[serde(default)]
    pub test: Option<TestHooks>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TestHooks {
    pub esp_dev: String,
    pub root_dev: String,
    pub source: String,
    pub work: String,
    /// Scratch environments without FAT support can stand in another filesystem.
    #[serde(default)]
    pub esp_fs: String,
    /// Rehearse the partitioning itself: `disk` is an image file, and each
    /// partition is reached through a loop device at its offset.
    #[serde(default)]
    pub image: bool,
    /// Stop after the drive is divided up, and report the two partitions.
    #[serde(default)]
    pub disk_only: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Event {
    Progress { percent: f32, stage: String },
    /// How far the files from the backup got, just before `Done`. `left`
    /// names what did not fit.
    Files { back: Back, left: String },
    Done,
    Error { message: String, log: String },
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Back {
    /// All here.
    All,
    /// Put off until after the restart.
    #[default]
    Later,
    /// The drive has to be plugged in again first.
    Unplugged,
}

/// How much of the bar the installation itself takes: with files to bring
/// back, those get the rest of it.
static SHARE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(100);
const WITH_FILES: u32 = 60;

fn emit(e: &Event) {
    if let Ok(s) = serde_json::to_string(e) {
        let out = std::io::stdout();
        let mut out = out.lock();
        let _ = writeln!(out, "{s}");
        let _ = out.flush();
    }
}

fn progress(percent: f32, stage: &str) {
    util::log(&format!("== {percent:.0}% {stage}"));
    emit_progress(percent, stage);
}

fn emit_progress(percent: f32, stage: &str) {
    let share = SHARE.load(std::sync::atomic::Ordering::Relaxed) as f32 / 100.0;
    emit(&Event::Progress { percent: percent * share, stage: stage.to_string() });
}

pub fn valid_username(u: &str) -> bool {
    let b = u.as_bytes();
    !b.is_empty()
        && b.len() <= 32
        && (b[0].is_ascii_lowercase() || b[0] == b'_')
        && b.iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_' || *c == b'-')
}

pub fn valid_hostname(h: &str) -> bool {
    let b = h.as_bytes();
    !b.is_empty()
        && b.len() <= 63
        && b[0].is_ascii_alphanumeric()
        && b[b.len() - 1].is_ascii_alphanumeric()
        && b.iter().all(|c| c.is_ascii_alphanumeric() || *c == b'-')
}

struct Ctx {
    cfg: Config,
    work: PathBuf,
    top: PathBuf,
    target: PathBuf,
    source: PathBuf,
    esp_dev: String,
    root_part: String,
    fs_dev: String,
    mapper: Option<String>,
    id: String,
    chroot: String,
    /// The startup partition already holds other systems' files.
    shared_esp: bool,
    /// Windows stays on the drive DiscoveryOS is installed on.
    other_os: bool,
    /// Loop devices made for a rehearsal on an image file.
    loops: Vec<String>,
}

impl Ctx {
    fn t(&self, rel: &str) -> PathBuf {
        util::join(&self.target, rel)
    }
    fn chroot(&self, argv: &[&str], input: Option<&[u8]>) -> Result<String> {
        let mut full: Vec<&str> = vec![&self.chroot, util::path_str(&self.target)];
        full.extend_from_slice(argv);
        let o = util::run_env(&full, &[("DISCOVERY_INSTALLING", "1")], input)?;
        if o.code != 0 {
            let detail = if o.err.trim().is_empty() { o.out } else { o.err };
            let tail: Vec<&str> = detail.trim().lines().rev().take(5).collect::<Vec<_>>().into_iter().rev().collect();
            bail!("'{}' failed in the new system: {}", argv.join(" "), tail.join(" | "));
        }
        Ok(o.out)
    }
}

pub fn main() -> u8 {
    let _ = fs::remove_file(LOG);
    let _ = util::log_to(Path::new(LOG));
    let mut text = String::new();
    if std::io::stdin().read_to_string(&mut text).is_err() {
        emit(&Event::Error { message: "The installer did not receive its instructions.".into(), log: LOG.into() });
        return 1;
    }
    let cfg: Config = match serde_json::from_str(&text) {
        Ok(c) => c,
        Err(e) => {
            emit(&Event::Error { message: format!("The installer's instructions were damaged ({e})."), log: LOG.into() });
            return 1;
        }
    };
    drop(text);
    match install(cfg) {
        Ok(()) => {
            emit(&Event::Done);
            0
        }
        Err(e) => {
            util::log(&format!("FAILED: {e}"));
            emit(&Event::Error { message: e.to_string(), log: LOG.into() });
            1
        }
    }
}

fn install(cfg: Config) -> Result<()> {
    if !util::is_root() {
        bail!("the installer needs administrator rights");
    }
    validate(&cfg)?;
    let test = cfg.test.clone();
    let work = PathBuf::from(test.as_ref().map(|t| t.work.as_str()).unwrap_or("/run/discovery-install"));
    let mut ctx = Ctx {
        top: work.join("top"),
        target: work.join("target"),
        source: PathBuf::from(test.as_ref().map(|t| t.source.as_str()).unwrap_or("/run/archiso/airootfs")),
        work,
        esp_dev: String::new(),
        root_part: String::new(),
        fs_dev: String::new(),
        mapper: None,
        id: deploy::new_id(),
        chroot: discovery_core::layout::chroot_program(),
        shared_esp: false,
        other_os: false,
        loops: Vec::new(),
        cfg,
    };
    if !ctx.source.join("usr").is_dir() {
        bail!("the system to copy was not found at {}", ctx.source.display());
    }
    // The window's look for backups opens drives for a moment. None may be
    // open while a drive is divided up: this waits for it, and keeps it out.
    fs::create_dir_all("/run/discovery")?;
    let _no_looking = util::Lock::take_wait(Path::new(LOOKING), 60).ok();
    match ctx.cfg.restore.clone() {
        Some(pick) => check_backup(&ctx, &pick)?,
        // One that was unlocked to look inside, and not chosen.
        None => {
            discovery_core::backup::relock();
        }
    }
    let result = steps(&mut ctx);
    if result.is_err() {
        teardown(&ctx);
    }
    result
}

/// Held while drives are looked at for backups, and by the installation.
pub const LOOKING: &str = "/run/discovery/looking-for-backups.lock";
/// The key of a locked backup drive, from when it was unlocked in the window.
pub const BACKUP_KEY: &str = "/run/discovery/bring-back.key";
/// "Finish this after restarting" was pressed.
pub const BACK_LATER: &str = "/run/discovery/bring-back.later";

/// The backup must never be on the drive that is about to be written to.
fn check_backup(ctx: &Ctx, pick: &bringback::Pick) -> Result<()> {
    let _ = fs::remove_file(BACK_LATER);
    SHARE.store(WITH_FILES, std::sync::atomic::Ordering::Relaxed);
    // Another locked drive, opened to look inside before this one was picked,
    // is closed: it may be the one to install on, which can't be divided up
    // while its lock is open.
    let opened = !pick.luks_uuid.is_empty() && discovery_core::backup::drives(&live_drives()).iter().any(|d| d.uuid == pick.uuid && !d.closed);
    if !opened {
        discovery_core::backup::relock();
    }
    let Some(from) = bringback::disk_of(pick, &live_drives()) else {
        util::log("bring back: the backup drive is not plugged in; its files come back after the first start");
        return Ok(());
    };
    let targets = [Some(ctx.cfg.disk.clone()), ctx.cfg.test.as_ref().map(|t| t.root_dev.clone())];
    if targets.iter().flatten().filter(|t| !t.is_empty()).any(|t| *t == from || bringback::whole_disk(t) == from) {
        bail!("the drive to install on holds the backup you want your files from. Choose another drive");
    }
    Ok(())
}

fn live_drives() -> discovery_core::careful::Drives {
    discovery_core::careful::system_drives(&Layout::from_env().esp)
}

/// The last thing: DiscoveryOS is on the drive, checked, and would start.
/// Whatever happens here can only leave files for later, never fail the
/// installation. What is not here yet comes by itself on the new system.
fn bring_files_back(ctx: &Ctx) {
    let l = target_layout(ctx);
    let Some(job) = bringback::pending(&l) else { return };
    let stage = "Bringing back your files";
    let start = WITH_FILES as f32;
    util::log(&format!("== {start:.0}% {stage}"));
    emit(&Event::Progress { percent: start, stage: stage.into() });
    let done = (|| -> Result<bringback::End> {
        let (home, uid, gid) = bringback::home_of(&ctx.target, &job.user).ok_or("the new home folder was not found")?;
        let to = bringback::To { home: &home, skel: &ctx.t("etc/skel"), uid, gid, in_use: false };
        let mut last = -1.0f32;
        bringback::carry_on(&l, &live_drives(), &to, &|| Path::new(BACK_LATER).exists(), &mut |n, of| {
            let p = start + (99.0 - start) * (n as f64 / of.max(1) as f64) as f32;
            if p - last >= 0.1 {
                last = p;
                emit(&Event::Progress { percent: p, stage: stage.into() });
            }
        })
    })();
    let (back, left) = match done {
        Ok(bringback::End::Done(j)) => {
            util::log("bring back: finished");
            (Back::All, j.left_words())
        }
        Ok(bringback::End::Later) => (Back::Later, String::new()),
        Ok(bringback::End::Unplugged) => (Back::Unplugged, String::new()),
        Err(e) => {
            util::log(&format!("bring back: put off until the new system has started: {e}"));
            (Back::Later, String::new())
        }
    };
    let _ = util::run(&["sync"]);
    emit(&Event::Files { back, left });
}

fn validate(c: &Config) -> Result<()> {
    if !valid_username(&c.username) {
        bail!("the sign-in name '{}' cannot be used", c.username);
    }
    if !valid_hostname(&c.hostname) {
        bail!("the computer name '{}' cannot be used", c.hostname);
    }
    if c.password.is_empty() || c.password.contains('\n') {
        bail!("the password cannot be empty");
    }
    // The same rules the installer's own screens enforce.
    if c.test.is_none() && c.password.chars().count() < 8 {
        bail!("the password needs at least 8 characters");
    }
    if c.test.is_none() && c.autologin && !c.encrypt {
        bail!("signing in once needs the drive lock (encryption) to be on");
    }
    if c.timezone.contains("..") || !Path::new("/usr/share/zoneinfo").join(&c.timezone).is_file() {
        bail!("the time zone '{}' is not known", c.timezone);
    }
    if !c.locale.chars().all(|ch| ch.is_ascii_alphanumeric() || "_.@-".contains(ch)) || c.locale.is_empty() {
        bail!("the language setting '{}' is not valid", c.locale);
    }
    for s in [&c.kb_layout, &c.kb_variant] {
        if !s.chars().all(|ch| ch.is_ascii_alphanumeric() || "_-".contains(ch)) {
            bail!("the keyboard setting '{s}' is not valid");
        }
    }
    if c.kb_layout.is_empty() {
        bail!("no keyboard was chosen");
    }
    Ok(())
}

fn steps(ctx: &mut Ctx) -> Result<()> {
    progress(1.0, "Preparing the drive");
    prepare_disk(ctx)?;
    if ctx.cfg.test.as_ref().map(|t| t.disk_only).unwrap_or(false) {
        util::log(&format!("RESULT esp={} root={} shared={} other_os={}", ctx.esp_dev, ctx.root_part, ctx.shared_esp, ctx.other_os));
        println!("RESULT {} {}", ctx.esp_dev, ctx.root_part);
        if !ctx.cfg.test.as_ref().map(|t| t.work.ends_with("keep")).unwrap_or(false) {
            teardown(ctx);
        }
        return Ok(());
    }
    if ctx.cfg.encrypt {
        progress(5.0, "Locking the drive");
        lock_drive(ctx)?;
    } else {
        ctx.fs_dev = ctx.root_part.clone();
    }
    progress(10.0, "Preparing the drive");
    make_filesystems(ctx)?;
    swap_space(ctx)?;
    progress(12.0, "Copying DiscoveryOS");
    copy_system(ctx)?;
    copy_bundled_apps(ctx);
    progress(72.0, "Creating your account");
    configure(ctx)?;
    account(ctx)?;
    open_drives(ctx);
    progress(80.0, "Setting up startup");
    startup(ctx)?;
    progress(93.0, "Checking everything");
    records(ctx)?;
    verify(ctx)?;
    if ctx.cfg.secure_boot {
        progress(96.0, "Setting up Secure Boot");
        secure_boot(ctx);
    }
    progress(98.0, "Checking everything");
    let _ = fs::create_dir_all(ctx.t("var/log/discovery"));
    let _ = fs::copy(LOG, ctx.t("var/log/discovery/install.log"));
    util::run_ok(&["sync"])?;
    if ctx.cfg.restore.is_some() {
        bring_files_back(ctx);
        SHARE.store(100, std::sync::atomic::Ordering::Relaxed);
        discovery_core::backup::relock();
        let _ = fs::remove_file(BACKUP_KEY);
        let _ = fs::copy(LOG, ctx.t("var/log/discovery/install.log"));
    }
    teardown(ctx);
    progress(100.0, "Checking everything");
    Ok(())
}

// ------------------------------------------------------------------ disk

fn lsblk_children(disk: &str) -> Vec<String> {
    util::run(&["lsblk", "-nrpo", "NAME,TYPE", disk]).map(|o| parts_in_order(&o.out)).unwrap_or_default()
}

/// The partitions in `lsblk -nrpo NAME,TYPE DISK`, by their number. lsblk
/// itself lists them in whatever order the kernel hands them out: now and
/// then the second came first, the system went onto the small startup
/// section, and the install ended with "no space left" (5.144).
fn parts_in_order(listing: &str) -> Vec<String> {
    let mut parts: Vec<String> = listing
        .lines()
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let (name, typ) = (f.next()?, f.next()?);
            (typ == "part").then(|| name.to_string())
        })
        .collect();
    // Names of one drive differ only in the number at their end.
    parts.sort_by_key(|p| (p.len(), p.clone()));
    parts
}

/// `lsblk --raw` writes a space, and anything else odd, in a name as \x20: a
/// drive called "My Files" could not be let go, and the install stopped
/// (5.135).
fn unescape(name: &str) -> String {
    let b = name.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'\\' && b.get(i + 1) == Some(&b'x')).then(|| name.get(i + 2..i + 4)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        if let Some(c) = hex {
            out.push(c);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Stop everything that uses the drive: mounts, swap, unlocked volumes.
fn release_disk(disk: &str) -> Result<()> {
    for _ in 0..3 {
        let out = util::run(&["lsblk", "-nrpo", "NAME,TYPE,MOUNTPOINTS", disk])?.out;
        let mut busy = false;
        for line in out.lines().rev() {
            let f: Vec<&str> = line.split_whitespace().collect();
            if f.len() < 2 {
                continue;
            }
            let (name, typ) = (f[0], f[1]);
            if let Some(mounts) = f.get(2) {
                for m in mounts.split("\\x0a") {
                    busy = true;
                    if m == "[SWAP]" {
                        let _ = util::run(&["swapoff", name]);
                    } else if !m.is_empty() {
                        let _ = util::run(&["umount", "-R", &unescape(m)]);
                    }
                }
            }
            if typ == "crypt" {
                busy = true;
                let _ = util::run(&["cryptsetup", "close", name]);
            }
            // An older Linux on the drive may keep its volumes in LVM or RAID.
            if typ == "lvm" {
                busy = true;
                let _ = util::run(&["dmsetup", "remove", name]);
            }
            if typ.starts_with("raid") && util::have("mdadm") {
                busy = true;
                let _ = util::run(&["mdadm", "--stop", name]);
            }
        }
        if !busy {
            return Ok(());
        }
        let _ = util::run(&["udevadm", "settle"]);
    }
    let out = util::run(&["lsblk", "-nrpo", "NAME,TYPE,MOUNTPOINTS", disk])?.out;
    if out.lines().any(|l| l.split_whitespace().count() > 2 || l.contains(" crypt") || l.contains(" lvm")) {
        bail!("the drive is still in use by something else. Close anything that uses it and try again.");
    }
    Ok(())
}

fn prepare_disk(ctx: &mut Ctx) -> Result<()> {
    fs::create_dir_all(&ctx.top)?;
    fs::create_dir_all(&ctx.target)?;
    let planned = ctx.cfg.plan.clone().filter(|p| !p.is_erase());
    let image = ctx.cfg.test.as_ref().map(|t| t.image).unwrap_or(false);
    if let Some(plan) = planned {
        return prepare_planned(ctx, &plan);
    }
    if let Some(t) = ctx.cfg.test.as_ref().filter(|_| !image) {
        ctx.esp_dev = t.esp_dev.clone();
        ctx.root_part = t.root_dev.clone();
    } else if image {
        // Rehearsal of "erase the whole drive" on an image file.
        let disk = ctx.cfg.disk.clone();
        let size = fs::metadata(&disk)?.len();
        util::run_ok(&["sgdisk", "--zap-all", &disk]).ctx("could not clear the drive")?;
        let esp_size = if size >= 60_000_000_000 { "+2G" } else { "+1G" };
        let root_type = if ctx.cfg.encrypt { "2:8309" } else { "2:8300" };
        util::run_ok(&["sgdisk", "-n", &format!("1:0:{esp_size}"), "-t", "1:ef00", "-c", &format!("1:{}", discovery_core::layout::ESP_PARTLABEL), "-n", "2:0:0", "-t", root_type, "-c", &format!("2:{}", discovery_core::layout::ROOT_PARTLABEL), &disk])
            .ctx("could not divide the drive")?;
        let d = disk::read_disk(&disk)?;
        if d.parts.len() != 2 {
            bail!("the drive did not show its new sections ({} found)", d.parts.len());
        }
        ctx.esp_dev = node_of(ctx, &d.parts[0])?;
        ctx.root_part = node_of(ctx, &d.parts[1])?;
    } else {
        let disk = ctx.cfg.disk.clone();
        let typ = util::run(&["lsblk", "-ndo", "TYPE", &disk])?.out.trim().to_string();
        if typ != "disk" {
            bail!("{disk} is not a whole drive");
        }
        if crate::probe::live_disk().as_deref() == Some(disk.as_str()) {
            bail!("that is the USB stick DiscoveryOS is running from. Choose another drive.");
        }
        let size = size_as_chosen(ctx, &disk)?;
        if size < MIN_DISK {
            bail!("the drive is too small. DiscoveryOS needs at least 25 GB.");
        }
        release_disk(&disk)?;
        let old_parts: Vec<String> = util::run(&["lsblk", "-nro", "PARTUUID", &disk]).map(|o| o.out.split_whitespace().map(String::from).collect()).unwrap_or_default();
        // The marks inside the old sections go first. Where a new section
        // begins or ends as an old one did, an old RAID or LVM mark in it was
        // found again at once: the volume came back to life and held the
        // new section, and locking it stopped with "in use" (5.165).
        for p in lsblk_children(&disk) {
            let _ = util::run(&["wipefs", "-af", &p]);
        }
        util::run_ok(&["wipefs", "-af", &disk]).ctx("could not clear the drive")?;
        if !layout::no_efi_vars() {
            bootentry::forget(&old_parts);
        }
        util::run_ok(&["sgdisk", "--zap-all", &disk]).ctx("could not clear the drive")?;
        let esp_size = if size >= 60_000_000_000 { "+2G" } else { "+1G" };
        let root_type = if ctx.cfg.encrypt { "2:8309" } else { "2:8300" };
        util::run_ok(&[
            "sgdisk",
            "-n", &format!("1:0:{esp_size}"), "-t", "1:ef00", "-c", "1:Discovery boot",
            "-n", "2:0:0", "-t", root_type, "-c", "2:DiscoveryOS",
            &disk,
        ])
        .ctx("could not divide the drive")?;
        let _ = util::run(&["partprobe", &disk]);
        let _ = util::run(&["udevadm", "settle", "--timeout=20"]);
        let mut parts = lsblk_children(&disk);
        for _ in 0..10 {
            if parts.len() >= 2 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            parts = lsblk_children(&disk);
        }
        if parts.len() != 2 {
            bail!("the drive did not show its new sections ({} found)", parts.len());
        }
        ctx.esp_dev = parts[0].clone();
        ctx.root_part = parts[1].clone();
        // Old signatures inside the new sections would confuse later steps.
        let _ = util::run(&["wipefs", "-af", &ctx.esp_dev]);
        let _ = util::run(&["wipefs", "-af", &ctx.root_part]);
    }
    if test_esp_fs(ctx).is_some() {
        util::run_ok(&["mkfs.ext4", "-q", "-F", &ctx.esp_dev])?;
    } else {
        util::run_ok(&["mkfs.fat", "-F", "32", "-n", discovery_core::layout::ESP_LABEL, &ctx.esp_dev]).ctx("could not prepare the startup section")?;
    }
    Ok(())
}

/// How big the drive is, or why it can't be the one that was picked: names
/// such as /dev/sda go to another drive when one is pulled out.
fn size_as_chosen(ctx: &Ctx, disk: &str) -> Result<u64> {
    let size: u64 = util::run_ok(&["lsblk", "-bdno", "SIZE", disk])?.trim().parse().unwrap_or(0);
    match ctx.cfg.disk_size {
        Some(want) if want != size => bail!("the drive at {disk} is not the one you chose (it was {}, this one is {}). Nothing was changed. Drives were plugged in or pulled out since: pick the drive again.", util::human_size(want), util::human_size(size)),
        _ => Ok(size),
    }
}

/// The device to use for one partition. On a real drive that is the
/// partition's own device; in a rehearsal on an image file it is a loop
/// device set up at the partition's offset.
fn node_of(ctx: &mut Ctx, p: &disk::Part) -> Result<String> {
    let image = ctx.cfg.test.as_ref().map(|t| t.image).unwrap_or(false);
    if !image {
        for _ in 0..20 {
            if disk::exists(&p.node) {
                return Ok(p.node.clone());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        bail!("partition {} did not appear", p.node);
    }
    let dev = util::run_ok(&["losetup", "--find", "--show", "-o", &p.start.to_string(), "--sizelimit", &p.size.to_string(), &ctx.cfg.disk])?.trim().to_string();
    ctx.loops.push(dev.clone());
    Ok(dev)
}

/// Make the kernel take a fresh look at a drive's partitions.
fn reread(disk_path: &str) {
    let _ = util::run(&["partprobe", disk_path]);
    let _ = util::run(&["partx", "-u", disk_path]);
    let _ = util::run(&["udevadm", "settle", "--timeout=20"]);
}

/// Divide the drive as planned on the drive step: make Windows smaller,
/// delete what was marked, and create the new partitions. Everything is
/// checked against the drive as it is now before the first change.
fn prepare_planned(ctx: &mut Ctx, plan: &DiskPlan) -> Result<()> {
    let path = ctx.cfg.disk.clone();
    let image = ctx.cfg.test.as_ref().map(|t| t.image).unwrap_or(false);
    if !image {
        let typ = util::run(&["lsblk", "-ndo", "TYPE", &path])?.out.trim().to_string();
        if typ != "disk" {
            bail!("{path} is not a whole drive");
        }
        if crate::probe::live_disk().as_deref() == Some(path.as_str()) {
            bail!("that is the USB stick DiscoveryOS is running from. Choose another drive.");
        }
        size_as_chosen(ctx, &path)?;
        release_disk(&path)?;
    }
    let mut d = disk::read_disk(&path)?;
    // How small Windows may go is measured again here, not taken on trust.
    if let Some(s) = &plan.shrink {
        if let Some(p) = d.parts.iter().find(|p| p.number == s.part.number).cloned() {
            let node = node_of(ctx, &p)?;
            let (min, problem) = disk::probe_ntfs(&node);
            if !problem.is_empty() {
                bail!("{problem}");
            }
            if let Some(q) = d.parts.iter_mut().find(|q| q.number == p.number) {
                q.ntfs_min = min;
            }
        }
    }
    disk::validate(&d, plan)?;
    util::log(&format!("drive plan ({}): {}", plan.mode, serde_json::to_string(plan).unwrap_or_default()));

    // A shared startup partition must have room before anything is changed.
    if plan.shares_esp() {
        let r = plan.esp.as_ref().unwrap();
        let p = d.part(r.number).cloned().ok_or("the startup partition was not found")?;
        let node = node_of(ctx, &p)?;
        let mnt = ctx.work.join("esp-check");
        fs::create_dir_all(&mnt)?;
        util::run_ok(&["mount", "-o", "ro", &node, util::path_str(&mnt)]).ctx("the startup partition could not be read")?;
        let free = util::run_ok(&["df", "-B1", "--output=avail", util::path_str(&mnt)]).ok().and_then(|o| o.lines().nth(1).and_then(|l| l.trim().parse::<u64>().ok()));
        let _ = util::run(&["umount", util::path_str(&mnt)]);
        match free {
            Some(f) if f >= disk::SHARED_ESP_FREE => {}
            Some(f) => bail!("the startup partition has only {} free. DiscoveryOS needs 300 MB there. Create a separate startup partition instead.", util::human_size(f)),
            None => bail!("could not tell how much room the startup partition has"),
        }
    }

    if let Some(s) = &plan.shrink {
        let p = d.part(s.part.number).cloned().ok_or("the Windows partition was not found")?;
        let node = node_of(ctx, &p)?;
        let size = s.new_size.to_string();
        // In the drive's own sectors, which sfdisk takes as they are. (It
        // rounds a size given in MiB, which could cut off the end of Windows.)
        let sector = if image { 512 } else { util::run_ok(&["blockdev", "--getss", &path])?.trim().parse::<u64>().unwrap_or(512).max(512) };
        if s.new_size % sector != 0 {
            bail!("the new size for Windows does not fit this drive. Nothing was changed.");
        }
        progress(2.0, "Making room next to Windows");
        // A practice run first: nothing is written if Windows would not fit.
        util::run_ok(&["ntfsresize", "--no-action", "--no-progress-bar", "--size", &size, &node]).ctx("Windows cannot be made that small")?;
        util::run_ok(&["ntfsresize", "--force", "--no-progress-bar", "--size", &size, &node]).ctx("making Windows smaller did not finish. Windows was not changed in any other way.")?;
        util::run_ok_input(&["sfdisk", "--no-reread", "--wipe", "never", "-N", &p.number.to_string(), &path], format!(",{}\n", s.new_size / sector).as_bytes())
            .ctx("the Windows partition could not be made smaller in the partition table")?;
        ctx.other_os = true;
    }
    let mut dels = plan.delete.clone();
    dels.sort_by_key(|r| std::cmp::Reverse(r.number));
    for r in &dels {
        util::run_ok(&["sgdisk", "-d", &r.number.to_string(), &path]).ctx("a partition could not be deleted")?;
    }
    for c in &plan.create {
        util::run_ok(&["sgdisk", "-a", "1", "-n", &format!("0:{}M:+{}M", c.start / MIB, c.size / MIB), &path]).ctx("a new partition could not be created")?;
    }
    if !image {
        reread(&path);
    }

    // Find what was made, by where it starts.
    let after = disk::read_disk(&path)?;
    let at = |start: u64| after.parts.iter().find(|p| p.start == start).cloned();
    let root_type = if ctx.cfg.encrypt { "8309" } else { "8300" };
    let mut esp: Option<disk::Part> = None;
    let mut root: Option<disk::Part> = None;
    for c in &plan.create {
        let p = at(c.start).ok_or("a new partition did not appear on the drive")?;
        if p.size != c.size {
            bail!("a new partition came out the wrong size ({} instead of {})", p.size, c.size);
        }
        let n = p.number.to_string();
        match c.role.as_str() {
            "esp" => {
                util::run_ok(&["sgdisk", "-t", &format!("{n}:ef00"), "-c", &format!("{n}:{}", discovery_core::layout::ESP_PARTLABEL), &path])?;
                esp = Some(p);
            }
            "root" => {
                util::run_ok(&["sgdisk", "-t", &format!("{n}:{root_type}"), "-c", &format!("{n}:{}", discovery_core::layout::ROOT_PARTLABEL), &path])?;
                root = Some(p);
            }
            _ => {
                util::run_ok(&["sgdisk", "-t", &format!("{n}:8300"), &path])?;
            }
        }
    }
    if let Some(r) = &plan.root {
        let p = at(r.start).ok_or("the partition for DiscoveryOS was not found")?;
        let n = p.number.to_string();
        util::run_ok(&["sgdisk", "-t", &format!("{n}:{root_type}"), "-c", &format!("{n}:{}", discovery_core::layout::ROOT_PARTLABEL), &path])?;
        root = Some(p);
    }
    let mut format_esp = true;
    if esp.is_none() {
        let r = plan.esp.as_ref().ok_or("no startup partition was planned")?;
        esp = at(r.start);
        format_esp = plan.esp_format;
        if format_esp {
            let n = r.number.to_string();
            util::run_ok(&["sgdisk", "-t", &format!("{n}:ef00"), &path])?;
        }
    }
    if !image {
        reread(&path);
    }
    let (esp, root) = (esp.ok_or("the startup partition was not found")?, root.ok_or("the partition for DiscoveryOS was not found")?);
    ctx.esp_dev = node_of(ctx, &esp)?;
    ctx.root_part = node_of(ctx, &root)?;
    ctx.shared_esp = !format_esp;
    ctx.other_os |= after.parts.iter().any(|p| p.is_windows());
    let _ = util::run(&["wipefs", "-af", &ctx.root_part]);
    if format_esp {
        let _ = util::run(&["wipefs", "-af", &ctx.esp_dev]);
        if test_esp_fs(ctx).is_some() {
            util::run_ok(&["mkfs.ext4", "-q", "-F", &ctx.esp_dev])?;
        } else {
            util::run_ok(&["mkfs.fat", "-F", "32", "-n", discovery_core::layout::ESP_LABEL, &ctx.esp_dev]).ctx("could not prepare the startup section")?;
        }
    }
    Ok(())
}

fn test_esp_fs(ctx: &Ctx) -> Option<&str> {
    ctx.cfg.test.as_ref().map(|t| t.esp_fs.as_str()).filter(|f| !f.is_empty())
}

fn lock_drive(ctx: &mut Ctx) -> Result<()> {
    let pw = ctx.cfg.password.as_bytes();
    util::run_ok_input(
        &["cryptsetup", "luksFormat", "--type", "luks2", "--pbkdf", "argon2id", "--iter-time", "1000", "--batch-mode", "--label", discovery_core::layout::LUKS_LABEL, "--key-file", "-", &ctx.root_part],
        pw,
    )
    .ctx("could not lock the drive")?;
    let name = "discovery-install";
    let _ = util::run(&["cryptsetup", "close", name]);
    util::run_ok_input(
        &["cryptsetup", "open", "--allow-discards", "--persistent", "--key-file", "-", &ctx.root_part, name],
        pw,
    )
    .ctx("could not open the locked drive")?;
    ctx.mapper = Some(name.to_string());
    ctx.fs_dev = format!("/dev/mapper/{name}");
    Ok(())
}

const MOUNT_OPTS: &str = "noatime,compress=zstd:1";

fn make_filesystems(ctx: &mut Ctx) -> Result<()> {
    util::run_ok(&["mkfs.btrfs", "-f", "-L", discovery_core::layout::FS_LABEL, &ctx.fs_dev]).ctx("could not prepare the drive")?;
    util::run_ok(&["mount", "-o", MOUNT_OPTS, &ctx.fs_dev, util::path_str(&ctx.top)])?;
    for sub in ["@sys", "@home", "@var", "@root", "@home-history"] {
        util::run_ok(&["btrfs", "subvolume", "create", util::path_str(&ctx.top.join(sub))])?;
    }
    let root_sub = format!("@sys/{}", ctx.id);
    util::run_ok(&["btrfs", "subvolume", "create", util::path_str(&ctx.top.join(&root_sub))])?;
    fs::set_permissions(ctx.top.join("@root"), fs::Permissions::from_mode(0o750))?;

    let tgt = util::path_str(&ctx.target).to_string();
    util::run_ok(&["mount", "-o", &format!("{MOUNT_OPTS},subvol={root_sub}"), &ctx.fs_dev, &tgt])?;
    for (dir, sub) in [("home", "@home"), ("var", "@var"), ("root", "@root")] {
        fs::create_dir_all(ctx.t(dir))?;
        util::run_ok(&["mount", "-o", &format!("{MOUNT_OPTS},subvol={sub}"), &ctx.fs_dev, util::path_str(&ctx.t(dir))])?;
    }
    fs::create_dir_all(ctx.t("efi"))?;
    let opts = if test_esp_fs(ctx).is_some() { "noatime" } else { "umask=0077" };
    util::run_ok(&["mount", "-o", opts, &ctx.esp_dev, util::path_str(&ctx.t("efi"))])?;
    Ok(())
}

/// Swap, as chosen under "More options". Compressed memory needs nothing
/// here: its settings file comes with the system.
fn swap_space(ctx: &Ctx) -> Result<()> {
    if ctx.cfg.swap != "file" {
        return Ok(());
    }
    // A swap file on Btrfs lives in its own subvolume, kept out of snapshots.
    util::run_ok(&["btrfs", "subvolume", "create", util::path_str(&ctx.top.join("@swap"))])?;
    let made = util::run(&["btrfs", "filesystem", "mkswapfile", "--size", "8g", "--uuid", "clear", util::path_str(&ctx.top.join("@swap/swapfile"))]);
    if made.map(|o| o.code != 0).unwrap_or(true) {
        util::log("the swap file could not be created; compressed memory is used instead");
        let _ = util::run(&["btrfs", "subvolume", "delete", util::path_str(&ctx.top.join("@swap"))]);
    }
    Ok(())
}

// ------------------------------------------------------------------ copy

/// Pull the percentage out of one piece of rsync's `--info=progress2` output.
pub fn rsync_percent(chunk: &str) -> Option<f32> {
    chunk
        .split_whitespace()
        .filter_map(|tok| tok.strip_suffix('%'))
        .filter_map(|n| n.parse::<f32>().ok())
        .next_back()
        .filter(|p| (0.0..=100.0).contains(p))
}

/// The percentage in one line of `unsquashfs -percentage` (a bare number).
pub fn unsquashfs_percent(line: &str) -> Option<f32> {
    line.trim().parse::<f32>().ok().filter(|p| (0.0..=100.0).contains(p))
}

/// The squashfs image behind the read-only system at `source`, from
/// /proc/self/mountinfo: the USB session mounts airootfs.sfs (on the stick,
/// or the copy archiso keeps in memory) from a loop device there. None for
/// anything else, such as the plain folder the installer's rehearsals copy.
pub fn squashfs_image(mountinfo: &str, source: &Path) -> Option<String> {
    let at = source.to_str()?.trim_end_matches('/');
    // id parent major:minor root mountpoint options [optional...] - type source super-options;
    // the last match wins (the top mount).
    mountinfo
        .lines()
        .filter_map(|l| {
            let (mine, theirs) = l.split_once(" - ")?;
            let mut t = theirs.split(' ');
            let (fstype, dev) = (t.next()?, t.next()?);
            Some((mine.split(' ').nth(4)? == at, fstype == "squashfs" && dev.starts_with("/dev/"), dev))
        })
        .filter(|(here, _, _)| *here)
        .last()
        .and_then(|(_, squashfs, dev)| squashfs.then(|| dev.to_string()))
}

/// Read a child's error output while it runs, keeping its end: if it filled
/// up unread, the child would stop and wait, and the installer would hang on
/// the copy screen.
fn error_tail(child: &mut std::process::Child) -> Result<std::thread::JoinHandle<String>> {
    let stderr = child.stderr.take().ok_or("no error output from the copy")?;
    Ok(std::thread::spawn(move || {
        let mut tail: Vec<u8> = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut e = stderr;
        while let Ok(n) = e.read(&mut chunk) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&chunk[..n]);
            if tail.len() > 16384 {
                tail.drain(..tail.len() - 8192);
            }
        }
        String::from_utf8_lossy(&tail).into_owned()
    }))
}

fn copy_system(ctx: &Ctx) -> Result<()> {
    // The USB session's system is one squashfs image. archiso mounts it with
    // the kernel's single decompressor, so rsync, reading file by file
    // through the mount, waited on one processor core unpacking everything.
    // unsquashfs reads the image straight through and unpacks it on every
    // core, to the same files, owners, times, links and extended attributes:
    // about four times as fast on four cores (5.119).
    let info = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    if let Some(image) = squashfs_image(&info, &ctx.source).filter(|_| util::have("unsquashfs")) {
        let started = std::time::Instant::now();
        match unpack_system(ctx, &image) {
            Ok(()) => {
                util::log(&format!("the system was unpacked in {} s", started.elapsed().as_secs()));
                return Ok(());
            }
            // rsync passes over whatever arrived whole, so the time is not lost.
            Err(e) => util::log(&format!("unpacking the system image did not finish ({e}); copying it file by file instead")),
        }
    }
    let started = std::time::Instant::now();
    rsync_system(ctx)?;
    util::log(&format!("the system was copied in {} s", started.elapsed().as_secs()));
    Ok(())
}

fn unpack_system(ctx: &Ctx, image: &str) -> Result<()> {
    let dst = util::path_str(&ctx.target).to_string();
    util::log(&format!("run: unsquashfs {image} -> {dst}"));
    // The startup partition is already mounted at efi; the bundled apps image
    // is unpacked on its own (copy_bundled_apps). Queues of 64 MB instead of
    // unsquashfs's 256 each: as fast, with at most about 150 MB of memory
    // instead of 500, which matters when the USB session runs from memory.
    let mut child = Command::new("unsquashfs")
        .args(["-f", "-d", &dst, "-da", "64", "-fr", "64", "-percentage", "-excludes", image, "efi", "usr/share/discovery/flatpak.sfs"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ctx("could not start unpacking")?;
    let err_reader = error_tail(&mut child)?;
    let stdout = child.stdout.take().ok_or("no output from unpacking")?;
    let mut last = -1.0f32;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        if let Some(p) = unsquashfs_percent(&line) {
            if p - last >= 1.0 {
                last = p;
                emit_progress(12.0 + p * 0.60, "Copying DiscoveryOS");
            }
        }
    }
    let status = child.wait()?;
    let err = err_reader.join().unwrap_or_default();
    if !status.success() {
        util::log(&format!("unsquashfs: {}", err.trim()));
        let code = status.code().map(|c| c.to_string()).unwrap_or_else(|| "stopped".into());
        bail!("unsquashfs code {code}: {}", err.trim().lines().last().unwrap_or(""))
    }
    Ok(())
}

fn rsync_system(ctx: &Ctx) -> Result<()> {
    let src = format!("{}/", ctx.source.display());
    let dst = format!("{}/", ctx.target.display());
    util::log(&format!("run: rsync {src} -> {dst}"));
    let mut child = Command::new("rsync")
        .args(["-aHAX", "--numeric-ids", "--info=progress2", "--no-inc-recursive", "--exclude=/efi/*", "--exclude=/usr/share/discovery/flatpak.sfs", &src, &dst])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ctx("could not start copying")?;
    let err_reader = error_tail(&mut child)?;
    let stdout = child.stdout.take().ok_or("no output from the copy")?;
    let mut reader = BufReader::new(stdout);
    let mut buf: Vec<u8> = Vec::new();
    let mut last = -1.0f32;
    loop {
        buf.clear();
        // rsync redraws its progress line with carriage returns.
        let n = reader.read_until(b'\r', &mut buf)?;
        if n == 0 {
            break;
        }
        if let Some(p) = rsync_percent(&String::from_utf8_lossy(&buf)) {
            if p - last >= 1.0 {
                last = p;
                emit_progress(12.0 + p * 0.60, "Copying DiscoveryOS");
            }
        }
    }
    let status = child.wait()?;
    let err = err_reader.join().unwrap_or_default();
    // 24: some files vanished while copying, which is harmless here.
    match status.code() {
        Some(0) | Some(24) => Ok(()),
        code => {
            util::log(&format!("rsync: {}", err.trim()));
            let last: Vec<&str> = err.trim().lines().rev().take(3).collect();
            let code = code.map(|c| c.to_string()).unwrap_or_else(|| "stopped".into());
            bail!("copying the system failed (rsync code {code}): {}", last.join(" | "))
        }
    }
}

// ------------------------------------------------------------------ settings

/// Unpack the apps that come on the USB stick (the browser) into the new
/// system. They are kept in one image file so that their file modes survive
/// the ISO build. Not fatal: anything missing downloads at first start.
fn copy_bundled_apps(ctx: &Ctx) {
    let image = ctx.source.join("usr/share/discovery/flatpak.sfs");
    if !image.is_file() {
        return;
    }
    let dest = ctx.t("var/lib/flatpak");
    let mnt = ctx.work.join("bundled-apps");
    let _ = fs::create_dir_all(&dest);
    let _ = fs::create_dir_all(&mnt);
    let from = format!("{}/", mnt.display());
    let to = format!("{}/", dest.display());
    let mounted = util::run_ok(&["mount", "-o", "loop,ro", util::path_str(&image), util::path_str(&mnt)]).is_ok();
    let result = if mounted {
        let r = util::run_ok(&["rsync", "-aH", "--numeric-ids", &from, &to]);
        let _ = util::run(&["umount", util::path_str(&mnt)]);
        r
    } else {
        util::run_ok(&["unsquashfs", "-f", "-d", util::path_str(&dest), util::path_str(&image)])
    };
    match result {
        Ok(_) => util::log("the apps that come on the USB stick were copied"),
        Err(e) => util::log(&format!("the apps on the USB stick could not be copied ({e}); they download at first start instead")),
    }
}

fn blkid(dev: &str, tag: &str) -> Result<String> {
    let v = util::run_ok(&["blkid", "-s", tag, "-o", "value", dev])?.trim().to_string();
    if v.is_empty() {
        bail!("could not read {tag} of {dev}");
    }
    Ok(v)
}

#[cfg(test)]
pub fn fstab(fs_uuid: &str, esp_uuid: &str) -> String {
    fstab_with(fs_uuid, esp_uuid, false)
}

pub fn fstab_with(fs_uuid: &str, esp_uuid: &str, swap_file: bool) -> String {
    let mut text = fstab_base(fs_uuid, esp_uuid);
    if swap_file {
        text.push_str(&format!("UUID={fs_uuid}  /swap  btrfs  rw,noatime,subvol=@swap  0 0\n/swap/swapfile  none  swap  defaults,nofail  0 0\n"));
    }
    text
}

fn fstab_base(fs_uuid: &str, esp_uuid: &str) -> String {
    let b = format!("UUID={fs_uuid}");
    let o = "rw,noatime,compress=zstd:1";
    format!(
        "# DiscoveryOS. The root line names no version on purpose: the boot loader picks it.\n\
         {b}  /      btrfs  {o}  0 0\n\
         {b}  /home  btrfs  {o},subvol=@home  0 0\n\
         {b}  /var   btrfs  {o},subvol=@var  0 0\n\
         {b}  /root  btrfs  {o},subvol=@root  0 0\n\
         UUID={esp_uuid}  /efi  vfat  rw,noatime,umask=0077,nofail  0 2\n"
    )
}

/// The USB vendor:product of the drive holding a partition, if it is on USB.
fn usb_id_of(part: &str) -> Option<String> {
    let name = Path::new(part).file_name()?.to_str()?;
    let part_sys = fs::canonicalize(format!("/sys/class/block/{name}")).ok()?;
    // A partition's folder sits inside its disk's folder; a whole disk has "device".
    let disk_sys = if part_sys.join("device").exists() { part_sys } else { part_sys.parent()?.to_path_buf() };
    let mut p = fs::canonicalize(disk_sys.join("device")).ok()?;
    loop {
        if let (Ok(v), Ok(d)) = (fs::read_to_string(p.join("idVendor")), fs::read_to_string(p.join("idProduct"))) {
            return Some(format!("{}:{}", v.trim(), d.trim()));
        }
        if !p.pop() || p.as_os_str() == "/" { return None; }
    }
}

fn usb_quirk_conf(id: &str) -> String {
    format!("# Written by the DiscoveryOS installer: the system drive is on USB and\n# uses plain USB storage mode (some drives hang for 30 seconds in UAS mode).\noptions usb-storage quirks={id}:u\n")
}

/// Languages whose text needs the CJK fonts.
pub fn needs_cjk_fonts(locale: &str) -> bool {
    ["zh_", "ja_", "ko_", "yue_"].iter().any(|p| locale.starts_with(p))
}

fn write(ctx: &Ctx, rel: &str, text: &str, mode: u32) -> Result<()> {
    util::write_atomic(&ctx.t(rel), text.as_bytes(), mode).ctx(format!("could not write /{rel}"))
}

/// A Wi-Fi joined on the USB stick, as the new system keeps it: for everyone
/// on the computer, and on whichever Wi-Fi chip it has. None for anything
/// else, and for one whose password is not in the file.
fn wifi_to_keep(profile: &str) -> Option<String> {
    let has = |l: &str| profile.lines().any(|x| x.trim() == l);
    let asks = profile.lines().any(|l| l.trim().strip_prefix("psk-flags=").is_some_and(|f| f != "0"));
    // Work and school networks name certificate files that stay on the stick.
    if !has("type=wifi") || has("mode=ap") || has("[802-1x]") || asks {
        return None;
    }
    let keep = |l: &&str| !["permissions=", "interface-name=", "timestamp="].iter().any(|k| l.starts_with(k));
    Some(profile.lines().filter(keep).map(|l| format!("{l}\n")).collect())
}

/// The Wi-Fi the installer was online with is joined again after restarting
/// (5.187): the apps then download without the password being typed again.
fn keep_wifi(ctx: &Ctx) {
    let files: Vec<PathBuf> = match &ctx.cfg.test {
        Some(t) => fs::read_dir(format!("{}-networks", t.work)).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default(),
        None => util::run(&["nmcli", "-t", "-e", "no", "-f", "TYPE,FILENAME", "connection", "show", "--active"])
            .map(|o| o.out.lines().filter_map(|l| l.strip_prefix("802-11-wireless:")).map(PathBuf::from).collect())
            .unwrap_or_default(),
    };
    for from in files {
        let (Some(name), Ok(text)) = (from.file_name().and_then(|n| n.to_str()), fs::read_to_string(&from)) else { continue };
        let Some(text) = wifi_to_keep(&text) else { continue };
        // The name of a network says where someone is: it stays out of the log.
        match write(ctx, &format!("etc/NetworkManager/system-connections/{name}"), &text, 0o600) {
            Ok(()) => util::log("the Wi-Fi in use now is kept for the new system"),
            Err(e) => util::log(&format!("the Wi-Fi could not be kept for the new system: {e}")),
        }
    }
}

fn configure(ctx: &Ctx) -> Result<()> {
    let c = &ctx.cfg;
    // Files that belong only on an installed system (not the USB session).
    let extra = ctx.t("usr/share/discovery/target");
    if extra.is_dir() {
        util::run_ok(&["cp", "-a", &format!("{}/.", extra.display()), util::path_str(&ctx.target)])?;
    }
    let _ = fs::remove_file(ctx.t("etc/mkinitcpio.conf.d/archiso.conf"));
    // Discovery's defaults that live in files owned by packages (package
    // settings, the cursor default, only Discovery's icon themes and
    // wallpapers). A package hook normally applies them; a fresh copy has had
    // no package change yet.
    let defaults = ctx.t("usr/lib/discovery/bin/apply-defaults");
    if defaults.is_file() {
        if let Err(e) = util::run_ok_env(&["bash", util::path_str(&defaults)], &[("DISCOVERY_ROOT", util::path_str(&ctx.target))]) {
            util::log(&format!("apply-defaults on the new system: {e}"));
        }
    }
    // "Install DiscoveryOS" stays in the apps: outside the USB session it opens
    // as a demonstration that never touches a drive (see ui::App::new).

    let fs_uuid = blkid(&ctx.fs_dev, "UUID")?;
    let esp_uuid = blkid(&ctx.esp_dev, "UUID")?;
    let luks_uuid = if c.encrypt { Some(blkid(&ctx.root_part, "UUID")?) } else { None };
    let swap_file = ctx.top.join("@swap/swapfile").is_file();
    write(ctx, "etc/fstab", &fstab_with(&fs_uuid, &esp_uuid, swap_file), 0o644)?;
    if swap_file {
        fs::create_dir_all(ctx.t("swap"))?;
    }
    if swap_file || ctx.cfg.swap == "none" {
        // An empty settings file switches compressed memory off.
        write(ctx, "etc/systemd/zram-generator.conf", "# Compressed memory was switched off when DiscoveryOS was installed.\n", 0o644)?;
    }
    fs::create_dir_all(ctx.t("etc/kernel"))?;
    let cmdline = bootcfg::cmdline(luks_uuid.as_deref(), &fs_uuid, &ctx.id);
    let cmdline = discovery_core::apparmor::cmdline_for(&ctx.t(""), &cmdline);
    write(ctx, "etc/kernel/cmdline", &cmdline, 0o644)?;
    // A system on a USB drive: use plain USB storage mode for it. Some drives
    // (the Framework Storage Expansion Card among them) hang for 30 seconds on
    // their first command in UAS mode, which stalls the unlock screen.
    if let Some(id) = usb_id_of(&ctx.root_part) {
        write(ctx, "etc/modprobe.d/discovery-usb-drive.conf", &usb_quirk_conf(&id), 0o644)?;
        util::log(&format!("system drive is USB ({id}); UAS switched off for it"));
    }

    // The package date of the USB stick carries over to the installed system.
    let pin = deploy::read_pin(&ctx.source)
        .or_else(|| deploy::read_pin(Path::new("/")))
        .unwrap_or_else(|| Day::from_unix(util::now_unix()).minus(deploy::DELAY_DAYS));
    bootcfg::write_identity(&ctx.target, &ctx.id, pin)?;

    // A fresh identity for this computer.
    let _ = fs::remove_file(ctx.t("etc/machine-id"));
    util::run_ok(&["systemd-machine-id-setup", &format!("--root={}", ctx.target.display())])
        .ctx("could not give the computer an identity")?;

    keep_wifi(ctx);

    write(ctx, "etc/hostname", &format!("{}\n", c.hostname), 0o644)?;
    write(ctx, "etc/hosts", &format!("127.0.0.1  localhost\n::1        localhost\n127.0.1.1  {0}.localdomain {0}\n", c.hostname), 0o644)?;

    let mut gen = String::from("en_US.UTF-8 UTF-8\n");
    if c.locale != "en_US.UTF-8" {
        let charset = if c.locale.contains("UTF-8") { "UTF-8" } else { "ISO-8859-1" };
        gen.push_str(&format!("{} {}\n", c.locale, charset));
    }
    write(ctx, "etc/locale.gen", &gen, 0o644)?;
    write(ctx, "etc/locale.conf", &format!("LANG={}\n", c.locale), 0o644)?;
    ctx.chroot(&["locale-gen"], None)?;

    let lt = ctx.t("etc/localtime");
    let _ = fs::remove_file(&lt);
    symlink(format!("/usr/share/zoneinfo/{}", c.timezone), &lt)?;
    if ctx.chroot(&["hwclock", "--systohc"], None).is_err() {
        util::log("could not set the hardware clock (normal in a virtual machine)");
    }

    let keymap = keyboard::console_keymap_on(&ctx.target, &c.kb_layout, &c.kb_variant);
    write(ctx, "etc/vconsole.conf", &keyboard::vconsole_conf(&keymap, &c.kb_layout, &c.kb_variant), 0o644)?;
    // The keyboard for the sign-in screen and for accounts made later. COSMIC
    // reads system defaults from ONE folder, so the stock defaults are copied
    // first: a folder holding only this one setting would hide all the others.
    let stock = ctx.t("usr/share/cosmic/com.system76.CosmicComp/v1");
    let ours = ctx.t("usr/local/share/cosmic/com.system76.CosmicComp/v1");
    fs::create_dir_all(&ours)?;
    if stock.is_dir() {
        util::run_ok(&["cp", "-a", &format!("{}/.", stock.display()), util::path_str(&ours)])?;
    }
    write(
        ctx,
        "usr/local/share/cosmic/com.system76.CosmicComp/v1/xkb_config",
        &keyboard::cosmic_xkb_config(&c.kb_layout, &c.kb_variant),
        0o644,
    )?;
    write(ctx, "etc/skel/.config/cosmic/com.system76.CosmicComp/v1/xkb_config", &keyboard::cosmic_xkb_config(&c.kb_layout, &c.kb_variant), 0o644)?;
    // The panel clock: with AM and PM, or counting to 24. New accounts start from this.
    write(ctx, "etc/skel/.config/cosmic/com.system76.CosmicAppletTime/v1/military_time", if c.clock12 { "false" } else { "true" }, 0o644)?;
    // Every unlock-screen design names the keyboard layout in use.
    if let Ok(rd) = fs::read_dir(ctx.t("usr/share/plymouth/themes")) {
        for dir in rd.flatten().map(|e| e.path()).filter(|p| discovery_core::unlock::is_ours(p)) {
            if let Err(e) = crate::textimg::render_label(&format!("Keyboard: {}", c.kb_name), 34.0, [169, 181, 202], &dir.join("keyboard.png")) {
                util::log(&format!("could not draw the keyboard label for the unlock screen: {e}"));
            }
        }
    }

    // The package database moves into the system copy, so that it always
    // matches the files of that version.
    let db_old = ctx.t("var/lib/pacman");
    let db_new = ctx.t("usr/lib/discovery/pacman");
    if db_old.is_dir() && !db_old.is_symlink() {
        fs::create_dir_all(db_new.parent().unwrap())?;
        util::run_ok(&["cp", "-a", util::path_str(&db_old), util::path_str(&db_new)])?;
        fs::remove_dir_all(&db_old)?;
        symlink("/usr/lib/discovery/pacman", &db_old)?;
    }
    write(ctx, "etc/pacman.d/discovery-options.conf", "DBPath = /usr/lib/discovery/pacman/\n", 0o644)?;
    ctx.chroot(&["pacman-key", "--init"], None).ctx("could not prepare package signature checking")?;
    ctx.chroot(&["pacman-key", "--populate"], None).ctx("could not prepare package signature checking")?;
    Ok(())
}

fn account(ctx: &Ctx) -> Result<()> {
    let c = &ctx.cfg;
    let gecos: String = c.full_name.chars().filter(|ch| !":,\n\r".contains(*ch)).collect();
    ctx.chroot(&["usermod", "-p", "!", "root"], None)?;
    ctx.chroot(&["useradd", "-m", "-G", "wheel", "-s", "/bin/bash", "-c", gecos.trim(), &c.username], None)
        .ctx("could not create your account")?;
    ctx.chroot(&["chpasswd"], Some(format!("{}:{}\n", c.username, c.password).as_bytes())).ctx("could not set your password")?;

    let home = ctx.t(&format!("home/{}", c.username));
    if home.is_dir() {
        // Keep bulky, replaceable folders out of the hourly file history.
        let owner = format!("{0}:{0}", c.username);
        for rel in [".cache", ".local/share/Steam"] {
            let p = home.join(rel);
            if p.exists() {
                continue;
            }
            if let Some(parent) = p.parent() {
                fs::create_dir_all(parent)?;
            }
            if util::run(&["btrfs", "subvolume", "create", util::path_str(&p)]).map(|o| o.code != 0).unwrap_or(true) {
                let _ = fs::create_dir_all(&p);
            }
        }
        let clock = home.join(".config/cosmic/com.system76.CosmicAppletTime/v1/military_time");
        util::write_atomic(&clock, if c.clock12 { b"false" } else { b"true" }, 0o644)?;
        let kb = home.join(".config/cosmic/com.system76.CosmicComp/v1/xkb_config");
        util::write_atomic(&kb, keyboard::cosmic_xkb_config(&c.kb_layout, &c.kb_variant).as_bytes(), 0o644)?;
        ctx.chroot(&["chown", "-R", &owner, &format!("/home/{}", c.username)], None)?;
    }

    if c.autologin {
        let p = ctx.t("etc/greetd/cosmic-greeter.toml");
        if let Ok(text) = fs::read_to_string(&p) {
            let rules = ctx.t(discovery_core::policy::ONCE_SERVICE_FILE).is_file() && ctx.t("etc/pam.d/greetd").is_file();
            if !rules {
                util::log("sign-in rules for signing in once are missing; 'type your password only once' was not applied");
            } else if !text.contains("[initial_session]") {
                util::write_atomic(&p, discovery_core::policy::greeter_with_auto_sign_in(&text, Some(&c.username)).as_bytes(), 0o644)?;
            }
        } else {
            util::log("sign-in screen settings not found; 'type your password only once' was not applied");
        }
    }
    Ok(())
}

/// Other drives of files, opened in the home folder at startup as they were
/// before (build 5.32). Never stops the installation: a drive that cannot be
/// added is only logged, and `discovery drives` can add it later.
fn open_drives(ctx: &Ctx) {
    let c = &ctx.cfg;
    if c.open_drives.is_empty() {
        return;
    }
    let live = crate::probe::live_disk();
    let mut skip = vec![c.disk.as_str()];
    if let Some(l) = live.as_deref() {
        skip.push(l);
    }
    let found = discovery_core::drives::find(&discovery_core::drives::lsblk(), &skip);
    let passwd = fs::read_to_string(ctx.t("etc/passwd")).unwrap_or_default();
    let ids = passwd.lines().find(|l| l.split(':').next() == Some(c.username.as_str())).and_then(|l| {
        let f: Vec<&str> = l.split(':').collect();
        Some((f.get(2)?.parse::<u32>().ok()?, f.get(3)?.parse::<u32>().ok()?))
    });
    let Some((uid, gid)) = ids else {
        util::log("other drives: the new account was not found; none were added");
        return;
    };
    // A list that cannot be read is never written back: it would then hold
    // only these drives, and the new system could not find its own parts.
    let Ok(mut tab) = fs::read_to_string(ctx.t("etc/fstab")) else {
        util::log("other drives: fstab could not be read; none were added");
        return;
    };
    for d in found.iter().filter(|d| c.open_drives.contains(&d.uuid)) {
        if discovery_core::drives::opened_at(&tab, d).is_some() {
            continue;
        }
        let d = &discovery_core::drives::with_free_name(d.clone(), &tab);
        let at = discovery_core::drives::mount_point(d);
        if fs::create_dir_all(ctx.t(at.trim_start_matches('/'))).is_err() {
            util::log(&format!("other drives: could not make {at}"));
            continue;
        }
        // A link in the home folder, where it was on the system before.
        let link = ctx.t(&format!("home/{}/{}", c.username, d.name));
        if !link.exists() && std::os::unix::fs::symlink(&at, &link).is_ok() {
            let _ = util::run(&["chown", "-h", &format!("{uid}:{gid}"), util::path_str(&link)]);
        }
        tab = discovery_core::drives::with_line(&tab, &d.uuid, &discovery_core::drives::fstab_line(d, uid, gid));
        util::log(&format!("other drives: {} ({}) opens at {at}", d.node, d.fstype));
    }
    if let Err(e) = util::write_atomic(&ctx.t("etc/fstab"), tab.as_bytes(), 0o644) {
        util::log(&format!("other drives: fstab could not be written: {e}"));
    }
}

// ------------------------------------------------------------------ startup

fn startup(ctx: &Ctx) -> Result<()> {
    let root = util::path_str(&ctx.target).to_string();
    // Switch on the services of an installed system.
    if let Ok(list) = fs::read_to_string(ctx.t("usr/share/discovery/enable-units.txt")) {
        for unit in list.lines().map(|l| l.trim()).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if let Ok(o) = util::run(&["systemctl", &format!("--root={root}"), "enable", unit]) {
                if o.code != 0 {
                    util::log(&format!("could not enable {unit}: {}", o.err.trim()));
                }
            }
        }
    }
    util::run_ok(&["systemctl", &format!("--root={root}"), "set-default", "graphical.target"])?;

    // The kernel sits next to its modules; the image builder expects a copy in /boot.
    fs::create_dir_all(ctx.t("boot"))?;
    let mut kernels = 0;
    for e in fs::read_dir(ctx.t("usr/lib/modules"))?.flatten() {
        let dir = e.path();
        let (vmlinuz, pkgbase) = (dir.join("vmlinuz"), dir.join("pkgbase"));
        if let (true, Ok(name)) = (vmlinuz.is_file(), fs::read_to_string(&pkgbase)) {
            fs::copy(&vmlinuz, ctx.t(&format!("boot/vmlinuz-{}", name.trim())))?;
            kernels += 1;
        }
    }
    if kernels == 0 {
        bail!("no kernel was found in the copied system");
    }
    progress(84.0, "Setting up startup");
    ctx.chroot(&["mkinitcpio", "-P"], None).ctx("could not build the startup image")?;
    let uki = ctx.t(UKI_IN_ROOT);
    if !uki.is_file() {
        bail!("the startup image was not produced");
    }
    progress(89.0, "Setting up startup");
    let dest = ctx.t(&format!("efi/EFI/Linux/{ENTRY_PREFIX}{}.efi", ctx.id));
    util::copy_flush_rename(&uki, &dest)?;

    ctx.chroot(&["bootctl", "--esp-path=/efi", "--no-variables", "install"], None).ctx("could not install the boot loader")?;
    if ctx.cfg.test.is_none() && !layout::no_efi_vars() {
        // Without the entry the firmware still finds the drive's standard
        // startup file, as long as no other system is installed.
        if let Err(e) = bootentry::add(&ctx.esp_dev) {
            util::log(&format!("the firmware did not take the \"DiscoveryOS\" entry: {e}"));
        }
    }
    // On a startup partition shared with other systems the menu is shown for
    // a few seconds, so that they can be picked.
    let conf = ctx.t("efi/loader/loader.conf");
    match fs::read_to_string(&conf) {
        // A startup partition shared with another system: its menu settings
        // are kept (and a copy saved); only the menu is made visible.
        Ok(old) if ctx.shared_esp && !old.trim().is_empty() => {
            let _ = fs::write(ctx.t("efi/loader/loader.conf.before-discovery"), &old);
            write(ctx, "efi/loader/loader.conf", &shared_loader_conf(&old), 0o600)?;
        }
        _ => {
            let timeout = if ctx.shared_esp { 5 } else { 0 };
            write(ctx, "efi/loader/loader.conf", &format!("timeout {timeout}\nconsole-mode keep\neditor no\n"), 0o600)?;
        }
    }
    // A design picked on an earlier installation would override this one's.
    let _ = fs::remove_file(ctx.t("efi").join(discovery_core::unlock::PICK_FILE));
    Ok(())
}

/// The other system's boot menu settings, kept as they are except that the
/// menu is shown for at least five seconds, so both systems can be picked.
pub fn shared_loader_conf(old: &str) -> String {
    let mut seen = false;
    let mut out: Vec<String> = Vec::new();
    for line in old.lines() {
        let mut f = line.split_whitespace();
        if f.next() == Some("timeout") {
            seen = true;
            let shown = match f.next() {
                Some("menu-force") => true,
                Some(v) => v.parse::<u32>().map(|n| n >= 5).unwrap_or(false),
                None => false,
            };
            out.push(if shown { line.to_string() } else { "timeout 5".to_string() });
        } else {
            out.push(line.to_string());
        }
    }
    if !seen {
        out.push("timeout 5".to_string());
    }
    out.join("\n") + "\n"
}

/// Services a computer is not usable without. Each must be switched on in
/// the new system (when its unit file is there at all), or the install stops
/// instead of finishing with a computer that starts to a blank screen.
const REQUIRED_UNITS: &[&str] = &["NetworkManager.service", "cosmic-greeter.service", "discovery-finalize.service", "discovery-health.service"];

fn required_units_on(ctx: &Ctx) -> Result<()> {
    let root = util::path_str(&ctx.target).to_string();
    for unit in REQUIRED_UNITS {
        if !ctx.t(&format!("usr/lib/systemd/system/{unit}")).is_file() {
            continue;
        }
        let Ok(o) = util::run(&["systemctl", &format!("--root={root}"), "is-enabled", unit]) else { continue };
        let state = o.out.trim();
        if matches!(state, "disabled" | "masked" | "masked-runtime") {
            // One more try before giving up.
            let again = util::run(&["systemctl", &format!("--root={root}"), "enable", unit]);
            if again.map(|a| a.code != 0).unwrap_or(true) {
                bail!("{unit} could not be switched on in the new system, so it would not start properly");
            }
        }
    }
    Ok(())
}

fn target_layout(ctx: &Ctx) -> Layout {
    Layout {
        top: ctx.top.clone(),
        esp: ctx.t("efi"),
        state: ctx.t("var/lib/discovery"),
        logdir: ctx.t("var/log/discovery"),
        run: ctx.work.clone(),
    }
}

/// What is to come back, written down on the new system.
fn note_backup(ctx: &Ctx, l: &Layout, pick: &bringback::Pick) -> Result<()> {
    // A computer without a drive lock of its own asks for the password again.
    if ctx.cfg.encrypt && Path::new(BACKUP_KEY).is_file() && !pick.luks_uuid.is_empty() {
        let key = l.state.join("bring-back.key");
        util::write_atomic(&key, &fs::read(BACKUP_KEY)?, 0o400)?;
    }
    bringback::begin(l, pick, &ctx.cfg.username)
}

fn records(ctx: &Ctx) -> Result<()> {
    let l = target_layout(ctx);
    fs::create_dir_all(&l.state)?;
    let pin = deploy::read_pin(&ctx.target).map(|d| d.slash()).unwrap_or_default();
    let st = State {
        versions: vec![Meta { id: ctx.id.clone(), created: util::now_unix(), pin, parent: None, origin: "install".into() }],
        // The system as installed is kept for good, as a known-good place to return to.
        pins: vec![deploy::Pin { id: ctx.id.clone(), kind: "original".into(), label: String::new(), time: util::now_unix() }],
        ..Default::default()
    };
    st.save(&l)?;
    let mut q = Catalog::load().queue(&ctx.cfg.username, &ctx.cfg.apps, &ctx.cfg.parts);
    // Hardware choices from the extras step, carried out with the downloads.
    use discovery_core::catalog::{Actions, Job};
    if ctx.cfg.wishes.iter().any(|w| w == "nvidia") {
        let actions = Actions { pacman: vec!["nvidia-open".into(), "nvidia-utils".into()], run: vec!["nvidia-extras".into()], ..Default::default() };
        q.jobs.insert(0, Job::new("hw/nvidia", "NVIDIA graphics driver", actions));
    }
    // Chinese, Japanese and Korean text needs about 100 MB of fonts that
    // everyone else can do without, so they come with the downloads only for
    // those languages (build 5.2).
    if needs_cjk_fonts(&ctx.cfg.locale) {
        q.jobs.push(Job::new("fonts/cjk", "Chinese, Japanese and Korean fonts", Actions { pacman: vec!["noto-fonts-cjk".into()], ..Default::default() }));
    }
    if ctx.cfg.wishes.iter().any(|w| w == "firmware") {
        q.jobs.push(Job::new("hw/firmware", "Firmware updates", Actions { run: vec!["firmware-updates".into()], ..Default::default() }));
    }
    if let Some(pick) = &ctx.cfg.restore {
        match note_backup(ctx, &l, pick) {
            Ok(()) => q.jobs.extend(setup::jobs_from_backup(pick)),
            Err(e) => util::log(&format!("bring back: nothing will come back from the backup: {e}")),
        }
    }
    q.save(&setup::queue_file(&l))?;
    if let Some(ai) = &ctx.cfg.ai {
        ai.save(&l.state.join("ai.json"))?;
    }
    // What the system starts with, so that "discovery added" can later tell
    // what was installed on top.
    match ctx.chroot(&["pacman", "-Qqe"], None) {
        Ok(list) if !list.trim().is_empty() => util::write_atomic(&l.state.join("base-packages"), list.as_bytes(), 0o644)?,
        Ok(_) => util::log("the list of starting packages came back empty; 'discovery added' will not be available"),
        Err(e) => util::log(&format!("could not record the starting packages: {e}")),
    }
    // Choices that are finished on the installed system; it reminds the person.
    if ctx.cfg.pin_unlock && ctx.cfg.encrypt {
        util::write_atomic(&l.state.join("wish-pin"), b"", 0o644)?;
    }
    // With Windows kept on this computer, the apps get a "Restart into
    // Windows" entry (see `discovery windows`).
    if ctx.other_os {
        let entry = "[Desktop Entry]\nType=Application\nName=Restart into Windows\nComment=Restart this computer and start Windows once\nExec=pkexec /usr/bin/discovery windows\nIcon=system-reboot\nCategories=System;\nKeywords=Windows;dual boot;restart;\n";
        util::write_atomic(&ctx.t("usr/local/share/applications/org.discoveryos.RestartWindows.desktop"), entry.as_bytes(), 0o644)?;
    }
    Ok(())
}

/// Secure Boot with this computer's own keys. Never fails the install: when
/// any part cannot be done now, a note is left and the person is shown how to
/// finish with one command after the first start.
fn secure_boot(ctx: &Ctx) {
    let wish = ctx.t("var/lib/discovery/wish-secureboot");
    let later = |why: &str| {
        util::log(&format!("Secure Boot will be finished after the first start: {why}"));
        let _ = util::write_atomic(&wish, b"", 0o644);
    };
    if ctx.cfg.test.is_some() {
        return later("test run");
    }
    if secure::setup_mode() != Some(true) {
        return later("the firmware is not in setup mode");
    }
    if let Err(e) = ctx.chroot(&["sbctl", "create-keys"], None) {
        return later(&format!("keys could not be created ({e})"));
    }
    // Sign first, hand the keys to the firmware last: if signing fails the
    // computer still starts, because Secure Boot stays off.
    let mut files = vec![
        "/efi/EFI/systemd/systemd-bootx64.efi".to_string(),
        "/efi/EFI/BOOT/BOOTX64.EFI".to_string(),
        format!("/efi/EFI/Linux/{ENTRY_PREFIX}{}.efi", ctx.id),
    ];
    files.retain(|f| ctx.t(f.trim_start_matches('/')).is_file());
    for f in &files {
        if let Err(e) = ctx.chroot(&["sbctl", "sign", f], None) {
            return later(&format!("{f} could not be signed ({e})"));
        }
    }
    for f in ["/usr/lib/systemd/boot/efi/systemd-bootx64.efi", "/usr/lib/fwupd/efi/fwupdx64.efi"] {
        if ctx.t(f.trim_start_matches('/')).is_file() {
            let _ = ctx.chroot(&["sbctl", "sign", "-o", &format!("{f}.signed"), f], None);
        }
    }
    if let Err(e) = ctx.chroot(&["sbctl", "enroll-keys", "-m"], None) {
        return later(&format!("the firmware did not accept the keys ({e})"));
    }
    util::log("Secure Boot: keys created and enrolled, startup files signed");
}

fn verify(ctx: &Ctx) -> Result<()> {
    deploy::check_version(&ctx.target)?;
    required_units_on(ctx)?;
    let uki = ctx.t(UKI_IN_ROOT);
    let dest = ctx.t(&format!("efi/EFI/Linux/{ENTRY_PREFIX}{}.efi", ctx.id));
    if !util::same_bytes(&uki, &dest) {
        bail!("the startup image on the startup section does not match the one that was built");
    }
    for f in ["efi/EFI/systemd/systemd-bootx64.efi", "efi/EFI/BOOT/BOOTX64.EFI", "efi/loader/loader.conf"] {
        if !ctx.t(f).is_file() {
            bail!("the boot loader is incomplete (/{f} is missing)");
        }
    }
    let passwd = fs::read_to_string(ctx.t("etc/passwd"))?;
    if !passwd.lines().any(|l| l.starts_with(&format!("{}:", ctx.cfg.username))) {
        bail!("your account was not created");
    }
    let shadow = fs::read_to_string(ctx.t("etc/shadow"))?;
    let has_pw = shadow
        .lines()
        .find(|l| l.starts_with(&format!("{}:", ctx.cfg.username)))
        .and_then(|l| l.split(':').nth(1))
        .map(|h| h.len() > 4)
        .unwrap_or(false);
    if !has_pw {
        bail!("your password was not stored");
    }
    let cmdline = fs::read_to_string(ctx.t("etc/kernel/cmdline"))?;
    if ctx.cfg.encrypt != cmdline.contains("rd.luks.name=") {
        bail!("the startup settings do not match the drive lock choice");
    }
    Ok(())
}

fn teardown(ctx: &Ctx) {
    let _ = util::run(&["sync"]);
    for p in [&ctx.target, &ctx.top] {
        if util::is_mountpoint(p) {
            let _ = util::run(&["umount", "-R", util::path_str(p)]);
        }
    }
    if let Some(name) = &ctx.mapper {
        let _ = util::run(&["cryptsetup", "close", name]);
    }
    for dev in &ctx.loops {
        let _ = util::run(&["losetup", "-d", dev]);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn partitions_come_by_number_whatever_lsblk_says() {
        let mixed = "/dev/nvme0n1 disk\n/dev/nvme0n1p2 part\n/dev/nvme0n1p10 part\n/dev/nvme0n1p1 part\n/dev/mapper/x crypt\n";
        assert_eq!(parts_in_order(mixed), ["/dev/nvme0n1p1", "/dev/nvme0n1p2", "/dev/nvme0n1p10"]);
        assert_eq!(parts_in_order("/dev/sda disk\n/dev/sda2 part\n/dev/sda1 part\n"), ["/dev/sda1", "/dev/sda2"]);
    }

    #[test]
    fn mounts_with_spaces_can_be_let_go() {
        assert_eq!(super::unescape("/run/media/live/My\\x20Files"), "/run/media/live/My Files");
        assert_eq!(super::unescape("/mnt/caf\\xc3\\xa9"), "/mnt/café");
        assert_eq!(super::unescape("/mnt/a\\x"), "/mnt/a\\x");
        assert_eq!(super::unescape("/mnt/\\xé"), "/mnt/\\xé");
    }

    #[test]
    fn a_shared_boot_menu_keeps_its_settings() {
        use super::shared_loader_conf as f;
        assert_eq!(f("default arch.conf\ntimeout 0\neditor yes\n"), "default arch.conf\ntimeout 5\neditor yes\n");
        assert_eq!(f("default arch.conf\ntimeout 10\n"), "default arch.conf\ntimeout 10\n");
        assert_eq!(f("timeout menu-force\n"), "timeout menu-force\n");
        assert_eq!(f("default @saved\n"), "default @saved\ntimeout 5\n");
    }

    #[test]
    fn cjk_fonts_only_for_those_languages() {
        assert!(super::needs_cjk_fonts("zh_TW.UTF-8") && super::needs_cjk_fonts("ja_JP.UTF-8") && super::needs_cjk_fonts("ko_KR.UTF-8"));
        assert!(!super::needs_cjk_fonts("en_US.UTF-8") && !super::needs_cjk_fonts("de_DE.UTF-8"));
    }

    #[test]
    fn usb_quirk_line() {
        assert!(super::usb_quirk_conf("32ac:0005").ends_with("options usb-storage quirks=32ac:0005:u\n"));
        assert_eq!(super::usb_id_of("/dev/definitely-not-a-disk"), None);
    }

    use super::*;

    #[test]
    fn names() {
        for ok in ["al", "sam", "a1", "_svc", "first-last"] {
            assert!(valid_username(ok), "{ok}");
        }
        for bad in ["", "Al", "1abc", "has space", "ünï", "a".repeat(33).as_str(), "x:y"] {
            assert!(!valid_username(bad), "{bad}");
        }
        for ok in ["ALLT", "al-computer", "a", "pc1"] {
            assert!(valid_hostname(ok), "{ok}");
        }
        for bad in ["", "-pc", "pc-", "my pc", "my_pc", "pc.local"] {
            assert!(!valid_hostname(bad), "{bad}");
        }
    }

    #[test]
    fn rsync_progress() {
        assert_eq!(rsync_percent("  1,234,567  12%   10.50MB/s    0:00:10 (xfr#5, to-chk=100/2000)\r"), Some(12.0));
        assert_eq!(rsync_percent("          0   0%    0.00kB/s    0:00:00  \r"), Some(0.0));
        assert_eq!(rsync_percent("3,456,789,012 100%   95.21MB/s    0:00:34 (xfr#91234, to-chk=0/123456)\n"), Some(100.0));
        assert_eq!(rsync_percent("sending incremental file list\n"), None);
    }

    #[test]
    fn unsquashfs_progress() {
        assert_eq!(unsquashfs_percent("38"), Some(38.0));
        assert_eq!(unsquashfs_percent("100\n"), Some(100.0));
        assert_eq!(unsquashfs_percent("Parallel unsquashfs: Using 4 processors"), None);
        assert_eq!(unsquashfs_percent("19877 inodes (13376 blocks) to write"), None);
        assert_eq!(unsquashfs_percent(""), None);
        assert_eq!(unsquashfs_percent("19877"), None, "a count, not a percentage");
    }

    #[test]
    fn system_image_behind_the_usb_session() {
        // archiso: airootfs.sfs on a loop device, the live root an overlay over it.
        let live = "22 1 0:21 / /run/archiso/bootmnt ro,relatime shared:2 - iso9660 /dev/sdb1 ro\n\
                    23 1 7:0 / /run/archiso/airootfs ro,relatime shared:3 - squashfs /dev/loop0 ro,errors=continue\n\
                    24 1 0:30 / / rw,relatime shared:1 - overlay airootfs rw,lowerdir=/run/archiso/airootfs\n";
        assert_eq!(squashfs_image(live, Path::new("/run/archiso/airootfs")).as_deref(), Some("/dev/loop0"));
        assert_eq!(squashfs_image(live, Path::new("/run/archiso/airootfs/")).as_deref(), Some("/dev/loop0"));
        // The installer's rehearsals copy a plain folder.
        assert_eq!(squashfs_image(live, Path::new("/tmp/source")), None);
        assert_eq!(squashfs_image(live, Path::new("/")), None, "an overlay is not an image");
        // Something mounted over the image afterwards is what a copy would read.
        let covered = format!("{live}25 23 0:40 / /run/archiso/airootfs rw shared:9 - tmpfs tmpfs rw\n");
        assert_eq!(squashfs_image(&covered, Path::new("/run/archiso/airootfs")), None);
        // Optional fields before the separator, and a mount point with a space.
        let more = "30 1 7:1 / /mnt/a\\040b ro master:4 shared:7 - squashfs /dev/loop1 ro\n31 1 7:2 / /mnt/c ro master:4 shared:7 - squashfs /dev/loop2 ro\n";
        assert_eq!(squashfs_image(more, Path::new("/mnt/c")).as_deref(), Some("/dev/loop2"));
    }

    #[test]
    fn fstab_lines() {
        let f = fstab("AAAA", "BBBB");
        assert!(f.contains("UUID=AAAA  /      btrfs  rw,noatime,compress=zstd:1  0 0\n"));
        assert!(f.contains("UUID=AAAA  /home  btrfs  rw,noatime,compress=zstd:1,subvol=@home  0 0\n"));
        assert!(f.contains("UUID=BBBB  /efi  vfat  rw,noatime,umask=0077,nofail  0 2\n"));
        // The root line must not name a version, or every version would mount the same one.
        assert!(!f.lines().any(|l| l.contains(" / ") && l.contains("subvol=")));
    }

    #[test]
    fn events_round_trip() {
        let e = Event::Progress { percent: 42.5, stage: "Copying DiscoveryOS".into() };
        let s = serde_json::to_string(&e).unwrap();
        assert_eq!(s, r#"{"t":"progress","percent":42.5,"stage":"Copying DiscoveryOS"}"#);
        assert_eq!(serde_json::from_str::<Event>(&s).unwrap(), e);
        assert_eq!(serde_json::to_string(&Event::Done).unwrap(), r#"{"t":"done"}"#);
        let e = Event::Files { back: Back::All, left: "Videos".into() };
        assert_eq!(serde_json::from_str::<Event>(&serde_json::to_string(&e).unwrap()).unwrap(), e);
    }
}
