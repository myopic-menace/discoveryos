//! The health check in plain words. `discovery doctor` works out each line;
//! a system service saves the result where Ground Control can read it
//! without a password.

use crate::layout::Layout;
use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// All good (green).
    Good,
    /// Worth knowing, nothing is broken (amber).
    Note,
    /// Needs attention (red).
    Problem,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Check {
    pub level: Level,
    /// One plain sentence: "Updates are working".
    pub title: String,
    /// What it means, or what to do. May be empty.
    #[serde(default)]
    pub detail: String,
    /// A fix that `discovery fix NAME` can apply, when there is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

impl Check {
    pub fn good(title: impl Into<String>) -> Check {
        Check { level: Level::Good, title: title.into(), detail: String::new(), fix: None }
    }
    pub fn note(title: impl Into<String>, detail: impl Into<String>) -> Check {
        Check { level: Level::Note, title: title.into(), detail: detail.into(), fix: None }
    }
    pub fn problem(title: impl Into<String>, detail: impl Into<String>) -> Check {
        Check { level: Level::Problem, title: title.into(), detail: detail.into(), fix: None }
    }
    pub fn with_fix(mut self, name: &str) -> Check {
        self.fix = Some(name.to_string());
        self
    }
    /// Good or problem depending on `ok`.
    pub fn either(ok: bool, good: impl Into<String>, bad: impl Into<String>, detail: impl Into<String>) -> Check {
        if ok { Check::good(good) } else { Check::problem(bad, detail) }
    }
}

/// The line about earlier copies of your files (file history).
///
/// Nothing new for two days counts as a problem only with a cause in sight:
/// the drive is short of room (copies stop then), or the last hourly try did
/// not work. Before 5.53 the age alone did, so a computer that had been off
/// or asleep over a weekend showed a red line whenever the health check ran
/// in the few minutes before the first hourly copy caught up.
///
/// On a new computer none is there yet, and that is no cause for a mark on
/// the first day (5.177): `up` is how long it has been on, in seconds.
pub fn history_check(snaps: usize, newest: i64, now: i64, scheduled: bool, short_of_room: bool, last_try_failed: bool, up: u64) -> Check {
    let stale = snaps > 0 && now - newest > 2 * 86_400 && scheduled;
    if stale && short_of_room {
        Check::problem(
            format!("No new earlier copy of your files since {}", util::fmt_time(newest, "%A %-d %B", true)),
            "File history stops taking copies when the drive is nearly full. Free some room and it carries on by itself.",
        )
    } else if stale && last_try_failed {
        Check::problem(
            format!("No new earlier copy of your files since {}", util::fmt_time(newest, "%A %-d %B", true)),
            "The hourly copy did not work the last time it was tried. Restarting usually fixes this; if it comes back, Report a bug in Ground Control sends what is needed.",
        )
    } else if snaps > 0 {
        Check::good(format!("Earlier copies of your files are kept ({snaps} so far, the newest from {})", util::fmt_time(newest, "%a %-d %b, %H:%M", true)))
    } else if up < 2 * 3600 && scheduled && !last_try_failed {
        Check::good("The first copy of your files is taken within the hour")
    } else {
        Check::note("No earlier copies of your files yet", "One is taken every hour while the computer is on.")
    }
}

/// How long the computer has been on, in seconds.
pub fn up_for() -> u64 {
    util::read_opt(std::path::Path::new("/proc/uptime")).and_then(|u| u.split('.').next()?.trim().parse().ok()).unwrap_or(u64::MAX)
}

/// The line about room on the system drive. A problem when updates can no
/// longer run (they need 5 GB) or the drive is nearly full; a note from the
/// point where the "getting full" notice is shown (`space::level`); fine
/// otherwise. Before 5.53 anything under 10 GB was a problem, also on a
/// small drive where that is a normal amount and no notice had been shown.
pub fn room_check(free: u64, total: u64) -> Check {
    let left = util::human_size(free);
    let how = "Updates need 5 GB of room. 'discovery space free' clears old versions, downloaded packages and old logs (Fix a problem has the same button).";
    let level = crate::space::level(free, total);
    if free < UPDATE_ROOM || level == crate::space::Level::Full {
        Check::problem(format!("The system drive is nearly full ({left} free)"), how)
    } else if level == crate::space::Level::Low {
        Check::note(format!("The system drive is getting full ({left} free)"), how)
    } else {
        Check::good(format!("The system drive has room ({left} free)"))
    }
}

/// The mark in front of a line, as `discovery doctor` prints it: green ok,
/// amber note, red FIX. `colour` adds the terminal's colours.
pub fn mark(level: Level, colour: bool) -> String {
    let (green, yellow, red, off) = if colour { ("\x1b[32m", "\x1b[33m", "\x1b[31m", "\x1b[0m") } else { ("", "", "", "") };
    match level {
        Level::Good => format!("{green}ok  {off}"),
        Level::Note => format!("{yellow}note{off}"),
        Level::Problem => format!("{red}FIX {off}"),
    }
}

/// The kernel safety settings DiscoveryOS ships (build 3; A3), and the later
/// one about old serial line drivers (5.142), which has a file of its own.
pub const SYSCTL_FILES: [&str; 2] = ["/etc/sysctl.d/50-discovery.conf", "/usr/lib/sysctl.d/50-discovery-tty.conf"];

/// Settings in a sysctl.d file that the running kernel has otherwise:
/// (name, wanted, now). `now` reads a setting by its name and gives None
/// for one this kernel does not have (yama, for instance), which is skipped.
pub fn sysctl_differences(conf: &str, now: &dyn Fn(&str) -> Option<String>) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for line in conf.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        // A leading "-" means: ignore it when it cannot be set.
        let Some((k, v)) = line.trim_start_matches('-').split_once('=') else { continue };
        let (k, v) = (k.trim(), v.split_whitespace().collect::<Vec<_>>().join(" "));
        if let Some(n) = now(k) {
            let n = n.split_whitespace().collect::<Vec<_>>().join(" ");
            if n != v {
                out.push((k.to_string(), v, n));
            }
        }
    }
    out
}

