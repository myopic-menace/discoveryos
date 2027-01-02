//! A hardware report (build 5.100): one plain summary of this computer that
//! can be read, or sent along when asking for help. Run from the USB stick
//! before installing, it also says whether DiscoveryOS will run well here.
//!
//! Everything is read the way an ordinary account can: /sys, /proc, lsblk,
//! UDisks for what drives say about their health, and the kernel log when
//! the account may read it. A missing tool only leaves its line out. The
//! text goes through the same cleaning as bug reports (bug::clean) before it
//! is shown or saved, and serial numbers and network addresses are never
//! read in the first place.

use crate::bug::{self, Private};
use crate::drivehealth::{self, Smart};
use crate::health::{self, Check, Level};
use crate::util::{self, Result};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// The smallest drive DiscoveryOS installs on (the installer uses it too).
pub const MIN_DISK: u64 = 24_000_000_000;

// ------------------------------------------------------------------ PCI devices

/// A device on the PCI bus, from /sys/bus/pci/devices.
#[derive(Debug, Clone, PartialEq)]
pub struct PciDev {
    pub class: u32,
    pub vendor: u32,
    pub device: u32,
    /// The kernel driver in charge of it, when there is one.
    pub driver: Option<String>,
}

fn hex_file(p: &Path) -> Option<u32> {
    util::read_opt(p).and_then(|t| u32::from_str_radix(t.trim().trim_start_matches("0x"), 16).ok())
}

fn link_name(p: &Path) -> Option<String> {
    fs::read_link(p).ok()?.file_name()?.to_str().map(str::to_string)
}

/// Every PCI device in `dir` (normally /sys/bus/pci/devices).
pub fn pci_devices(dir: &Path) -> Vec<PciDev> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    paths.sort();
    for p in paths {
        if let (Some(vendor), Some(device)) = (hex_file(&p.join("vendor")), hex_file(&p.join("device"))) {
            out.push(PciDev { class: hex_file(&p.join("class")).unwrap_or(0), vendor, device, driver: link_name(&p.join("driver")) });
        }
    }
    out
}

/// Graphics cards from the kernel's device folders: (vendor id, device id) pairs.
pub fn graphics_at(dir: &Path) -> Vec<(u32, u32)> {
    // Display controllers have a class that starts with 0x03.
    let mut out: Vec<(u32, u32)> = pci_devices(dir).into_iter().filter(|d| d.class >> 16 == 0x03).map(|d| (d.vendor, d.device)).collect();
    out.sort();
    out.dedup();
    out
}

/// NVIDIA's current driver supports the GTX 16 and RTX 20 series and newer,
/// whose device numbers start at 0x1E00.
pub fn nvidia_is_new(device: u32) -> bool {
    device >= 0x1E00
}

// ------------------------------------------------------------------ names

/// The tables of device names that come with the system (hwdata). Either
/// may be missing; names then fall back to the maker and a number.
#[derive(Debug, Default)]
pub struct Ids {
    pub pci: String,
    pub usb: String,
    pub pnp: String,
}

impl Ids {
    pub fn load() -> Ids {
        let first = |names: &[&str]| names.iter().find_map(|n| util::read_opt(Path::new(n))).unwrap_or_default();
        Ids {
            pci: first(&["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"]),
            usb: first(&["/usr/share/hwdata/usb.ids", "/usr/share/misc/usb.ids"]),
            pnp: first(&["/usr/share/hwdata/pnp.ids"]),
        }
    }
}

/// Look a vendor and device up in a pci.ids or usb.ids table.
pub fn ids_lookup(table: &str, vendor: u32, device: u32) -> (Option<String>, Option<String>) {
    let (v, d) = (format!("{vendor:04x}"), format!("{device:04x}"));
    let mut vname = None;
    for line in table.lines() {
        if vname.is_none() {
            if let Some(rest) = line.strip_prefix(v.as_str()) {
                if rest.starts_with("  ") {
                    vname = Some(rest.trim().to_string());
                }
            }
            continue;
        }
        if line.starts_with("\t\t") || line.starts_with('#') || line.is_empty() {
            continue;
        }
        match line.strip_prefix('\t') {
            Some(rest) => {
                if let Some(name) = rest.strip_prefix(d.as_str()).filter(|r| r.starts_with("  ")) {
                    return (vname, Some(name.trim().to_string()));
                }
            }
            // The next maker: the device is not listed.
            None => break,
        }
    }
    (vname, None)
}

/// A maker's everyday name.
pub fn short_vendor(id: u32, listed: Option<&str>) -> String {
    let known = match id {
        0x8086 | 0x8087 => "Intel",
        0x1002 | 0x1022 => "AMD",
        0x10de => "NVIDIA",
        0x14c3 | 0x0e8d => "MediaTek",
        0x10ec | 0x0bda => "Realtek",
        0x168c | 0x0cf3 => "Qualcomm Atheros",
        0x17cb => "Qualcomm",
        0x14e4 | 0x0a5c => "Broadcom",
        0x1af4 => "Virtual",
        0x15ad => "VMware",
        0x80ee => "VirtualBox",
        0x1234 => "QEMU",
        0x1b21 => "ASMedia",
        0x144d | 0x04e8 => "Samsung",
        _ => "",
    };
    if !known.is_empty() {
        return known.to_string();
    }
    match listed {
        Some(n) if !n.is_empty() => tidy_maker(n),
        _ => format!("maker {id:04x}"),
    }
}

/// "Dell Inc." is Dell, "Aquantia Corp." is Aquantia.
fn tidy_maker(name: &str) -> String {
    let mut n = name.split([',', '(', '[']).next().unwrap_or(name).trim();
    for end in [" Inc.", " Inc", " Corp.", " Corp", " Corporation", " Co.", " Ltd.", " Ltd", " Limited", " GmbH"] {
        n = n.strip_suffix(end).unwrap_or(n).trim();
    }
    n.to_string()
}

/// "AMD Radeon RX 7900 XT" from the tables, or "AMD device 744c" without them.
/// `prefer_bracket` takes the market name ("GeForce RTX 4090") over the chip's.
pub fn device_name(table: &str, vendor: u32, device: u32, prefer_bracket: bool) -> String {
    let (vname, dname) = ids_lookup(table, vendor, device);
    let maker = short_vendor(vendor, vname.as_deref());
    match dname {
        Some(d) => {
            let d = if prefer_bracket {
                match (d.find('['), d.rfind(']')) {
                    (Some(a), Some(b)) if b > a + 1 => d[a + 1..b].to_string(),
                    _ => d,
                }
            } else {
                d
            };
            if d.starts_with(&maker) { d } else { format!("{maker} {d}") }
        }
        None => format!("{maker} device {device:04x}"),
    }
}

// ------------------------------------------------------------------ the computer

/// What kind of computer the firmware says this is (SMBIOS chassis type).
pub fn chassis_word(code: &str) -> Option<&'static str> {
    Some(match code.trim().parse::<u32>().ok()? {
        3 | 4 | 5 | 6 | 7 | 15 | 16 | 24 => "desktop",
        8 | 9 | 10 | 14 => "laptop",
        11 => "handheld",
        13 => "all-in-one",
        30 => "tablet",
        31 => "convertible laptop",
        32 => "detachable laptop",
        35 => "mini PC",
        36 => "stick PC",
        17 | 23 | 28 | 29 => "server",
        _ => return None,
    })
}

/// Words makers leave in the firmware when they did not fill a field in.
fn filled(s: &str) -> bool {
    let l = s.trim().to_lowercase();
    !(l.is_empty()
        || l.contains("to be filled")
        || l.contains("o.e.m")
        || l == "default string"
        || l == "system product name"
        || l == "system manufacturer"
        || l == "not applicable"
        || l == "not specified"
        || l == "none"
        || l == "unknown")
}

/// The computer's name from the firmware's own fields in `dmi` (/sys/class/dmi/id).
pub fn model_from(dmi: &Path) -> String {
    let get = |f: &str| util::read_opt(&dmi.join(f)).map(|s| s.trim().to_string()).filter(|s| filled(s)).unwrap_or_default();
    let (mut vendor, mut product) = (get("sys_vendor"), get("product_name"));
    // Lenovo puts a part number in product_name and the name people know in product_version.
    if vendor.eq_ignore_ascii_case("LENOVO") {
        let v = get("product_version");
        if !v.is_empty() {
            product = v;
        }
        vendor = "Lenovo".into();
    }
    if product.is_empty() {
        // A self-built desktop: the motherboard says more.
        let (bv, bn) = (get("board_vendor"), get("board_name"));
        if !bn.is_empty() {
            return format!("{} {} (motherboard)", bv, bn).trim().to_string();
        }
    }
    if !vendor.is_empty() && product.to_lowercase().starts_with(&vendor.to_lowercase()) {
        return product;
    }
    format!("{vendor} {product}").trim().to_string()
}

