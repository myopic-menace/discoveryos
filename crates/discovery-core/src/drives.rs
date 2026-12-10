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

/// The fstab text without Discovery's line for this drive. The owner's own
/// lines are never touched.
pub fn without(fstab: &str, uuid: &str) -> String {
    let key = format!("UUID={uuid} ");
    let mut out = String::new();
    for l in fstab.lines() {
        if l.trim_end().ends_with(MARK) && l.starts_with(&key) {
            continue;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// UUIDs that already have a line in fstab (Discovery's or the owner's).
pub fn listed(fstab: &str) -> Vec<String> {
    fstab
        .lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_whitespace().next())
        .filter_map(|f| f.strip_prefix("UUID="))
        .map(|u| u.trim_matches('"').to_string())
        .collect()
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

/// Of those, the ones that are in the computer but not open (5.62). They
/// open with `nofail`, so a drive that could not be opened (left "in use"
/// by Windows, or not shut down cleanly) just leaves an empty folder and
/// says nothing. A drive that was taken out is not a problem and not listed.
pub fn not_open(fstab: &str, present: &dyn Fn(&str) -> bool, open: &dyn Fn(&str) -> bool) -> Vec<(String, String, String)> {
    ours(fstab).into_iter().filter(|(uuid, at, _)| present(uuid) && !open(at)).collect()
}

/// Where a line of Discovery's opens a drive, if there is one.
pub fn opened_at(fstab: &str, uuid: &str) -> Option<String> {
    let key = format!("UUID={uuid} ");
    fstab
        .lines()
        .find(|l| l.starts_with(&key))
        .and_then(|l| l.split_whitespace().nth(1))
        .map(|p| p.replace("\\040", " "))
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
        let tab = "UUID=2222  /  btrfs  rw  0 0\nUUID=1111-aaaa  /mnt/mine  ext4  defaults  0 2\n";
        let added = with_line(tab, "1111-aaaa", "UUID=1111-aaaa  /home/al/Media4T  ext4  defaults  0 2  # discovery-drive");
        assert!(added.contains("/mnt/mine") && added.contains("/home/al/Media4T"));
        let back = without(&added, "1111-aaaa");
        assert_eq!(back, tab);
        assert_eq!(listed(tab), vec!["2222", "1111-aaaa"]);
        assert_eq!(opened_at(&added, "1111-aaaa").as_deref(), Some("/mnt/mine"));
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