/// The running value of a kernel setting, from /proc/sys.
pub fn sysctl_now(name: &str) -> Option<String> {
    util::read_opt(&std::path::Path::new("/proc/sys").join(name.replace('.', "/"))).map(|s| s.trim().to_string())
}

/// The doctor's line about them.
pub fn sysctl_check(differences: &[(String, String, String)]) -> Check {
    if differences.is_empty() {
        return Check::good("Kernel safety settings are in place (kernel addresses and filter programs kept from ordinary programs)");
    }
    let list = differences.iter().map(|(k, want, now)| format!("{k} is {now}, not {want}")).collect::<Vec<_>>().join("; ");
    Check::note(
        if differences.len() == 1 { "1 kernel safety setting differs from DiscoveryOS's".to_string() } else { format!("{} kernel safety settings differ from DiscoveryOS's", differences.len()) },
        format!("{list}. Restarting puts them back, unless a settings file of your own in /etc/sysctl.d changes them."),
    )
}

/// Room an update needs on the system drive before it starts.
pub const UPDATE_ROOM: u64 = 5 << 30;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Report {
    /// Seconds since 1970 when the check ran.
    pub when: i64,
    pub checks: Vec<Check>,
}

impl Report {
    pub fn file(l: &Layout) -> PathBuf {
        l.state.join("health.json")
    }
    pub fn load(l: &Layout) -> Option<Report> {
        util::read_opt(&Self::file(l)).and_then(|t| serde_json::from_str(&t).ok())
    }
    /// Saved readable by everyone: it holds nothing private.
    pub fn save(&self, l: &Layout) -> Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        util::write_atomic(&Self::file(l), text.as_bytes(), 0o644)
    }
    pub fn worst(&self) -> Level {
        if self.checks.iter().any(|c| c.level == Level::Problem) {
            Level::Problem
        } else if self.checks.iter().any(|c| c.level == Level::Note) {
            Level::Note
        } else {
            Level::Good
        }
    }
    pub fn notes(&self) -> usize {
        self.checks.iter().filter(|c| c.level == Level::Note).count()
    }
    pub fn problems(&self) -> usize {
        self.checks.iter().filter(|c| c.level == Level::Problem).count()
    }
}

// ------------------------------------------------------------------ fixes

