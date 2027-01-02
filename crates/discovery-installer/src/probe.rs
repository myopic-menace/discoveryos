//! What the installer needs to know about this computer and its choices.

use discovery_core::keyboard::{self, KeyLayout};
use discovery_core::util;
use serde_json::Value;
use std::fmt;
use std::fs;
use std::process::Command;

pub const MIN_DISK: u64 = discovery_core::hwreport::MIN_DISK;

#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub path: String,
    pub title: String,
    pub detail: String,
    pub size: u64,
    pub usable: bool,
}

fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(|x| x.as_str()).unwrap_or("")
}

fn truthy(v: &Value, key: &str) -> bool {
    match v.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(t)) => t == "1" || t == "true",
        Some(Value::Number(n)) => n.as_i64() == Some(1),
        _ => false,
    }
}

fn size_of(v: &Value) -> u64 {
    match v.get("size") {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(t)) => t.parse().unwrap_or(0),
        _ => 0,
    }
}

/// A startup (EFI system) partition: the drive holds a system.
fn is_esp(c: &Value) -> bool {
    s(c, "parttype").eq_ignore_ascii_case("c12a7328-f81f-11d2-ba4b-00a0c93ec93b")
        || (s(c, "fstype") == "vfat" && s(c, "partlabel").to_ascii_lowercase().contains("efi"))
}

fn contents(children: &[Value]) -> String {
    if children.is_empty() {
        return "Empty".into();
    }
    let has = |f: &dyn Fn(&Value) -> bool| children.iter().any(|c| f(c));
    let fst = |c: &Value, names: &[&str]| names.contains(&s(c, "fstype"));
    if has(&|c| fst(c, &["ntfs", "BitLocker"]) || s(c, "partlabel").contains("Microsoft")) {
        "Has Windows on it now".into()
    } else if has(&|c| fst(c, &["apfs", "hfsplus"])) {
        "Has macOS on it now".into()
    } else if has(&|c| discovery_core::layout::is_fs_label(&s(c, "label")) || discovery_core::layout::is_luks_label(&s(c, "label")) || s(c, "label").eq_ignore_ascii_case("discovery") || discovery_core::layout::is_root_partlabel(&s(c, "partlabel"))) {
        "Has DiscoveryOS on it now".into()
    } else if !has(&is_esp) && !has(&|c| fst(c, &["crypto_LUKS", "LVM2_member", "swap"])) && has(&|c| fst(c, &["ext4", "ext3", "btrfs", "xfs", "f2fs", "exfat"])) {
        // No startup partition: a drive of files, not a system (build 5.32).
        // Named by its labels, so it is not mistaken for the system drive.
        let labels: Vec<&str> = children.iter().map(|c| s(c, "label")).filter(|l| !l.is_empty()).collect();
        if labels.is_empty() { "Has files on it now".into() } else { format!("Has files on it now ({})", labels.join(", ")) }
    } else if has(&|c| fst(c, &["ext4", "ext3", "btrfs", "xfs", "f2fs", "crypto_LUKS", "LVM2_member", "swap"])) {
        "Has Linux on it now".into()
    } else {
        "Has files on it now".into()
    }
}

/// Turn `lsblk --json` output into the list shown on the drive step.
pub fn drives_from(lsblk_json: &str, live_disk: Option<&str>) -> Vec<Drive> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else { return Vec::new() };
    let empty = Vec::new();
    let devs = v.get("blockdevices").and_then(|x| x.as_array()).unwrap_or(&empty);
    // (order, kind: 0 USB / 1 memory card / 2 internal, drive without its title yet)
    let mut found: Vec<(usize, u8, Drive)> = Vec::new();
    for d in devs {
        if s(d, "type") != "disk" {
            continue;
        }
        let path = s(d, "path").to_string();
        let name = s(d, "name");
        if name.starts_with("zram") || name.starts_with("loop") || name.starts_with("sr") || name.starts_with("fd") {
            continue;
        }
        let size = size_of(d);
        if size == 0 {
            continue;
        }
        let tran = s(d, "tran");
        let removable = truthy(d, "rm") || truthy(d, "hotplug") || tran == "usb";
        let children = d.get("children").and_then(|x| x.as_array()).cloned().unwrap_or_default();
        // Internal drives are listed with the one that holds a system first,
        // then NVMe before SATA, so "Main drive" is the one the computer
        // starts from, wherever the firmware lists it (build 5.32: on a
        // desktop, a SATA drive of files was listed first as "Main drive").
        let kind = if tran == "usb" {
            0
        } else if name.starts_with("mmcblk") && removable {
            1
        } else {
            2
        };
        let rank = if kind != 2 {
            found.len()
        } else {
            let sys = if children.iter().any(is_esp) { 0 } else { 1 };
            let nvme = if tran == "nvme" || name.starts_with("nvme") { 0 } else { 1 };
            (sys * 2 + nvme) * 1000 + found.len()
        };
        let model = s(d, "model").trim().to_string();
        let is_live = live_disk == Some(path.as_str())
            || children.iter().any(|c| {
                c.get("mountpoints")
                    .and_then(|m| m.as_array())
                    .map(|m| m.iter().any(|p| p.as_str().map(|p| p.starts_with("/run/archiso")).unwrap_or(false)))
                    .unwrap_or(false)
            });
        let (usable, what) = if is_live {
            (false, "The stick you started from, so it can't be chosen".to_string())
        } else if truthy(d, "ro") {
            (false, "Read-only, so it can't be chosen".to_string())
        } else if size < MIN_DISK {
            (false, "Too small. DiscoveryOS needs 25 GB".to_string())
        } else {
            (true, contents(&children))
        };
        let detail = if model.is_empty() { format!("{what}.") } else { format!("{model}. {what}.") };
        found.push((rank, kind, Drive { title: String::new(), detail, path, size, usable }));
    }
    // Internal drives get their names in their own order; the list keeps the
    // order lsblk gave, except that internal drives are sorted among themselves.
    let mut internal: Vec<(usize, usize)> = found.iter().enumerate().filter(|(_, f)| f.1 == 2).map(|(i, f)| (f.0, i)).collect();
    internal.sort();
    let slots: Vec<usize> = found.iter().enumerate().filter(|(_, f)| f.1 == 2).map(|(i, _)| i).collect();
    let mut order: Vec<usize> = (0..found.len()).collect();
    for (slot, (_, src)) in slots.iter().zip(internal.iter()) {
        order[*slot] = *src;
    }
    let (mut n_int, mut n_usb) = (0, 0);
    let mut out = Vec::new();
    for i in order {
        let (_, kind, d) = &found[i];
        let label = match kind {
            0 => {
                n_usb += 1;
                if n_usb == 1 { "USB drive".to_string() } else { format!("USB drive {n_usb}") }
            }
            1 => "Memory card".to_string(),
            _ => {
                n_int += 1;
                match n_int {
                    1 => "Main drive".to_string(),
                    2 => "Second drive".to_string(),
                    n => format!("Drive {n}"),
                }
            }
        };
        let mut d = d.clone();
        d.title = format!("{label}, {}", util::human_size(d.size));
        out.push(d);
    }
    // What can't be chosen comes last, the stick in the computer above all.
    out.sort_by_key(|d| !d.usable);
    out
}