/// (model name, cores, threads) from /proc/cpuinfo.
pub fn cpu_from(cpuinfo: &str) -> (String, Option<usize>, usize) {
    let mut name = String::new();
    let mut threads = 0;
    let mut cores = std::collections::BTreeSet::new();
    let mut phys = String::new();
    for line in cpuinfo.lines() {
        let Some((k, v)) = line.split_once(':') else { continue };
        let (k, v) = (k.trim(), v.trim());
        match k {
            "processor" => threads += 1,
            "model name" | "Model" | "cpu model" if name.is_empty() => name = v.split_whitespace().collect::<Vec<_>>().join(" "),
            "physical id" => phys = v.to_string(),
            "core id" => {
                cores.insert((phys.clone(), v.to_string()));
            }
            _ => {}
        }
    }
    (name, (!cores.is_empty()).then_some(cores.len()), threads)
}

/// Memory in bytes, from /proc/meminfo.
pub fn memory_from(meminfo: &str) -> u64 {
    meminfo
        .lines()
        .find(|l| l.starts_with("MemTotal:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse::<u64>().ok())
        .map(|kb| kb * 1024)
        .unwrap_or(0)
}

/// Installed memory the way the box says it: 32 GB, not the 30.9 the system
/// keeps after the graphics chip and the firmware have taken their share.
pub fn memory_words(bytes: u64) -> String {
    let gib = bytes as f64 / (1u64 << 30) as f64;
    if gib <= 0.0 {
        return "unknown".into();
    }
    // Round up to the next usual size when within 10% of it.
    for size in [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 24.0, 32.0, 48.0, 64.0, 96.0, 128.0, 192.0, 256.0] {
        if gib <= size && gib >= size * 0.88 {
            return format!("{size:.0} GB");
        }
    }
    format!("{gib:.0} GB")
}

// ------------------------------------------------------------------ screens

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Edid {
    /// Three-letter maker code (BOE, DEL, GSM...).
    pub maker: String,
    /// The name the screen gives itself, when it does.
    pub name: String,
    /// Width and height in centimetres.
    pub size_cm: Option<(u32, u32)>,
    /// From the first detailed timing: the screen's own resolution.
    pub native: Option<(u32, u32)>,
}

/// Read the parts of a screen's EDID that are worth saying. The serial
/// number in it is never read.
pub fn parse_edid(b: &[u8]) -> Option<Edid> {
    if b.len() < 128 || b[..8] != [0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0] {
        return None;
    }
    let id = u16::from_be_bytes([b[8], b[9]]);
    let letter = |n: u16| char::from(b'A' - 1 + (n & 0x1f) as u8);
    let maker: String = [letter(id >> 10), letter(id >> 5), letter(id)].iter().collect();
    let size_cm = (b[21] > 0 && b[22] > 0).then_some((b[21] as u32, b[22] as u32));
    let mut name = String::new();
    let mut native = None;
    for i in 0..4 {
        let d = &b[54 + i * 18..54 + (i + 1) * 18];
        if d[0] != 0 || d[1] != 0 {
            if i == 0 {
                let w = d[2] as u32 | ((d[4] as u32 >> 4) << 8);
                let h = d[5] as u32 | ((d[7] as u32 >> 4) << 8);
                if w > 0 && h > 0 {
                    native = Some((w, h));
                }
            }
            continue;
        }
        // 0xFC: the screen's name. (0xFF would be its serial number: skipped.)
        if d[3] == 0xfc {
            name = d[5..18].iter().take_while(|c| **c != 0x0a && **c != 0).map(|c| *c as char).collect::<String>().trim().to_string();
        }
    }
    Some(Edid { maker, name, size_cm, native })
}

/// A maker's name from the pnp.ids table ("DEL" is "Dell").
fn pnp_name(table: &str, code: &str) -> Option<String> {
    table.lines().find_map(|l| l.strip_prefix(code).and_then(|r| r.strip_prefix('\t')).map(tidy_maker)).filter(|n| !n.is_empty())
}

#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub builtin: bool,
    pub name: String,
    pub inches: Option<f64>,
    pub resolution: Option<String>,
}

impl Screen {
    pub fn words(&self) -> String {
        let mut s = if self.builtin && self.name.is_empty() { "Built-in screen".to_string() } else if self.builtin { format!("Built-in screen ({})", self.name) } else if self.name.is_empty() { "A screen".to_string() } else { self.name.clone() };
        if let Some(i) = self.inches {
            s.push_str(&format!(", {i:.1}\""));
        }
        if let Some(r) = &self.resolution {
            s.push_str(&format!(", {r}"));
        }
        s
    }
}

/// Connected screens, from `drm` (normally /sys/class/drm).
pub fn screens_at(drm: &Path, pnp: &str) -> Vec<Screen> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(drm) else { return out };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for d in dirs {
        let Some(n) = d.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        // card1-eDP-1, card0-HDMI-A-1: connectors only.
        let Some((_, conn)) = n.split_once('-').filter(|(c, _)| c.starts_with("card")) else { continue };
        if util::read_opt(&d.join("status")).map(|s| s.trim().to_string()).as_deref() != Some("connected") {
            continue;
        }
        let builtin = ["eDP", "LVDS", "DSI"].iter().any(|p| conn.starts_with(p));
        let edid = fs::read(d.join("edid")).ok().and_then(|b| parse_edid(&b));
        let mode = util::read_opt(&d.join("modes")).and_then(|m| m.lines().next().map(|l| l.trim().to_string())).filter(|m| !m.is_empty());
        let (mut name, mut inches, mut res) = (String::new(), None, mode);
        if let Some(e) = &edid {
            let maker = pnp_name(pnp, &e.maker).unwrap_or_else(|| e.maker.clone());
            name = if e.name.is_empty() { if builtin { String::new() } else { maker } } else if e.name.to_lowercase().starts_with(&maker.to_lowercase()) { e.name.clone() } else { format!("{maker} {}", e.name) };
            inches = e.size_cm.map(|(w, h)| ((w * w + h * h) as f64).sqrt() / 2.54);
            if res.is_none() {
                res = e.native.map(|(w, h)| format!("{w}x{h}"));
            }
        }
        out.push(Screen { builtin, name, inches, resolution: res });
    }
    // The built-in screen first.
    out.sort_by_key(|s| !s.builtin);
    out
}

// ------------------------------------------------------------------ network and Bluetooth

/// A chip found for Wi-Fi, Bluetooth or a network socket.
#[derive(Debug, Clone, PartialEq)]
pub struct Chip {
    pub name: String,
    pub driver: Option<String>,
}

impl Chip {
    pub fn words(&self) -> String {
        match &self.driver {
            Some(d) => format!("{} (driver {d})", self.name),
            None => format!("{} (no driver)", self.name),
        }
    }
}

/// Name a device from its /sys folder: a PCI device, or a USB one (the
/// folder may be a USB interface, whose device is one level up).
fn chip_at(dev: &Path, ids: &Ids) -> Chip {
    let driver = link_name(&dev.join("driver"));
    let real = fs::canonicalize(dev).unwrap_or_else(|_| dev.to_path_buf());
    let mut at = real.as_path();
    for _ in 0..4 {
        if let (Some(v), Some(d)) = (hex_file(&at.join("idVendor")), hex_file(&at.join("idProduct"))) {
            return Chip { name: device_name(&ids.usb, v, d, false), driver };
        }
        if link_name(&at.join("subsystem")).as_deref() == Some("pci") {
            if let (Some(v), Some(d)) = (hex_file(&at.join("vendor")), hex_file(&at.join("device"))) {
                return Chip { name: device_name(&ids.pci, v, d, false), driver };
            }
        }
        match at.parent() {
            Some(p) => at = p,
            None => break,
        }
    }
    Chip { name: "A chip with no name".into(), driver }
}

/// (Wi-Fi, wired) chips, from `net` (normally /sys/class/net).
pub fn network_at(net: &Path, ids: &Ids) -> (Vec<Chip>, Vec<Chip>) {
    let (mut wifi, mut wired) = (Vec::new(), Vec::new());
    let Ok(rd) = fs::read_dir(net) else { return (wifi, wired) };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    dirs.sort();
    for d in dirs {
        // Bridges, tunnels and the like have no device behind them.
        if !d.join("device").exists() {
            continue;
        }
        let chip = chip_at(&d.join("device"), ids);
        let list = if d.join("phy80211").exists() || d.join("wireless").exists() { &mut wifi } else { &mut wired };
        if !list.contains(&chip) {
            list.push(chip);
        }
    }
    (wifi, wired)
}

/// Bluetooth chips, from `bt` (normally /sys/class/bluetooth).
pub fn bluetooth_at(bt: &Path, ids: &Ids) -> Vec<Chip> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(bt) else { return out };
    let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("hci") && !n.contains(':'))).collect();
    dirs.sort();
    for d in dirs {
        let chip = if d.join("device").exists() { chip_at(&d.join("device"), ids) } else { Chip { name: "Bluetooth".into(), driver: None } };
        if !out.contains(&chip) {
            out.push(chip);
        }
    }
    out
}

