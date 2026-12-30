//! Other drives inside the computer (build 5.32): a second drive that only
//! holds files (games, photos, a Steam library) is kept by the installer and
//! opened at startup at /mnt/NAME (so every account and Steam find it in the
//! same place), with a link to it in the home folder under the same name.
//! `discovery drives` lists them and switches each on or off.
//!
//! Only whole drives that hold no system are offered: no EFI partition on
//! them, not USB, not removable. Lines Discovery adds to /etc/fstab end in
//! `# discovery-drive`, so they can be told apart from the owner's own.

use crate::util;
use serde_json::Value;

pub const MARK: &str = "# discovery-drive";
const ESP_TYPE: &str = "c12a7328-f81f-11d2-ba4b-00a0c93ec93b";
const FILE_SYSTEMS: [&str; 5] = ["ext4", "btrfs", "xfs", "exfat", "ntfs"];
/// What `lsblk -J -b -o` is asked for.
pub const LSBLK_COLS: &str = "NAME,PATH,TYPE,TRAN,RM,HOTPLUG,FSTYPE,LABEL,UUID,PARTTYPE,SIZE,MOUNTPOINTS";

#[derive(Debug, Clone, PartialEq)]
pub struct DataDrive {
    pub uuid: String,
    pub fstype: String,
    pub label: String,
    pub size: u64,
    /// The whole drive it is on, such as /dev/sda.
    pub disk: String,
    /// The partition, such as /dev/sda1.
    pub node: String,
    /// The folder name in the home folder.
    pub name: String,
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}
fn truthy(v: &Value, k: &str) -> bool {
    match v.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(t)) => t == "1" || t == "true",
        Some(Value::Number(n)) => n.as_u64() == Some(1),
        _ => false,
    }
}
fn size(v: &Value) -> u64 {
    match v.get("size") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(t)) => t.parse().unwrap_or(0),
        _ => 0,
    }
}

/// A folder name from a drive's label: letters, digits, space, dot, dash
/// and underscore. Without a usable label, "Drive" plus its size.
pub fn folder_name(label: &str, size: u64) -> String {
    let clean: String = label.chars().filter(|c| c.is_alphanumeric() || " ._-".contains(*c)).collect();
    let clean = clean.trim().trim_start_matches('.').trim().to_string();
    if clean.is_empty() {
        format!("Drive {}", util::human_size(size).replace(' ', ""))
    } else {
        clean
    }
}

/// Data partitions on other internal drives, from `lsblk -J -b -o LSBLK_COLS`.
/// `skip`: whole drives to leave out (the one being installed to, the stick).
pub fn find(lsblk_json: &str, skip: &[&str]) -> Vec<DataDrive> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else { return Vec::new() };
    let empty = Vec::new();
    let mut out: Vec<DataDrive> = Vec::new();
    for d in v.get("blockdevices").and_then(|x| x.as_array()).unwrap_or(&empty) {
        let path = s(d, "path");
        let name = s(d, "name");
        if s(d, "type") != "disk" || skip.contains(&path) || name.starts_with("zram") || name.starts_with("loop") || name.starts_with("sr") {
            continue;
        }
        if s(d, "tran") == "usb" || truthy(d, "rm") || truthy(d, "hotplug") || name.starts_with("mmcblk") {
            continue;
        }
        let children = d.get("children").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        // A drive with a startup partition holds a system: never offered.
        if children.iter().any(|c| s(c, "parttype").eq_ignore_ascii_case(ESP_TYPE)) {
            continue;
        }
        // A file system written straight on the drive, or in its partitions.
        let parts: Vec<&Value> = if children.is_empty() { vec![d] } else { children.iter().collect() };
        for p in parts {
            let fstype = s(p, "fstype");
            let uuid = s(p, "uuid");
            if !FILE_SYSTEMS.contains(&fstype) || uuid.is_empty() || size(p) < 1 << 30 {
                continue;
            }
            // One file system on two drives (a Btrfs pair, or an exact copy of
            // a drive) has one identifier and opens once: listed once.
            if out.iter().any(|o| o.uuid == uuid) {
                continue;
            }
            // Mounted by the running system as part of itself (/, /home): not a data drive.
            let busy = p.get("mountpoints").and_then(|m| m.as_array()).map(|m| {
                m.iter().filter_map(|x| x.as_str()).any(|x| x == "/" || x.starts_with("/run/archiso") || x == "/home" || x == "/var")
            });
            if busy == Some(true) {
                continue;
            }
            let label = s(p, "label").to_string();
            let mut folder = folder_name(&label, size(p));
            let base = folder.clone();
            let mut n = 2;
            while out.iter().any(|o| o.name == folder) {
                folder = format!("{base} {n}");
                n += 1;
            }
            out.push(DataDrive {
                uuid: uuid.to_string(),
                fstype: fstype.to_string(),
                label,
                size: size(p),
                disk: path.to_string(),
                node: s(p, "path").to_string(),
                name: folder,
            });
        }
    }
    out
}