/// The stick this system was started from. With enough memory archiso copies
/// itself there and lets go of the stick, so it isn't mounted any more: then
/// it is the drive with the date the boot loader looked for (`archisosearchuuid`).
pub fn live_disk() -> Option<String> {
    let whole = |dev: &str| {
        let parent = util::run(&["lsblk", "-ndpo", "PKNAME", dev]).ok().map(|o| o.out.lines().next().unwrap_or("").trim().to_string()).unwrap_or_default();
        if parent.is_empty() { dev.to_string() } else { parent }
    };
    let src = util::run(&["findmnt", "-no", "SOURCE", "/run/archiso/bootmnt"]).map(|o| o.out.trim().to_string()).unwrap_or_default();
    if !src.is_empty() {
        return Some(whole(&src));
    }
    let cmdline = std::fs::read_to_string("/proc/cmdline").unwrap_or_default();
    let out = util::run(&["lsblk", "-J", "-o", "NAME,PATH,TYPE,TRAN,LABEL,UUID"]).ok()?.out;
    stick_in(&out, &cmdline)
}

/// The same from lsblk's list, by the date or, on a stick the files were
/// copied onto, by the name such programs give it (FAT keeps 11 letters).
fn stick_in(lsblk_json: &str, cmdline: &str) -> Option<String> {
    let want = cmdline.split_whitespace().find_map(|w| w.strip_prefix("archisosearchuuid=")).filter(|w| !w.is_empty())?;
    let v = serde_json::from_str::<Value>(lsblk_json).ok()?;
    let disks: Vec<&Value> = v.get("blockdevices")?.as_array()?.iter().filter(|d| s(d, "type") == "disk").collect();
    let has = |d: &Value, yes: &dyn Fn(&Value) -> bool| yes(d) || d.get("children").and_then(|c| c.as_array()).is_some_and(|c| c.iter().any(yes));
    let dated = |x: &Value| s(x, "uuid") == want;
    let named = |x: &Value| s(x, "label").starts_with("DISCOVERY_I");
    disks.iter().find(|d| has(d, &dated)).or_else(|| disks.iter().find(|d| s(d, "tran") == "usb" && has(d, &named))).map(|d| s(d, "path").to_string())
}

pub fn drives() -> Vec<Drive> {
    let cols = "NAME,PATH,SIZE,MODEL,TYPE,TRAN,RM,RO,HOTPLUG,FSTYPE,LABEL,PARTLABEL,PARTTYPE,MOUNTPOINTS";
    match util::run(&["lsblk", "-J", "-b", "-o", cols]) {
        Ok(o) if o.code == 0 => drives_from(&o.out, live_disk().as_deref()),
        _ => Vec::new(),
    }
}

pub fn demo_drives() -> Vec<Drive> {
    vec![
        Drive { path: "/dev/demo0".into(), title: "Main drive, 1 TB".into(), detail: "Samsung 990 Pro. Has Windows on it now.".into(), size: 1_000_204_886_016, usable: true },
        Drive { path: "/dev/demo1".into(), title: "Second drive, 4 TB".into(), detail: "WD Black. Has files on it now.".into(), size: 4_000_787_030_016, usable: true },
        Drive { path: "/dev/demo2".into(), title: "USB drive, 32 GB".into(), detail: "SanDisk. The stick you started from, so it can't be chosen.".into(), size: 31_914_983_424, usable: false },
    ]
}