// ------------------------------------------------------------------ battery

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Battery {
    /// What it holds now, compared with when it was new, in percent.
    pub health: Option<u32>,
    pub cycles: Option<u32>,
    pub charge: Option<u32>,
}

/// The computer's own battery, from `dir` (normally /sys/class/power_supply).
pub fn battery_at(dir: &Path) -> Option<Battery> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| crate::policy::system_battery_at(p)).collect();
    found.sort();
    let b = found.first()?;
    let num = |f: &str| util::read_opt(&b.join(f)).and_then(|s| s.trim().parse::<u64>().ok());
    let pair = |full: &str, design: &str| num(full).zip(num(design)).filter(|(_, d)| *d > 0);
    let health = pair("energy_full", "energy_full_design").or_else(|| pair("charge_full", "charge_full_design")).map(|(f, d)| ((f * 100 + d / 2) / d).min(100) as u32);
    // Some batteries report 0 cycles because they do not count them.
    let cycles = num("cycle_count").filter(|c| *c > 0).map(|c| c as u32);
    Some(Battery { health, cycles, charge: num("capacity").map(|c| c as u32) })
}

// ------------------------------------------------------------------ drives

#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    pub path: String,
    pub model: String,
    /// NVMe, SSD, hard disk, USB, memory card.
    pub kind: &'static str,
    pub size: u64,
    pub usb: bool,
    /// The USB stick the computer was started from.
    pub stick: bool,
}

/// Drives from `lsblk -J -b -o NAME,PATH,SIZE,MODEL,TYPE,TRAN,RM,ROTA,MOUNTPOINTS`.
pub fn drives_from(lsblk_json: &str) -> Vec<Drive> {
    let Ok(v) = serde_json::from_str::<Value>(lsblk_json) else { return Vec::new() };
    let s = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let truthy = |v: &Value, k: &str| match v.get(k) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(t)) => t == "1" || t == "true",
        Some(Value::Number(n)) => n.as_i64() == Some(1),
        _ => false,
    };
    let mut out = Vec::new();
    for d in v.get("blockdevices").and_then(|x| x.as_array()).into_iter().flatten() {
        let name = s(d, "name");
        if s(d, "type") != "disk" || ["zram", "loop", "sr", "fd", "ram"].iter().any(|p| name.starts_with(p)) {
            continue;
        }
        let size = match d.get("size") {
            Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
            Some(Value::String(t)) => t.parse().unwrap_or(0),
            _ => 0,
        };
        if size == 0 {
            continue;
        }
        let tran = s(d, "tran");
        let usb = tran == "usb";
        let kind = if usb {
            "USB"
        } else if tran == "nvme" || name.starts_with("nvme") {
            "NVMe"
        } else if name.starts_with("mmcblk") {
            if truthy(d, "rm") { "memory card" } else { "built-in memory" }
        } else if tran == "virtio" || name.starts_with("vd") {
            "virtual drive"
        } else if truthy(d, "rota") {
            "hard disk"
        } else {
            "SSD"
        };
        let mounted_at = |c: &Value| c.get("mountpoints").and_then(|m| m.as_array()).is_some_and(|m| m.iter().any(|p| p.as_str().is_some_and(|p| p.starts_with("/run/archiso"))));
        let stick = mounted_at(d) || d.get("children").and_then(|c| c.as_array()).is_some_and(|c| c.iter().any(mounted_at));
        out.push(Drive { path: s(d, "path"), model: s(d, "model"), kind, size, usb, stick });
    }
    out
}

/// The UDisks drive object behind a block device, from `udisksctl info -b DEV`.
pub fn udisks_drive_of(block_info: &str) -> Option<String> {
    let v = block_info.lines().find_map(|l| l.trim().strip_prefix("Drive:"))?.trim().trim_matches('\'').to_string();
    let name = v.rsplit('/').next().unwrap_or("").to_string();
    (v.starts_with("/org/freedesktop/UDisks2/drives/") && !name.is_empty()).then_some(name)
}

/// What a drive says about its health, as UDisks keeps it (readable without
/// a password), from `udisksctl info -d DRIVE`. Nothing when UDisks has not
/// asked the drive yet.
pub fn udisks_smart(drive_info: &str) -> Smart {
    let get = |k: &str| drive_info.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_string()));
    let updated = get("SmartUpdated:").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
    if updated == 0 {
        return Smart::default();
    }
    let mut s = Smart::default();
    s.passed = match get("SmartFailing:").as_deref() {
        Some("true") => Some(false),
        Some("false") => Some(true),
        _ => None,
    };
    if let Some(n) = get("SmartNumBadSectors:").and_then(|v| v.parse::<u64>().ok()) {
        s.reallocated = Some(n);
    }
    if let Some(w) = get("SmartCriticalWarning:") {
        s.critical_warning = Some(if w.is_empty() || w == "[]" { 0 } else { 1 });
    }
    // SmartUpdated says when data was read, not whether the controller
    // reported healthy. Only the explicit empty SmartCriticalWarning array
    // is a clear NVMe health assessment:
    // https://storaged.org/doc/udisks2-api/latest/gdbus-org.freedesktop.UDisks2.NVMe.Controller.html
    s
}

/// A drive's health: read directly as administrator, through UDisks otherwise.
fn drive_health(d: &Drive) -> Option<Check> {
    if d.usb || d.stick {
        // Never asked (drivehealth::read_smart says why).
        return None;
    }
    let smart = if util::is_root() {
        drivehealth::read_smart(&d.path)
    } else {
        let block = util::run(&["udisksctl", "info", "-b", &d.path]).ok().filter(|o| o.code == 0).map(|o| o.out).unwrap_or_default();
        match udisks_drive_of(&block) {
            Some(name) => util::run(&["udisksctl", "info", "-d", &name]).ok().filter(|o| o.code == 0).map(|o| udisks_smart(&o.out)).unwrap_or_default(),
            None => Smart::default(),
        }
    };
    drivehealth::smart_check(&smart)
}

// ------------------------------------------------------------------ the kernel log

/// Firmware files the kernel asked for and did not find, from the kernel log.
/// Files that are usually missing without harm are left out: the wireless
/// regulatory database, and the newer Intel Wi-Fi files tried before the
/// one that loads.
pub fn missing_firmware(log: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let intel_loaded = log.lines().any(|l| l.contains("iwlwifi") && l.contains("loaded firmware version"));
    for line in log.lines() {
        let file = if let Some(i) = line.find("Direct firmware load for ") {
            let rest = &line[i + "Direct firmware load for ".len()..];
            rest.contains("failed").then(|| rest.split_whitespace().next().unwrap_or("").to_string())
        } else if let Some(i) = line.find("firmware: failed to load ") {
            Some(line[i + "firmware: failed to load ".len()..].split_whitespace().next().unwrap_or("").to_string())
        } else {
            None
        };
        let Some(f) = file.filter(|f| !f.is_empty()) else { continue };
        if f.starts_with("regulatory.db") || (intel_loaded && f.starts_with("iwlwifi-")) {
            continue;
        }
        if !out.contains(&f) {
            out.push(f);
        }
    }
    out
}

/// This start's kernel log, when this account may read it.
fn kernel_log() -> Option<String> {
    for argv in [&["journalctl", "-k", "-b", "-q", "-o", "cat", "--no-pager"][..], &["dmesg"][..]] {
        if let Ok(o) = util::run(argv) {
            if o.code == 0 && !o.out.trim().is_empty() {
                return Some(o.out);
            }
        }
    }
    None
}

// ------------------------------------------------------------------ everything

#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub model: String,
    pub chassis: Option<&'static str>,
    pub vendor: String,
    pub product: String,
    pub bios_vendor: String,
    pub bios_version: String,
    pub bios_date: String,
    pub uefi: bool,
    pub secure_boot: Option<bool>,
    pub tpm: bool,
    pub cpu: String,
    pub cores: Option<usize>,
    pub threads: usize,
    pub memory: u64,
    pub graphics: Vec<Chip>,
    /// Device numbers of NVIDIA cards.
    pub nvidia: Vec<u32>,
    pub vram: u64,
    pub screens: Vec<Screen>,
    pub drives: Vec<(Drive, Option<Check>)>,
    pub wifi: Vec<Chip>,
    pub wired: Vec<Chip>,
    pub bluetooth: Vec<Chip>,
    pub battery: Option<Battery>,
    pub kernel: String,
    pub build: String,
    pub from_stick: bool,
    /// None when the kernel log could not be read.
    pub missing_firmware: Option<Vec<String>>,
    /// Network and graphics chips no driver took charge of.
    pub no_driver: Vec<String>,
}