/// The fixes `discovery fix` knows: (name, what it does, how to undo it).
pub const FIXES: &[(&str, &str, &str)] = &[
    (
        "usb-wait",
        "Use plain USB storage mode for the system drive, so the unlock screen no longer waits 30 seconds, and rebuild the startup image (about a minute).",
        "sudo discovery fix usb-wait --undo",
    ),
    (
        "boot-entry",
        "Put the \"DiscoveryOS\" entry back in the computer's startup menu.",
        "Nothing to undo: it only adds the entry.",
    ),
    (
        "bring-back",
        "Bring back the rest of your files from the backup drive now (it asks for the drive's password if it takes one).",
        "Nothing to undo: files you already have here are never replaced.",
    ),
    (
        "old-versions",
        "Remove system versions that can no longer be started or are no longer needed. The one in use and the ones to go back to stay.",
        "Nothing to undo: only versions past use go.",
    ),
    (
        "sign-startup",
        "Sign the startup files with this computer's own Secure Boot keys, so it keeps starting with Secure Boot on.",
        "Nothing to undo: a signature changes nothing else.",
    ),
    (
        "power-saver",
        "Turn Power Saver back on whenever the computer runs on its battery.",
        "sudo discovery fix power-saver --undo",
    ),
    (
        "desktop-session",
        "Sign in to the desktop through Discovery's own sign-in rules, so the system knows it is a desktop (the Lock Screen button and automatic locking then work). Takes effect at the next restart.",
        "sudo discovery sign-in-once off (then on again) puts the sign-in settings back as they were.",
    ),
    (
        "app-store",
        "Repair the app store's downloaded files (flatpak repair), bring its apps up to date, and try the apps that could not be set up again.",
        "Nothing to undo: it only checks and repairs the store's files.",
    ),
    (
        "apps",
        "Try the apps that could not be set up again, after clearing a package lock left behind by an install that was stopped.",
        "Nothing to undo: it only tries the downloads again.",
    ),
    (
        "android-store",
        "Swap Android's microG for its small bundle, which takes Google Play Store, Aurora Droid and Aurora Services out of your apps (microG keeps working). Android restarts.",
        "Nothing to undo: microG stays, only the extra apps go.",
    ),
    (
        "steam-twice",
        "Remove the store (Flatpak) copy of Steam and keep the system one, which Game Mode, the frame-rate overlay and the Steam Controller are set up for. Its saved data stays in ~/.var/app/com.valvesoftware.Steam.",
        "sudo discovery fix steam-twice --undo installs the store copy again.",
    ),
    (
        "steam",
        "When every Steam game ends with \"Compatibility tool failed\": close Steam and move aside the copies of Proton and the Steam Linux Runtime that Steam says it can't read (often from a game drive carried over from another system), so it downloads fresh ones. Your games stay. Run it as yourself, without sudo. DiscoveryOS also does this by itself when Steam is closed.",
        "Nothing to undo: the old copies wait in old-steam-tools in the same Steam library until Steam has fresh ones.",
    ),
    (
        "mouse",
        "Reconnect a Bluetooth mouse that arrived without its maker's ids (a Bluetooth bug on the first connection after pairing), so Solaar sees it, then start Solaar over and put your mouse buttons back. Run it as yourself, without sudo.",
        "Nothing to undo: it only reconnects the mouse.",
    ),
    (
        "sleep",
        "For a laptop that doesn't wake from sleep: turn off Discovery's idle power for internal chips (from the next restart), then look for a firmware (BIOS) update and fetch it (the charger must be plugged in; it installs at the next restart).",
        "sudo discovery fix sleep --undo turns the idle power for internal chips back on. A firmware update stays.",
    ),
    (
        "drive-names",
        "Name the system drive \"DiscoveryOS\" as new installs do (it was \"Discovery OS\" or \"discovery\"). Repair mode then needs a USB stick from build 4.2 or later.",
        "sudo discovery fix drive-names --undo",
    ),
    (
        "drive-open",
        "For a second drive that is in the computer but did not open at startup (often one that Windows used last): try opening it again and, if it still won't open, check the drive in its careful mode, which never deletes files, and try once more.",
        "Nothing to undo: it only checks the drive and opens it.",
    ),
];

/// The store copy of Steam: (whether it is installed for everyone, the
/// accounts that installed it for themselves). Used when the system Steam
/// (the Games use case) is there too, so the app drawer shows two Steams.
pub const STEAM_FLATPAK: &str = "com.valvesoftware.Steam";