// ------------------------------------------------------------------ time zones

#[derive(Debug, Clone, PartialEq)]
pub struct Zone {
    pub id: String,
    pub label: String,
}

impl fmt::Display for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

pub fn zone_label(id: &str) -> String {
    let parts: Vec<String> = id.split('/').map(|p| p.replace('_', " ")).collect();
    match parts.len() {
        1 => parts[0].clone(),
        _ => format!("{} ({})", parts[parts.len() - 1], parts[..parts.len() - 1].join(", ")),
    }
}

pub fn zones_from(tab: &str) -> Vec<Zone> {
    let mut ids: Vec<String> = tab
        .lines()
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split('\t').nth(2))
        .map(|z| z.trim().to_string())
        .filter(|z| !z.is_empty())
        .collect();
    ids.push("UTC".into());
    ids.sort();
    ids.dedup();
    let mut zones: Vec<Zone> = ids.into_iter().map(|id| Zone { label: zone_label(&id), id }).collect();
    zones.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
    zones
}

pub fn zones() -> Vec<Zone> {
    for p in ["/usr/share/zoneinfo/zone1970.tab", "/usr/share/zoneinfo/zone.tab"] {
        if let Ok(t) = fs::read_to_string(p) {
            let z = zones_from(&t);
            if z.len() > 10 {
                return z;
            }
        }
    }
    ["America/Denver", "America/Chicago", "America/New_York", "America/Los_Angeles", "UTC"]
        .iter()
        .map(|id| Zone { id: id.to_string(), label: zone_label(id) })
        .collect()
}

