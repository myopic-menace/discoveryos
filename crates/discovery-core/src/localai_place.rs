//! Where Local AI's models are kept: any folder the person picks.
//!
//! The text models belong to the engine (Ollama), which keeps them in one
//! folder of `blobs` (each named by its own checksum) and `manifests` (which
//! blobs make up which model). New downloads go to the same folder. Moving it:
//!
//! - everything is copied first and every file checked against the checksum in
//!   its name, while the engine keeps running from the old folder;
//! - only then is the engine pointed at the new folder, and it must see every
//!   model there, or it is pointed back;
//! - the old copies go last. Whatever stops it on the way (Stop, a full drive,
//!   a pulled plug), one whole set of models is always there, and moving again
//!   carries on from what was copied.
//!
//! In the folder picked, the engine's part is `Ollama` and the voices' and
//! picture makers' is `Local AI voice and pictures`: the same as
//! tools/move-ai-models.sh makes, so its folders are known here and the other
//! way round. A folder from before a reinstall is taken into use as it is.

use crate::util::{self, Result};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

pub const CONF: &str = "/etc/systemd/system/ollama.service.d/discovery-models.conf";
/// Starts the engine when the drive with the models turns up.
pub const WATCH: &str = "/etc/systemd/system/discovery-models.path";
/// Lets go of that drive when it is pulled out.
pub const LET_GO: &str = "/etc/systemd/system/discovery-models-drive.service";
/// The engine's own place, when nothing was picked.
pub const USUAL: &str = "/var/lib/ollama";
/// Names the folder whose old copies are still to be cleared away.
pub const LEFT_OVER: &str = "/var/lib/discovery/ai-models-old";
pub const ENGINE_DIR: &str = "Ollama";
pub const EXTRAS_DIR: &str = "Local AI voice and pictures";
const NEW_DIR: &str = "AI Models";
/// Left free on the drive the models go to.
const SPARE: u64 = 2 << 30;
pub const STOPPED: &str = "stopped";

type Res<T> = std::result::Result<T, String>;

// ---------------------------------------------------------------- what is in a folder

/// A folder with models in it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Found {
    /// The one with `blobs` and `manifests`.
    pub dir: PathBuf,
    /// The names of the models that are whole.
    pub models: Vec<String>,
    /// Models a piece of which is missing.
    pub broken: Vec<String>,
    pub bytes: u64,
}

/// `sha256:ab…` as the engine names the file.
fn blob_name(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| format!("sha256-{hex}"))
}

/// Where the engine keeps the models' names. Since 0.40 the ones it puts
/// together itself (what Local AI gets from Hugging Face) are only in the
/// second, as links into `blobs`.
const NAMES: [&str; 2] = ["manifests-v2", "manifests"];

/// Every manifest: its path within `dir`, and the name the model goes by. A
/// model can have one in both places.
fn manifests(dir: &Path) -> Vec<(PathBuf, String)> {
    fn walk(at: &Path, rel: &Path, out: &mut Vec<PathBuf>, depth: u32) {
        for e in fs::read_dir(at).into_iter().flatten().flatten() {
            let Ok(t) = e.file_type() else { continue };
            let rel = rel.join(e.file_name());
            if t.is_dir() && depth > 0 {
                walk(&e.path(), &rel, out, depth - 1);
            } else if (t.is_file() || t.is_symlink() && e.path().is_file()) && !e.file_name().to_string_lossy().starts_with('.') {
                out.push(rel);
            }
        }
    }
    let mut found = Vec::new();
    for top in NAMES {
        walk(&dir.join(top), Path::new(top), &mut found, 6);
    }
    found.sort();
    found
        .into_iter()
        .filter_map(|rel| {
            let parts: Vec<String> = rel.iter().map(|p| p.to_string_lossy().into_owned()).collect();
            let [_, host, middle @ .., tag] = parts.as_slice() else { return None };
            let host = match host.as_str() {
                "ollama.com" => "registry.ollama.ai".to_string(),
                h => h.replace("%3A", ":").replace("%3a", ":"),
            };
            let name = match (host.as_str(), middle) {
                (_, []) => return None,
                ("registry.ollama.ai", [lib, rest @ ..]) if lib == "library" && !rest.is_empty() => rest.join("/"),
                ("registry.ollama.ai", _) => middle.join("/"),
                _ => format!("{host}/{}", middle.join("/")),
            };
            Some((rel, format!("{name}:{tag}")))
        })
        .collect()
}

/// The files a model is made of, with their sizes. `rel`: its manifest, in the
/// engine's folder `dir`.
fn pieces(dir: &Path, rel: &Path) -> Option<Vec<(String, u64)>> {
    let v: Value = serde_json::from_slice(&fs::read(dir.join(rel)).ok()?).ok()?;
    // One that lists others, each a file of its own among the blobs.
    if let Some(l) = v["manifests"].as_array().filter(|_| !v["layers"].is_array()) {
        let mut all = Vec::new();
        for m in l {
            let rel = Path::new("blobs").join(blob_name(m["digest"].as_str()?)?);
            all.push((rel.file_name()?.to_str()?.to_string(), fs::metadata(dir.join(&rel)).ok()?.len()));
            all.extend(of(&serde_json::from_slice(&fs::read(dir.join(&rel)).ok()?).ok()?)?);
        }
        return Some(all);
    }
    of(&v)
}

fn of(v: &Value) -> Option<Vec<(String, u64)>> {
    std::iter::once(&v["config"]).chain(v["layers"].as_array()?).map(|l| Some((blob_name(l["digest"].as_str()?)?, l["size"].as_u64()?))).collect()
}

fn is_engine_dir(d: &Path) -> bool {
    d.join("blobs").is_dir() && NAMES.iter().any(|n| d.join(n).is_dir())
}

/// The models in exactly this folder.
pub fn look_in(dir: &Path) -> Found {
    let mut f = Found { dir: dir.to_path_buf(), ..Default::default() };
    let mut seen = BTreeSet::new();
    let mut named = BTreeSet::new();
    for (rel, name) in manifests(dir) {
        if !named.insert(name.clone()) {
            continue;
        }
        let whole = pieces(dir, &rel).filter(|p| p.iter().all(|(n, size)| fs::metadata(dir.join("blobs").join(n)).is_ok_and(|m| m.len() == *size)));
        match whole {
            Some(p) => {
                f.bytes += p.into_iter().filter(|(n, _)| seen.insert(n.clone())).map(|x| x.1).sum::<u64>();
                f.models.push(name);
            }
            None => f.broken.push(name),
        }
    }
    f
}

/// The engine's folder in what was picked: that folder itself, or one in it
/// where Local AI, the earlier script or Ollama by itself would have put it.
pub fn engine_dir_in(picked: &Path) -> Option<PathBuf> {
    ["", ENGINE_DIR, "models", "AI Models/Ollama", "AI-models", "AI Models", "ollama", "ollama/models", ".ollama/models"].iter().map(|s| if s.is_empty() { picked.to_path_buf() } else { picked.join(s) }).find(|d| is_engine_dir(d))
}

/// Folders with models on the other drives that are open now: what a fresh
/// install offers to take into use. Two folders deep, and never slow.
pub fn on_other_drives(now: &Path) -> Vec<Found> {
    let mut places: Vec<PathBuf> = Vec::new();
    for top in ["/mnt", "/run/media", "/media"] {
        for e in fs::read_dir(top).into_iter().flatten().flatten().take(20) {
            places.push(e.path());
            if top != "/mnt" {
                places.extend(fs::read_dir(e.path()).into_iter().flatten().flatten().take(20).map(|e| e.path()));
            }
        }
    }
    places.retain(|p| util::is_mountpoint(p));
    let mut out: Vec<Found> = Vec::new();
    for p in places {
        let inside = fs::read_dir(&p).into_iter().flatten().flatten().take(200).map(|e| e.path()).filter(|p| p.is_dir());
        for d in std::iter::once(p.clone()).chain(inside).filter_map(|d| engine_dir_in(&d)).filter_map(|d| d.canonicalize().ok()) {
            if d != now && !out.iter().any(|f| f.dir == d) {
                let f = look_in(&d);
                if !f.models.is_empty() {
                    out.push(f);
                }
            }
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.bytes));
    out
}

// ---------------------------------------------------------------- the drive under it

/// The drive a folder is on.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Drive {
    /// Where it is opened.
    pub at: PathBuf,
    /// Such as /dev/sdb1.
    pub node: String,
    pub fstype: String,
    pub uuid: String,
    pub label: String,
    /// Such as sdb.
    pub disk: String,
}

impl Drive {
    /// Can files there belong to the engine's own account?
    pub fn has_owners(&self) -> bool {
        matches!(self.fstype.as_str(), "ext4" | "ext3" | "btrfs" | "xfs" | "f2fs" | "bcachefs" | "zfs" | "overlay" | "tmpfs")
    }
    fn windows(&self) -> bool {
        matches!(self.fstype.as_str(), "ntfs3" | "ntfs" | "fuseblk" | "exfat")
    }
    /// What the person calls it.
    pub fn name(&self) -> String {
        if !self.label.is_empty() {
            return self.label.clone();
        }
        self.at.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "this drive".into())
    }
}