pub fn steam_flatpaks(root: &std::path::Path) -> (bool, Vec<String>) {
    let system = root.join("var/lib/flatpak/app").join(STEAM_FLATPAK).is_dir();
    let mut users = Vec::new();
    if let Ok(rd) = std::fs::read_dir(root.join("home")) {
        for e in rd.flatten() {
            if e.path().join(".local/share/flatpak/app").join(STEAM_FLATPAK).is_dir() {
                users.push(e.file_name().to_string_lossy().to_string());
            }
        }
    }
    users.sort();
    (system, users)
}

/// One session as logind lists it: (user, class, type).
pub type Session = (String, String, String);

/// People whose desktop is running but registered as a text console (or
/// not at all), which leaves the Lock Screen button and automatic locking
/// with nothing to lock. `desktop_users` are the owners of a running
/// desktop (cosmic-comp), the sign-in screen's own account left out.
pub fn desktops_registered_wrong(sessions: &[Session], desktop_users: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for u in desktop_users {
        if u == "cosmic-greeter" || u == "greeter" || out.contains(u) {
            continue;
        }
        let graphical = sessions.iter().any(|(su, class, ty)| su == u && class == "user" && (ty == "wayland" || ty == "x11"));
        if !graphical {
            out.push(u.clone());
        }
    }
    out
}

/// Where an override switches off Discovery's idle power for internal chips
/// (91-discovery-pci-pm.rules); `discovery fix sleep` writes it (5.30).
pub const PCI_PM_OFF: &str = "etc/udev/rules.d/91-discovery-pci-pm.rules";

/// The health check's line for a previous start that ended asleep. On a
/// laptop that is a hang: its battery keeps it asleep (and one that ran
/// empty is told apart, see `start_began_flat`). A computer without a
/// battery ends the same way whenever its power is cut or switched off
/// at the wall while it sleeps, so there it is a note that says both
/// (5.55), not a red line that names a fault.
pub fn missed_wake_check(has_battery: bool) -> Check {
    if has_battery {
        Check::problem(
            "The computer didn't wake from sleep last time",
            "It hung while asleep and had to be switched off. The fix turns off Discovery's idle power for internal chips and looks for a firmware (BIOS) update; plug in the charger first.",
        )
        .with_fix("sleep")
    } else {
        Check::note(
            "The last start ended while the computer was asleep",
            "If its power was cut or switched off while it slept, nothing is wrong. If it would not wake up and had to be switched off, the fix turns off Discovery's idle power for internal chips and looks for a firmware (BIOS) update.",
        )
        .with_fix("sleep")
    }
}

/// True when the previous start ended while the computer was asleep: in the
/// end of its journal, the last "Performing sleep operation" has no line after
/// it saying that the computer woke up (or that sleep failed). That is a
/// laptop that hung in sleep and was switched off by holding the power button.
pub fn missed_wake(journal_tail: &str) -> bool {
    let lines: Vec<&str> = journal_tail.lines().collect();
    let Some(at) = lines.iter().rposition(|l| l.contains("Performing sleep operation")) else { return false };
    !lines[at + 1..].iter().any(|l| {
        l.contains("returned from sleep")
            || l.contains("System resumed")
            || l.contains("Failed to put system to sleep")
            || l.contains("PM: suspend exit")
            || l.contains("System is powering down")
            || l.contains("System is rebooting")
    })
}

/// True when this start began on an all but empty battery: seen in its
/// first minutes, before the charger has put much back. Then a previous
/// start that ended asleep most likely ended because the battery ran out
/// (a laptop left asleep for days), not because it hung. Before 5.53 that
/// was reported as "didn't wake from sleep", with a fix that costs battery.
pub fn start_began_flat(uptime_secs: u64, battery_percent: Option<u32>) -> bool {
    uptime_secs < 600 && battery_percent.is_some_and(|p| p <= 20)
}

/// Firmware known to hang in sleep on Linux: the Framework Laptop 13 Pro
/// (Intel Core Ultra Series 3) before BIOS 03.04, whose sleep fixes owners
/// report (Framework community and issue tracker, 2026).
pub fn sleep_firmware_old(vendor: &str, product: &str, bios: &str) -> bool {
    if !vendor.contains("Framework") || !product.contains("13 Pro") {
        return false;
    }
    let mut parts = bios.trim().split('.').map(|p| p.trim().parse::<u32>().ok());
    match (parts.next().flatten(), parts.next().flatten()) {
        (Some(major), Some(minor)) => (major, minor) < (3, 4),
        _ => false,
    }
}

pub fn fix_about(name: &str) -> Option<(&'static str, &'static str)> {
    FIXES.iter().find(|(n, _, _)| *n == name).map(|(_, what, undo)| (*what, *undo))
}