/// "Thursday 3:12 PM" in the given zone.
pub fn time_in(zone: &str) -> String {
    Command::new("date")
        .arg("+%A %-I:%M %p")
        .env("TZ", zone)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

// ------------------------------------------------------------------ languages

#[derive(Debug, Clone, PartialEq)]
pub struct Lang {
    pub code: &'static str,
    pub name: &'static str,
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

pub const LANGS: &[Lang] = &[
    Lang { code: "en_US.UTF-8", name: "English (United States)" },
    Lang { code: "en_GB.UTF-8", name: "English (United Kingdom)" },
    Lang { code: "en_CA.UTF-8", name: "English (Canada)" },
    Lang { code: "en_AU.UTF-8", name: "English (Australia)" },
    Lang { code: "cs_CZ.UTF-8", name: "Czech" },
    Lang { code: "da_DK.UTF-8", name: "Danish" },
    Lang { code: "nl_NL.UTF-8", name: "Dutch" },
    Lang { code: "fi_FI.UTF-8", name: "Finnish" },
    Lang { code: "fr_FR.UTF-8", name: "French (France)" },
    Lang { code: "fr_CA.UTF-8", name: "French (Canada)" },
    Lang { code: "de_DE.UTF-8", name: "German" },
    Lang { code: "el_GR.UTF-8", name: "Greek" },
    Lang { code: "hu_HU.UTF-8", name: "Hungarian" },
    Lang { code: "it_IT.UTF-8", name: "Italian" },
    Lang { code: "ja_JP.UTF-8", name: "Japanese" },
    Lang { code: "ko_KR.UTF-8", name: "Korean" },
    Lang { code: "nb_NO.UTF-8", name: "Norwegian" },
    Lang { code: "pl_PL.UTF-8", name: "Polish" },
    Lang { code: "pt_BR.UTF-8", name: "Portuguese (Brazil)" },
    Lang { code: "pt_PT.UTF-8", name: "Portuguese (Portugal)" },
    Lang { code: "ro_RO.UTF-8", name: "Romanian" },
    Lang { code: "ru_RU.UTF-8", name: "Russian" },
    Lang { code: "es_ES.UTF-8", name: "Spanish (Spain)" },
    Lang { code: "es_MX.UTF-8", name: "Spanish (Mexico)" },
    Lang { code: "sv_SE.UTF-8", name: "Swedish" },
    Lang { code: "tr_TR.UTF-8", name: "Turkish" },
    Lang { code: "uk_UA.UTF-8", name: "Ukrainian" },
    Lang { code: "zh_CN.UTF-8", name: "Chinese (Simplified)" },
    Lang { code: "zh_TW.UTF-8", name: "Chinese (Traditional)" },
];

// ------------------------------------------------------------------ keyboards and accounts

pub fn layouts() -> Vec<KeyLayout> {
    keyboard::load_layouts()
}

/// Apply a keyboard layout to the running COSMIC session right away.
pub fn apply_layout_now(k: &KeyLayout) {
    let Some(home) = std::env::var_os("HOME") else { return };
    let p = std::path::Path::new(&home).join(".config/cosmic/com.system76.CosmicComp/v1/xkb_config");
    let _ = util::write_atomic(&p, keyboard::cosmic_xkb_config(&k.layout, &k.variant).as_bytes(), 0o644);
}

const RESERVED: &[&str] = &[
    "root", "live", "bin", "daemon", "mail", "ftp", "http", "nobody", "dbus", "git", "games", "admin", "wheel", "users",
    "sys", "adm", "tty", "disk", "lp", "mem", "kmem", "log", "uucp", "audio", "video", "input", "kvm", "render",
    "network", "power", "storage", "optical", "scanner", "rfkill", "lock", "utmp", "proc", "greeter", "polkitd",
    "avahi", "colord", "cups", "rtkit", "geoclue", "flatpak", "keyd", "ollama", "clock", "sgx", "floppy", "usbmux", "tss", "uuidd", "ntp", "systemd", "cosmic",
];

fn fold(ch: char) -> Option<char> {
    // Every letter of the languages this installer offers: "Łukasz" is
    // lukasz, where a letter that was not known used to be left out.
    let c = match ch.to_lowercase().next()? {
        c @ ('a'..='z' | '0'..='9') => c,
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'æ' => 'a',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'į' | 'ı' => 'i',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ő' | 'œ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => 'u',
        'ñ' | 'ń' | 'ň' => 'n',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' | 'ð' => 'd',
        'ğ' => 'g',
        'ĺ' | 'ľ' | 'ł' => 'l',
        'ŕ' | 'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' | 'ß' => 's',
        'ţ' | 'ť' | 'ț' | 'þ' => 't',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        _ => return None,
    };
    Some(c)
}

/// A sign-in name the system keeps for itself, or that is already in use.
pub fn username_taken(name: &str, taken: &[String]) -> bool {
    RESERVED.contains(&name) || name.starts_with("systemd-") || taken.iter().any(|t| t == name)
}

/// A sign-in name made from the first word of someone's name.
pub fn username_from(full_name: &str, taken: &[String]) -> String {
    let first = full_name.split_whitespace().next().unwrap_or("");
    let mut u: String = first.chars().filter_map(fold).take(24).collect();
    if u.is_empty() {
        return String::new();
    }
    if u.as_bytes()[0].is_ascii_digit() {
        u.insert(0, 'u');
    }
    let clash = |n: &str| username_taken(n, taken);
    if clash(&u) {
        let base = u.clone();
        let mut n = 1;
        while clash(&u) {
            u = format!("{base}{n}");
            n += 1;
        }
    }
    u
}

/// Accounts and groups: a new account brings a group of its own name, and
/// can't be made when there is one already.
pub fn system_users() -> Vec<String> {
    ["/etc/passwd", "/etc/group"]
        .iter()
        .filter_map(|f| fs::read_to_string(f).ok())
        .flat_map(|t| t.lines().filter_map(|l| l.split(':').next()).map(|s| s.to_string()).collect::<Vec<_>>())
        .collect()
}

pub fn hostname_from(username: &str) -> String {
    // An underscore is fine in a sign-in name but not in a computer's name.
    let u = username.replace('_', "-");
    let u = u.trim_matches('-');
    if u.is_empty() { String::new() } else { format!("{u}-computer") }
}

// ------------------------------------------------------------------ hardware hints

#[derive(Debug, Clone, Default)]
pub struct Hardware {
    pub controller: bool,
    pub smartcard: bool,
    pub uefi: bool,
    /// A security chip that can hold a PIN for unlocking the drive.
    pub tpm: bool,
    /// Whether the firmware would accept new Secure Boot keys right now.
    pub setup_mode: bool,
    /// Secure Boot is switched on in the firmware right now.
    pub secure_boot_on: bool,
    /// The firmware has Secure Boot at all (a Steam Deck does not; build 5.32).
    pub secure_boot_capable: bool,
    /// Some(true) on battery, Some(false) plugged in, None for a computer with no battery.
    pub on_battery: Option<bool>,
    /// Graphics found, in plain words ("AMD", "Intel", "NVIDIA").
    pub graphics: Vec<String>,
    /// An NVIDIA card that NVIDIA's current driver supports.
    pub nvidia_new: bool,
    /// An NVIDIA card too old for NVIDIA's current driver.
    pub nvidia_old: bool,
    /// A System76 Launch keyboard is plugged in.
    pub launch_keyboard: bool,
    /// Memory on the largest graphics card, in MB (0 when not known).
    pub vram_mb: u64,
}

/// Whether the computer is running on its battery, from the kernel's
/// power-supply folder, by the one rule the installed system uses too. With
/// no battery at all (a desktop, or an empty battery bay) the answer is None.
pub fn on_battery_at(dir: &std::path::Path) -> Option<bool> {
    use discovery_core::policy;
    let battery = fs::read_dir(dir).ok()?.flatten().any(|e| policy::system_battery_at(&e.path()));
    battery.then(|| policy::on_battery_at(dir))
}

// Shared with `discovery report` (build 5.100).
pub use discovery_core::hwreport::{graphics_at, nvidia_is_new};

pub fn hardware() -> Hardware {
    let controller = fs::read_to_string("/proc/bus/input/devices")
        .map(|t| t.lines().any(|l| l.starts_with("H: Handlers=") && l.split_whitespace().any(|w| w.starts_with("js"))))
        .unwrap_or(false);
    let mut smartcard = false;
    let mut launch_keyboard = false;
    if let Ok(rd) = fs::read_dir("/sys/bus/usb/devices") {
        for e in rd.flatten() {
            if let Ok(class) = fs::read_to_string(e.path().join("bInterfaceClass")) {
                if class.trim().eq_ignore_ascii_case("0b") {
                    smartcard = true;
                }
            }
            if let Ok(vendor) = fs::read_to_string(e.path().join("idVendor")) {
                // 3384 is System76; its keyboards are the Launch family.
                if vendor.trim() == "3384" {
                    launch_keyboard = true;
                }
            }
        }
    }
    let cards = graphics_at(std::path::Path::new("/sys/bus/pci/devices"));
    let mut graphics: Vec<String> = Vec::new();
    for (v, _) in &cards {
        let name = match v {
            0x10de => "NVIDIA",
            0x1002 => "AMD",
            0x8086 => "Intel",
            _ => continue,
        };
        if !graphics.iter().any(|g| g == name) {
            graphics.push(name.to_string());
        }
    }
    let nvidia: Vec<u32> = cards.iter().filter(|c| c.0 == 0x10de).map(|c| c.1).collect();
    let mut vram_mb = 0;
    if let Ok(rd) = fs::read_dir("/sys/class/drm") {
        for e in rd.flatten() {
            if let Ok(t) = fs::read_to_string(e.path().join("device/mem_info_vram_total")) {
                vram_mb = vram_mb.max(t.trim().parse::<u64>().unwrap_or(0) >> 20);
            }
        }
    }
    Hardware {
        controller,
        smartcard,
        uefi: std::path::Path::new("/sys/firmware/efi").is_dir(),
        tpm: discovery_core::secure::tpm_present(),
        setup_mode: discovery_core::secure::setup_mode() == Some(true),
        secure_boot_on: secure_boot_on(),
        secure_boot_capable: discovery_core::secure::setup_mode().is_some() || discovery_core::secure::secure_boot_on().is_some(),
        on_battery: on_battery_at(std::path::Path::new("/sys/class/power_supply")),
        graphics,
        nvidia_new: nvidia.iter().any(|d| nvidia_is_new(*d)),
        nvidia_old: !nvidia.is_empty() && nvidia.iter().all(|d| !nvidia_is_new(*d)),
        launch_keyboard,
        vram_mb,
    }
}

fn secure_boot_on() -> bool {
    // The last byte of the firmware's SecureBoot variable is 1 when it is on.
    fs::read("/sys/firmware/efi/efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c").map(|b| b.last() == Some(&1)).unwrap_or(false)
}

impl Hardware {
    pub fn has(&self, hint: &str) -> bool {
        match hint {
            "controller" => self.controller,
            "smartcard" => self.smartcard,
            _ => false,
        }
    }
}

// ------------------------------------------------------------------ the internet

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Network {
    pub ssid: String,
    /// 0 to 100.
    pub signal: u8,
    pub locked: bool,
    pub in_use: bool,
}

/// nmcli puts a backslash before every colon and backslash in a name.
fn unescaped(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars();
    while let Some(x) = c.next() {
        out.push(if x == '\\' { c.next().unwrap_or(x) } else { x });
    }
    out
}

/// Parse `nmcli -t -f IN-USE,SIGNAL,SECURITY,SSID device wifi list`. The
/// network name comes last because it may itself contain colons.
pub fn networks_from(out: &str) -> Vec<Network> {
    let mut nets: Vec<Network> = Vec::new();
    for line in out.lines() {
        let mut f = line.splitn(4, ':');
        let (Some(used), Some(signal), Some(security), Some(ssid)) = (f.next(), f.next(), f.next(), f.next()) else { continue };
        let ssid = unescaped(ssid);
        if ssid.trim().is_empty() {
            continue;
        }
        let n = Network { ssid, signal: signal.parse().unwrap_or(0), locked: !security.trim().is_empty() && security.trim() != "--", in_use: used.trim() == "*" };
        // A network heard from several places is listed once, by its best signal.
        match nets.iter_mut().find(|m| m.ssid == n.ssid) {
            Some(m) => {
                m.in_use |= n.in_use;
                m.signal = m.signal.max(n.signal);
            }
            None => nets.push(n),
        }
    }
    nets.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    nets
}

pub fn networks() -> Vec<Network> {
    util::run(&["nmcli", "-t", "-f", "IN-USE,SIGNAL,SECURITY,SSID", "device", "wifi", "list", "--rescan", "auto"]).map(|o| networks_from(&o.out)).unwrap_or_default()
}

/// Connected to the internet, as NetworkManager sees it.
pub fn online() -> bool {
    util::run(&["nmcli", "-t", "-f", "CONNECTIVITY", "general"]).map(|o| o.out.trim() == "full").unwrap_or(false)
}

/// Join a Wi-Fi network. Returns a plain sentence when it does not work, and
/// one for a network that is joined and still has no internet.
pub fn connect(ssid: &str, password: &str) -> std::result::Result<String, String> {
    let mut argv = vec!["nmcli", "--wait", "30", "device", "wifi", "connect", ssid];
    if !password.is_empty() {
        argv.extend_from_slice(&["password", password]);
    }
    match util::run(&argv) {
        Ok(o) if o.code == 0 => Ok(util::run(&["nmcli", "networking", "connectivity", "check"]).map(|o| joined_note(&o.out)).unwrap_or_default().into()),
        Ok(o) => {
            let all = format!("{} {}", o.out, o.err).to_lowercase();
            Err(if all.contains("802.1x") || all.contains("802-1x") {
                "That is a work or school network. Join it from the network icon in the panel.".to_string()
            } else if all.contains("secrets were required") || all.contains("password") || all.contains("802-11-wireless-security") {
                "That password didn't work. Check it and try again.".to_string()
            } else if all.contains("no network with ssid") {
                "That network is no longer in range.".to_string()
            } else if all.contains("timeout") {
                "That network didn't answer in time. Check the password, or move closer to the router, and try again.".to_string()
            } else {
                "Could not connect to that network.".to_string()
            })
        }
        Err(_) => Err("Wi-Fi is not available on this computer.".to_string()),
    }
}

/// What to say about a network that was just joined, by NetworkManager's word.
fn joined_note(connectivity: &str) -> &'static str {
    match connectivity.trim() {
        "portal" => "Connected. This network wants you to sign in on its web page first: open Firefox, or do it after installing.",
        "limited" | "none" => "Connected, but this network has no internet right now.",
        _ => "",
    }
}

/// The time zone this internet connection is in, asked from the same
/// address-lookup service other Linux installers use. Only the zone comes back.
pub fn zone_from_reply(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let z = v.get("time_zone")?.as_str()?.trim().to_string();
    (z.contains('/') && z.chars().all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c))).then_some(z)
}

