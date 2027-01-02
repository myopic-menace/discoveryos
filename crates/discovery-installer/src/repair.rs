//! Repair mode: get at an installed DiscoveryOS from the USB stick.
//!
//! Runs as root (`--repair <what>`), started by the window. It only uses
//! tools that are already on the stick. Each call prints one JSON document.
//!
//!   find            look for an installed DiscoveryOS
//!   open DEV        unlock (password on standard input) and mount it
//!   start ID        make an earlier build the one that starts next
//!   fix-boot        put the startup menu back
//!   builds          the builds that can be started now
//!   close           unmount and lock everything again

use discovery_core::deploy::{self, State};
use discovery_core::layout::{Layout, ENTRY_PREFIX, UKI_IN_ROOT};
use discovery_core::util::{self, Context, Result};
use discovery_core::{bail, bootentry, layout};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAPPER: &str = "discovery-repair";

fn base() -> PathBuf {
    PathBuf::from(std::env::var("DISCOVERY_REPAIR_DIR").unwrap_or_else(|_| "/run/discovery-repair".into()))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Found {
    pub dev: String,
    pub locked: bool,
    /// "1 TB, Samsung SSD 990 PRO"
    pub drive: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Build {
    pub id: String,
    /// "Thursday 3 December, 2:15 PM"
    pub when: String,
    /// "Original", "Checkpoint", "Pinned: name", or empty.
    pub kept: String,
    /// The one that starts now.
    pub current: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Opened {
    pub builds: Vec<Build>,
    /// Where people's files are mounted (read-only), for copying them off.
    pub home: String,
    /// Where the whole system is mounted, for a terminal. Empty: the drive is
    /// too damaged for more than reading, so only the files can be had.
    pub target: String,
    /// What was put right while opening it.
    #[serde(default)]
    pub note: String,
}

/// Pick DiscoveryOS partitions out of `lsblk -J -b -o PATH,SIZE,FSTYPE,LABEL,PARTLABEL,MODEL,TYPE,PKNAME`.
pub fn found_from(lsblk_json: &str) -> Vec<Found> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else { return Vec::new() };
    let mut out: Vec<Found> = Vec::new();
    let tops = v.get("blockdevices").and_then(|x| x.as_array()).cloned().unwrap_or_default();
    // lsblk nests partitions under their drive only when it draws a tree;
    // otherwise every drive and partition is listed side by side. Both forms
    // are read: each partition is looked at wherever it appears.
    fn visit(p: &Value, about: &str, tops: &[Value], out: &mut Vec<Found>) {
        let s = |d: &Value, k: &str| d.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let size = |d: &Value| d.get("size").and_then(|x| x.as_u64()).unwrap_or(0);
        let describe = |d: &Value| format!("{}, {}", util::human_size(size(d)), s(d, "model").trim()).trim_end_matches(", ").to_string();
        if s(p, "type") == "part" {
            let (fstype, label) = (s(p, "fstype"), s(p, "label"));
            // In a flat list the drive is the row named by PKNAME.
            let drive = if about.is_empty() {
                let parent = s(p, "pkname");
                tops.iter().find(|d| !parent.is_empty() && (s(d, "path") == parent || s(d, "path").ends_with(&format!("/{parent}")))).map(describe).unwrap_or_else(|| describe(p))
            } else {
                about.to_string()
            };
            let dev = s(p, "path");
            if out.iter().any(|f| f.dev == dev) {
                return;
            }
            if fstype == "crypto_LUKS" && layout::is_luks_label(&label) {
                out.push(Found { dev, locked: true, drive });
            } else if fstype == "btrfs" && layout::is_fs_label(&label) {
                out.push(Found { dev, locked: false, drive });
            }
            return;
        }
        let about = describe(p);
        for c in p.get("children").and_then(|x| x.as_array()).cloned().unwrap_or_default() {
            visit(&c, &about, tops, out);
        }
    }
    for d in &tops {
        visit(d, "", &tops, &mut out);
    }
    out
}

fn find() -> Result<Vec<Found>> {
    if let Ok(dev) = std::env::var("DISCOVERY_REPAIR_DEV") {
        let locked = util::run(&["blkid", "-p", "-s", "TYPE", "-o", "value", &dev]).map(|o| o.out.trim() == "crypto_LUKS").unwrap_or(false);
        return Ok(vec![Found { dev, locked, drive: "test drive".into() }]);
    }
    // NAME first and --tree, so partitions come nested under their drive
    // (without them lsblk prints a flat list; found_from reads both).
    let cols = "NAME,PATH,SIZE,FSTYPE,LABEL,PARTLABEL,MODEL,TYPE,PKNAME";
    let o = match util::run_ok(&["lsblk", "-J", "-b", "--tree", "-o", cols]) {
        Ok(o) => o,
        Err(_) => util::run_ok(&["lsblk", "-J", "-b", "-o", cols])?,
    };
    Ok(found_from(&o))
}

fn layout_here() -> Layout {
    let b = base();
    Layout { top: b.join("top"), esp: b.join("esp"), state: b.join("top/@var/lib/discovery"), logdir: b.join("top/@var/log/discovery"), run: b.join("run") }
}

/// The version that is meant to start: the one picked by "go back", else the
/// newest that is not waiting and not a preparation (or a removal) that was
/// cut short: half a system, which must not be given a startup entry.
fn current_id(l: &Layout, st: &State) -> Option<String> {
    if let Some(c) = &st.chosen {
        if l.version_root(c).is_dir() {
            return Some(c.clone());
        }
    }
    let mut ids: Vec<String> = deploy::list_ids(l).into_iter().filter(|id| st.staged.as_deref() != Some(id) && !st.failed.contains(id) && !st.rejected.contains(id) && st.unfinished.as_deref() != Some(id)).collect();
    ids.sort();
    // One that used up its tries never started. The record says so only once
    // another version has started, which has not happened when this is needed.
    let gave_up: Vec<String> = deploy::entries(l).into_iter().filter(|e| !e.staged && e.failed()).map(|e| e.id).collect();
    ids.iter().rev().find(|id| !gave_up.contains(id)).or(ids.last()).cloned()
}

fn builds(l: &Layout) -> Vec<Build> {
    let st = State::load(l);
    let current = current_id(l, &st);
    let on_esp: Vec<String> = deploy::entries(l).into_iter().filter(|e| !e.staged && !e.failed()).map(|e| e.id).collect();
    let mut out: Vec<Build> = deploy::list_ids(l)
        .into_iter()
        .filter(|id| on_esp.contains(id))
        .map(|id| Build {
            when: deploy::id_when(&id),
            kept: st
                .pin_of(&id)
                .map(|p| match p.kind.as_str() {
                    "original" => "Original".to_string(),
                    "checkpoint" => "Checkpoint".to_string(),
                    _ if p.label.is_empty() => "Pinned".to_string(),
                    _ => format!("Pinned: {}", p.label),
                })
                .unwrap_or_default(),
            current: current.as_deref() == Some(id.as_str()),
            id,
        })
        .collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

fn mounted(p: &Path) -> bool {
    util::is_mountpoint(p)
}

fn open(dev: &str) -> Result<Opened> {
    close();
    let b = base();
    let l = layout_here();
    for d in [&l.top, &l.esp, &b.join("home"), &b.join("target"), &l.run] {
        fs::create_dir_all(d)?;
    }
    let locked = util::run(&["blkid", "-p", "-s", "TYPE", "-o", "value", dev]).map(|o| o.out.trim() == "crypto_LUKS").unwrap_or(false);
    let fs_dev = if locked {
        let mut pw = String::new();
        std::io::stdin().read_to_string(&mut pw)?;
        let pw = pw.trim_end_matches('\n');
        match util::run_env(&["cryptsetup", "open", "--key-file", "-", dev, MAPPER], &[], Some(pw.as_bytes()))?.code {
            0 => {}
            // The right password, but something else holds the drive.
            5 => bail!("The drive is open already in Files. Close it there first, then try again."),
            _ => bail!("That password didn't open the drive. Check the keyboard layout and try again."),
        }
        format!("/dev/mapper/{MAPPER}")
    } else {
        dev.to_string()
    };
    let result = (|| -> Result<Opened> {
        let Some(note) = open_drive(&fs_dev, &l.top)? else {
            // Only to be read: the files, and nothing else.
            util::run_ok(&["mount", "--bind", util::path_str(&l.top.join("@home")), util::path_str(&b.join("home"))]).ctx("your files could not be read")?;
            return Ok(Opened { home: b.join("home").display().to_string(), ..Opened::default() });
        };
        if !l.sys_dir().is_dir() {
            bail!("This drive does not hold a DiscoveryOS installation. Pick another drive.");
        }
        util::run_ok(&["mount", "-o", "ro,noatime,subvol=@home", &fs_dev, util::path_str(&b.join("home"))]).ctx("your files could not be read")?;
        let st = State::load(&l);
        let cur = current_id(&l, &st).ok_or("no DiscoveryOS build was found on this drive")?;
        // The whole system, for the terminal and for fixing the startup menu.
        let target = b.join("target");
        util::run_ok(&["mount", "-o", &format!("noatime,subvol=@sys/{cur}"), &fs_dev, util::path_str(&target)])?;
        for (dir, sub) in [("home", "@home"), ("var", "@var"), ("root", "@root")] {
            let _ = fs::create_dir_all(target.join(dir));
            let _ = util::run(&["mount", "-o", &format!("noatime,subvol={sub}"), &fs_dev, util::path_str(&target.join(dir))]);
        }
        // The startup partition named in that system's own settings.
        if let Some(esp) = esp_device(&target) {
            // After a power cut its file system may need the small repair
            // that is otherwise done at startup, which this drive no longer
            // reaches. Without it the partition can open read-only.
            if !in_rehearsal() {
                let _ = util::run(&["fsck.fat", "-a", &esp]);
            }
            let _ = mount_esp(&l, &target, &esp);
        }
        Ok(Opened { builds: builds(&l), home: b.join("home").display().to_string(), target: target.display().to_string(), note: note.into() })
    })();
    if result.is_err() {
        close();
    }
    result
}

/// Open the whole drive at `top`. One that does not open is put right where
/// that is certain to lose nothing but the last seconds before a power cut,
/// and what was done is told. None: it can only be read.
fn open_drive(dev: &str, top: &Path) -> Result<Option<&'static str>> {
    let at = util::path_str(top).to_string();
    let open = |how: &str| util::run_ok(&["mount", "-t", "btrfs", "-o", how, dev, &at]);
    let Err(why) = open("noatime") else { return Ok(Some("")) };
    util::log(&format!("repair: {dev} does not open: {why}"));
    const MENDED: &str = "A power cut had damaged the drive. That is put right: restart to start DiscoveryOS.";
    // Its front page is damaged: there are copies further in (2: one was used).
    if util::run(&["btrfs", "rescue", "super-recover", "-y", dev]).is_ok_and(|o| o.code == 2) && open("noatime").is_ok() {
        util::log("repair: the drive's superblock was put back from a copy");
        return Ok(Some(MENDED));
    }
    // Its list of the very last writes is damaged, and it opens without.
    if open("ro,rescue=nologreplay").is_ok() {
        util::run_ok(&["umount", &at])?;
        if util::run_ok(&["btrfs", "rescue", "zero-log", dev]).is_ok() && open("noatime").is_ok() {
            util::log("repair: the drive's list of its last writes was damaged and was cleared");
            return Ok(Some(MENDED));
        }
    }
    open("ro,noatime,rescue=usebackuproot,rescue=all").map_err(|_| why).ctx("the drive could not be read")?;
    util::log("repair: the drive can only be read");
    if !top.join("@home").is_dir() {
        bail!("This drive does not hold a DiscoveryOS installation. Pick another drive.");
    }
    Ok(None)
}

fn in_rehearsal() -> bool {
    std::env::var_os("DISCOVERY_REPAIR_DEV").is_some()
}

/// Open the startup partition, also inside the system the terminal shows.
fn mount_esp(l: &Layout, target: &Path, esp: &str) -> Result<()> {
    // The kind is named: right after it is made, mount may not see it yet and
    // tries whatever comes first.
    let how: &[&str] = if in_rehearsal() { &["-o", "noatime"] } else { &["-t", "vfat", "-o", "umask=0077"] };
    let mut mount = vec!["mount"];
    mount.extend(how);
    mount.extend([esp, util::path_str(&l.esp)]);
    util::run_ok(&mount)?;
    let _ = fs::create_dir_all(target.join("efi"));
    let _ = util::run(&["mount", "--bind", util::path_str(&l.esp), util::path_str(&target.join("efi"))]);
    Ok(())
}

/// DiscoveryOS's own startup partition on this drive, by its partition name,
/// out of `lsblk -nrpo NAME,TYPE,PARTLABEL DISK`. Only when there is exactly one.
fn own_esp_from(listing: &str) -> Option<String> {
    let mut found = listing.lines().filter_map(|l| {
        let mut f = l.split(' ');
        let (name, typ, label) = (f.next()?, f.next()?, f.next()?);
        (typ == "part" && label.replace("\\x20", " ") == layout::ESP_PARTLABEL).then(|| name.to_string())
    });
    let one = found.next()?;
    found.next().is_none().then_some(one)
}

/// The startup partition is there but holds no file system any more (another
/// system's installer emptied it, or it was damaged beyond reading): make it
/// anew under the identity the installed system looks for. Only DiscoveryOS's
/// own partition, on this drive, and only when nothing at all is on it.
fn new_esp(l: &Layout, target: &Path) -> Result<()> {
    let gone = "The startup partition of this installation was not found, so the startup menu cannot be rebuilt from here.";
    let tab = fs::read_to_string(target.join("etc/fstab")).unwrap_or_default();
    let id = esp_uuid_from(&tab).map(|u| u.replace('-', "")).filter(|u| u.len() == 8 && u.bytes().all(|b| b.is_ascii_hexdigit())).ok_or(gone)?;
    let source = util::run_ok(&["findmnt", "-nvo", "SOURCE", util::path_str(&l.top)])?;
    let above = util::run_ok(&["lsblk", "-nsrpo", "NAME,TYPE", source.trim()])?;
    let disk = above.lines().filter_map(|x| x.split_once(' ')).find(|(_, t)| *t == "disk").map(|(n, _)| n.to_string()).ok_or(gone)?;
    let dev = own_esp_from(&util::run_ok(&["lsblk", "-nrpo", "NAME,TYPE,PARTLABEL", &disk])?).ok_or(gone)?;
    // blkid ends with 2 for "nothing found", or with 0 when it only knows the
    // partition itself. Anything named, or an answer it isn't sure of (8), is left alone.
    let looked = util::run(&["blkid", "-p", "-s", "TYPE", "-s", "PTTYPE", "-o", "value", &dev])?;
    if !matches!(looked.code, 0 | 2) || !looked.out.trim().is_empty() {
        bail!("{gone}");
    }
    util::log(&format!("repair: {dev} holds no file system; making the startup partition anew"));
    util::run_ok(&["mkfs.fat", "-F", "32", "-i", &id, "-n", layout::ESP_LABEL, &dev]).ctx("the startup partition could not be made again")?;
    let _ = util::run(&["udevadm", "settle", "--timeout=10"]);
    mount_esp(l, target, &dev).ctx("the new startup partition could not be opened")
}

/// The startup partition's device, from the installed system's fstab.
fn esp_device(target: &Path) -> Option<String> {
    if let Ok(dev) = std::env::var("DISCOVERY_REPAIR_ESP") {
        return Some(dev);
    }
    let tab = fs::read_to_string(target.join("etc/fstab")).ok()?;
    let uuid = esp_uuid_from(&tab)?;
    let dev = util::run_ok(&["blkid", "-U", &uuid]).ok()?.trim().to_string();
    (!dev.is_empty()).then_some(dev)
}

pub fn esp_uuid_from(fstab: &str) -> Option<String> {
    fstab.lines().filter(|l| !l.trim_start().starts_with('#')).find_map(|l| {
        let mut f = l.split_whitespace();
        let (what, at) = (f.next()?, f.next()?);
        (at == "/efi").then(|| what.strip_prefix("UUID=").map(|u| u.to_string())).flatten()
    })
}

fn need_open(l: &Layout) -> Result<()> {
    if !mounted(&l.top) {
        bail!("Unlock the drive first.");
    }
    if !mounted(&base().join("target")) {
        bail!("The drive is too damaged for this. Copy your files off it, then install DiscoveryOS again.");
    }
    Ok(())
}

fn start(id: &str) -> Result<Opened> {
    let l = layout_here();
    need_open(&l)?;
    if !deploy::valid_id(id) || !l.version_root(id).is_dir() || !deploy::entries(&l).iter().any(|e| e.id == id && !e.staged) {
        bail!("That build is no longer on the drive. Pick another one.");
    }
    if !layout::no_efi_vars() {
        util::run_ok(&["bootctl", &format!("--esp-path={}", l.esp.display()), "set-default", &format!("{ENTRY_PREFIX}{id}.efi")])
            .ctx("the computer's firmware would not take the change")?;
    }
    let mut st = State::read(&l)?;
    st.chosen = Some(id.to_string());
    st.staged = None;
    // Picked on purpose, so it is wanted again (as in deploy::go_back).
    st.rejected.retain(|x| x != id);
    st.save(&l)?;
    Ok(Opened { builds: builds(&l), home: base().join("home").display().to_string(), target: base().join("target").display().to_string(), note: String::new() })
}

fn fix_boot() -> Result<String> {
    let l = layout_here();
    need_open(&l)?;
    let target = base().join("target");
    let chroot = layout::chroot_program();
    let tgt = util::path_str(&target).to_string();
    let mut done: Vec<&str> = Vec::new();
    if !mounted(&l.esp) {
        new_esp(&l, &target)?;
        done.push("The startup partition was empty and was made again.");
    }
    // The boot loader itself, and its entry in the computer's firmware.
    util::run_ok(&[&chroot, &tgt, "bootctl", "--esp-path=/efi", "--no-variables", "install"]).ctx("the boot loader could not be put back")?;
    let entry = if layout::no_efi_vars() { Ok(()) } else { util::run_ok(&["findmnt", "-nvo", "SOURCE", util::path_str(&l.esp)]).and_then(|dev| bootentry::add(dev.trim())) };
    match entry {
        Ok(()) => done.push("The boot loader and its entry in the computer's startup menu were put back."),
        Err(e) => {
            util::log(&format!("repair: no firmware entry: {e}"));
            done.push("The boot loader was put back, but this computer's firmware did not accept a new menu entry. Pick the drive in the firmware's startup menu once.");
        }
    }
    if !l.esp.join("loader/loader.conf").is_file() {
        util::write_atomic(&l.esp.join("loader/loader.conf"), b"timeout 0\nconsole-mode keep\neditor no\n", 0o600)?;
    }
    // With the owner's own Secure Boot keys, the boot loader just put back is
    // unsigned and would be refused: sign both copies again.
    if target.join("var/lib/sbctl/keys/db/db.key").is_file() {
        let mut ok = true;
        for f in ["/efi/EFI/systemd/systemd-bootx64.efi", "/efi/EFI/BOOT/BOOTX64.EFI"] {
            if target.join(f.trim_start_matches('/')).is_file() {
                ok &= util::run_ok(&[&chroot, &tgt, "sbctl", "sign", f]).is_ok();
            }
        }
        done.push(if ok {
            "The boot loader was signed with this computer's Secure Boot keys."
        } else {
            "The boot loader could not be signed for Secure Boot: turn Secure Boot off in the firmware settings to start, then run 'sudo discovery secureboot'."
        });
    }
    // The startup image of the build that should start.
    let st = State::load(&l);
    if let Some(cur) = current_id(&l, &st) {
        let uki = target.join(UKI_IN_ROOT);
        let there = deploy::entries(&l).into_iter().find(|e| e.id == cur && !e.staged).map(|e| e.file);
        // One that is there but is not what was built (cut short by a power
        // cut, damaged on the drive) does not start either.
        let whole = there.as_ref().is_some_and(|f| !uki.is_file() || util::same_bytes(&uki, f));
        if !whole {
            if !uki.is_file() {
                util::run_ok(&[&chroot, &tgt, "mkinitcpio", "-P"]).ctx("the startup image could not be rebuilt")?;
            }
            if !uki.is_file() {
                bail!("The startup image could not be rebuilt. Start an earlier build instead.");
            }
            fs::create_dir_all(l.entries_dir())?;
            let was_there = there.is_some();
            let dest = there.unwrap_or_else(|| l.entries_dir().join(format!("{ENTRY_PREFIX}{cur}.efi")));
            util::copy_flush_rename(&uki, &dest)?;
            done.push(if was_there { "The startup image of the current build was put back fresh." } else { "The startup image of the current build was missing and was rebuilt." });
            // With the owner's own Secure Boot keys, an unsigned image would not start.
            if target.join("var/lib/sbctl/keys/db/db.key").is_file() {
                let inside = format!("/efi/EFI/Linux/{}", dest.file_name().and_then(|n| n.to_str()).unwrap_or_default());
                if util::run_ok(&[&chroot, &tgt, "sbctl", "sign", &inside]).is_ok() {
                    done.push("It was signed with this computer's Secure Boot keys.");
                } else {
                    done.push("It could not be signed for Secure Boot: turn Secure Boot off in the firmware settings to start, then run 'sudo discovery secureboot'.");
                }
            }
        }
        // Earlier versions to go back to: each keeps its own startup image
        // inside. Without one here the next clean-up would remove them.
        let keys = target.join("var/lib/sbctl/keys/db/db.key").is_file();
        let mut back = 0;
        for id in earlier_without_image(&l, &st, &cur) {
            let uki = l.version_root(&id).join(UKI_IN_ROOT);
            let size = fs::metadata(&uki).map(|m| m.len()).unwrap_or(0);
            // Room for the next update's image stays free.
            if size < (8 << 20) && !in_rehearsal() || util::free_bytes(&l.esp).unwrap_or(0) < size * 5 / 2 {
                continue;
            }
            let name = format!("{ENTRY_PREFIX}{id}.efi");
            if util::copy_flush_rename(&uki, &l.entries_dir().join(&name)).is_err() {
                continue;
            }
            if keys {
                let _ = util::run_ok(&[&chroot, &tgt, "sbctl", "sign", &format!("/efi/EFI/Linux/{name}")]);
            }
            back += 1;
        }
        if back > 0 {
            done.push("The earlier versions to go back to are in the startup menu again.");
        }
    }
    Ok(done.join(" "))
}

/// Versions older than the current one that have started properly before (or
/// are kept for good) but have no startup image, newest first. One that never
/// started is left out: it may be an update that was cut short.
fn earlier_without_image(l: &Layout, st: &State, cur: &str) -> Vec<String> {
    let have: Vec<String> = deploy::entries(l).into_iter().map(|e| e.id).collect();
    let mut v: Vec<String> = deploy::list_ids(l)
        .into_iter()
        .filter(|id| id.as_str() < cur && !have.contains(id) && !st.failed.contains(id) && st.staged.as_deref() != Some(id))
        .filter(|id| st.proven.contains_key(id) || st.pin_of(id).is_some())
        .filter(|id| l.version_root(id).join(UKI_IN_ROOT).is_file())
        .collect();
    v.reverse();
    v
}

/// Unmount and lock again. Safe to call at any time. False: something (a
/// terminal or a file window) still holds the drive, so it stays open.
fn close() -> bool {
    let b = base();
    let _ = util::run(&["sync"]);
    for p in [b.join("target"), b.join("home"), b.join("esp"), b.join("top")] {
        for _ in 0..3 {
            if !mounted(&p) {
                break;
            }
            let _ = util::run(&["umount", "-R", util::path_str(&p)]);
        }
    }
    if Path::new(&format!("/dev/mapper/{MAPPER}")).exists() {
        let _ = util::run(&["cryptsetup", "close", MAPPER]);
    }
    !mounted(&b.join("top")) && !mounted(&b.join("home")) && !Path::new(&format!("/dev/mapper/{MAPPER}")).exists()
}

pub fn reply<T: Serialize>(r: Result<T>) -> u8 {
    match r {
        Ok(v) => {
            println!("{}", serde_json::json!({ "ok": v }));
            0
        }
        Err(e) => {
            println!("{}", serde_json::json!({ "error": e.to_string() }));
            1
        }
    }
}

pub fn main(args: &[String]) -> u8 {
    if !util::is_root() {
        println!("{}", serde_json::json!({ "error": "Repair needs administrator rights." }));
        return 1;
    }
    match (args.first().map(|s| s.as_str()), args.get(1)) {
        (Some("find"), _) => reply(find()),
        (Some("open"), Some(dev)) => reply(open(dev)),
        (Some("start"), Some(id)) => reply(start(id)),
        (Some("fix-boot"), _) => reply(fix_boot()),
        (Some("builds"), _) => reply(need_open(&layout_here()).map(|()| builds(&layout_here()))),
        (Some("close"), _) => reply(Ok(close())),
        _ => 2,
    }
}

// ------------------------------------------------------------------ the window's side

fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_default()
}

/// Run one repair action through the root helper and read its answer.
pub fn call<T: for<'a> Deserialize<'a>>(args: &[&str], input: Option<&str>) -> std::result::Result<T, String> {
    ask("--repair", args, input)
}

/// Ask a root helper of this program (`--repair`, `--restore`) something.
pub fn ask<T: for<'a> Deserialize<'a>>(helper: &str, args: &[&str], input: Option<&str>) -> std::result::Result<T, String> {
    let exe = exe();
    let mut argv: Vec<&str> = if util::is_root() { vec![&exe, helper] } else { vec!["sudo", "-n", &exe, helper] };
    argv.extend_from_slice(args);
    let o = util::run_env(&argv, &[], input.map(|s| s.as_bytes())).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(o.out.trim()).map_err(|_| "The helper program could not be started. Restart from the USB stick and try again.".to_string())?;
    if let Some(e) = v.get("error").and_then(|e| e.as_str()) {
        return Err(e.to_string());
    }
    serde_json::from_value(v.get("ok").cloned().unwrap_or(Value::Null)).map_err(|_| "The helper program gave an answer that could not be read. Restart from the USB stick and try again.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_a_system_is_never_the_one_to_start() {
        let d = std::env::temp_dir().join(format!("discovery-repair-half-{}", std::process::id()));
        let l = Layout { top: d.join("top"), esp: d.join("esp"), state: d.join("state"), logdir: d.join("log"), run: d.join("run") };
        let (good, half) = ("20261201.100000", "20261208.100000");
        for id in [good, half] {
            fs::create_dir_all(l.version_root(id)).unwrap();
        }
        // The power went while an update was being prepared.
        let st = State { unfinished: Some(half.into()), ..Default::default() };
        assert_eq!(current_id(&l, &st).as_deref(), Some(good));
        assert_eq!(current_id(&l, &State::default()).as_deref(), Some(half));
        // Nor one that used up its tries, before anything else has started to
        // write that down.
        fs::create_dir_all(l.entries_dir()).unwrap();
        let entry = |id: &str, tries: &str| l.entries_dir().join(format!("discovery-{id}{tries}.efi"));
        fs::write(entry(half, "+0-3"), "x").unwrap();
        fs::write(entry(good, ""), "x").unwrap();
        assert_eq!(current_id(&l, &State::default()).as_deref(), Some(good));
        // With nothing better there, that one is still what can be repaired.
        fs::rename(entry(good, ""), entry(good, "+0-3")).unwrap();
        assert_eq!(current_id(&l, &State::default()).as_deref(), Some(half));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn finds_installations() {
        let json = r#"{"blockdevices":[
          {"path":"/dev/sda","size":31914983424,"fstype":"iso9660","label":"DISCOVERY_202612","model":"Ultra Fit","type":"disk"},
          {"path":"/dev/nvme0n1","size":1000204886016,"fstype":null,"label":null,"model":"Samsung SSD 990 PRO 1TB","type":"disk","children":[
            {"path":"/dev/nvme0n1p1","size":2147483648,"fstype":"vfat","label":"DISCOVERY","type":"part"},
            {"path":"/dev/nvme0n1p2","size":998000000000,"fstype":"crypto_LUKS","label":"discovery-locked","type":"part"}]},
          {"path":"/dev/sdb","size":500107862016,"fstype":null,"label":null,"model":"WD Blue","type":"disk","children":[
            {"path":"/dev/sdb2","size":400000000000,"fstype":"btrfs","label":"discovery","type":"part"},
            {"path":"/dev/sdb3","size":90000000000,"fstype":"crypto_LUKS","label":"fedora","type":"part"}]}]}"#;
        let f = found_from(json);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0], Found { dev: "/dev/nvme0n1p2".into(), locked: true, drive: "1 TB, Samsung SSD 990 PRO 1TB".into() });
        assert_eq!(f[1].dev, "/dev/sdb2");
        assert!(!f[1].locked);
    }

    #[test]
    fn finds_installations_in_a_flat_list() {
        // What lsblk prints without a tree: drives and partitions side by side.
        let json = r#"{"blockdevices":[
          {"path":"/dev/nvme0n1","size":1000204886016,"fstype":null,"label":null,"model":"Samsung SSD 990 PRO 1TB","type":"disk","pkname":null},
          {"path":"/dev/nvme0n1p1","size":2147483648,"fstype":"vfat","label":"DISCOVERY","model":null,"type":"part","pkname":"nvme0n1"},
          {"path":"/dev/nvme0n1p2","size":998000000000,"fstype":"crypto_LUKS","label":"discovery-locked","model":null,"type":"part","pkname":"nvme0n1"}]}"#;
        let f = found_from(json);
        assert_eq!(f, vec![Found { dev: "/dev/nvme0n1p2".into(), locked: true, drive: "1 TB, Samsung SSD 990 PRO 1TB".into() }]);
    }

    #[test]
    fn only_our_own_startup_partition_is_made_again() {
        let ours = "/dev/nvme0n1 disk \n/dev/nvme0n1p1 part Discovery\\x20boot\n/dev/nvme0n1p2 part DiscoveryOS\n/dev/mapper/discovery-repair crypt \n";
        assert_eq!(own_esp_from(ours).as_deref(), Some("/dev/nvme0n1p1"));
        let windows = "/dev/sda disk \n/dev/sda1 part EFI\\x20system\\x20partition\n/dev/sda2 part DiscoveryOS\n";
        assert_eq!(own_esp_from(windows), None);
        let two = "/dev/sda1 part Discovery\\x20boot\n/dev/sda5 part Discovery\\x20boot\n";
        assert_eq!(own_esp_from(two), None);
    }

    #[test]
    fn startup_partition_from_fstab() {
        let tab = "# DiscoveryOS\nUUID=AAAA  /      btrfs  rw  0 0\nUUID=BBBB-CCCC  /efi  vfat  rw,noatime,umask=0077,nofail  0 2\n";
        assert_eq!(esp_uuid_from(tab), Some("BBBB-CCCC".into()));
        assert_eq!(esp_uuid_from("UUID=AAAA / btrfs rw 0 0\n"), None);
    }
}