/// A fix as Ground Control shows it while it runs: (name, title, its steps).
/// `discovery fix` tells which step it is at; looking at the computer again
/// comes after the last of them (see `fix_steps`).
const FIX_STEPS: &[(&str, &str, &[&str])] = &[
    ("usb-wait", "Shorten the wait at the unlock screen", &["changing how the system drive is used", "rebuilding the startup image (about a minute)"]),
    ("boot-entry", "Repair the startup menu", &["putting the recovery entry back", "putting the startup menu entry back"]),
    ("bring-back", "Bring your files back", &["copying your files from the backup drive"]),
    ("old-versions", "Remove old system versions", &["removing versions that are no longer needed"]),
    ("sign-startup", "Sign the startup files", &["signing the startup files"]),
    ("power-saver", "Power Saver on battery", &["turning Power Saver on for the battery"]),
    ("desktop-session", "Repair the sign-in settings", &["putting the sign-in settings right"]),
    ("app-store", "Repair the app store", &["checking the store's downloaded files (a few minutes)", "downloading damaged files again", "trying apps that failed again"]),
    ("apps", "Set up apps again", &["clearing what held the installs up", "starting the downloads again"]),
    ("android-store", "Tidy Android's store apps", &["swapping microG for its small bundle (a minute or two)"]),
    ("steam-twice", "Keep one Steam", &["removing the store copy of Steam"]),
    ("steam", "Repair Steam's tools", &["closing Steam", "setting aside what Steam can't read"]),
    ("mouse", "Reconnect the mouse", &["reconnecting the mouse", "starting Solaar over", "putting your mouse buttons back"]),
    ("sleep", "Wake from sleep", &["turning off idle power for internal chips", "looking for a firmware update (a minute or two)"]),
    ("drive-names", "Name the system drive", &["giving the system drive its new name"]),
    ("drive-open", "Open the second drive", &["checking the drive and opening it"]),
];

/// Those that run as yourself, so the health check is not run after them.
pub const FIXES_AS_YOU: &[&str] = &["mouse", "steam"];

pub fn fix_title(name: &str) -> &'static str {
    FIX_STEPS.iter().find(|f| f.0 == name).map_or("Fix a problem", |f| f.1)
}

/// The steps of a fix, in words that follow "Step 1 of 3: ".
pub fn fix_steps(name: &str) -> Vec<&'static str> {
    let mut v = FIX_STEPS.iter().find(|f| f.0 == name).map(|f| f.2.to_vec()).unwrap_or_default();
    if !v.is_empty() && !FIXES_AS_YOU.contains(&name) {
        v.push("looking at the computer again");
    }
    v
}

/// Where the USB storage setting for the system drive is kept.
pub const USB_QUIRK_FILE: &str = "etc/modprobe.d/discovery-usb-drive.conf";

/// The modprobe line that makes one USB drive use plain storage mode.
pub fn usb_quirk_conf(id: &str, by: &str) -> String {
    format!("# Written by {by}: the system drive is on USB and\n# uses plain USB storage mode (some drives hang for 30 seconds in UAS mode).\noptions usb-storage quirks={id}:u\n")
}

/// True when a modprobe setting already covers this vendor:product.
pub fn quirk_covers(conf: &str, id: &str) -> bool {
    conf.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#') && l.contains("usb-storage") && l.contains("quirks="))
        .any(|l| l.split("quirks=").nth(1).map(|q| q.split([',', ' ']).any(|e| e.to_lowercase().starts_with(&format!("{}:", id.to_lowercase())))).unwrap_or(false))
}

/// The USB vendor:product of the drive that holds the given block device
/// (a partition or a whole disk, such as "nvme0n1p2" or "sda2"), if it is on USB.
pub fn usb_id_of(dev: &str) -> Option<String> {
    let name = std::path::Path::new(dev).file_name()?.to_str()?;
    let part_sys = std::fs::canonicalize(format!("/sys/class/block/{name}")).ok()?;
    let disk_sys = if part_sys.join("device").exists() { part_sys } else { part_sys.parent()?.to_path_buf() };
    let mut p = std::fs::canonicalize(disk_sys.join("device")).ok()?;
    loop {
        if let (Ok(v), Ok(d)) = (std::fs::read_to_string(p.join("idVendor")), std::fs::read_to_string(p.join("idProduct"))) {
            return Some(format!("{}:{}", v.trim(), d.trim()));
        }
        if !p.pop() || p.as_os_str() == "/" {
            return None;
        }
    }
}