pub fn guess_zone() -> Option<String> {
    let o = util::run(&["curl", "-fsS", "--max-time", "6", "https://geoip.kde.org/v1/calamares"]).ok()?;
    if o.code != 0 {
        return None;
    }
    zone_from_reply(&o.out)
}

/// Whether people in this language setting usually read a 12-hour clock.
pub fn twelve_hour(locale: &str) -> bool {
    ["en_US", "en_CA", "en_AU", "es_MX"].iter().any(|l| locale.starts_with(l))
}

/// Read what is on a drive through the root helper.
pub fn disk(path: &str) -> Option<crate::disk::Disk> {
    let exe = std::env::current_exe().ok()?;
    let exe = exe.to_string_lossy().to_string();
    let o = if util::is_root() { util::run(&[&exe, "--probe-disk", path]) } else { util::run(&["sudo", "-n", &exe, "--probe-disk", path]) }.ok()?;
    if o.code != 0 {
        return None;
    }
    serde_json::from_str(o.out.trim()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LSBLK: &str = r#"{"blockdevices":[
      {"name":"sda","path":"/dev/sda","size":31914983424,"model":"Ultra Fit","type":"disk","tran":"usb","rm":true,"ro":false,"hotplug":true,"fstype":"iso9660","label":"DISCOVERY_202612","partlabel":null,"mountpoints":[null],
        "children":[{"name":"sda1","path":"/dev/sda1","size":3000000000,"type":"part","fstype":"iso9660","label":"DISCOVERY_202612","partlabel":null,"mountpoints":["/run/archiso/bootmnt"]}]},
      {"name":"nvme0n1","path":"/dev/nvme0n1","size":1000204886016,"model":"Samsung SSD 990 PRO 1TB","type":"disk","tran":"nvme","rm":false,"ro":false,"hotplug":false,"fstype":null,"label":null,"partlabel":null,"mountpoints":[null],
        "children":[{"name":"nvme0n1p1","path":"/dev/nvme0n1p1","size":629145600,"type":"part","fstype":"vfat","label":null,"partlabel":"EFI System Partition","mountpoints":[null]},
                    {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","size":998000000000,"type":"part","fstype":"crypto_LUKS","label":null,"partlabel":null,"mountpoints":[null]}]},
      {"name":"sdb","path":"/dev/sdb","size":4000787030016,"model":"WDC WD4005FZBX","type":"disk","tran":"sata","rm":false,"ro":false,"hotplug":false,"fstype":null,"label":null,"partlabel":null,"mountpoints":[null],
        "children":[{"name":"sdb1","path":"/dev/sdb1","size":4000785000000,"type":"part","fstype":"ntfs","label":"Games","partlabel":"Basic data partition","mountpoints":[null]}]},
      {"name":"sdc","path":"/dev/sdc","size":8000000000,"model":"Tiny","type":"disk","tran":"usb","rm":true,"ro":false,"hotplug":true,"fstype":null,"label":null,"partlabel":null,"mountpoints":[null]},
      {"name":"loop0","path":"/dev/loop0","size":900000000,"model":null,"type":"loop","tran":null,"rm":false,"ro":true,"hotplug":false,"mountpoints":["/run/archiso/airootfs"]},
      {"name":"zram0","path":"/dev/zram0","size":4000000000,"model":null,"type":"disk","tran":null,"rm":false,"ro":false,"hotplug":false,"mountpoints":["[SWAP]"]},
      {"name":"vda","path":"/dev/vda","size":42949672960,"model":null,"type":"disk","tran":"virtio","rm":false,"ro":false,"hotplug":false,"mountpoints":[null]}
    ]}"#;

    // A desktop (build 5.32): the SATA drive of files comes first in lsblk.
    const DESK: &str = r#"{"blockdevices":[
      {"name":"sda","path":"/dev/sda","size":4000787030016,"model":"Samsung SSD 870 QVO 4TB","type":"disk","tran":"sata","rm":false,"ro":false,"hotplug":false,"mountpoints":[null],
        "children":[{"name":"sda1","path":"/dev/sda1","size":4000785104896,"type":"part","fstype":"ext4","label":"Media4T","partlabel":null,"parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","mountpoints":[null]}]},
      {"name":"nvme0n1","path":"/dev/nvme0n1","size":500107862016,"model":"KINGSTON SNV3S500G","type":"disk","tran":"nvme","rm":false,"ro":false,"hotplug":false,"mountpoints":[null],
        "children":[{"name":"nvme0n1p1","path":"/dev/nvme0n1p1","size":629145600,"type":"part","fstype":"vfat","label":null,"partlabel":null,"parttype":"c12a7328-f81f-11d2-ba4b-00a0c93ec93b","mountpoints":[null]},
                    {"name":"nvme0n1p2","path":"/dev/nvme0n1p2","size":2147483648,"type":"part","fstype":"ext4","label":null,"partlabel":null,"parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","mountpoints":[null]},
                    {"name":"nvme0n1p3","path":"/dev/nvme0n1p3","size":497000000000,"type":"part","fstype":"btrfs","label":"fedora_fedora","partlabel":null,"parttype":"0fc63daf-8483-4772-8e79-3d69d8477de4","mountpoints":[null]}]}
    ]}"#;

    #[test]
    fn the_system_drive_is_main_and_a_files_drive_says_so() {
        let d = drives_from(DESK, None);
        assert_eq!(d[0].path, "/dev/nvme0n1");
        assert_eq!(d[0].title, "Main drive, 500 GB".replace("500 GB", &util::human_size(500107862016)));
        assert_eq!(d[0].detail, "KINGSTON SNV3S500G. Has Linux on it now.");
        assert!(d[1].title.starts_with("Second drive, "));
        assert_eq!(d[1].detail, "Samsung SSD 870 QVO 4TB. Has files on it now (Media4T).");
    }

    #[test]
    fn drive_list() {
        let d = drives_from(LSBLK, None);
        let titles: Vec<&str> = d.iter().map(|x| x.title.as_str()).collect();
        assert_eq!(titles, vec!["Main drive, 1 TB", "Second drive, 4 TB", "Drive 3, 43 GB", "USB drive, 32 GB", "USB drive 2, 8 GB"]);
        assert!(d[0].usable && d[0].detail == "Samsung SSD 990 PRO 1TB. Has Linux on it now.");
        assert!(d[1].usable && d[1].detail.contains("Has Windows"));
        assert!(d[2].usable && d[2].detail == "Empty.");
        assert!(!d[3].usable && d[3].detail.contains("started from"));
        assert!(!d[4].usable && d[4].detail.contains("Too small"));
    }

    #[test]
    fn the_stick_is_known_after_it_was_copied_to_memory() {
        let line = "archisobasedir=discovery archisosearchuuid=2027-01-01-19-17-36-00 quiet";
        let list = |uuid: &str, label: &str| {
            format!(
                r#"{{"blockdevices":[{{"name":"nvme0n1","path":"/dev/nvme0n1","type":"disk","tran":"nvme","label":null,"uuid":null}},
                  {{"name":"sda","path":"/dev/sda","type":"disk","tran":"usb","label":null,"uuid":null,"children":[{{"name":"sda1","path":"/dev/sda1","type":"part","tran":null,"label":"{label}","uuid":"{uuid}"}}]}}]}}"#
            )
        };
        assert_eq!(stick_in(&list("2027-01-01-19-17-36-00", "DISCOVERY_INSTALL"), line).as_deref(), Some("/dev/sda"));
        // The files copied onto a FAT stick.
        assert_eq!(stick_in(&list("1234-ABCD", "DISCOVERY_I"), line).as_deref(), Some("/dev/sda"));
        assert_eq!(stick_in(&list("1234-ABCD", "PHOTOS"), line), None, "the stick was pulled out, another one is in");
        assert_eq!(stick_in(&list("1234-ABCD", "DISCOVERY_I"), "quiet"), None);
    }

    #[test]
    fn zone_names() {
        assert_eq!(zone_label("America/Denver"), "Denver (America)");
        assert_eq!(zone_label("America/Argentina/Buenos_Aires"), "Buenos Aires (America, Argentina)");
        assert_eq!(zone_label("UTC"), "UTC");
        let z = zones_from("# comment\nUS\t+394421-1045903\tAmerica/Denver\tMountain (most areas)\nFR\t+4852+00220\tEurope/Paris\n");
        assert_eq!(z.len(), 3);
        assert!(z.iter().any(|x| x.id == "Europe/Paris" && x.label == "Paris (Europe)"));
    }

    #[test]
    fn usernames() {
        let none: Vec<String> = vec![];
        assert_eq!(username_from("Al Sample", &none), "al");
        assert_eq!(username_from("  Sam  ", &none), "sam");
        assert_eq!(username_from("Émilie Dubois", &none), "emilie");
        assert_eq!(username_from("Łukasz Żak", &none), "lukasz");
        assert_eq!(username_from("Šárka", &none), "sarka");
        assert_eq!(username_from("İpek", &none), "ipek");
        assert_eq!(username_from("Root", &none), "root1");
        assert_eq!(username_from("Games", &none), "games1");
        assert_eq!(username_from("3PO", &none), "u3po");
        assert_eq!(username_from("Оля", &none), "");
        assert_eq!(username_from("", &none), "");
        assert_eq!(username_from("Al", &["al".to_string(), "al1".to_string()]), "al2");
        assert_eq!(username_from("O'Brien-Smith", &none), "obriensmith");
        assert_eq!(hostname_from("al"), "al-computer");
        assert_eq!(hostname_from("j_smith"), "j-smith-computer");
        assert_eq!(hostname_from("_"), "");
    }

    #[test]
    fn names_the_system_keeps() {
        let taken = vec!["live".to_string(), "sddm".to_string()];
        assert!(username_taken("root", &taken) && username_taken("sddm", &taken) && username_taken("systemd-network", &taken));
        // A dash, an underscore or a long name is not a name the system uses.
        for free in ["mary-ann", "j_smith", "al", "al-with-quite-a-long-name-1234"] {
            assert!(!username_taken(free, &taken), "{free}");
        }
    }

    #[test]
    fn power() {
        let t = std::env::temp_dir().join(format!("discovery-power-{}", std::process::id()));
        let mk = |name: &str, files: &[(&str, &str)]| {
            let d = t.join(name);
            fs::create_dir_all(&d).unwrap();
            for (f, v) in files {
                fs::write(d.join(f), v).unwrap();
            }
        };
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(&t).unwrap();
        assert_eq!(on_battery_at(&t), None, "a desktop has no battery");
        mk("AC", &[("type", "Mains\n"), ("online", "1\n")]);
        assert_eq!(on_battery_at(&t), None, "mains only is still a desktop");
        mk("BAT1", &[("type", "Battery\n"), ("status", "Charging\n")]);
        assert_eq!(on_battery_at(&t), Some(false));
        // Plugged in and full: some laptops then say "Discharging" or "Not charging".
        mk("BAT1", &[("type", "Battery\n"), ("status", "Discharging\n")]);
        assert_eq!(on_battery_at(&t), Some(false), "plugged in always wins");
        mk("AC", &[("type", "Mains\n"), ("online", "0\n")]);
        assert_eq!(on_battery_at(&t), Some(true));
        // Just pulled out: the battery may not say "Discharging" yet.
        mk("BAT1", &[("type", "Battery\n"), ("status", "Not charging\n")]);
        assert_eq!(on_battery_at(&t), Some(true), "no charger is on battery, whatever the battery says");
        // Charging over USB-C counts as plugged in.
        mk("ucsi", &[("type", "USB\n"), ("online", "1\n")]);
        assert_eq!(on_battery_at(&t), Some(false));
        // A wireless mouse's battery is not the computer's.
        let _ = fs::remove_dir_all(&t);
        mk("hidpp_battery_0", &[("type", "Battery\n"), ("scope", "Device\n"), ("status", "Discharging\n")]);
        assert_eq!(on_battery_at(&t), None);
        // Nor is an empty battery bay a battery.
        mk("BAT0", &[("type", "Battery\n"), ("present", "0\n")]);
        assert_eq!(on_battery_at(&t), None);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn graphics() {
        let t = std::env::temp_dir().join(format!("discovery-gpu-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        for (name, class, vendor, device) in [("0000:01:00.0", "0x030000", "0x10de", "0x2684"), ("0000:00:02.0", "0x030000", "0x8086", "0x46a6"), ("0000:00:1f.3", "0x040300", "0x8086", "0x51c8")] {
            let d = t.join(name);
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("class"), class).unwrap();
            fs::write(d.join("vendor"), vendor).unwrap();
            fs::write(d.join("device"), device).unwrap();
        }
        assert_eq!(graphics_at(&t), vec![(0x10de, 0x2684), (0x8086, 0x46a6)]);
        assert!(nvidia_is_new(0x2684) && nvidia_is_new(0x1f82) && !nvidia_is_new(0x1c03) && !nvidia_is_new(0x13c2));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn a_joined_network_without_internet_says_so() {
        assert_eq!(joined_note("full\n"), "");
        assert!(joined_note("portal\n").contains("sign in"));
        assert!(joined_note("limited\n").contains("no internet"));
    }

    #[test]
    fn wifi_list_and_zone() {
        let out = " :82:WPA2:Home Net\n*:67:WPA2 WPA3:Al\\: Phone\n :40::Cafe\n :31:WPA2:Home Net\n :20:WPA2:\n";
        let n = networks_from(out);
        assert_eq!(n.len(), 3);
        assert_eq!(n[0], Network { ssid: "Al: Phone".into(), signal: 67, locked: true, in_use: true });
        assert_eq!(n[1].ssid, "Home Net");
        assert_eq!(n[1].signal, 82);
        assert!(!n[2].locked);
        // A backslash or a space at the end is part of the name, or it can't be joined.
        assert_eq!(networks_from(" :50:WPA2:Lab\\\\5\\: x \n")[0].ssid, "Lab\\5: x ");
        assert_eq!(zone_from_reply("{\"time_zone\":\"America/Chicago\"}"), Some("America/Chicago".into()));
        assert_eq!(zone_from_reply("{\"time_zone\":\"../../etc\"}"), None);
        assert_eq!(zone_from_reply("<html>"), None);
        assert!(twelve_hour("en_US.UTF-8") && !twelve_hour("en_GB.UTF-8") && !twelve_hour("de_DE.UTF-8"));
    }
}