pub fn lsblk() -> String {
    util::run(&["lsblk", "-J", "-b", "-o", LSBLK_COLS]).ok().filter(|o| o.code == 0).map(|o| o.out).unwrap_or_default()
}

/// fstab writes spaces in paths as \040.
fn fstab_path(p: &str) -> String {
    p.replace(' ', "\\040")
}

/// Where a drive is opened.
pub fn mount_point(d: &DataDrive) -> String {
    format!("/mnt/{}", d.name)
}

/// The /etc/fstab line that opens a drive at startup. `nofail` and a short
/// wait: a drive that is unplugged or broken never holds up startup.
/// `uid`/`gid` own the files on drives without Linux permissions (exFAT, NTFS).
pub fn fstab_line(d: &DataDrive, uid: u32, gid: u32) -> String {
    let at = fstab_path(&mount_point(d));
    let common = "nofail,x-systemd.device-timeout=10s,x-gvfs-show";
    let (fs, opts, pass) = match d.fstype.as_str() {
        "ext4" => ("ext4", format!("defaults,noatime,{common}"), 2),
        "xfs" => ("xfs", format!("defaults,noatime,{common}"), 2),
        "btrfs" => ("btrfs", format!("defaults,noatime,{common}"), 0),
        "exfat" => ("exfat", format!("defaults,noatime,uid={uid},gid={gid},umask=022,{common}"), 0),
        // The kernel's own NTFS driver, with Windows' rules for file names.
        _ => ("ntfs3", format!("defaults,noatime,uid={uid},gid={gid},umask=022,windows_names,{common}"), 0),
    };
    format!("UUID={}  {at}  {fs}  {opts}  0 {pass}  {MARK}", d.uuid)
}

/// The fstab text with this drive's line added (or replaced).
pub fn with_line(fstab: &str, uuid: &str, line: &str) -> String {
    let mut out = without(fstab, uuid);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(line);
    out.push('\n');
    out
}

/// The first two fields of an fstab line (what is opened, and where), with
/// quotes and \040 undone. None for comments and empty lines. Fields may be
/// separated by any number of spaces or tabs.
fn fields(line: &str) -> Option<(String, String)> {
    let l = line.trim();
    if l.is_empty() || l.starts_with('#') {
        return None;
    }
    let mut f = l.split_whitespace();
    let what = f.next()?.replace('"', "").replace("\\040", " ");
    let at = f.next().unwrap_or("").replace("\\040", " ");
    Some((what, at))
}

fn names_uuid(what: &str, uuid: &str) -> bool {
    what.strip_prefix("UUID=").or_else(|| what.strip_prefix("/dev/disk/by-uuid/")).is_some_and(|u| u.eq_ignore_ascii_case(uuid))
}

/// Does this first field of an fstab line name this drive? By identifier,
/// by label or by its place in /dev, the ways people write them by hand.
fn names_drive(what: &str, d: &DataDrive) -> bool {
    let by_label = what.strip_prefix("LABEL=").or_else(|| what.strip_prefix("/dev/disk/by-label/"));
    names_uuid(what, &d.uuid) || (!d.node.is_empty() && what == d.node) || (!d.label.is_empty() && by_label == Some(d.label.as_str()))
}

fn is_ours(line: &str, uuid: &str) -> bool {
    line.trim_end().ends_with(MARK) && fields(line).is_some_and(|(what, _)| names_uuid(&what, uuid))
}