/// The whole drives below a partition (more than one for a joined one).
fn disks_of(node: &str) -> Vec<String> {
    let out = util::run(&["lsblk", "-nsro", "NAME,TYPE", node]).map(|o| o.out).unwrap_or_default();
    out.lines().filter_map(|l| l.split_once(' ')).filter(|x| x.1.trim() == "disk").map(|x| x.0.to_string()).collect()
}

pub fn drive_of(dir: &Path) -> Option<Drive> {
    let there = dir.ancestors().find(|a| a.exists())?;
    let o = util::run(&["findmnt", "-J", "-v", "-o", "TARGET,SOURCE,FSTYPE,UUID,LABEL", "-T", util::path_str(there)]).ok()?;
    let v: Value = serde_json::from_str(&o.out).ok()?;
    let m = v["filesystems"].as_array()?.last()?.clone();
    let s = |k: &str| m[k].as_str().unwrap_or("").to_string();
    let node = s("source");
    Some(Drive { at: s("target").into(), fstype: s("fstype"), uuid: s("uuid"), label: s("label"), disk: disks_of(&node).join(" "), node })
}

/// What reinstalling DiscoveryOS does to a folder.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Reinstall {
    /// On another drive: left alone.
    Kept,
    /// Another part of the drive DiscoveryOS is on: only kept when the
    /// installer is told to leave that part.
    SameDrive,
    /// With the system itself: always gone.
    Gone,
}

pub fn after_reinstall(d: &Drive, system: &Drive) -> Reinstall {
    if d.node == system.node || !system.uuid.is_empty() && d.uuid == system.uuid {
        Reinstall::Gone
    } else if !d.disk.is_empty() && d.disk.split(' ').any(|x| system.disk.split(' ').any(|y| x == y)) {
        Reinstall::SameDrive
    } else {
        Reinstall::Kept
    }
}

impl Reinstall {
    pub fn words(self) -> &'static str {
        match self {
            Reinstall::Kept => "Reinstalling DiscoveryOS leaves this drive alone, unless you pick it as the drive to install on. Afterwards choose this folder here again, and your models are back without a download.",
            Reinstall::SameDrive => "This is another part of the drive DiscoveryOS is on. \u{201c}Erase the whole drive\u{201d} in the installer erases it too. A folder on another drive is safe.",
            Reinstall::Gone => "This is on the drive DiscoveryOS itself is on, so reinstalling DiscoveryOS erases it. Pick a folder on another drive to keep your models.",
        }
    }
}

// ---------------------------------------------------------------- the engine's settings

/// The folder the engine keeps its models in.
pub fn now() -> PathBuf {
    let dir = crate::localai::models_folder();
    // Older set-ups kept them one level down.
    if dir == Path::new(USUAL) && !is_engine_dir(&dir) && is_engine_dir(&dir.join("models")) { dir.join("models") } else { dir }
}

/// The folder as the person knows it: the one they picked, not the engine's in it.
pub fn shown(engine: &Path) -> PathBuf {
    match (engine.file_name().and_then(|n| n.to_str()), engine.parent()) {
        (Some(ENGINE_DIR), Some(p)) => p.to_path_buf(),
        _ => engine.to_path_buf(),
    }
}

/// Why this path can't be written into the engine's settings.
pub fn bad_path(dir: &str) -> Option<&'static str> {
    if !dir.starts_with('/') || dir.split('/').any(|p| p == "..") {
        Some("give the full path of the folder, starting with /")
    } else if dir.chars().any(|c| c.is_control() || matches!(c, '"' | '\\' | '$' | '%' | ':')) {
        Some("choose a folder without \" \\ $ % or : in its name")
    } else {
        None
    }
}

/// The engine's settings for models in `dir`. It normally runs as an account
/// of its own that sees no home folder; one in a home folder is opened to it
/// alone. A drive in a Windows format can't hold files of that account, so
/// there it runs as `person` (uid, gid), who owns them, and sees nothing else
/// of theirs.
pub fn conf(dir: &str, person: Option<(u32, u32)>) -> String {
    let mut c = format!("# DiscoveryOS: where local AI models are kept.\n[Unit]\nRequiresMountsFor=\"{dir}\"\nConditionPathIsDirectory={dir}\n[Service]\nEnvironment=\"OLLAMA_MODELS={dir}\"\n");
    if dir.starts_with("/home/") || person.is_some() {
        c.push_str(&format!("ProtectHome=tmpfs\nBindPaths=\"{dir}\"\n"));
    }
    if let Some((uid, gid)) = person {
        c.push_str(&format!("User={uid}\nGroup={gid}\nStateDirectory=discovery-ai-engine\nWorkingDirectory=/var/lib/discovery-ai-engine\nEnvironment=\"HOME=/var/lib/discovery-ai-engine\"\n"));
    }
    c
}

/// Starts the engine when its drive is plugged in or unlocked later on.
pub fn watch_unit(uuid: &str) -> String {
    format!("# DiscoveryOS: start Local AI's engine when the drive with its models turns up.\n[Unit]\nDescription=The drive with Local AI's models\n[Path]\nPathExists=/dev/disk/by-uuid/{uuid}\nUnit=ollama.service\n[Install]\nWantedBy=multi-user.target\n")
}

/// A drive pulled out while another program still had a file or folder of it
/// open stayed mounted as an empty shell, and plugged in again it couldn't
/// open: the models were gone until a restart. So the shell is let go of.
pub fn let_go_unit(uuid: &str, at: &str) -> String {
    let dev = format!("dev-disk-by\\x2duuid-{}.device", uuid.replace('-', "\\x2d"));
    format!("# DiscoveryOS: let go of the drive with Local AI's models when it is pulled out.\n[Unit]\nDescription=Local AI's models drive\nBindsTo={dev}\nAfter={dev}\n[Service]\nType=oneshot\nRemainAfterExit=yes\nEnvironment=\"AT={at}\"\nExecStart=/usr/bin/true\nExecStop=-/usr/bin/sh -c '[ -e /dev/disk/by-uuid/{uuid} ] || umount -l \"$$AT\"'\n[Install]\nWantedBy={dev}\n")
}

/// The units that go with a drive of its own, on (their texts) or off.
fn watch(units: Option<[String; 2]>) -> Result<()> {
    let names = ["discovery-models.path", "discovery-models-drive.service"];
    match units {
        Some(texts) => {
            for (path, text) in [WATCH, LET_GO].iter().zip(&texts) {
                util::write_atomic(Path::new(path), text.as_bytes(), 0o644)?;
            }
            util::run_ok(&["systemctl", "daemon-reload"])?;
            util::run_ok(&["systemctl", "enable", "--now", names[0], names[1]])?;
        }
        None => {
            let _ = util::run(&["systemctl", "disable", "--now", names[0], names[1]]);
            let _ = fs::remove_file(WATCH);
            let _ = fs::remove_file(LET_GO);
            util::run_ok(&["systemctl", "daemon-reload"])?;
        }
    }
    Ok(())
}

/// Point the engine at `dir` (None: its own place) and start it. As root.
fn point_at(dir: Option<&Path>, person: Option<(u32, u32)>) -> Result<()> {
    let sys = |a: &[&str]| util::run_ok(&[&["systemctl"], a].concat());
    watch(None)?;
    let mut units = None;
    match dir {
        None => {
            let _ = fs::remove_file(CONF);
        }
        Some(d) => {
            util::write_atomic(Path::new(CONF), conf(util::path_str(d), person).as_bytes(), 0o644)?;
            let system = drive_of(Path::new("/var")).unwrap_or_default();
            units = drive_of(d).filter(|x| !x.uuid.is_empty() && after_reinstall(x, &system) != Reinstall::Gone).map(|x| [watch_unit(&x.uuid), let_go_unit(&x.uuid, util::path_str(&x.at))]);
        }
    }
    sys(&["daemon-reload"])?;
    let _ = sys(&["reset-failed", "ollama.service"]);
    sys(&["restart", "ollama.service"])?;
    if units.is_some() {
        watch(units)?;
    }
    Ok(())
}