/// The block device the system lives on: under the drive lock when there is one.
pub fn system_device() -> Option<String> {
    if let Ok(o) = util::run(&["cryptsetup", "status", "discovery"]) {
        if let Some(d) = o.out.lines().find_map(|l| l.trim().strip_prefix("device:").map(|d| d.trim().to_string())) {
            return Some(d);
        }
    }
    let o = util::run(&["findmnt", "-no", "SOURCE", "/"]).ok()?;
    let src = o.out.trim().split('[').next().unwrap_or("").to_string();
    // /dev/mapper/discovery → its backing partition.
    if src.starts_with("/dev/mapper/") {
        let dm = std::fs::canonicalize(&src).ok()?;
        let slaves = std::fs::read_dir(format!("/sys/class/block/{}/slaves", dm.file_name()?.to_str()?)).ok()?;
        return slaves.flatten().next().map(|e| format!("/dev/{}", e.file_name().to_string_lossy()));
    }
    (!src.is_empty()).then_some(src)
}

/// True when the firmware's startup menu has an entry named "DiscoveryOS"
/// (or "Discovery OS", as installs before 5.33 named it).
/// None when it cannot be read (not started in UEFI mode, or no efibootmgr).
pub fn has_boot_entry(efibootmgr_out: &str) -> bool {
    efibootmgr_out.lines().any(|l| l.starts_with("Boot") && (l.contains("DiscoveryOS") || l.contains("Discovery OS")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_fix_names_its_steps() {
        for (name, ..) in FIXES {
            let steps = fix_steps(name);
            assert!(steps.len() >= 2 && fix_title(name) != "Fix a problem", "{name}");
            for w in steps {
                assert!(w.len() < 60 && !w.ends_with('.') && w.starts_with(char::is_lowercase), "{name}: {w}");
            }
        }
        assert_eq!(FIX_STEPS.len(), FIXES.len());
    }

    #[test]
    fn a_desktop_that_lost_power_asleep_is_not_called_a_hang() {
        let laptop = missed_wake_check(true);
        assert_eq!(laptop.level, Level::Problem);
        let desktop = missed_wake_check(false);
        assert_eq!(desktop.level, Level::Note);
        assert!(desktop.detail.contains("power was cut"));
        // The fix stays one press away for the case that it did hang.
        assert_eq!((laptop.fix.as_deref(), desktop.fix.as_deref()), (Some("sleep"), Some("sleep")));
    }

    #[test]
    fn a_battery_that_ran_out_asleep_is_not_a_hang() {
        use super::start_began_flat;
        assert!(start_began_flat(200, Some(4)), "just started, nearly empty: it ran out");
        assert!(!start_began_flat(200, Some(63)), "plenty left: the sleep itself went wrong");
        assert!(!start_began_flat(4 * 3600, Some(4)), "hours into this start, a low battery says nothing about how it began");
        assert!(!start_began_flat(200, None), "a desktop has no battery to run out");
    }

    #[test]
    fn file_history_is_a_problem_only_with_a_cause() {
        use super::{history_check, Level};
        let (now, day) = (1_796_307_302, 86_400);
        // Off over a long weekend, checked before the first hourly copy: fine.
        assert_eq!(history_check(40, now - 3 * day, now, true, false, false, 90_000).level, Level::Good);
        // The same age with the drive short of room, or after a failed try: say so.
        let full = history_check(40, now - 3 * day, now, true, true, false, 90_000);
        assert_eq!(full.level, Level::Problem);
        assert!(full.detail.contains("nearly full"));
        let failed = history_check(40, now - 3 * day, now, true, false, true, 90_000);
        assert_eq!(failed.level, Level::Problem);
        assert!(failed.detail.contains("did not work"));
        // A recent copy is fine whatever else; none yet is a note.
        assert_eq!(history_check(40, now - 3600, now, true, true, true, 90_000).level, Level::Good);
        assert_eq!(history_check(0, 0, now, true, false, false, 90_000).level, Level::Note);
        // Nor is it one in a new computer's first minutes.
        assert_eq!(history_check(0, 0, now, true, false, false, 300).level, Level::Good);
        assert_eq!(history_check(0, 0, now, true, false, true, 300).level, Level::Note);
        // Not scheduled: the line about the schedule says so, not this one.
        assert_eq!(history_check(40, now - 3 * day, now, false, true, true, 90_000).level, Level::Good);
    }

    #[test]
    fn room_on_the_drive_matches_the_notices_and_what_updates_need() {
        use super::{room_check, Level};
        let gb = 1u64 << 30;
        // A large drive: a note under 8 GB (when the notice shows), a problem under 5 GB (updates stop).
        assert_eq!(room_check(9 * gb, 1000 * gb).level, Level::Good);
        assert_eq!(room_check(7 * gb, 1000 * gb).level, Level::Note);
        assert_eq!(room_check(4 * gb, 1000 * gb).level, Level::Problem);
        // A 64 GB drive: 7 GB free is ordinary there.
        assert_eq!(room_check(7 * gb, 64 * gb).level, Level::Good);
        assert_eq!(room_check(6 * gb, 64 * gb).level, Level::Note);
        assert_eq!(room_check(4 * gb, 64 * gb).level, Level::Problem);
    }

    #[test]
    fn desktop_registered_as_console() {
        let s = |u: &str, c: &str, t: &str| (u.to_string(), c.to_string(), t.to_string());
        let users = vec!["cosmic-greeter".to_string(), "al".to_string()];
        // One 5.4 laptop: the desktop came up as a text console.
        let bad = vec![s("al", "user", "tty"), s("al", "manager", "unspecified")];
        assert_eq!(desktops_registered_wrong(&bad, &users), vec!["al".to_string()]);
        let good = vec![s("al", "user", "wayland"), s("al", "user", "tty"), s("al", "manager", "unspecified")];
        assert!(desktops_registered_wrong(&good, &users).is_empty());
        assert!(desktops_registered_wrong(&bad, &["cosmic-greeter".to_string()]).is_empty());
    }

    use super::*;

    #[test]
    fn quirk_is_recognised() {
        let conf = usb_quirk_conf("32ac:0005", "the DiscoveryOS installer");
        assert!(quirk_covers(&conf, "32ac:0005"));
        assert!(quirk_covers(&conf, "32AC:0005"));
        assert!(!quirk_covers(&conf, "1234:5678"));
        assert!(quirk_covers("options usb-storage quirks=1111:2222:u,32ac:0005:u\n", "32ac:0005"));
        assert!(!quirk_covers("# options usb-storage quirks=32ac:0005:u\n", "32ac:0005"));
    }

    #[test]
    fn boot_entry_is_found() {
        let out = "BootCurrent: 0001\nBootOrder: 0001,0000\nBoot0000* Fedora\tHD(1,GPT)\nBoot0001* DiscoveryOS\tHD(1,GPT)\n";
        assert!(has_boot_entry(out));
        assert!(has_boot_entry("Boot0001* Discovery OS\tHD(1,GPT)\n"));
        assert!(!has_boot_entry("BootCurrent: 0000\nBoot0000* Fedora\n"));
    }

    #[test]
    fn report_round_trips() {
        let r = Report { when: 1, checks: vec![Check::good("Updates are working"), Check::problem("x", "y").with_fix("usb-wait")] };
        let back: Report = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back.worst(), Level::Problem);
        assert_eq!(back.checks[1].fix.as_deref(), Some("usb-wait"));
        assert!(fix_about("usb-wait").is_some() && fix_about("nope").is_none());
    }

    #[test]
    fn steam_twice_is_found() {
        let root = std::env::temp_dir().join(format!("disc-steam-{}", std::process::id()));
        assert_eq!(steam_flatpaks(&root), (false, vec![]));
        std::fs::create_dir_all(root.join("var/lib/flatpak/app/com.valvesoftware.Steam")).unwrap();
        std::fs::create_dir_all(root.join("home/al/.local/share/flatpak/app/com.valvesoftware.Steam")).unwrap();
        assert_eq!(steam_flatpaks(&root), (true, vec!["al".to_string()]));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missed_wake_reads_the_end_of_a_start() {
        let hung = "Dec 07 16:51:07 systemd-sleep[19511]: Successfully froze unit 'user.slice'.\nDec 07 16:51:07 systemd-sleep[19511]: Performing sleep operation 'suspend'...\nDec 07 16:51:07 kernel: PM: suspend entry (s2idle)\n";
        assert!(missed_wake(hung));
        let woke = format!("{hung}Dec 07 17:30:00 kernel: PM: suspend exit\nDec 07 17:30:01 systemd-sleep[19511]: System returned from sleep operation 'suspend'.\n");
        assert!(!missed_wake(&woke));
        let woke_then_slept = format!("{woke}Dec 07 18:00:00 systemd-sleep[2]: Performing sleep operation 'suspend'...\n");
        assert!(missed_wake(&woke_then_slept));
        assert!(!missed_wake("Dec 07 systemd[1]: Reached target Power-Off.\n"));
        assert!(!missed_wake(""));
        assert!(!missed_wake("systemd-sleep[1]: Performing sleep operation 'suspend'...\nsystemd-sleep[1]: Failed to put system to sleep. System resumed again: Device or resource busy\n"));
    }

    #[test]
    fn sleep_firmware_old_knows_the_framework_13_pro() {
        let p = "Laptop 13 Pro (Intel Core Ultra Series 3)";
        assert!(sleep_firmware_old("Framework", p, "03.02"));
        assert!(sleep_firmware_old("Framework", p, "03.02\n"));
        assert!(!sleep_firmware_old("Framework", p, "03.04"));
        assert!(!sleep_firmware_old("Framework", p, "03.10"));
        assert!(!sleep_firmware_old("Framework", "Laptop 13 (AMD Ryzen 7040Series)", "03.02"));
        assert!(!sleep_firmware_old("LENOVO", p, "03.02"));
        assert!(!sleep_firmware_old("Framework", p, "unknown"));
    }

    #[test]
    fn kernel_safety_settings() {
        let conf = "# comment\nkernel.kptr_restrict = 2\nkernel.unprivileged_bpf_disabled = 1\n-kernel.yama.ptrace_scope = 1\nnet.ipv4.conf.all.rp_filter=2\n\n";
        let all_set = |k: &str| match k {
            "kernel.kptr_restrict" => Some("2".to_string()),
            "kernel.unprivileged_bpf_disabled" => Some("1\n".to_string()),
            "net.ipv4.conf.all.rp_filter" => Some("2".to_string()),
            _ => None,
        };
        assert!(sysctl_differences(conf, &all_set).is_empty());
        assert_eq!(sysctl_check(&[]).level, Level::Good);
        // The kernel's own default (2) where the file says 1: it was not applied.
        let arch_default = |k: &str| if k == "kernel.unprivileged_bpf_disabled" { Some("2".to_string()) } else { all_set(k) };
        let d = sysctl_differences(conf, &arch_default);
        assert_eq!(d, vec![("kernel.unprivileged_bpf_disabled".to_string(), "1".to_string(), "2".to_string())]);
        let c = sysctl_check(&d);
        assert_eq!(c.level, Level::Note);
        assert!(c.title.starts_with("1 kernel safety setting") && c.detail.starts_with("kernel.unprivileged_bpf_disabled is 2, not 1."), "{c:?}");
        assert_eq!((mark(Level::Good, false), mark(Level::Problem, true)), ("ok  ".to_string(), "\x1b[31mFIX \x1b[0m".to_string()));
    }

    #[test]
    fn the_shipped_hardening_keeps_unprivileged_bpf_off() {
        // Build 3 (A3): only administrators may load kernel filter programs.
        // 1, not the kernel's default 2: it cannot be switched back on
        // without a restart. Nothing DiscoveryOS ships needs it (see the file).
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../iso/airootfs/etc/sysctl.d/50-discovery.conf");
        let Ok(conf) = std::fs::read_to_string(file) else { return };
        let wanted = |k: &str| conf.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).map(|(_, v)| v.trim().to_string()));
        assert_eq!(wanted("kernel.unprivileged_bpf_disabled").as_deref(), Some("1"));
        assert_eq!(wanted("net.core.bpf_jit_harden").as_deref(), Some("2"));
        assert_eq!(wanted("kernel.kptr_restrict").as_deref(), Some("2"));
        // Every file the health check compares with is one that is shipped.
        for f in SYSCTL_FILES {
            let shipped = format!("{}/../../iso/airootfs{f}", env!("CARGO_MANIFEST_DIR"));
            let conf = std::fs::read_to_string(&shipped).unwrap_or_else(|e| panic!("{shipped}: {e}"));
            assert!(!sysctl_differences(&conf, &|_| Some("something else".into())).is_empty(), "{f} sets nothing");
        }
    }
}