/// The fstab text without Discovery's line for this drive. The owner's own
/// lines are never touched.
pub fn without(fstab: &str, uuid: &str) -> String {
    let mut out = String::new();
    for l in fstab.lines() {
        if is_ours(l, uuid) {
            continue;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Where fstab already opens this drive at startup, by a line of Discovery's
/// or one the owner wrote (which may name the drive by label or as /dev/sdb1
/// instead of by identifier).
pub fn opened_at(fstab: &str, d: &DataDrive) -> Option<String> {
    fstab.lines().filter_map(fields).find(|(what, _)| names_drive(what, d)).map(|(_, at)| at)
}

/// The drive under a folder name that is still free: two drives of one name
/// are listed in no fixed order, and the owner may open something at that
/// place too, and two drives never share one folder (5.147).
pub fn with_free_name(mut d: DataDrive, fstab: &str) -> DataDrive {
    let base = d.name.clone();
    let mut n = 2;
    while fstab.lines().filter_map(fields).any(|(what, at)| !names_drive(&what, &d) && at.trim_end_matches('/') == mount_point(&d)) {
        d.name = format!("{base} {n}");
        n += 1;
    }
    d
}

/// The same drives, with names that fit what fstab already says. The order
/// drives are found in can change from one startup to the next, and a drive
/// can be taken out, so a name counted out by `find` alone could be the
/// place of another drive with the same label. A drive Discovery opens keeps
/// the name of its place; any other gets a name that no line of fstab uses.
pub fn settle_names(mut found: Vec<DataDrive>, fstab: &str) -> Vec<DataDrive> {
    let in_mnt = |at: &str| at.trim_end_matches('/').strip_prefix("/mnt/").filter(|n| !n.is_empty() && !n.contains('/')).map(str::to_string);
    let kept: Vec<Option<String>> = found.iter().map(|d| ours_at(fstab, &d.uuid).and_then(|at| in_mnt(&at))).collect();
    let mut used: Vec<String> = kept.iter().flatten().cloned().collect();
    for (d, kept) in found.iter_mut().zip(kept) {
        if let Some(name) = kept {
            d.name = name;
            continue;
        }
        let others: Vec<String> = fstab.lines().filter_map(fields).filter(|(what, _)| !names_drive(what, d)).filter_map(|(_, at)| in_mnt(&at)).collect();
        let base = folder_name(&d.label, d.size);
        let mut name = base.clone();
        let mut n = 2;
        while used.contains(&name) || others.contains(&name) {
            name = format!("{base} {n}");
            n += 1;
        }
        used.push(name.clone());
        d.name = name;
    }
    found
}

/// The drive meant by a typed name: its folder name first, as two drives can
/// share a label, then its label or its place in /dev.
pub fn pick<'a>(found: &'a [DataDrive], name: &str) -> Option<&'a DataDrive> {
    found
        .iter()
        .find(|d| d.name == name)
        .or_else(|| found.iter().find(|d| d.name.eq_ignore_ascii_case(name)))
        .or_else(|| found.iter().find(|d| d.label.eq_ignore_ascii_case(name) || d.node == name))
}

/// Drives Discovery opens at startup: (UUID, where, kind of filesystem).
pub fn ours(fstab: &str) -> Vec<(String, String, String)> {
    fstab
        .lines()
        .map(str::trim)
        .filter(|l| l.ends_with(MARK) && !l.starts_with('#'))
        .filter_map(|l| {
            let mut f = l.split_whitespace();
            let uuid = f.next()?.strip_prefix("UUID=")?.trim_matches('"').to_string();
            Some((uuid, f.next()?.replace("\\040", " "), f.next()?.to_string()))
        })
        .collect()
}

/// The folders in /mnt that lines of fstab open something in, whoever wrote them.
pub fn folders(fstab: &str) -> Vec<String> {
    fstab.lines().filter_map(fields).map(|(_, at)| at).filter(|at| at.starts_with("/mnt/") && !at.split('/').any(|p| p == "..")).collect()
}

/// Of those, the ones that are in the computer but not open (5.62). They
/// open with `nofail`, so a drive that could not be opened (left "in use"
/// by Windows, or not shut down cleanly) just leaves an empty folder and
/// says nothing. A drive that was taken out is not a problem and not listed.
pub fn not_open(fstab: &str, present: &dyn Fn(&str) -> bool, open: &dyn Fn(&str) -> bool) -> Vec<(String, String, String)> {
    ours(fstab).into_iter().filter(|(uuid, at, _)| present(uuid) && !open(at)).collect()
}

/// Where Discovery's own line opens a drive, if it has one.
pub fn ours_at(fstab: &str, uuid: &str) -> Option<String> {
    fstab.lines().find(|l| is_ours(l, uuid)).and_then(fields).map(|(_, at)| at)
}

/// The line on the review step and in `discovery drives`.
pub fn describe(d: &DataDrive) -> String {
    format!("{} ({}), opened at startup, also in your Home folder as \u{201c}{}\u{201d}", if d.label.is_empty() { "A drive" } else { &d.label }, util::human_size(d.size), d.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A desktop: Fedora on the NVMe, a 4 TB SATA SSD of files.
    const DESK: &str = r#"{"blockdevices":[
      {"name":"sda","path":"/dev/sda","type":"disk","tran":"sata","rm":false,"hotplug":false,"fstype":null,"label":null,"uuid":null,"parttype":null,"size":4000787030016,"mountpoints":[null],
        "children":[{"name":"sda1","path":"/dev/sda1","type":"part","tran":null,"rm":false,"hotplug":false,"fstype":"ext4","label":"Media4T","uuid":"1111-aaaa","parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","size":4000785104896,"mountpoints":[null]}]},
      {"name":"zram0","path":"/dev/zram0","type":"disk","size":8589934592},
      {"name":"nvme0n1","path":"/dev/nvme0n1","type":"disk","tran":"nvme","rm":false,"hotplug":false,"size":500107862016,
        "children":[{"name":"nvme0n1p1","path":"/dev/nvme0n1p1","type":"part","fstype":"vfat","uuid":"AB-CD","parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b","size":629145600},
                    {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","type":"part","fstype":"btrfs","label":"fedora_fedora","uuid":"2222","parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","size":497000000000}]},
      {"name":"sdb","path":"/dev/sdb","type":"disk","tran":"usb","rm":true,"size":32000000000,
        "children":[{"name":"sdb1","path":"/dev/sdb1","type":"part","fstype":"exfat","label":"STICK","uuid":"3333","size":31000000000}]}
    ]}"#;

    #[test]
    fn finds_the_files_drive_and_nothing_else() {
        let f = find(DESK, &["/dev/nvme0n1"]);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].name, "Media4T");
        assert_eq!(f[0].disk, "/dev/sda");
        // The system drive is never offered, even when it is not the install target.
        assert_eq!(find(DESK, &[]).len(), 1);
        // The drive being installed to is never offered.
        assert!(find(DESK, &["/dev/sda", "/dev/nvme0n1"]).is_empty());
    }

    #[test]
    fn folder_names_are_safe() {
        assert_eq!(folder_name("Media4T", 1), "Media4T");
        assert_eq!(folder_name("../../etc", 1), "etc");
        assert_eq!(folder_name("", 4_000_000_000_000), "Drive 3.6TB".replace("3.6TB", &util::human_size(4_000_000_000_000).replace(' ', "")));
        assert_eq!(folder_name("Games/Steam", 1), "GamesSteam");
    }

    #[test]
    fn fstab_lines_never_hold_up_startup() {
        let d = &find(DESK, &[])[0];
        let l = fstab_line(d, 1000, 1000);
        assert!(l.starts_with("UUID=1111-aaaa  /mnt/Media4T  ext4  "));
        assert!(l.contains("nofail") && l.contains("x-systemd.device-timeout=10s") && l.ends_with(MARK));
        let mut n = d.clone();
        n.fstype = "ntfs".into();
        n.name = "My Games".into();
        let l = fstab_line(&n, 1000, 1000);
        assert!(l.contains("/mnt/My\\040Games  ntfs3  ") && l.contains("uid=1000"));
    }

    #[test]
    fn only_our_own_lines_change() {
        let d = &find(DESK, &[])[0];
        let tab = "UUID=2222  /  btrfs  rw  0 0\nUUID=1111-aaaa  /mnt/mine  ext4  defaults  0 2\n";
        let added = with_line(tab, "1111-aaaa", "UUID=1111-aaaa  /mnt/Media4T  ext4  defaults  0 2  # discovery-drive");
        assert!(added.contains("/mnt/mine") && added.contains("/mnt/Media4T"));
        let back = without(&added, "1111-aaaa");
        assert_eq!(back, tab);
        assert_eq!(opened_at(&added, d).as_deref(), Some("/mnt/mine"));
        // Closing looks only at Discovery's line, never at the owner's.
        assert_eq!(ours_at(&added, "1111-aaaa").as_deref(), Some("/mnt/Media4T"));
        assert_eq!(ours_at(tab, "1111-aaaa"), None);
    }

    #[test]
    fn two_drives_never_share_a_folder() {
        let d = find(DESK, &[])[0].clone();
        assert_eq!(with_free_name(d.clone(), "UUID=2222 / btrfs rw 0 0\n").name, "Media4T");
        // Another drive, or a shared folder of the owner's, is opened there already.
        let tab = "UUID=9999  /mnt/Media4T  ext4  defaults  0 2  # discovery-drive\n//nas/files /mnt/Media4T\\0402/ cifs defaults 0 0\n";
        assert_eq!(with_free_name(d.clone(), tab).name, "Media4T 3");
        // Its own line doesn't count against it.
        assert_eq!(with_free_name(d.clone(), "UUID=1111-aaaa /mnt/Media4T ext4 defaults 0 2\n").name, "Media4T");
    }

    #[test]
    fn the_owners_own_lines_are_seen_however_they_are_written() {
        let d = &find(DESK, &[])[0];
        for line in [
            "UUID=1111-aaaa\t/data\text4\tdefaults\t0\t2",
            "  UUID=\"1111-AAAA\" /data ext4 defaults 0 2",
            "/dev/sda1 /data ext4 defaults 0 2",
            "LABEL=Media4T /data ext4 defaults 0 2",
            "/dev/disk/by-uuid/1111-aaaa /data ext4 defaults 0 2",
            "/dev/disk/by-label/Media4T /data ext4 defaults 0 2",
        ] {
            let tab = format!("# my drives\nUUID=2222 / btrfs rw 0 0\n{line}\n");
            assert_eq!(opened_at(&tab, d).as_deref(), Some("/data"), "{line}");
            // Never Discovery's to remove.
            assert_eq!(ours_at(&tab, &d.uuid), None, "{line}");
            assert_eq!(without(&tab, &d.uuid), tab, "{line}");
        }
        // Other drives, lines that are switched off, and a drive without a label.
        for line in ["#UUID=1111-aaaa /data ext4 defaults 0 2", "UUID=1111-aaaa-b /data ext4 defaults 0 2", "/dev/sda11 /data ext4 defaults 0 2", "LABEL=Media4T2 /data ext4 defaults 0 2", "LABEL= /data ext4 defaults 0 2"] {
            assert_eq!(opened_at(line, d), None, "{line}");
        }
        let mut plain = d.clone();
        plain.label = String::new();
        assert_eq!(opened_at("LABEL= /data ext4 defaults 0 2", &plain), None);
    }

    #[test]
    fn our_line_is_found_with_tabs_and_spaces_in_the_name() {
        let mut d = find(DESK, &[])[0].clone();
        d.name = "My Games".into();
        let line = fstab_line(&d, 1000, 1000);
        let tab = with_line("UUID=2222 / btrfs rw 0 0\n", &d.uuid, &line);
        assert_eq!(ours_at(&tab, &d.uuid).as_deref(), Some("/mnt/My Games"));
        assert_eq!(opened_at(&tab, &d).as_deref(), Some("/mnt/My Games"));
        // The same line after an editor turned its spaces into tabs.
        let tabbed = tab.replace("  ", "\t");
        assert_eq!(ours_at(&tabbed, &d.uuid).as_deref(), Some("/mnt/My Games"));
        assert_eq!(without(&tabbed, &d.uuid), "UUID=2222 / btrfs rw 0 0\n");
        // Adding it again replaces it instead of adding a second line.
        assert_eq!(with_line(&tabbed, &d.uuid, &line), tab);
    }

    #[test]
    fn one_file_system_on_two_drives_is_listed_once() {
        // A Btrfs pair: both drives carry the same identifier and label.
        let pair = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","type":"disk","tran":"sata","rm":false,"hotplug":false,"fstype":"btrfs","label":"Media","uuid":"5555","size":2000398934016,"mountpoints":[null]},
          {"name":"sdb","path":"/dev/sdb","type":"disk","tran":"sata","rm":false,"hotplug":false,"fstype":"btrfs","label":"Media","uuid":"5555","size":2000398934016,"mountpoints":[null]},
          {"name":"sdc","path":"/dev/sdc","type":"disk","tran":"sata","rm":false,"hotplug":false,"fstype":"ext4","label":"Media","uuid":"6666","size":2000398934016,"mountpoints":[null]}
        ]}"#;
        let f = find(pair, &[]);
        assert_eq!(f.iter().map(|d| (d.uuid.as_str(), d.name.as_str(), d.node.as_str())).collect::<Vec<_>>(), vec![("5555", "Media", "/dev/sda"), ("6666", "Media 2", "/dev/sdc")]);
    }

    #[test]
    fn two_drives_with_one_label_never_share_a_place() {
        let two = |first: &str, second: &str| {
            let one = |n: &str, uuid: &str| format!(r#"{{"name":"{n}","path":"/dev/{n}","type":"disk","tran":"sata","rm":false,"hotplug":false,"fstype":"ext4","label":"Media","uuid":"{uuid}","size":2000398934016,"mountpoints":[null]}}"#);
            find(&format!(r#"{{"blockdevices":[{},{}]}}"#, one("sda", first), one("sdb", second)), &[])
        };
        let names = |f: &[DataDrive]| f.iter().map(|d| (d.uuid.clone(), d.name.clone())).collect::<Vec<_>>();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let root = "UUID=2222 / btrfs rw 0 0\n";
        let f = settle_names(two("5555", "6666"), root);
        assert_eq!(names(&f), vec![pair("5555", "Media"), pair("6666", "Media 2")]);
        let tab = with_line(root, "5555", &fstab_line(&f[0], 1000, 1000));
        // The next startup finds them the other way round.
        let f = settle_names(two("6666", "5555"), &tab);
        assert_eq!(names(&f), vec![pair("6666", "Media 2"), pair("5555", "Media")]);
        assert_eq!(pick(&f, "Media").unwrap().uuid, "5555", "the name goes before a shared label");
        assert_eq!(pick(&f, "media 2").unwrap().uuid, "6666");
        assert_eq!(pick(&f, "/dev/sda").unwrap().uuid, "6666");
        assert!(pick(&f, "Films").is_none());
        // Both open: each keeps its place, in either order.
        let both = with_line(&tab, "6666", &fstab_line(&f[0], 1000, 1000));
        for f in [two("5555", "6666"), two("6666", "5555")] {
            for d in settle_names(f, &both) {
                assert_eq!(ours_at(&both, &d.uuid), Some(mount_point(&d)));
            }
        }
        // The first drive was taken out for a new one: its place stays its own.
        let f = settle_names(two("7777", "8888"), &tab);
        assert_eq!(names(&f), vec![pair("7777", "Media 2"), pair("8888", "Media 3")]);
        // A place the owner uses for something else is not taken either, but
        // the owner's line for this very drive does not count against it.
        assert_eq!(settle_names(two("5555", "6666"), "nas:/films /mnt/Media/ nfs defaults 0 0\n")[0].name, "Media 2");
        assert_eq!(settle_names(two("5555", "6666"), "UUID=5555 /mnt/Media ext4 defaults 0 2\n")[0].name, "Media");
    }

    #[test]
    fn parts_of_the_running_system_are_not_offered() {
        // No startup partition on this drive, but the system keeps /home on it.
        let sys = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","type":"disk","tran":"sata","rm":false,"hotplug":false,"size":2000398934016,
            "children":[{"name":"sda1","path":"/dev/sda1","type":"part","fstype":"btrfs","label":"Home","uuid":"7777","size":1000000000000,"mountpoints":["/var/log","/home"]},
                        {"name":"sda2","path":"/dev/sda2","type":"part","fstype":"ext4","label":"Films","uuid":"8888","size":1000000000000,"mountpoints":["/mnt/Films"]}]}
        ]}"#;
        let f = find(sys, &[]);
        assert_eq!(f.len(), 1);
        assert_eq!((f[0].name.as_str(), f[0].node.as_str()), ("Films", "/dev/sda2"));
    }

    #[test]
    fn a_drive_that_is_here_but_not_open_is_noticed() {
        let tab = format!("UUID=AAAA  /  btrfs  rw  0 0\nUUID=1111  /mnt/Films  ext4  defaults,nofail  0 2  {MARK}\nUUID=2222  /mnt/My\\040Games  ntfs3  defaults,nofail  0 0  {MARK}\nUUID=3333  /mnt/Gone  ext4  defaults,nofail  0 2  {MARK}\n");
        assert_eq!(ours(&tab).len(), 3);
        let present = |u: &str| u != "3333";
        let open = |at: &str| at == "/mnt/Films";
        assert_eq!(not_open(&tab, &present, &open), vec![("2222".to_string(), "/mnt/My Games".to_string(), "ntfs3".to_string())]);
    }
}