/// The models the engine itself says it has; None while it doesn't answer.
fn engine_has(wait: u32) -> Option<BTreeSet<String>> {
    for _ in 0..wait.max(1) {
        if let Ok(o) = util::run(&["curl", "-fsS", "--max-time", "5", &format!("{}/api/tags", crate::localai::OLLAMA)]) {
            if let Some(l) = serde_json::from_str::<Value>(&o.out).ok().as_ref().and_then(|v| v["models"].as_array()) {
                return Some(l.iter().filter_map(|m| m["name"].as_str().map(str::to_string)).collect());
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
    None
}

// ---------------------------------------------------------------- a folder that was picked

/// What picking a folder would mean, before anything is done.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// Where the engine's part is, or will be.
    pub engine: PathBuf,
    /// Models that are there already.
    pub there: Found,
    /// Models the engine has now.
    pub here: Found,
    /// Bytes to copy.
    pub copy: u64,
    pub free: u64,
    pub reinstall: Reinstall,
    pub drive: String,
    /// The voices and picture makers go along.
    pub extras: bool,
}

/// Look at a picked folder. Err says, in words for the person, why it won't do.
pub fn look(home: &Path, picked: &Path) -> Res<Look> {
    let picked = picked.canonicalize().map_err(|_| "That folder isn't there any more.".to_string())?;
    if let Some(why) = bad_path(util::path_str(&picked)) {
        return Err(format!("{}.", capital(why)));
    }
    if ["/usr", "/etc", "/boot", "/efi", "/proc", "/sys", "/dev", "/root", "/tmp", "/opt", "/srv", "/var"].iter().any(|s| picked.starts_with(s) && !picked.starts_with(USUAL)) || ["/", "/home", "/mnt", "/run", "/run/media"].iter().any(|s| picked == Path::new(s)) {
        return Err("That folder belongs to the system. Pick one on another drive or in your home folder.".into());
    }
    if let Some(p) = waits_for_drive(&picked) {
        return Err(format!("The drive that belongs at {} isn't connected. Connect it, then pick the folder again.", p.display()));
    }
    let drive = drive_of(&picked).ok_or("That folder's drive couldn't be read.")?;
    if !drive.has_owners() && !drive.windows() {
        return Err(match drive.fstype.as_str() {
            "vfat" | "msdos" => format!("{} is formatted as FAT, which can't hold files over 4 GB. Most models are bigger.", drive.name()),
            _ => format!("{} isn't a drive the AI engine can work from. Pick a folder on a drive in or plugged into this computer.", drive.name()),
        });
    }
    let current = now();
    let engine = if picked == Path::new(USUAL) { picked.clone() } else { engine_dir_in(&picked).unwrap_or_else(|| new_place(home, &picked)) };
    let engine = engine.canonicalize().unwrap_or(engine);
    if engine != current && (engine.starts_with(&current) || current.starts_with(&engine)) {
        return Err("That's inside the folder the models are in now. Pick another one.".into());
    }
    let (there, here) = (look_in(&engine), look_in(&current));
    let same = engine == current;
    let copy = if same { 0 } else { to_copy(&current, &engine).iter().map(|x| x.1).sum() };
    let system = drive_of(Path::new("/var")).unwrap_or_default();
    let reinstall = after_reinstall(&drive, &system);
    let from = crate::localai_addons::root(home);
    let extras = drive.has_owners() && !same && from.is_dir() && !from.is_symlink();
    Ok(Look { there, here, copy, free: util::free_bytes(&picked).unwrap_or(u64::MAX), reinstall, drive: drive.name(), extras, engine })
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// Where the engine's folder goes in a picked one without models: right in it
/// when it is empty or only holds models' folders, else in one of its own, so
/// that the person's files there stay apart.
fn new_place(home: &Path, picked: &Path) -> PathBuf {
    let own = [ENGINE_DIR, EXTRAS_DIR, "Handy", "Hugging Face", "lost+found", "Ollama.moved-from", ".Trash-1000"];
    let mut files = fs::read_dir(picked).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
    let whole_place = util::is_mountpoint(picked) || picked == home;
    if whole_place || files.any(|n| !own.contains(&n.as_str())) { picked.join(NEW_DIR).join(ENGINE_DIR) } else { picked.join(ENGINE_DIR) }
}

/// The blobs in `from` that `to` lacks, with their sizes. Pieces of a paused
/// download stay behind: the engine starts that one again.
fn to_copy(from: &Path, to: &Path) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = fs::read_dir(from.join("blobs"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.metadata().ok().filter(|m| m.is_file())?.len())))
        .filter(|(n, size)| n.strip_prefix("sha256-").is_some_and(|h| h.len() == 64) && !fs::metadata(to.join("blobs").join(n)).is_ok_and(|m| m.len() == *size))
        .collect();
    v.sort_by_key(|x| x.1);
    v
}

// ---------------------------------------------------------------- moving

/// How far it is: bytes done, bytes in all, and what it is doing.
pub type Say<'a> = &'a mut dyn FnMut(u64, u64, &str);

/// This file is damaged where it is, and can't be used by the engine either.
const SPOILED: &str = "damaged";

/// Does the model of this manifest need one of the damaged files, or is it one?
fn needs(dir: &Path, rel: &Path, spoiled: &BTreeSet<String>) -> bool {
    let link = fs::read_link(dir.join(rel)).ok().and_then(|l| Some(l.file_name()?.to_string_lossy().into_owned()));
    !spoiled.is_empty() && (link.is_some_and(|n| spoiled.contains(&n)) || pieces(dir, rel).is_some_and(|p| p.iter().any(|(n, _)| spoiled.contains(n))))
}

/// The models that can't go along for that reason.
fn lost(dir: &Path, spoiled: &BTreeSet<String>) -> BTreeSet<String> {
    let (bad, good): (Vec<_>, Vec<_>) = manifests(dir).into_iter().partition(|(rel, _)| needs(dir, rel, spoiled));
    bad.into_iter().map(|x| x.1).filter(|n| !good.iter().any(|g| g.1 == *n)).collect()
}

/// One file, copied beside its place, checked, then given its name. A blob's
/// name is its checksum, so a wrong copy (or a file that had gone bad on the
/// old drive) is found here, not later.
fn copy_blob(from: &Path, to: &Path, stop: &AtomicBool, moved: &mut dyn FnMut(u64)) -> Res<()> {
    let name = from.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let part = to.with_file_name(format!(".moving-{name}"));
    let _ = fs::remove_file(&part);
    let size = fs::metadata(from).map_err(|e| read_words(&e))?.len();
    let r = (|| -> Res<()> {
        let mut src = fs::File::open(from).map_err(|e| read_words(&e))?;
        let mut dst = fs::File::create_new(&part).map_err(|e| write_words(&e))?;
        // On one Btrfs drive the two can share the same room (FICLONE).
        // SAFETY: both are open files; the call copies nothing by itself.
        if unsafe { libc::ioctl(dst.as_raw_fd(), 0x4004_9409, src.as_raw_fd()) } == 0 {
            moved(size);
        } else {
            let mut buf = vec![0u8; 8 << 20];
            let mut unsynced = 0usize;
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Err(STOPPED.into());
                }
                let n = src.read(&mut buf).map_err(|e| read_words(&e))?;
                if n == 0 {
                    break;
                }
                dst.write_all(&buf[..n]).map_err(|e| write_words(&e))?;
                moved(n as u64);
                // Written out as it goes: gigabytes held back in memory would
                // stall the computer, and Stop, at the end.
                unsynced += n;
                if unsynced >= 256 << 20 {
                    unsynced = 0;
                    dst.sync_data().map_err(|e| write_words(&e))?;
                }
            }
        }
        dst.sync_all().map_err(|e| write_words(&e))?;
        // Forget what is in memory, so the check reads the drive itself.
        // SAFETY: advice about an open file.
        unsafe { libc::posix_fadvise(dst.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
        let sum = util::run(&["sha256sum", "-b", "--", util::path_str(&part)]).map_err(|e| e.to_string())?;
        if sum.out.trim_start_matches('\\').split_whitespace().next() != name.strip_prefix("sha256-") {
            // Read again from its own drive: was it bad there already?
            // SAFETY: advice about an open file.
            unsafe { libc::posix_fadvise(src.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED) };
            let own = util::run(&["sha256sum", "-b", "--", util::path_str(from)]).map_err(|e| e.to_string())?;
            if own.code == 0 && own.out.trim_start_matches('\\').split_whitespace().next() != name.strip_prefix("sha256-") {
                return Err(SPOILED.into());
            }
            return Err("A copy didn't match its original, so nothing was changed. One of the two drives may be failing.".into());
        }
        fs::set_permissions(&part, fs::Permissions::from_mode(0o644)).or_else(|e| if e.raw_os_error() == Some(libc::EPERM) { Ok(()) } else { Err(e) }).map_err(|e| write_words(&e))?;
        fs::rename(&part, to).map_err(|e| write_words(&e))
    })();
    if r.is_err() {
        let _ = fs::remove_file(&part);
    }
    r
}

/// A drive that went away while it was read or written.
fn pulled(e: &std::io::Error) -> bool {
    matches!(e.raw_os_error(), Some(libc::EIO | libc::ENODEV | libc::ENXIO | libc::EROFS | libc::ENOENT | libc::ENOTCONN | libc::ESHUTDOWN))
}

const PULLED: &str = "The drive stopped answering (was it unplugged?). Your models are still where they were.";

fn read_words(e: &std::io::Error) -> String {
    if pulled(e) {
        return "The drive your models are on stopped answering (was it unplugged?). Nothing was changed. Connect it and pick the folder again to carry on.".into();
    }
    format!("A model couldn't be read ({e}). Nothing was changed.")
}

fn write_words(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(libc::ENOSPC) | Some(libc::EDQUOT) => "The drive filled up on the way. Your models are still where they were.".into(),
        _ if pulled(e) => PULLED.into(),
        _ => format!("The folder couldn't be written to ({e}). Your models are still where they were."),
    }
}