impl Facts {
    /// Read this computer. Nothing here needs a password.
    pub fn read() -> Facts {
        let sys = Path::new("/sys");
        let ids = Ids::load();
        let dmi_dir = sys.join("class/dmi/id");
        let dmi = |f: &str| util::read_opt(&dmi_dir.join(f)).map(|s| s.trim().to_string()).filter(|s| filled(s)).unwrap_or_default();
        let (cpu, cores, threads) = cpu_from(&util::read_opt(Path::new("/proc/cpuinfo")).unwrap_or_default());
        let pci = pci_devices(&sys.join("bus/pci/devices"));
        let mut graphics = Vec::new();
        let mut no_driver = Vec::new();
        for d in &pci {
            let class = d.class >> 16;
            if class == 0x03 {
                let chip = Chip { name: device_name(&ids.pci, d.vendor, d.device, true), driver: d.driver.clone() };
                if !graphics.contains(&chip) {
                    graphics.push(chip);
                }
            }
            if (class == 0x03 || class == 0x02) && d.driver.is_none() {
                no_driver.push(device_name(&ids.pci, d.vendor, d.device, class == 0x03));
            }
        }
        let nvidia = pci.iter().filter(|d| d.class >> 16 == 0x03 && d.vendor == 0x10de).map(|d| d.device).collect();
        let mut vram = 0;
        if let Ok(rd) = fs::read_dir(sys.join("class/drm")) {
            for e in rd.flatten() {
                if let Some(v) = util::read_opt(&e.path().join("device/mem_info_vram_total")).and_then(|t| t.trim().parse::<u64>().ok()) {
                    vram = vram.max(v);
                }
            }
        }
        let lsblk = util::run(&["lsblk", "-J", "-b", "-o", "NAME,PATH,SIZE,MODEL,TYPE,TRAN,RM,ROTA,MOUNTPOINTS"]).ok().filter(|o| o.code == 0).map(|o| o.out).unwrap_or_default();
        let drives = drives_from(&lsblk).into_iter().map(|d| {
            let h = drive_health(&d);
            (d, h)
        });
        let (wifi, wired) = network_at(&sys.join("class/net"), &ids);
        let r = crate::release::Release::load();
        Facts {
            model: model_from(&dmi_dir),
            chassis: util::read_opt(&dmi_dir.join("chassis_type")).and_then(|c| chassis_word(&c)),
            vendor: dmi("sys_vendor"),
            product: dmi("product_name"),
            bios_vendor: dmi("bios_vendor"),
            bios_version: dmi("bios_version"),
            bios_date: dmi("bios_date"),
            uefi: sys.join("firmware/efi").is_dir(),
            secure_boot: crate::secure::secure_boot_on(),
            tpm: crate::secure::tpm_present(),
            cpu,
            cores,
            threads,
            memory: memory_from(&util::read_opt(Path::new("/proc/meminfo")).unwrap_or_default()),
            graphics,
            nvidia,
            vram,
            screens: screens_at(&sys.join("class/drm"), &ids.pnp),
            drives: drives.collect(),
            wifi,
            wired,
            bluetooth: bluetooth_at(&sys.join("class/bluetooth"), &ids),
            battery: battery_at(&sys.join("class/power_supply")),
            kernel: util::read_opt(Path::new("/proc/sys/kernel/osrelease")).map(|s| s.trim().to_string()).unwrap_or_default(),
            build: r.title(),
            from_stick: Path::new("/run/archiso").is_dir(),
            missing_firmware: kernel_log().map(|l| missing_firmware(&l)),
            no_driver,
        }
    }
}

/// What works, and what may need attention, in plain words.
pub fn checks(f: &Facts) -> Vec<Check> {
    let mut out = Vec::new();
    if f.uefi {
        out.push(Check::good("Started in UEFI mode, as DiscoveryOS needs"));
    } else {
        out.push(Check::problem("Started in legacy (BIOS) mode", "DiscoveryOS needs UEFI mode: switch it in the computer's firmware settings, then start from the USB stick again."));
    }
    let mem = memory_words(f.memory);
    let gb = f.memory as f64 / (1u64 << 30) as f64;
    if f.memory == 0 {
        // Not known: nothing to say.
    } else if gb < 3.5 {
        out.push(Check::problem(format!("Only {mem} of memory"), "DiscoveryOS needs at least 4 GB, and runs best with 8 GB or more."));
    } else if gb < 7.0 {
        out.push(Check::note(format!("{mem} of memory"), "Enough for everyday use. Many apps at once, games and Local AI want 8 GB or more."));
    } else {
        out.push(Check::good(format!("{mem} of memory: plenty for everyday use")));
    }
    if f.threads > 0 && f.threads < 4 {
        out.push(Check::note(format!("The processor works on {} things at once", f.threads), "DiscoveryOS runs, but feels quicker with 4 or more."));
    }
    // Graphics.
    for g in &f.graphics {
        match g.driver.as_deref() {
            Some("nvidia") => out.push(Check::good(format!("{} uses NVIDIA's own driver", g.name))),
            Some("nouveau") => out.push(if f.nvidia.iter().any(|d| nvidia_is_new(*d)) {
                Check::note(format!("{} uses the open driver for now", g.name), "It works, but games are slow on it. The installer offers NVIDIA's own driver (Extras step).")
            } else {
                Check::note(format!("{} is an older NVIDIA card", g.name), "It runs on the open driver, which is fine for the desktop and video but slow for games.")
            }),
            Some(d @ ("amdgpu" | "i915" | "xe" | "radeon")) => out.push(Check::good(format!("{} works with the built-in driver ({d})", g.name))),
            Some(d) => out.push(Check::good(format!("{} works with the {d} driver", g.name))),
            None => {}
        }
    }
    for n in &f.no_driver {
        out.push(Check::problem(format!("No driver took charge of {n}"), "It may not work. A newer DiscoveryOS build often brings support; Report a bug in Ground Control sends what is needed."));
    }
    if f.graphics.is_empty() {
        out.push(Check::note("No graphics chip was found", "The screen may still work through the firmware's simple display, but slowly."));
    }
    // Network.
    match f.wifi.iter().find(|c| c.driver.is_some()) {
        Some(w) => out.push(Check::good(format!("Wi-Fi works ({})", w.name))),
        None if f.wifi.is_empty() => out.push(Check::note("No Wi-Fi was found", "A network cable or a USB Wi-Fi adapter works instead.")),
        None => {}
    }
    if !f.bluetooth.is_empty() {
        out.push(Check::good("Bluetooth works"));
    }
    if let Some(m) = &f.missing_firmware {
        if !m.is_empty() {
            let list = if m.len() > 4 { format!("{} and {} more", m[..4].join(", "), m.len() - 4) } else { m.join(", ") };
            out.push(Check::note(
                if m.len() == 1 { "1 firmware file the kernel asked for is missing".to_string() } else { format!("{} firmware files the kernel asked for are missing", m.len()) },
                format!("Often harmless (a newer version was tried first). If a part does not work, these names help: {list}"),
            ));
        }
    }
    // Drives.
    let internal: Vec<&Drive> = f.drives.iter().map(|(d, _)| d).filter(|d| !d.usb && !d.stick).collect();
    if f.from_stick && !internal.iter().any(|d| d.size >= MIN_DISK) {
        out.push(Check::problem("No drive inside the computer is big enough", "DiscoveryOS needs a drive of at least 24 GB."));
    }
    for (d, h) in &f.drives {
        if let Some(c) = h.as_ref().filter(|c| c.level != Level::Good) {
            let mut c = c.clone();
            c.title = format!("{}: {}", drive_label(d), lower_first(&c.title));
            out.push(c);
        }
    }
    if let Some(b) = &f.battery {
        match b.health {
            Some(h) if h < 50 => out.push(Check::note(format!("The battery holds {h}% of what it did when new"), "It wears out with age. A new battery brings back the hours away from the charger.")),
            Some(h) if h < 80 => out.push(Check::note(format!("The battery holds {h}% of what it did when new"), "Normal wear for a battery that has been used a while.")),
            Some(h) => out.push(Check::good(format!("The battery holds {h}% of what it did when new"))),
            None => {}
        }
    }
    if health::sleep_firmware_old(&f.vendor, &f.product, &f.bios_version) {
        out.push(Check::note("This firmware version is known to hang in sleep", "A firmware update from the maker fixes it (Ground Control \u{203a} Updates \u{203a} Firmware, once installed)."));
    }
    out.push(match f.secure_boot {
        Some(true) => Check::good("Secure Boot is on"),
        Some(false) => Check::good("Secure Boot is off (optional; DiscoveryOS can set it up with its own keys)"),
        None => Check::good("This firmware has no Secure Boot (optional)"),
    });
    out
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn drive_label(d: &Drive) -> String {
    let model = if d.model.is_empty() { "A drive".to_string() } else { d.model.clone() };
    format!("{model} ({}, {})", d.kind, util::human_size(d.size))
}

/// The one-line answer at the top.
pub fn verdict(f: &Facts, checks: &[Check]) -> String {
    let problems = checks.iter().filter(|c| c.level == Level::Problem).count();
    let notes = checks.iter().filter(|c| c.level == Level::Note).count();
    let things = |n: usize| if n == 1 { "1 thing".to_string() } else { format!("{n} things") };
    match (problems, notes, f.from_stick) {
        (0, 0, true) => "DiscoveryOS should run well on this computer.".into(),
        (0, n, true) => format!("DiscoveryOS should run well on this computer. {} worth knowing below.", things(n)),
        (p, _, true) => format!("{} to look at before installing, below.", things(p)),
        (0, 0, false) => "Everything found here works.".into(),
        (0, n, false) => format!("Everything important works. {} worth knowing below.", things(n)),
        (1, _, false) => "1 thing needs attention, below.".into(),
        (p, _, false) => format!("{p} things need attention, below."),
    }
}

/// The report as text. `colour` adds the terminal's colours to the marks.
pub fn render(f: &Facts, checks: &[Check], heading: &str, colour: bool) -> String {
    let mut t = String::new();
    t.push_str(heading);
    t.push_str("\n\n");
    t.push_str(&verdict(f, checks));
    t.push_str("\n\n");
    let mut line = |label: &str, value: String| {
        if !value.trim().is_empty() {
            t.push_str(&format!("  {label:<11} {value}\n"));
        }
    };
    let mut model = if f.model.is_empty() { "Not named by its firmware".to_string() } else { f.model.clone() };
    if let Some(c) = f.chassis {
        model.push_str(&format!(" ({c})"));
    }
    line("Computer", model);
    let mut cpu = if f.cpu.is_empty() { "Unknown".to_string() } else { f.cpu.clone() };
    match f.cores {
        Some(c) if c != f.threads && f.threads > 0 => cpu.push_str(&format!(", {c} cores, {} threads", f.threads)),
        _ if f.threads > 0 => cpu.push_str(&format!(", {} threads", f.threads)),
        _ => {}
    }
    line("Processor", cpu);
    line("Memory", if f.memory > 0 { memory_words(f.memory) } else { String::new() });
    let mut gfx: Vec<String> = f.graphics.iter().map(Chip::words).collect();
    if f.vram > 0 && !gfx.is_empty() {
        let last = gfx.len() - 1;
        gfx[last].push_str(&format!(", {} of its own memory", memory_words(f.vram)));
    }
    line("Graphics", if gfx.is_empty() { "None found".into() } else { gfx.join("; ") });
    for (i, s) in f.screens.iter().enumerate() {
        line(if i == 0 { "Screens" } else { "" }, s.words());
    }
    if f.drives.is_empty() {
        line("Drives", "None found".into());
    }
    for (i, (d, h)) in f.drives.iter().enumerate() {
        let state = if d.stick {
            "the USB stick this computer started from".to_string()
        } else if d.usb {
            "on USB, health not asked".to_string()
        } else {
            match h {
                Some(c) if c.level == Level::Good => "healthy".to_string(),
                Some(_) => "see below".to_string(),
                None => "health not reported".to_string(),
            }
        };
        line(if i == 0 { "Drives" } else { "" }, format!("{}: {state}", drive_label(d)));
    }
    line("Wi-Fi", if f.wifi.is_empty() { "None found".into() } else { f.wifi.iter().map(Chip::words).collect::<Vec<_>>().join("; ") });
    line("Bluetooth", if f.bluetooth.is_empty() { "None found".into() } else { f.bluetooth.iter().map(Chip::words).collect::<Vec<_>>().join("; ") });
    if !f.wired.is_empty() {
        line("Network", f.wired.iter().map(Chip::words).collect::<Vec<_>>().join("; "));
    }
    match &f.battery {
        Some(b) => {
            let mut s = match b.health {
                Some(h) => format!("{h}% of its original capacity"),
                None => "present".to_string(),
            };
            if let Some(c) = b.cycles {
                s.push_str(&format!(", {c} charge cycles"));
            }
            if let Some(c) = b.charge {
                s.push_str(&format!(", {c}% charged now"));
            }
            line("Battery", s);
        }
        None => line("Battery", "None (runs on mains power)".into()),
    }
    let mut fw = [f.bios_vendor.as_str(), f.bios_version.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ");
    if !f.bios_date.is_empty() {
        fw.push_str(&format!(" ({})", f.bios_date));
    }
    let mut boot = vec![if f.uefi { "UEFI" } else { "legacy BIOS mode" }.to_string()];
    boot.push(match f.secure_boot {
        Some(true) => "Secure Boot on".into(),
        Some(false) => "Secure Boot off".into(),
        None => "no Secure Boot".into(),
    });
    if f.tpm {
        boot.push("security chip (TPM 2.0)".into());
    }
    line("Firmware", if fw.is_empty() { boot.join(", ") } else { format!("{fw}; {}", boot.join(", ")) });
    line("System", format!("DiscoveryOS {}, kernel {}{}", f.build, f.kernel, if f.from_stick { ", running from the USB stick" } else { "" }));
    t.push_str("\nWhat works, and what may need attention:\n");
    for c in checks {
        t.push_str(&format!("  {} {}\n", health::mark(c.level, colour), c.title));
        if c.level != Level::Good && !c.detail.is_empty() {
            t.push_str(&format!("       {}\n", c.detail));
        }
    }
    if f.missing_firmware.is_none() {
        t.push_str("\n(The kernel's messages could not be read from this account, so missing firmware is not listed.)\n");
    }
    t
}

// ------------------------------------------------------------------ saving

/// The name of report number `n`.
pub fn file_name(n: u32) -> String {
    format!("discovery-hardware-{n:02}.txt")
}

/// The next free number in the reports folder.
pub fn next_number(dir: &Path) -> u32 {
    let Ok(rd) = fs::read_dir(dir) else { return 1 };
    rd.flatten()
        .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("discovery-hardware-")?.strip_suffix(".txt")?.parse::<u32>().ok()))
        .max()
        .unwrap_or(0)
        + 1
}