/// Bring everything in `from` that `to` lacks over to it: first the blobs,
/// then the manifests that name them. `from` is only read.
/// One damaged file doesn't hold up the others: it is put in `spoiled`, and it
/// and its model stay behind.
pub fn copy_all(from: &Path, to: &Path, spoiled: &mut BTreeSet<String>, stop: &AtomicBool, say: Say) -> Res<()> {
    // The drive `to` is on: when it is pulled out its folder's path leads to
    // the system's own drive, where nothing may be written.
    let on = |p: &Path| fs::metadata(p).map(|m| m.dev()).ok();
    for d in ["blobs", "manifests"] {
        fs::create_dir_all(to.join(d)).map_err(|e| write_words(&e))?;
    }
    let drive = on(to).ok_or(PULLED)?;
    let still = || if on(to) == Some(drive) { Ok(()) } else { Err(PULLED.to_string()) };
    // Halves of an earlier try.
    for e in fs::read_dir(to.join("blobs")).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(".moving-")) {
        let _ = fs::remove_file(e.path());
    }
    let list: Vec<_> = to_copy(from, to).into_iter().filter(|x| !spoiled.contains(&x.0)).collect();
    let total: u64 = list.iter().map(|x| x.1).sum();
    let mut done = 0u64;
    say(0, total, "Copying");
    for (name, _) in &list {
        if stop.load(Ordering::Relaxed) {
            return Err(STOPPED.into());
        }
        still()?;
        match copy_blob(&from.join("blobs").join(name), &to.join("blobs").join(name), stop, &mut |n| {
            done += n;
            say(done, total, "Copying");
        }) {
            Err(e) if e == SPOILED => {
                spoiled.insert(name.clone());
            }
            r => r?,
        }
    }
    for (rel, _) in manifests(from) {
        still()?;
        if needs(from, &rel, spoiled) {
            continue;
        }
        let (a, b) = (from.join(&rel), to.join(&rel));
        // A link into the blobs stays one, where the drive can hold it.
        if let Ok(l) = fs::read_link(&a) {
            if fs::read_link(&b).is_ok_and(|x| x == l) {
                continue;
            }
            fs::create_dir_all(b.parent().unwrap_or(to)).map_err(|e| write_words(&e))?;
            let part = b.with_file_name(".moving-name");
            let _ = fs::remove_file(&part);
            if l.is_relative() && std::os::unix::fs::symlink(&l, &part).and_then(|()| fs::rename(&part, &b)).is_ok() {
                continue;
            }
        }
        let text = fs::read(&a).map_err(|e| read_words(&e))?;
        // One that is whole there and says the same stays as it is.
        if fs::read(&b).is_ok_and(|t| t == text) {
            continue;
        }
        fs::create_dir_all(b.parent().unwrap_or(to)).map_err(|e| write_words(&e))?;
        util::write_atomic(&b, &text, 0o644).map_err(|_| "The folder couldn't be written to. Your models are still where they were.".to_string())?;
    }
    util::sync_dir(&to.join("blobs"));
    Ok(())
}

/// Is every model of `from` whole in `to`, with the same pieces?
fn all_there(from: &Path, to: &Path, spoiled: &BTreeSet<String>) -> bool {
    manifests(from).into_iter().filter(|(rel, _)| !needs(from, rel, spoiled)).all(|(rel, _)| {
        let (a, b) = (pieces(from, &rel), pieces(to, &rel));
        match (a, b) {
            (Some(a), Some(b)) => a == b && b.iter().all(|(n, size)| fs::metadata(to.join("blobs").join(n)).is_ok_and(|m| m.len() == *size) || !from.join("blobs").join(n).exists()),
            // One that was broken before isn't a reason to stop.
            (None, _) => true,
            _ => false,
        }
    })
}

/// Clear the old copies away: only files that are in the new folder too.
pub fn clear_old(old: &Path, new: &Path) -> bool {
    if old == new || !is_engine_dir(new) || !all_there(old, new, &BTreeSet::new()) {
        return false;
    }
    for e in fs::read_dir(old.join("blobs")).into_iter().flatten().flatten() {
        let there = fs::metadata(new.join("blobs").join(e.file_name())).is_ok_and(|m| e.metadata().is_ok_and(|o| o.len() == m.len()));
        // Pieces of a paused download are no use without the engine.
        if there || e.file_name().to_string_lossy().contains("-partial") {
            let _ = fs::remove_file(e.path());
        }
    }
    let gone = fs::remove_dir(old.join("blobs")).is_ok();
    if gone {
        for d in NAMES.iter().chain(&["metadata"]) {
            let _ = fs::remove_dir_all(old.join(d));
        }
        // The folder itself too when it was made for this; never the usual one.
        if old != Path::new(USUAL) {
            let _ = fs::remove_dir(old);
        }
    }
    gone
}

/// Old copies that a move didn't get to clearing away: where, and how much.
pub fn left_over() -> Option<(PathBuf, u64)> {
    let old = PathBuf::from(util::read_opt(Path::new(LEFT_OVER))?.trim());
    let bytes = look_in(&old).bytes;
    (bytes > 0 && old != now()).then_some((old, bytes))
}

/// Try again to clear them away. As root.
pub fn tidy() -> bool {
    let Some(old) = util::read_opt(Path::new(LEFT_OVER)).map(|t| PathBuf::from(t.trim())) else { return true };
    let done = old == now() || !old.join("blobs").exists() || clear_old(&old, &now());
    if done {
        let _ = fs::remove_file(LEFT_OVER);
    }
    done
}

/// The accounts and rights the new folder needs. As root.
fn hand_over(engine: &Path, drive: &Drive, person: Option<(u32, u32)>) -> Res<Option<(u32, u32)>> {
    if !drive.has_owners() {
        return person.map(Some).ok_or_else(|| "Run this as yourself, not as root: models on that drive belong to you.".to_string());
    }
    // Links are never followed: the folder may be someone else's.
    util::run_ok(&["chown", "-hR", "ollama:ollama", "--", util::path_str(engine)]).map_err(|e| e.to_string())?;
    // The engine's account needs a way in from the drive's top; a home folder
    // is opened to it another way (see `conf`).
    if !engine.starts_with("/home") {
        for a in engine.ancestors().take_while(|a| a.starts_with(&drive.at) && *a != Path::new("/")) {
            if let Ok(m) = fs::metadata(a) {
                if m.mode() & 0o001 == 0 {
                    let _ = fs::set_permissions(a, fs::Permissions::from_mode(m.mode() | 0o001));
                }
            }
        }
    }
    Ok(None)
}