/// What identifies the person, for cleaning. The USB stick's own account
/// and computer names are the same on every stick and say nothing about
/// anyone; replacing them would only garble words of the report.
pub fn private_for(home: &Path) -> Private {
    let mut p = Private::find(home);
    if Path::new("/run/archiso").is_dir() {
        if p.user == "live" {
            p.user.clear();
        }
        if p.host == "discovery" {
            p.host.clear();
        }
    }
    p
}

pub struct Made {
    pub path: PathBuf,
    /// The report as saved.
    pub text: String,
    /// The same with the terminal's colours.
    pub coloured: String,
}

/// Read this computer, clean the text, and save it in Downloads/discovery-reports.
pub fn make(home: &Path) -> Result<Made> {
    let f = Facts::read();
    let c = checks(&f);
    let p = private_for(home);
    let when = util::fmt_time(util::now_unix(), "%Y-%m-%d %H:%M", true);
    let (path, (text, coloured)) = save(home, |n| {
        let heading = format!("Hardware report {n:02} \u{b7} {when}");
        (bug::clean(&render(&f, &c, &heading, false), &p), bug::clean(&render(&f, &c, &heading, true), &p))
    })?;
    Ok(Made { path, text, coloured })
}

/// Save report number n (the next free one) in `home`'s reports folder;
/// `texts` gives it as saved, and anything else to hand back.
///
/// Run with sudo, the folder and the file are made with the rights of the
/// home folder's owner (5.84, like every other file root leaves in a home):
/// they belong to the person by themselves, and a link left in Downloads
/// cannot lead root into a file only root may change. (Until this review
/// they were written as root and handed over with chown afterwards.)
fn save<T>(home: &Path, texts: impl FnOnce(u32) -> (String, T)) -> Result<(PathBuf, (String, T))> {
    let _as = if util::is_root() {
        let (uid, gid) = util::folder_owner(home).ok_or_else(|| util::Error(format!("{} may be changed by anyone, so the report is not saved there", home.display())))?;
        Some(util::AsUser::enter(uid, gid)?)
    } else {
        None
    };
    let dir = bug::reports_dir(home);
    fs::create_dir_all(&dir)?;
    let n = next_number(&dir);
    let (text, more) = texts(n);
    let path = dir.join(file_name(n));
    util::write_atomic(&path, text.as_bytes(), 0o644)?;
    Ok((path, (text, more)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("discovery-hw-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn put(dir: &Path, files: &[(&str, &str)]) {
        fs::create_dir_all(dir).unwrap();
        for (n, v) in files {
            fs::write(dir.join(n), v).unwrap();
        }
    }

    const PCI_IDS: &str = "# comment\n1002  Advanced Micro Devices, Inc. [AMD/ATI]\n\t15bf  Phoenix1\n\t744c  Navi 31 [Radeon RX 7900 XT/7900 XTX/7900 GRE/7900M]\n\t\t1002 0e3b  Radeon RX 7900 XTX\n10de  NVIDIA Corporation\n\t2684  AD102 [GeForce RTX 4090]\n14c3  MEDIATEK Corp.\n\t0616  MT7922 802.11ax PCI Express Wireless Network Adapter\n1d6a  Aquantia Corp.\n\t07b1  AQC107 NBase-T/IEEE 802.3an Ethernet Controller [AQtion]\nC 00  Unclassified device\n";

    #[test]
    fn names_from_the_tables() {
        assert_eq!(ids_lookup(PCI_IDS, 0x1002, 0x15bf), (Some("Advanced Micro Devices, Inc. [AMD/ATI]".into()), Some("Phoenix1".into())));
        assert_eq!(device_name(PCI_IDS, 0x1002, 0x744c, true), "AMD Radeon RX 7900 XT/7900 XTX/7900 GRE/7900M");
        assert_eq!(device_name(PCI_IDS, 0x10de, 0x2684, true), "NVIDIA GeForce RTX 4090");
        assert_eq!(device_name(PCI_IDS, 0x14c3, 0x0616, false), "MediaTek MT7922 802.11ax PCI Express Wireless Network Adapter");
        assert_eq!(device_name(PCI_IDS, 0x1d6a, 0x07b1, false), "Aquantia AQC107 NBase-T/IEEE 802.3an Ethernet Controller [AQtion]");
        // Not listed, or no table at all.
        assert_eq!(device_name(PCI_IDS, 0x10de, 0x9999, true), "NVIDIA device 9999");
        assert_eq!(device_name("", 0x1234, 0x1111, true), "QEMU device 1111");
        assert_eq!(device_name("", 0xabcd, 0x0001, false), "maker abcd device 0001");
        // A device number of another maker is not mistaken for this one's.
        assert_eq!(ids_lookup(PCI_IDS, 0x10de, 0x15bf).1, None);
    }

    #[test]
    fn computer_processor_and_memory() {
        let d = tmp("dmi");
        put(&d, &[("sys_vendor", "Framework\n"), ("product_name", "Laptop 13 (AMD Ryzen 7040Series)\n"), ("chassis_type", "10\n")]);
        assert_eq!(model_from(&d), "Framework Laptop 13 (AMD Ryzen 7040Series)");
        put(&d, &[("sys_vendor", "LENOVO\n"), ("product_name", "21CB00B9US\n"), ("product_version", "ThinkPad X1 Carbon Gen 10\n")]);
        assert_eq!(model_from(&d), "Lenovo ThinkPad X1 Carbon Gen 10");
        put(&d, &[("sys_vendor", "To Be Filled By O.E.M.\n"), ("product_name", "To Be Filled By O.E.M.\n"), ("product_version", "x\n"), ("board_vendor", "ASRock\n"), ("board_name", "B650M Pro RS\n")]);
        assert_eq!(model_from(&d), "ASRock B650M Pro RS (motherboard)");
        put(&d, &[("sys_vendor", "Dell Inc.\n"), ("product_name", "Dell Inc. XPS 13 9310\n"), ("board_name", "\n")]);
        assert_eq!(model_from(&d), "Dell Inc. XPS 13 9310");
        assert_eq!(chassis_word("10\n"), Some("laptop"));
        assert_eq!(chassis_word("3"), Some("desktop"));
        assert_eq!(chassis_word("31"), Some("convertible laptop"));
        assert_eq!(chassis_word("2"), None);
        assert_eq!(chassis_word("x"), None);

        let cpu = "processor\t: 0\nmodel name\t: AMD Ryzen 7 7840U w/ Radeon  780M Graphics\nphysical id\t: 0\ncore id\t\t: 0\n\nprocessor\t: 1\nmodel name\t: AMD Ryzen 7 7840U w/ Radeon  780M Graphics\nphysical id\t: 0\ncore id\t\t: 0\n\nprocessor\t: 2\nphysical id\t: 0\ncore id\t\t: 1\n\nprocessor\t: 3\nphysical id\t: 0\ncore id\t\t: 1\n";
        assert_eq!(cpu_from(cpu), ("AMD Ryzen 7 7840U w/ Radeon 780M Graphics".into(), Some(2), 4));
        assert_eq!(cpu_from("processor : 0\nprocessor : 1\n"), (String::new(), None, 2));

        assert_eq!(memory_from("MemTotal:       32301234 kB\nMemFree: 1 kB\n"), 32301234 * 1024);
        assert_eq!(memory_from(""), 0);
        assert_eq!(memory_words(32301234 * 1024), "32 GB");
        assert_eq!(memory_words(15_900_000 * 1024), "16 GB");
        assert_eq!(memory_words(7_800_000 * 1024), "8 GB");
        assert_eq!(memory_words(3_900_000 * 1024), "4 GB");
        assert_eq!(memory_words(0), "unknown");
    }

    fn edid(name: Option<&str>, serial: Option<&str>) -> Vec<u8> {
        let mut b = vec![0u8; 128];
        b[..8].copy_from_slice(&[0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        // "DEL": D=4, E=5, L=12.
        let id: u16 = (4 << 10) | (5 << 5) | 12;
        b[8..10].copy_from_slice(&id.to_be_bytes());
        b[21] = 60;
        b[22] = 34;
        // First detailed timing: 3840x2160.
        b[54] = 0x08;
        b[55] = 0xe8;
        b[56] = (3840 & 0xff) as u8;
        b[58] = ((3840 >> 8) as u8) << 4;
        b[59] = (2160 & 0xff) as u8;
        b[61] = ((2160 >> 8) as u8) << 4;
        let mut desc = |at: usize, tag: u8, s: &str| {
            b[at + 3] = tag;
            let mut t: Vec<u8> = s.bytes().collect();
            t.push(0x0a);
            t.resize(13, 0x20);
            b[at + 5..at + 18].copy_from_slice(&t);
        };
        if let Some(s) = serial {
            desc(72, 0xff, s);
        }
        if let Some(n) = name {
            desc(90, 0xfc, n);
        }
        b
    }

    #[test]
    fn screens() {
        let e = parse_edid(&edid(Some("DELL U2720Q"), Some("ABC123SERIAL"))).unwrap();
        assert_eq!(e, Edid { maker: "DEL".into(), name: "DELL U2720Q".into(), size_cm: Some((60, 34)), native: Some((3840, 2160)) });
        assert!(parse_edid(&[0u8; 128]).is_none());
        assert!(parse_edid(&[0u8; 10]).is_none());

        let drm = tmp("drm");
        put(&drm.join("card1-DP-1"), &[("status", "connected\n"), ("modes", "3840x2160\n2560x1440\n")]);
        fs::write(drm.join("card1-DP-1/edid"), edid(Some("U2720Q"), Some("ABC123SERIAL"))).unwrap();
        put(&drm.join("card1-eDP-1"), &[("status", "connected\n"), ("modes", "2256x1504\n")]);
        fs::write(drm.join("card1-eDP-1/edid"), edid(None, None)).unwrap();
        put(&drm.join("card1-HDMI-A-1"), &[("status", "disconnected\n")]);
        put(&drm.join("card1"), &[("dev", "226:1\n")]);
        let s = screens_at(&drm, "DEL\tDell Inc.\nBOE\tBOE\n");
        assert_eq!(s.len(), 2);
        assert!(s[0].builtin);
        assert_eq!(s[0].words(), "Built-in screen, 27.2\", 2256x1504");
        assert_eq!(s[1].words(), "Dell U2720Q, 27.2\", 3840x2160");
        let all = s.iter().map(Screen::words).collect::<String>();
        assert!(!all.contains("SERIAL"), "{all}");
    }

    #[test]
    fn chips_and_drivers() {
        let root = tmp("chips");
        // A PCI Wi-Fi card with its driver, and a wired socket without one.
        let pci = root.join("devices/pci0000:00/0000:01:00.0");
        put(&pci, &[("vendor", "0x14c3\n"), ("device", "0x0616\n"), ("class", "0x028000\n")]);
        put(&root.join("bus/pci/drivers/mt7921e"), &[]);
        symlink(root.join("bus/pci"), pci.join("subsystem")).unwrap();
        symlink(root.join("bus/pci/drivers/mt7921e"), pci.join("driver")).unwrap();
        let eth = root.join("devices/pci0000:00/0000:02:00.0");
        put(&eth, &[("vendor", "0x1d6a\n"), ("device", "0x07b1\n"), ("class", "0x020000\n")]);
        symlink(root.join("bus/pci"), eth.join("subsystem")).unwrap();
        // A Bluetooth chip on USB: the interface, inside its USB device.
        let usb = root.join("devices/usb1/1-4");
        put(&usb, &[("idVendor", "0e8d\n"), ("idProduct", "0616\n")]);
        let intf = usb.join("1-4:1.0");
        put(&intf, &[]);
        put(&root.join("bus/usb/drivers/btusb"), &[]);
        symlink(root.join("bus/usb/drivers/btusb"), intf.join("driver")).unwrap();

        let net = root.join("class/net");
        put(&net.join("wlan0/phy80211"), &[]);
        symlink(&pci, net.join("wlan0/device")).unwrap();
        put(&net.join("enp2s0"), &[]);
        symlink(&eth, net.join("enp2s0/device")).unwrap();
        put(&net.join("lo"), &[]);
        put(&net.join("virbr0"), &[]);
        let bt = root.join("class/bluetooth");
        put(&bt.join("hci0"), &[]);
        symlink(&intf, bt.join("hci0/device")).unwrap();
        put(&bt.join("hci0:1"), &[]);

        let ids = Ids { pci: PCI_IDS.into(), usb: "0e8d  MediaTek Inc.\n\t0616  Wireless_Device\n".into(), pnp: String::new() };
        let (wifi, wired) = network_at(&net, &ids);
        assert_eq!(wifi, vec![Chip { name: "MediaTek MT7922 802.11ax PCI Express Wireless Network Adapter".into(), driver: Some("mt7921e".into()) }]);
        assert_eq!(wired.len(), 1);
        assert_eq!(wired[0].driver, None);
        assert!(wired[0].words().ends_with("(no driver)"));
        assert_eq!(bluetooth_at(&bt, &ids), vec![Chip { name: "MediaTek Wireless_Device".into(), driver: Some("btusb".into()) }]);
    }

    #[test]
    fn graphics_from_pci_folders() {
        let root = tmp("pci");
        let t = root.join("devices");
        for (name, class, vendor, device) in [("0000:01:00.0", "0x030000", "0x10de", "0x2684"), ("0000:00:02.0", "0x030000", "0x8086", "0x46a6"), ("0000:00:1f.3", "0x040300", "0x8086", "0x51c8")] {
            put(&t.join(name), &[("class", class), ("vendor", vendor), ("device", device)]);
        }
        put(&root.join("drivers/i915"), &[]);
        symlink(root.join("drivers/i915"), t.join("0000:00:02.0/driver")).unwrap();
        assert_eq!(graphics_at(&t), vec![(0x10de, 0x2684), (0x8086, 0x46a6)]);
        let all = pci_devices(&t);
        assert_eq!(all.len(), 3);
        assert_eq!(all.iter().find(|d| d.vendor == 0x8086 && d.class >> 16 == 3).unwrap().driver.as_deref(), Some("i915"));
        assert!(nvidia_is_new(0x2684) && !nvidia_is_new(0x1c03));
    }

    #[test]
    fn battery() {
        let t = tmp("bat");
        put(&t.join("BAT1"), &[("type", "Battery\n"), ("energy_full", "44000000\n"), ("energy_full_design", "55000000\n"), ("cycle_count", "212\n"), ("capacity", "71\n"), ("serial_number", "SECRET1\n")]);
        put(&t.join("hidpp_battery_0"), &[("type", "Battery\n"), ("scope", "Device\n"), ("capacity", "10\n")]);
        put(&t.join("ACAD"), &[("type", "Mains\n"), ("online", "1\n")]);
        assert_eq!(battery_at(&t), Some(Battery { health: Some(80), cycles: Some(212), charge: Some(71) }));
        // Charge in place of energy; no cycle count kept.
        put(&t.join("BAT1"), &[("energy_full", ""), ("charge_full", "3000000\n"), ("charge_full_design", "5000000\n"), ("cycle_count", "0\n")]);
        let _ = fs::remove_file(t.join("BAT1/energy_full"));
        assert_eq!(battery_at(&t), Some(Battery { health: Some(60), cycles: None, charge: Some(71) }));
        let none = tmp("nobat");
        put(&none.join("ACAD"), &[("type", "Mains\n")]);
        assert_eq!(battery_at(&none), None);
    }

    #[test]
    fn udisks_timestamp_is_not_a_health_assessment() {
        let status = "  org.freedesktop.UDisks2.NVMe.Controller:\n    SmartUpdated:               1765700000\n";
        assert!(drivehealth::smart_check(&udisks_smart(status)).is_none());
        let unknown = "  org.freedesktop.UDisks2.Drive.Ata:\n    SmartFailing:               unknown\n    SmartUpdated:               1765700000\n";
        assert!(drivehealth::smart_check(&udisks_smart(unknown)).is_none());
    }

    #[test]
    fn drives_and_their_health() {
        let json = r#"{"blockdevices":[
          {"name":"sda","path":"/dev/sda","size":31914983424,"model":"Ultra Fit","type":"disk","tran":"usb","rm":true,"rota":false,"mountpoints":[null],
            "children":[{"name":"sda1","path":"/dev/sda1","size":3000000000,"type":"part","mountpoints":["/run/archiso/bootmnt"]}]},
          {"name":"nvme0n1","path":"/dev/nvme0n1","size":1000204886016,"model":"WD_BLACK SN850X 1000GB","type":"disk","tran":"nvme","rm":false,"rota":false,"mountpoints":[null]},
          {"name":"sdb","path":"/dev/sdb","size":4000787030016,"model":"WDC WD4005FZBX","type":"disk","tran":"sata","rm":false,"rota":true,"mountpoints":[null]},
          {"name":"loop0","path":"/dev/loop0","size":900000000,"model":null,"type":"loop","tran":null,"rm":false,"rota":false,"mountpoints":["/run/archiso/airootfs"]},
          {"name":"zram0","path":"/dev/zram0","size":4000000000,"model":null,"type":"disk","tran":null,"rm":false,"rota":false,"mountpoints":["[SWAP]"]}
        ]}"#;
        let d = drives_from(json);
        assert_eq!(d.len(), 3);
        assert!(d[0].stick && d[0].usb && d[0].kind == "USB");
        assert_eq!((d[1].kind, d[1].stick), ("NVMe", false));
        assert_eq!(d[2].kind, "hard disk");
        assert!(drives_from("not json").is_empty());

        let block = "/org/freedesktop/UDisks2/block_devices/nvme0n1:\n  org.freedesktop.UDisks2.Block:\n    Device:                     /dev/nvme0n1\n    Drive:                      '/org/freedesktop/UDisks2/drives/WD_BLACK_SN850X_1000GB_22XXXX'\n";
        assert_eq!(udisks_drive_of(block).as_deref(), Some("WD_BLACK_SN850X_1000GB_22XXXX"));
        assert_eq!(udisks_drive_of("    Drive:                      '/'\n"), None);
        let ata = "  org.freedesktop.UDisks2.Drive.Ata:\n    SmartEnabled:               true\n    SmartFailing:               false\n    SmartNumBadSectors:         0\n    SmartUpdated:               1765700000\n";
        let s = udisks_smart(ata);
        assert_eq!((s.passed, s.reallocated), (Some(true), Some(0)));
        assert_eq!(drivehealth::smart_check(&s).unwrap().level, Level::Good);
        let failing = ata.replace("SmartFailing:               false", "SmartFailing:               true");
        assert_eq!(drivehealth::smart_check(&udisks_smart(&failing)).unwrap().level, Level::Problem);
        let nvme = "  org.freedesktop.UDisks2.NVMe.Controller:\n    SmartCriticalWarning:       \n    SmartPowerOnHours:          1200\n    SmartUpdated:               1765700000\n";
        assert_eq!(drivehealth::smart_check(&udisks_smart(nvme)).unwrap().level, Level::Good);
        let warn = nvme.replace("SmartCriticalWarning:       ", "SmartCriticalWarning:       spare");
        assert_eq!(drivehealth::smart_check(&udisks_smart(&warn)).unwrap().level, Level::Problem);
        // Never read yet: nothing is claimed.
        assert!(!udisks_smart(&ata.replace("1765700000", "0")).knows_anything());
    }

    #[test]
    fn firmware_from_the_kernel_log() {
        let log = "cfg80211: loading regulatory.db\nfirmware: failed to load regulatory.db (-2)\n\
                   iwlwifi 0000:00:14.3: Direct firmware load for iwlwifi-so-a0-gf-a0-89.ucode failed with error -2\n\
                   iwlwifi 0000:00:14.3: loaded firmware version 86.fb5c9aeb.0 so-a0-gf-a0-86.ucode op_mode iwlmvm\n\
                   amdgpu 0000:c1:00.0: Direct firmware load for amdgpu/psp_14_0_1_toc.bin failed with error -2\n\
                   amdgpu 0000:c1:00.0: Direct firmware load for amdgpu/psp_14_0_1_toc.bin failed with error -2\n\
                   Bluetooth: hci0: Direct firmware load for mediatek/BT_RAM_CODE_MT7922_1_1_hdr.bin failed with error -2\n";
        assert_eq!(missing_firmware(log), vec!["amdgpu/psp_14_0_1_toc.bin".to_string(), "mediatek/BT_RAM_CODE_MT7922_1_1_hdr.bin".to_string()]);
        // Intel Wi-Fi that never loaded at all is worth saying.
        assert_eq!(missing_firmware("iwlwifi 0000:00:14.3: Direct firmware load for iwlwifi-ty-a0-gf-a0-83.ucode failed with error -2\n"), vec!["iwlwifi-ty-a0-gf-a0-83.ucode".to_string()]);
        assert!(missing_firmware("all fine\n").is_empty());
    }

    fn laptop() -> Facts {
        Facts {
            model: "Framework Laptop 13 (AMD Ryzen 7040Series)".into(),
            chassis: Some("laptop"),
            vendor: "Framework".into(),
            product: "Laptop 13 (AMD Ryzen 7040Series)".into(),
            bios_vendor: "INSYDE Corp.".into(),
            bios_version: "03.05".into(),
            bios_date: "03/29/2024".into(),
            uefi: true,
            secure_boot: Some(false),
            tpm: true,
            cpu: "AMD Ryzen 7 7840U w/ Radeon 780M Graphics".into(),
            cores: Some(8),
            threads: 16,
            memory: 32_000_000 * 1024,
            graphics: vec![Chip { name: "AMD Phoenix1".into(), driver: Some("amdgpu".into()) }],
            screens: vec![Screen { builtin: true, name: String::new(), inches: Some(13.5), resolution: Some("2256x1504".into()) }],
            drives: vec![
                (Drive { path: "/dev/sda".into(), model: "Ultra Fit".into(), kind: "USB", size: 31_914_983_424, usb: true, stick: true }, None),
                (Drive { path: "/dev/nvme0n1".into(), model: "WD_BLACK SN850X 1000GB".into(), kind: "NVMe", size: 1_000_204_886_016, usb: false, stick: false }, Some(Check::good("The drive reports that it is healthy"))),
            ],
            wifi: vec![Chip { name: "MediaTek MT7922".into(), driver: Some("mt7921e".into()) }],
            bluetooth: vec![Chip { name: "MediaTek Wireless_Device".into(), driver: Some("btusb".into()) }],
            battery: Some(Battery { health: Some(91), cycles: Some(120), charge: Some(80) }),
            kernel: "6.17.9-arch1-1".into(),
            build: "5.99".into(),
            from_stick: true,
            missing_firmware: Some(vec![]),
            ..Default::default()
        }
    }

    #[test]
    fn a_laptop_that_will_run_well() {
        let f = laptop();
        let c = checks(&f);
        assert!(c.iter().all(|c| c.level == Level::Good), "{c:?}");
        let t = render(&f, &c, "Hardware report 01", false);
        assert!(t.starts_with("Hardware report 01\n\nDiscoveryOS should run well on this computer.\n"), "{t}");
        assert!(t.contains("  Computer    Framework Laptop 13 (AMD Ryzen 7040Series) (laptop)\n"), "{t}");
        assert!(t.contains("  Processor   AMD Ryzen 7 7840U w/ Radeon 780M Graphics, 8 cores, 16 threads\n"), "{t}");
        assert!(t.contains("  Memory      32 GB\n"), "{t}");
        assert!(t.contains("WD_BLACK SN850X 1000GB (NVMe, 1 TB): healthy"), "{t}");
        assert!(t.contains("Ultra Fit (USB, 32 GB): the USB stick this computer started from"), "{t}");
        assert!(t.contains("  Battery     91% of its original capacity, 120 charge cycles, 80% charged now\n"), "{t}");
        assert!(t.contains("INSYDE Corp. 03.05 (03/29/2024); UEFI, Secure Boot off, security chip (TPM 2.0)"), "{t}");
        assert!(t.contains("  ok   Wi-Fi works (MediaTek MT7922)\n"), "{t}");
        assert!(!t.contains('\x1b'));
        assert!(render(&f, &c, "x", true).contains("\x1b[32m"));
    }

    #[test]
    fn things_that_need_attention() {
        let mut f = laptop();
        f.uefi = false;
        f.memory = 3_900_000 * 1024;
        f.graphics = vec![Chip { name: "NVIDIA GeForce RTX 4090".into(), driver: Some("nouveau".into()) }];
        f.nvidia = vec![0x2684];
        f.wifi = vec![Chip { name: "Realtek device b852".into(), driver: None }];
        f.no_driver = vec!["Realtek device b852".into()];
        f.drives[1].1 = Some(Check::problem("The drive reports that it is failing", "Copy what matters."));
        f.battery = Some(Battery { health: Some(45), cycles: None, charge: None });
        f.missing_firmware = Some(vec!["rtw89/rtw8852b_fw.bin".into()]);
        let c = checks(&f);
        let titles: Vec<&str> = c.iter().map(|c| c.title.as_str()).collect();
        assert!(titles.contains(&"Started in legacy (BIOS) mode"), "{titles:?}");
        assert!(titles.contains(&"4 GB of memory"), "{titles:?}");
        assert!(titles.contains(&"NVIDIA GeForce RTX 4090 uses the open driver for now"), "{titles:?}");
        assert!(titles.contains(&"No driver took charge of Realtek device b852"), "{titles:?}");
        assert!(titles.contains(&"WD_BLACK SN850X 1000GB (NVMe, 1 TB): the drive reports that it is failing"), "{titles:?}");
        assert!(titles.contains(&"1 firmware file the kernel asked for is missing"), "{titles:?}");
        assert!(titles.contains(&"The battery holds 45% of what it did when new"), "{titles:?}");
        assert!(!titles.iter().any(|t| t.starts_with("Wi-Fi works")));
        let t = render(&f, &c, "Hardware report 02", false);
        assert!(t.contains("3 things to look at before installing, below."), "{t}");
        assert!(t.contains("Realtek device b852 (no driver)"), "{t}");
        assert!(t.contains("  FIX  Started in legacy (BIOS) mode\n       DiscoveryOS needs UEFI mode"), "{t}");
        // Installed, not on the stick: no drive-size line, other words.
        f.from_stick = false;
        f.uefi = true;
        let c = checks(&f);
        assert!(verdict(&f, &c).ends_with("need attention, below."));
        // No kernel log: said once, plainly.
        f.missing_firmware = None;
        assert!(render(&f, &c, "x", false).contains("could not be read from this account"));
    }

    #[test]
    fn no_internal_drive_big_enough() {
        let mut f = laptop();
        f.drives.truncate(1);
        let c = checks(&f);
        assert!(c.iter().any(|c| c.level == Level::Problem && c.title == "No drive inside the computer is big enough"));
    }

    #[test]
    fn cleaned_before_it_is_shown() {
        let mut f = laptop();
        f.model = "alex-computer special edition".into();
        f.wifi[0].name = "Chip aa:bb:cc:dd:ee:ff".into();
        let p = Private { user: "alex".into(), home: "/home/alex".into(), host: "alex-computer".into(), wifi: vec![], serials: vec!["FRAN1234SERIAL".into()] };
        f.bios_version = "FRAN1234SERIAL".into();
        let t = bug::clean(&render(&f, &checks(&f), "Hardware report 01", false), &p);
        assert!(!t.contains("alex") && !t.contains("aa:bb") && !t.contains("FRAN1234"), "{t}");
        assert!(t.contains("[computer] special edition") && t.contains("[mac]") && t.contains("[serial]"), "{t}");
        // The command's own words survive on the USB stick.
        let stick = Private { user: String::new(), host: String::new(), ..p };
        assert!(bug::clean("discovery report", &stick).contains("discovery report"));
    }

    /// 'sudo discovery report': what is saved belongs to the person, and
    /// root does not follow a link they left where the reports go.
    #[test]
    fn saved_with_the_owners_rights() {
        use std::os::unix::fs::MetadataExt;
        let home = tmp("owner");
        let (path, (text, _)) = save(&home, |n| (format!("report {n}"), ())).unwrap();
        assert_eq!(path, bug::reports_dir(&home).join(file_name(1)));
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        if !util::is_root() {
            return;
        }
        // Someone else's home (as root's own tests can make one).
        let home = tmp("owner-other");
        let chown = |p: &Path, id: u32| std::os::unix::fs::chown(p, Some(id), Some(id)).unwrap();
        chown(&home, 54321);
        let (path, _) = save(&home, |n| (format!("report {n}"), ())).unwrap();
        for p in [path.as_path(), path.parent().unwrap(), path.parent().unwrap().parent().unwrap()] {
            assert_eq!(fs::metadata(p).unwrap().uid(), 54321, "{}", p.display());
        }
        // The reports folder replaced by a link into a folder of root's: refused, nothing written there.
        let roots = tmp("owner-roots");
        fs::set_permissions(&roots, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let reports = bug::reports_dir(&home);
        fs::remove_dir_all(&reports).unwrap();
        symlink(&roots, &reports).unwrap();
        std::os::unix::fs::lchown(&reports, Some(54321), Some(54321)).unwrap();
        assert!(save(&home, |n| (format!("report {n}"), ())).is_err());
        assert_eq!(fs::read_dir(&roots).unwrap().count(), 0);
    }

    #[test]
    fn numbers_the_files() {
        let d = tmp("numbers");
        assert_eq!(next_number(&d), 1);
        fs::write(d.join(file_name(1)), "").unwrap();
        fs::write(d.join(file_name(7)), "").unwrap();
        fs::write(d.join("discovery-bug-09.md"), "").unwrap();
        assert_eq!(next_number(&d), 8);
        assert_eq!(file_name(8), "discovery-hardware-08.txt");
        assert_eq!(next_number(&d.join("missing")), 1);
    }
}