/// Keep the models in `engine` from now on, bringing over what the engine has
/// (`copy`), or only taking what is there into use. As root. `person`: whose
/// computer this is, for folders made on the way.
pub fn change(engine: &Path, copy: bool, person: Option<(u32, u32)>, stop: &AtomicBool, say: Say) -> Res<(usize, Vec<String>)> {
    let old = now();
    if engine == old {
        // Moved before, or the engine lost its way there (a reinstall).
        return Ok((look_in(&old).models.len(), Vec::new()));
    }
    if copy && Path::new(LEFT_OVER).exists() {
        tidy();
    }
    let mine = look_in(&old);
    let mut spoiled = BTreeSet::new();
    let drive = drive_of(engine).ok_or("That folder's drive couldn't be read.")?;
    if copy {
        let from = drive_of(&old).unwrap_or_default();
        let need: u64 = to_copy(&old, engine).iter().map(|x| x.1).sum();
        let there = engine.ancestors().find(|a| a.exists()).unwrap_or(Path::new("/"));
        let free = util::free_bytes(there).unwrap_or(u64::MAX);
        let shares = from.fstype == "btrfs" && from.uuid == drive.uuid;
        if !shares && free < need.saturating_add(SPARE) {
            return Err(format!("There isn't room: your models need {:.0} GB and {} has {:.0} GB free. Nothing was changed.", need as f64 / 1e9, drive.name(), free as f64 / 1e9));
        }
    }
    // Folders made on the way belong to the person, not to root.
    let made: Vec<PathBuf> = engine.ancestors().skip(1).take_while(|a| !a.exists()).map(Path::to_path_buf).collect();
    fs::create_dir_all(engine).map_err(|e| write_words(&e))?;
    if let Some((u, g)) = person.filter(|_| drive.has_owners()) {
        for m in &made {
            let _ = std::os::unix::fs::chown(m, Some(u), Some(g));
        }
    }
    if copy {
        copy_all(&old, engine, &mut spoiled, stop, say)?;
    } else {
        for d in ["blobs", "manifests"] {
            fs::create_dir_all(engine.join(d)).map_err(|e| write_words(&e))?;
        }
    }
    let as_person = hand_over(engine, &drive, person)?;
    // The last look: the engine rests, so that nothing comes in between.
    say(1, 1, "Switching over");
    let before = engine_has(1);
    let _ = util::run(&["systemctl", "stop", "discovery-models.path", "ollama.service"]);
    let was = util::read_opt(Path::new(CONF));
    let watched = util::read_opt(Path::new(WATCH)).zip(util::read_opt(Path::new(LET_GO))).map(|(a, b)| [a, b]);
    let back = |why: String| -> String {
        let _ = match &was {
            Some(text) => util::write_atomic(Path::new(CONF), text.as_bytes(), 0o644),
            None => fs::remove_file(CONF).map_err(Into::into),
        };
        // What the engine itself said, for whoever looks into it.
        if let Ok(o) = util::run(&["journalctl", "-u", "ollama.service", "-n", "15", "--no-pager", "-o", "cat"]) {
            util::log(&format!("moving the models: {why} The engine's last words:\n{}", o.out.trim()));
        }
        let _ = watch(None);
        let _ = util::run(&["systemctl", "reset-failed", "ollama.service"]);
        let _ = util::run(&["systemctl", "restart", "ollama.service"]);
        if watched.is_some() {
            let _ = watch(watched.clone());
        }
        format!("{why} Your models are still where they were, and work from there.")
    };
    if copy {
        // Pulled out since: the folder is gone, or it is another drive's now.
        let there = drive_of(engine).is_some_and(|d| d.node == drive.node) && engine.join("blobs").is_dir();
        if let Err(e) = there.then_some(()).ok_or_else(|| PULLED.to_string()).and_then(|()| copy_all(&old, engine, &mut spoiled, stop, &mut |_, _, _| {})).and_then(|()| hand_over(engine, &drive, person).map(|_| ())) {
            let _ = util::run(&["systemctl", "start", "ollama.service"]);
            if watched.is_some() {
                let _ = util::run(&["systemctl", "start", "discovery-models.path"]);
            }
            return Err(e);
        }
        if !all_there(&old, engine, &spoiled) {
            return Err(back("The copy isn't whole.".into()));
        }
        // Everything on the new drive for good before the old copies may go.
        let _ = util::run(&["sync", "-f", util::path_str(engine)]);
        let _ = fs::create_dir_all("/var/lib/discovery");
        let _ = util::write_atomic(Path::new(LEFT_OVER), format!("{}\n", old.display()).as_bytes(), 0o644);
    }
    let usual = engine == Path::new(USUAL);
    if let Err(e) = point_at((!usual).then_some(engine), as_person) {
        let _ = fs::remove_file(LEFT_OVER);
        return Err(back(format!("The AI engine didn't start from the new folder ({e}).")));
    }
    let lost = lost(&old, &spoiled);
    let mut want: BTreeSet<String> = if copy { before.unwrap_or_else(|| mine.models.iter().cloned().collect()) } else { look_in(engine).models.into_iter().collect() };
    want.retain(|n| !lost.contains(n));
    match engine_has(60) {
        Some(has) if want.is_subset(&has) => {
            if copy {
                say(1, 1, "Clearing the old copies");
                // What is damaged is of no use to anyone: read twice, wrong both times.
                for (rel, _) in manifests(&old).into_iter().filter(|(rel, _)| needs(&old, rel, &spoiled)).collect::<Vec<_>>() {
                    let _ = fs::remove_file(old.join(rel));
                }
                for n in &spoiled {
                    let _ = fs::remove_file(old.join("blobs").join(n));
                }
                tidy();
            }
            Ok((has.len(), lost.into_iter().collect()))
        }
        has => {
            let _ = fs::remove_file(LEFT_OVER);
            Err(back(if has.is_none() { "The AI engine didn't start from the new folder.".into() } else { "The AI engine didn't find every model in the new folder.".into() }))
        }
    }
}

// ---------------------------------------------------------------- half downloads

/// Before the engine starts: put its half downloads in order, so that Get goes
/// on with them.
/// - It throws away those over an hour old when it starts. The ones begun in
///   the last two months are marked as new, so that a paused one can wait.
/// - A drive pulled out (or a power cut) can leave the note about one part
///   empty. The engine then fails on it at every try. That part is noted anew,
///   as is what was written in the last moments: it may not have reached the
///   drive.
/// - It notes how far a part came only when it is done or paused. Sixteen parts
///   of up to 1 GB come at once, so a restart, a crash or a power cut threw
///   most of an evening's download away. What is really there counts instead.
pub fn mend_downloads(engine: &Path) {
    let two_months = std::time::Duration::from_secs(60 * 86_400);
    let blobs = engine.join("blobs");
    let mut all: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    for e in fs::read_dir(&blobs).into_iter().flatten().flatten() {
        if let Some((blob, _)) = e.file_name().to_string_lossy().split_once("-partial") {
            all.entry(blob.to_string()).or_default().push(e.path());
        }
    }
    for (blob, files) in all {
        let data = blobs.join(format!("{blob}-partial"));
        let begun = files.iter().filter_map(|f| fs::metadata(f).ok()?.created().ok()).min();
        if begun.and_then(|t| t.elapsed().ok()).is_some_and(|age| age > two_months) {
            continue; // the engine clears it away
        }
        if !mend(&data, &files) {
            for f in &files {
                let _ = fs::remove_file(f);
            }
            continue;
        }
        for f in &files {
            if let Ok(f) = fs::File::options().write(true).open(f) {
                let _ = f.set_modified(std::time::SystemTime::now());
            }
        }
    }
}

/// Throw away the pieces of a paused download. `files`: what the engine calls
/// them (sha256:...). A finished file has another name, so it is never touched.
pub fn drop_pieces(engine: &Path, files: &[String]) {
    let ours: Vec<String> = files.iter().filter_map(|f| f.strip_prefix("sha256:")).filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).map(|h| format!("sha256-{h}-partial")).collect();
    for e in fs::read_dir(engine.join("blobs")).into_iter().flatten().flatten() {
        if ours.iter().any(|o| e.file_name().to_string_lossy().starts_with(o.as_str())) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// How much of each part is on the drive, from its beginning: the engine makes
/// the file at its full size, with holes where nothing was written yet. None
/// where a drive doesn't tell of holes (exFAT, NTFS).
fn on_drive(data: &Path, total: u64, size: u64) -> Option<Vec<u64>> {
    use std::os::fd::AsRawFd;
    let f = fs::File::open(data).ok()?;
    let seek = |at: u64, whence| {
        let r = unsafe { libc::lseek(f.as_raw_fd(), at as libc::off_t, whence) };
        (r >= 0).then_some(r as u64)
    };
    if seek(0, libc::SEEK_HOLE)? >= total {
        return None; // all there, or it can't tell
    }
    (0..total.div_ceil(size)).map(|n| {
        let (from, to) = (n * size, ((n + 1) * size).min(total));
        // No data at all from here on is an error of its own (ENXIO).
        match seek(from, libc::SEEK_DATA) {
            // A part begins in the middle of a block, which counts as data.
            Some(d) if d == from => Some(seek(from, libc::SEEK_HOLE)?.min(to) - from),
            _ => Some(0),
        }
    }).collect()
}

/// One download: false when there is nothing in it to go on with.
fn mend(data: &Path, files: &[PathBuf]) -> bool {
    let total = fs::metadata(data).map(|m| m.len()).unwrap_or(0);
    let when = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    // Part number, and (offset, size, done) where its note can be read.
    let notes: BTreeMap<u64, Option<[u64; 3]>> = files
        .iter()
        .filter_map(|f| {
            let n: u64 = f.to_str()?.rsplit_once("-partial-")?.1.parse().ok()?;
            let v: Value = fs::read(f).ok().and_then(|t| serde_json::from_slice(&t).ok()).unwrap_or(Value::Null);
            Some((n, (|| Some([v["Offset"].as_u64()?, v["Size"].as_u64()?, v["Completed"].as_u64()?]))()))
        })
        .collect();
    // All parts but the last are the same size.
    let size = notes.iter().find_map(|(n, p)| p.map(|p| if *n > 0 { p[0] / n } else { p[1] })).unwrap_or(0);
    if size == 0 {
        return notes.is_empty() && total == 0;
    }
    if total == 0 {
        // Only the notes so far: whole, or of no use.
        return notes.values().all(|p| p.is_some_and(|p| p[2] == 0));
    }
    let count = total.div_ceil(size);
    let there = on_drive(data, total, size);
    if there.is_none() && notes.values().all(Option::is_some) && notes.len() as u64 == count {
        return true;
    }
    if notes.keys().any(|n| *n >= count) || notes.iter().any(|(n, p)| p.is_some_and(|p| p[0] != n * size)) {
        return false;
    }
    let last = files.iter().filter_map(|f| when(f)).max();
    for n in 0..count {
        let f = data.with_file_name(format!("{}-{n}", data.file_name().unwrap_or_default().to_string_lossy()));
        let sure = when(&f).zip(last).is_some_and(|(a, b)| b.duration_since(a).is_ok_and(|d| d.as_secs() > 45));
        let noted = notes.get(&n).copied().flatten().map_or(0, |p| p[2]);
        let done = match &there {
            Some(t) if noted >= size.min(total - n * size) && t[n as usize] >= noted => noted,
            // A little less, whatever size of blocks the drive counts in.
            Some(t) => t[n as usize].saturating_sub(4 << 20),
            None if sure => noted,
            None => 0,
        };
        let note = serde_json::json!({ "N": n, "Offset": n * size, "Size": size.min(total - n * size), "Completed": done });
        if util::write_atomic(&f, note.to_string().as_bytes(), 0o644).is_err() {
            return false;
        }
    }
    true
}

// ---------------------------------------------------------------- voices and picture makers

/// Take the voices and picture makers along, and leave a link where Local AI
/// looks for them. `picked`: the folder the engine's is in. As the person.
/// A folder of them from before a reinstall is linked as it is.
pub fn move_extras(home: &Path, picked: &Path) -> Res<()> {
    let (from, to) = (crate::localai_addons::root(home), picked.join(EXTRAS_DIR));
    let link = from.with_file_name(".local-ai-addons-link");
    let empty = |p: &Path| fs::read_dir(p).map(|mut d| d.next().is_none()).unwrap_or(true);
    // A power cut while the old copy went leaves it (or some of it) under this
    // name. The checked one took its place before, so while that one can be
    // read, the rest goes: it took up room and stopped every later move.
    if link.is_dir() && !link.is_symlink() && !empty(&from) {
        let _ = fs::remove_dir_all(&link);
    }
    if from.canonicalize().ok().is_some_and(|a| to.canonicalize().ok() == Some(a)) {
        return Ok(());
    }
    if drive_of(picked).is_none_or(|d| !d.has_owners()) {
        return Ok(()); // these hold programs, which a Windows format can't keep runnable
    }
    let fail = |e: &dyn std::fmt::Display| format!("The voices and picture makers stayed where they were ({e}).");
    let _ = fs::remove_file(&link);
    fs::create_dir_all(from.parent().unwrap_or(home)).map_err(|e| fail(&e))?;
    // From one picked folder on to the next: that copy goes too, at the end.
    let earlier = from.canonicalize().ok().filter(|p| from.is_symlink() && p.file_name().is_some_and(|n| n == EXTRAS_DIR));
    if !empty(&from) {
        // What is there already (from before a reinstall) stays; ours goes on
        // top of it, checked file by file.
        let src = format!("{}/", util::path_str(&from.canonicalize().map_err(|e| fail(&e))?));
        let need = util::tree_bytes(Path::new(&src), 12);
        if util::free_bytes(picked).is_ok_and(|f| f < need + SPARE) {
            return Err(fail(&"there isn't room for them"));
        }
        fs::create_dir_all(&to).map_err(|e| fail(&e))?;
        let dst = format!("{}/", util::path_str(&to));
        util::run_ok(&["rsync", "-aH", "--", &src, &dst]).map_err(|e| fail(&e))?;
        let left = util::run_ok(&["rsync", "-aHnic", "--", &src, &dst]).map_err(|e| fail(&e))?;
        if left.lines().any(|l| !l.starts_with(".d")) {
            return Err(fail(&"a copy didn't match"));
        }
        // On the new drive for good before the old ones go: rsync leaves that open.
        util::settle_all();
    } else if !to.is_dir() {
        return Ok(());
    }
    std::os::unix::fs::symlink(&to, &link).map_err(|e| fail(&e))?;
    if fs::symlink_metadata(&from).is_err() {
        return fs::rename(&link, &from).map_err(|e| fail(&e));
    }
    // The two change places in one step, so there is never a moment without.
    let c = |p: &Path| std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap_or_default();
    let (a, b) = (c(&link), c(&from));
    // SAFETY: two paths that live through the call.
    if unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_EXCHANGE) } != 0 {
        let e = std::io::Error::last_os_error();
        let _ = fs::remove_file(&link);
        return Err(fail(&e));
    }
    // The link on its drive for good before the copy on the other one goes.
    // The two drives write in their own time: a power cut could bring back
    // the old link while what it leads to was gone already.
    util::settle_all();
    if let Some(e) = earlier {
        let _ = fs::remove_dir_all(e);
    }
    if link.is_symlink() { fs::remove_file(&link) } else { fs::remove_dir_all(&link) }.map_err(|e| format!("The voices and picture makers were moved, but their old copy is still at {} ({e}).", link.display()))
}

/// Is the drive the watch unit waits for out of the computer? Known the moment
/// it is pulled, while its folder can still look as if it were there.
fn unplugged(watch: &str, by_uuid: &Path) -> bool {
    let uuid = watch.lines().find_map(|l| l.strip_prefix("PathExists=/dev/disk/by-uuid/")).unwrap_or("").trim();
    !uuid.is_empty() && by_uuid.is_dir() && !by_uuid.join(uuid).exists()
}

/// Is `dir` where a drive from fstab belongs that isn't open now? What is
/// written there would land on the system's drive, and hide under the other
/// one once it is back.
pub fn waits_for_drive(dir: &Path) -> Option<PathBuf> {
    let tab = util::read_opt(Path::new("/etc/fstab"))?;
    belongs_to(&tab, dir).filter(|p| !util::is_mountpoint(p))
}

fn belongs_to(fstab: &str, dir: &Path) -> Option<PathBuf> {
    fstab
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_whitespace().nth(1))
        .map(|p| PathBuf::from(p.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\")))
        .filter(|p| p.starts_with("/mnt") || p.starts_with("/media") || p.starts_with("/run/media"))
        .filter(|p| dir.starts_with(p))
        .max_by_key(|p| p.as_os_str().len())
}

/// The same, a moment after something went wrong: the engine can be gone a
/// little before its drive is.
pub fn missing_now() -> Option<String> {
    if crate::localai::models_folder() == Path::new(USUAL) {
        return None;
    }
    for _ in 0..5 {
        if let Some(w) = missing() {
            return Some(w);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
    None
}

/// Wait for the drive with the models, and the engine on it, to be back.
/// False: stopped before that.
pub fn wait_back(stop: &AtomicBool) -> bool {
    let mut looks = 0;
    loop {
        if stop.load(Ordering::Relaxed) {
            return false;
        }
        if missing().is_none() {
            // Back, but the engine can't start from it: that is said, not waited out.
            if engine_has(1).is_some() || looks > 60 {
                return true;
            }
            looks += 1;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

/// Why the models can't be reached now, when their drive or folder is gone.
pub fn missing() -> Option<String> {
    let dir = crate::localai::models_folder();
    if dir == Path::new(USUAL) {
        return None;
    }
    let out = util::read_opt(Path::new(WATCH)).is_some_and(|w| unplugged(&w, Path::new("/dev/disk/by-uuid")));
    if dir.is_dir() && !out {
        return None;
    }
    let shown = shown(&dir);
    let drive = dir.strip_prefix("/mnt").ok().or_else(|| dir.strip_prefix("/run/media").ok()).and_then(|p| p.iter().next()).map(|n| n.to_string_lossy().into_owned());
    Some(match drive {
        Some(d) if out || !util::is_mountpoint(&Path::new("/mnt").join(&d)) => format!("Your models are on the drive \u{201c}{d}\u{201d}, which isn't connected. Connect it and they're back, or pick another folder in Settings \u{203a} Models."),
        _ => format!("The folder your models were in, {}, isn't there any more. Put it back, or pick another folder in Settings \u{203a} Models.", shown.display()),
    })
}

/// Names shown for models that aren't in the engine's hands yet.
pub fn list_words(f: &Found) -> String {
    let mut by: BTreeMap<&str, usize> = BTreeMap::new();
    for m in &f.models {
        *by.entry(m.rsplit('/').next().unwrap_or(m)).or_default() += 1;
    }
    let names: Vec<&str> = by.keys().copied().take(4).collect();
    let more = f.models.len().saturating_sub(names.len());
    if more > 0 { format!("{} and {more} more", names.join(", ")) } else { names.join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pulled_drive_is_noticed_and_nothing_goes_in_its_empty_folder() {
        let d = std::env::temp_dir().join(format!("dl-pulled-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        assert!(unplugged(&watch_unit("1111-aaaa"), &d));
        fs::write(d.join("1111-aaaa"), "").unwrap();
        assert!(!unplugged(&watch_unit("1111-aaaa"), &d) && !unplugged("", &d));
        // No such folder: a computer without udev, where nothing is known.
        assert!(!unplugged(&watch_unit("1111-aaaa"), &d.join("none")));
        let u = let_go_unit("1111-aaaa", "/mnt/My Games");
        assert!(u.contains("BindsTo=dev-disk-by\\x2duuid-1111\\x2daaaa.device\n") && u.contains("\"AT=/mnt/My Games\"") && u.contains("$$AT"), "{u}");
        let tab = "# /mnt/Old\nUUID=1  /  btrfs  rw  0 0\nUUID=2  /mnt/My\\040Games  ntfs3  rw  0 0\nUUID=3 /mnt/Big ext4 rw 0 0\n";
        assert_eq!(belongs_to(tab, Path::new("/mnt/My Games/AI")), Some("/mnt/My Games".into()));
        assert_eq!(belongs_to(tab, Path::new("/mnt/Big")), Some("/mnt/Big".into()));
        assert!(belongs_to(tab, Path::new("/mnt/Bigger/AI")).is_none() && belongs_to(tab, Path::new("/home/me")).is_none());
        // Its folder went while files were on their way: nothing is made in its place.
        let (from, to) = (d.join("from"), d.join("to"));
        for f in [&from, &to] { fs::create_dir_all(f.join("blobs")).unwrap(); }
        let name = format!("sha256-{}", sum(b"abc"));
        fs::write(from.join("blobs").join(&name), b"abc").unwrap();
        let gone = to.clone();
        let r = copy_all(&from, &to, &mut BTreeSet::new(), &AtomicBool::new(false), &mut |_, _, _| { let _ = fs::remove_dir_all(&gone); });
        assert_eq!(r.unwrap_err(), PULLED);
        assert!(!to.exists());
        let _ = fs::remove_dir_all(&d);
    }

    fn sum(b: &[u8]) -> String {
        use std::process::{Command, Stdio};
        let mut c = Command::new("sha256sum").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        c.stdin.take().unwrap().write_all(b).unwrap();
        String::from_utf8(c.wait_with_output().unwrap().stdout).unwrap()[..64].to_string()
    }

    /// A models folder as the engine makes it.
    fn put(dir: &Path, model: &str, blobs: &[&[u8]]) {
        fs::create_dir_all(dir.join("blobs")).unwrap();
        let mut l = Vec::new();
        for b in blobs {
            let s = sum(b);
            fs::write(dir.join("blobs").join(format!("sha256-{s}")), b).unwrap();
            l.push(serde_json::json!({ "digest": format!("sha256:{s}"), "size": b.len() }));
        }
        let m = dir.join("manifests").join(model);
        fs::create_dir_all(m.parent().unwrap()).unwrap();
        fs::write(m, serde_json::json!({ "config": l[0], "layers": l[1..] }).to_string()).unwrap();
    }

    fn scratch(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-place-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_the_pieces_of_the_paused_one_go() {
        let d = std::env::temp_dir().join(format!("dl-drop-{}", std::process::id()));
        let b = d.join("blobs");
        fs::create_dir_all(&b).unwrap();
        let (x, y) = ("a".repeat(64), "b".repeat(64));
        for n in [format!("sha256-{x}-partial"), format!("sha256-{x}-partial-0"), format!("sha256-{x}-partial-11"), format!("sha256-{x}"), format!("sha256-{y}-partial")] {
            fs::write(b.join(n), "1").unwrap();
        }
        drop_pieces(&d, &[format!("sha256:{x}"), "sha256:".into(), "sha256:../../etc".into(), String::new()]);
        let mut left: Vec<String> = fs::read_dir(&b).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        left.sort();
        assert_eq!(left, [format!("sha256-{x}"), format!("sha256-{y}-partial")]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn removing_one_paused_model_preserves_shared_layer_pieces() {
        let d = scratch("shared-halves");
        let b = d.join("blobs");
        fs::create_dir_all(&b).unwrap();
        let (shared, only_x, only_y) = ("a".repeat(64), "b".repeat(64), "c".repeat(64));
        for h in [&shared, &only_x, &only_y] {
            fs::write(b.join(format!("sha256-{h}-partial")), "keep bytes").unwrap();
        }
        use crate::localai::{Half, unshared_half_files};
        let all = vec![
            Half { id:"x".into(), files:vec![format!("sha256:{shared}"), format!("sha256:{only_x}")], ..Default::default() },
            Half { id:"y".into(), files:vec![format!("sha256:{shared}"), format!("sha256:{only_y}")], ..Default::default() },
        ];
        assert!(unshared_half_files(&all, "absent").is_empty());
        let drop = unshared_half_files(&all, "x");
        assert_eq!(drop, [format!("sha256:{only_x}")]);
        drop_pieces(&d, &drop);
        assert!(b.join(format!("sha256-{shared}-partial")).exists());
        assert!(b.join(format!("sha256-{only_y}-partial")).exists());
        assert!(!b.join(format!("sha256-{only_x}-partial")).exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn a_half_download_goes_on_after_a_pulled_drive() {
        let t = scratch("half");
        let b = t.join("blobs");
        fs::create_dir_all(&b).unwrap();
        let part = |n: u64| b.join(format!("sha256-aa-partial-{n}"));
        let note = |n: u64, size: u64, done: u64| fs::write(part(n), serde_json::json!({ "N": n, "Offset": n * 100, "Size": size, "Completed": done }).to_string()).unwrap();
        let read = |n: u64| serde_json::from_slice::<Value>(&fs::read(part(n)).unwrap()).unwrap();
        let old = |n: u64| fs::File::options().write(true).open(part(n)).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(7200)).unwrap();
        fs::write(b.join("sha256-aa-partial"), vec![0u8; 350]).unwrap();
        for (n, size, done) in [(0, 100, 100), (1, 100, 100), (2, 100, 0), (3, 50, 0)] { note(n, size, done); }
        // Whole: nothing changes, but it is no longer old.
        old(0);
        mend_downloads(&t);
        assert_eq!(read(0)["Completed"], 100);
        assert!(fs::metadata(part(0)).unwrap().modified().unwrap().elapsed().unwrap().as_secs() < 60);
        // One note empty and one gone: they start again, and so does what came last.
        old(0);
        fs::write(part(2), "").unwrap();
        fs::remove_file(part(3)).unwrap();
        mend_downloads(&t);
        assert_eq!((0..4).map(|n| read(n)["Completed"].as_u64().unwrap()).collect::<Vec<_>>(), [100, 0, 0, 0]);
        assert_eq!((read(2)["Offset"].as_u64(), read(3)["Offset"].as_u64(), read(3)["Size"].as_u64(), read(3)["N"].as_u64()), (Some(200), Some(300), Some(50), Some(3)));
        // Nothing to go on with: cleared away, so that it can begin anew.
        for n in 0..4 { fs::write(part(n), "").unwrap(); }
        fs::write(b.join("sha256-bb"), "whole").unwrap();
        mend_downloads(&t);
        assert_eq!(fs::read_dir(&b).unwrap().count(), 1);
        let _ = fs::remove_dir_all(&t);
    }

    /// Cut off in the middle: what each part has on the drive counts, not the
    /// engine's notes, which still say that nothing came.
    #[test]
    fn a_download_cut_off_keeps_what_came() {
        use std::os::unix::fs::FileExt;
        let t = scratch("half-holes");
        let b = t.join("blobs");
        fs::create_dir_all(&b).unwrap();
        const M: u64 = 1 << 20;
        let part = |n: u64| b.join(format!("sha256-aa-partial-{n}"));
        let f = fs::File::create(b.join("sha256-aa-partial")).unwrap();
        f.set_len(70 * M).unwrap();
        // Whole; 12 of 20 MB; nothing; all of the short last one but a hole.
        for (at, len) in [(0, 20), (20, 12), (60, 6)] {
            f.write_all_at(&vec![7u8; (len * M) as usize], at * M).unwrap();
        }
        f.sync_all().unwrap();
        for (n, done) in [(0, 20 * M), (1, 0), (2, 20 * M)] {
            fs::write(part(n), serde_json::json!({ "N": n, "Offset": n * 20 * M, "Size": 20 * M, "Completed": done }).to_string()).unwrap();
        }
        fs::write(part(3), "").unwrap();
        for _ in 0..2 {
            mend_downloads(&t);
            let read = |n: u64| serde_json::from_slice::<Value>(&fs::read(part(n)).unwrap()).unwrap();
            assert_eq!((0..4).map(|n| read(n)["Completed"].as_u64().unwrap() / M).collect::<Vec<_>>(), [20, 8, 0, 2]);
            assert_eq!((read(3)["Offset"].as_u64(), read(3)["Size"].as_u64()), (Some(60 * M), Some(10 * M)));
        }
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn models_the_engine_put_together_itself_go_along() {
        let t = scratch("v2");
        let (old, new) = (t.join("old"), t.join("new"));
        put(&old, "registry.ollama.ai/library/got/1b", &[b"cfg", b"got"]);
        put(&old, "registry.ollama.ai/library/made/latest", &[b"cfg", b"made"]);
        // As 0.40 keeps it: the manifest is a blob, the name a link to it.
        let text = fs::read(old.join("manifests/registry.ollama.ai/library/made/latest")).unwrap();
        let blob = format!("sha256-{}", sum(&text));
        fs::write(old.join("blobs").join(&blob), &text).unwrap();
        fs::remove_dir_all(old.join("manifests/registry.ollama.ai/library/made")).unwrap();
        // And one that lists it, under a host with a port.
        let list = serde_json::json!({ "manifests": [{ "digest": blob.replace('-', ":") }] }).to_string();
        let lists = format!("sha256-{}", sum(list.as_bytes()));
        fs::write(old.join("blobs").join(&lists), &list).unwrap();
        for (dir, blob) in [("ollama.com/library/made", &blob), ("my%3A5000/a/b", &lists)] {
            let d = old.join("manifests-v2").join(dir);
            fs::create_dir_all(&d).unwrap();
            std::os::unix::fs::symlink(format!("../../../../blobs/{blob}"), d.join("latest")).unwrap();
        }
        let f = look_in(&old);
        assert_eq!(f.models, ["got:1b", "my:5000/a/b:latest", "made:latest"], "{:?}", f.broken);
        copy_all(&old, &new, &mut BTreeSet::new(), &AtomicBool::new(false), &mut |_, _, _| {}).unwrap();
        assert_eq!(look_in(&new).models, f.models);
        assert!(fs::read_link(new.join("manifests-v2/ollama.com/library/made/latest")).is_ok() && all_there(&old, &new, &BTreeSet::new()));
        assert!(clear_old(&old, &new) && !old.exists());
        assert_eq!(look_in(&new), Found { dir: new.clone(), ..f });
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn models_are_found_by_the_names_they_go_by() {
        let t = scratch("names");
        let e = t.join("AI Models/Ollama");
        put(&e, "registry.ollama.ai/library/qwen4/35b-a3b", &[b"cfg", b"weights"]);
        put(&e, "registry.ollama.ai/richardyoung/x/latest", &[b"cfg", b"other"]);
        put(&e, "hf.co/someone/My-GGUF/Q4", &[b"cfg2", b"third"]);
        assert_eq!(engine_dir_in(&t), Some(e.clone()));
        assert_eq!(engine_dir_in(&t.join("AI Models")), Some(e.clone()));
        assert_eq!(engine_dir_in(&e), Some(e.clone()));
        let f = look_in(&e);
        assert_eq!(f.models, ["hf.co/someone/My-GGUF:Q4", "qwen4:35b-a3b", "richardyoung/x:latest"]);
        // What two models share counts once.
        assert_eq!(f.bytes, 3 + 7 + 5 + 4 + 5);
        // A piece that is missing or cut short is noticed.
        fs::write(e.join("blobs").join(format!("sha256-{}", sum(b"third"))), b"thi").unwrap();
        assert_eq!(look_in(&e).broken, ["hf.co/someone/My-GGUF:Q4"]);
        assert_eq!(engine_dir_in(&t.join("nothing")), None);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn a_move_loses_nothing_wherever_it_stops() {
        let t = scratch("move");
        let (old, new) = (t.join("old"), t.join("drive/AI Models/Ollama"));
        put(&old, "registry.ollama.ai/library/a/1b", &[b"ca", b"shared", b"wa"]);
        put(&old, "registry.ollama.ai/library/b/1b", &[b"cb", b"shared", b"wb"]);
        fs::write(old.join("blobs").join(format!("sha256-{}-partial-0", sum(b"p"))), b"p").unwrap();
        // One that is there from before stays.
        put(&new, "registry.ollama.ai/library/c/1b", &[b"cc", b"wc"]);
        let whole = look_in(&old);
        // Stopped after the first file or so: the old folder is as it was.
        let stop = AtomicBool::new(false);
        let r = copy_all(&old, &new, &mut BTreeSet::new(), &stop, &mut |d, _, _| if d > 0 { stop.store(true, Ordering::Relaxed) });
        assert_eq!(r, Err(STOPPED.to_string()));
        assert_eq!(look_in(&old), whole);
        assert!(!clear_old(&old, &new), "nothing is cleared before all of it is there");
        assert_eq!(look_in(&old), whole);
        // A half-written file of a power cut doesn't count, and a wrong one of the right name is made again.
        fs::write(new.join("blobs/.moving-sha256-x"), b"half").unwrap();
        fs::write(new.join("blobs").join(format!("sha256-{}", sum(b"wa"))), b"w").unwrap();
        // Carries on.
        copy_all(&old, &new, &mut BTreeSet::new(), &AtomicBool::new(false), &mut |_, _, _| {}).unwrap();
        assert_eq!(look_in(&new).models, ["a:1b", "b:1b", "c:1b"]);
        assert!(look_in(&new).broken.is_empty() && !new.join("blobs/.moving-sha256-x").exists());
        assert!(to_copy(&old, &new).is_empty());
        assert!(clear_old(&old, &new) && !old.exists());
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn a_file_gone_bad_is_not_taken_for_a_good_one() {
        let t = scratch("bad");
        let (old, new) = (t.join("old"), t.join("new"));
        put(&old, "registry.ollama.ai/library/a/1b", &[b"ca", b"weights"]);
        fs::write(old.join("blobs").join(format!("sha256-{}", sum(b"weights"))), b"weighty").unwrap();
        put(&old, "registry.ollama.ai/library/b/1b", &[b"ca", b"good"]);
        let mut spoiled = BTreeSet::new();
        copy_all(&old, &new, &mut spoiled, &AtomicBool::new(false), &mut |_, _, _| {}).unwrap();
        // The other one goes along; the damaged one stays, and is named.
        assert_eq!(look_in(&new).models, ["b:1b"]);
        assert!(lost(&old, &spoiled).iter().eq(["a:1b"]) && all_there(&old, &new, &spoiled) && !clear_old(&old, &new));
        assert!(!new.join("manifests/registry.ollama.ai/library/a").exists());
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn a_new_place_stays_apart_from_other_files() {
        let t = scratch("apart");
        assert_eq!(new_place(Path::new("/home/x"), &t), t.join("Ollama"));
        fs::create_dir(t.join(EXTRAS_DIR)).unwrap();
        assert_eq!(new_place(Path::new("/home/x"), &t), t.join("Ollama"));
        fs::write(t.join("letter.txt"), "x").unwrap();
        assert_eq!(new_place(Path::new("/home/x"), &t), t.join("AI Models/Ollama"));
        assert_eq!(shown(&t.join("AI Models/Ollama")), t.join("AI Models"));
        assert_eq!(shown(Path::new(USUAL)), Path::new(USUAL));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn a_reinstall_and_the_drives() {
        let d = |node: &str, disk: &str| Drive { node: node.into(), disk: disk.into(), uuid: node.into(), ..Default::default() };
        let system = d("/dev/mapper/system", "nvme0n1");
        assert_eq!(after_reinstall(&system, &system), Reinstall::Gone);
        assert_eq!(after_reinstall(&d("/dev/nvme0n1p5", "nvme0n1"), &system), Reinstall::SameDrive);
        assert_eq!(after_reinstall(&d("/dev/sda1", "sda"), &system), Reinstall::Kept);
        assert!(Reinstall::Gone.words().contains("erases it") && Reinstall::Kept.words().contains("back without a download"));
    }

    #[test]
    fn the_engines_settings() {
        let c = conf("/mnt/My Drive/AI Models/Ollama", None);
        assert_eq!(crate::claude::models_dir_in(&c).as_deref(), Some("/mnt/My Drive/AI Models/Ollama"));
        assert!(c.contains("RequiresMountsFor=\"/mnt/My Drive/AI Models/Ollama\"\n") && !c.contains("User=") && !c.contains("ProtectHome"));
        let home = conf("/home/al/Models/Ollama", None);
        assert!(home.contains("ProtectHome=tmpfs\nBindPaths=\"/home/al/Models/Ollama\"\n") && !home.contains("User="));
        let win = conf("/mnt/Games/Ollama", Some((1000, 1000)));
        assert!(win.contains("User=1000\nGroup=1000\n") && win.contains("ProtectHome=tmpfs"));
        assert!(bad_path("/mnt/a:b").is_some() && bad_path("models").is_some() && bad_path("/mnt/a/../b").is_some() && bad_path("/mnt/It's here..").is_none());
    }

    #[test]
    fn voices_go_along_and_come_back_by_a_link() {
        let t = scratch("extras");
        let (home, picked) = (t.join("home"), t.join("drive"));
        let from = crate::localai_addons::root(&home);
        fs::create_dir_all(from.join("voice/bin")).unwrap();
        fs::create_dir_all(&picked).unwrap();
        fs::write(from.join("voice/bin/tts"), "program").unwrap();
        std::os::unix::fs::symlink("tts", from.join("voice/bin/link")).unwrap();
        if !util::have("rsync") {
            return;
        }
        move_extras(&home, &picked).unwrap();
        assert!(from.is_symlink());
        assert_eq!(fs::read_to_string(from.join("voice/bin/link")).unwrap(), "program");
        assert_eq!(fs::read_dir(from.parent().unwrap()).unwrap().count(), 1, "nothing left beside it");
        // Again changes nothing; a fresh home folder is linked to what is there.
        move_extras(&home, &picked).unwrap();
        let new_home = t.join("new");
        move_extras(&new_home, &picked).unwrap();
        assert!(crate::localai_addons::root(&new_home).join("voice/bin/tts").exists());
        // A power cut brought the old copy back under its other name: it goes,
        // and moving on still works.
        let old = from.with_file_name(".local-ai-addons-link");
        fs::create_dir_all(old.join("voice/bin")).unwrap();
        fs::write(old.join("voice/bin/tts"), "old").unwrap();
        move_extras(&home, &picked).unwrap();
        assert!(!old.exists());
        fs::create_dir_all(old.join("voice/bin")).unwrap();
        fs::write(old.join("voice/bin/tts"), "old").unwrap();
        // On to another folder.
        let second = t.join("second");
        fs::create_dir_all(&second).unwrap();
        move_extras(&home, &second).unwrap();
        assert_eq!(fs::read_link(&from).unwrap(), second.join(EXTRAS_DIR));
        assert!(from.join("voice/bin/tts").exists() && !picked.join(EXTRAS_DIR).exists());
        assert_eq!(fs::read_to_string(from.join("voice/bin/tts")).unwrap(), "program");
        assert!(!old.exists());
        let _ = fs::remove_dir_all(&t);
    }
}
