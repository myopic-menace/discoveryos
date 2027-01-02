//! Small decisions and switches: when a background update may run, whether
//! updates may use a phone hotspot, and fingerprint sign-in.

use crate::util::{self, Result};
use std::fs;
use std::path::Path;

pub const HOTSPOT_FILE: &str = "etc/discovery/hotspot-updates";
const FINGER_MARK: &str = "# discovery-fingerprint";
const FINGER_LINE: &str = "-auth      sufficient  pam_fprintd.so max-tries=2 timeout=10  # discovery-fingerprint";
/// Where a fingerprint is accepted in place of the password. Files that do
/// not exist on a system are skipped.
pub const FINGER_SERVICES: [&str; 4] = ["sudo", "polkit-1", "cosmic-greeter", "greetd"];

/// May background updates use a metered connection (a phone hotspot)?
pub fn hotspot_updates(root: &Path) -> bool {
    util::read_opt(&root.join(HOTSPOT_FILE)).map(|s| s.trim() == "on").unwrap_or(false)
}

pub fn set_hotspot_updates(root: &Path, on: bool) -> Result<()> {
    util::write_atomic(&root.join(HOTSPOT_FILE), if on { b"on\n" } else { b"off\n" }, 0o644)
}

/// NetworkManager's verdict: 1 = metered, 3 = probably metered.
pub fn metered_from(busctl_output: &str) -> bool {
    matches!(busctl_output.split_whitespace().nth(1), Some("1") | Some("3"))
}

pub fn on_metered_connection() -> bool {
    util::run(&[
        "busctl", "get-property", "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager",
        "org.freedesktop.NetworkManager", "Metered",
    ])
    .map(|o| o.code == 0 && metered_from(&o.out))
    .unwrap_or(false)
}

/// A power_supply `type` that is a charger of some kind. USB-C chargers
/// report USB, USB_C, USB_PD and so on, depending on the driver.
pub fn is_charger_type(kind: &str) -> bool {
    let k = kind.trim();
    k == "Mains" || k.starts_with("USB") || k == "Wireless" || k == "BrickID"
}

/// A battery belonging to this computer: not a mouse's or headset's
/// (scope Device), and not an empty battery bay (present 0).
pub fn system_battery_at(path: &Path) -> bool {
    fs::read_to_string(path.join("type")).is_ok_and(|s| s.trim() == "Battery")
        && !fs::read_to_string(path.join("scope")).is_ok_and(|s| s.trim() == "Device")
        && !fs::read_to_string(path.join("present")).is_ok_and(|s| s.trim() == "0")
}

/// True when the computer has a battery and is not plugged in.
pub fn on_battery() -> bool {
    on_battery_at(Path::new("/sys/class/power_supply"))
}

/// The one rule every part of Discovery uses (also power-auto, in shell):
/// the computer's own battery, and no charger online. When no charger is
/// listed at all, a battery that is running down counts as on battery.
pub fn on_battery_at(dir: &Path) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return false };
    let mut mains = None;
    let mut battery = false;
    let mut draining = false;
    for e in rd.flatten() {
        let kind = fs::read_to_string(e.path().join("type")).unwrap_or_default();
        if is_charger_type(&kind) {
            // 1, or 2 for a USB-C charger whose voltage is being set to order (the kernel's "programmable").
            let online = fs::read_to_string(e.path().join("online")).map(|s| matches!(s.trim(), "1" | "2")).unwrap_or(false);
            mains = Some(mains.unwrap_or(false) || online);
        } else if system_battery_at(&e.path()) {
            // Mice and headsets report batteries too; only the computer's own counts.
            battery = true;
            draining |= fs::read_to_string(e.path().join("status")).map(|s| s.trim() == "Discharging").unwrap_or(false);
        }
    }
    battery && (mains == Some(false) || (mains.is_none() && draining))
}

// ------------------------------------------------------------------ power (build 5.12)

/// "off" here stops the automatic switch to Power Saver on battery
/// (read by /usr/lib/discovery/bin/power-auto).
pub const POWER_SAVER_FILE: &str = "etc/discovery/power-saver";

/// How full the computer's own battery is, in percent (the emptiest one
/// when there are two). None without a battery.
pub fn battery_percent() -> Option<u32> {
    battery_percent_at(Path::new("/sys/class/power_supply"))
}

pub fn battery_percent_at(dir: &Path) -> Option<u32> {
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| system_battery_at(&e.path()))
        .filter_map(|e| fs::read_to_string(e.path().join("capacity")).ok()?.trim().parse::<u32>().ok())
        .min()
}

/// Does this computer have a battery of its own (not a mouse's or headset's)?
pub fn has_battery() -> bool {
    let Ok(rd) = fs::read_dir("/sys/class/power_supply") else { return false };
    rd.flatten().any(|e| system_battery_at(&e.path()))
}

/// Switch to Power Saver on battery, and back when plugged in? On unless turned off.
pub fn power_saver_auto(root: &Path) -> bool {
    // A game handheld (Steam Deck) has it off unless switched on by hand,
    // like power-auto (build 5.32).
    let default = !is_handheld(&root.join("sys/class/dmi/id"));
    util::read_opt(&root.join(POWER_SAVER_FILE)).map(|s| if default { s.trim() != "off" } else { s.trim() == "on" }).unwrap_or(default)
}

/// A game handheld: Valve's Steam Deck (LCD "Jupiter", OLED "Galileo").
pub fn is_handheld(dmi: &Path) -> bool {
    util::read_opt(&dmi.join("sys_vendor")).map(|v| v.trim() == "Valve").unwrap_or(false)
}

pub fn set_power_saver_auto(root: &Path, on: bool) -> Result<()> {
    util::write_atomic(&root.join(POWER_SAVER_FILE), if on { b"on\n" } else { b"off\n" }, 0o644)
}

/// Watts drawn from (or into) the battery, from a power_supply folder's files.
/// Some batteries report power_now (µW), others current_now (µA) and voltage_now (µV).
pub fn watts_from(power_now: Option<&str>, current_now: Option<&str>, voltage_now: Option<&str>) -> Option<f64> {
    let num = |s: Option<&str>| s.and_then(|v| v.trim().parse::<f64>().ok());
    if let Some(p) = num(power_now) {
        return Some(p.abs() / 1e6);
    }
    match (num(current_now), num(voltage_now)) {
        (Some(c), Some(v)) => Some((c * v).abs() / 1e12),
        _ => None,
    }
}

/// The computer's own batteries taken together, for `discovery power`.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Batteries {
    /// How full, in percent.
    pub percent: Option<u32>,
    /// Watts drawn (or going in).
    pub watts: Option<f64>,
    /// Watt-hours left.
    pub left: Option<f64>,
}

/// Every battery of the computer added up: a laptop with two uses them one
/// after the other, so either one alone gives the wrong use and time left.
/// A sum that misses a battery is left out. None without a battery.
pub fn batteries_at(dir: &Path) -> Option<Batteries> {
    let own: Vec<_> = fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).filter(|p| system_battery_at(p)).collect();
    if own.is_empty() {
        return None;
    }
    let sum = |whole: &str, charge: &str, volts: &str| {
        own.iter()
            .map(|p| {
                let read = |f: &str| util::read_opt(&p.join(f));
                watts_from(read(whole).as_deref(), read(charge).as_deref(), read(volts).as_deref())
            })
            .sum::<Option<f64>>()
    };
    let left = sum("energy_now", "charge_now", "voltage_now");
    let percent = if own.len() == 1 {
        battery_percent_at(dir)
    } else {
        match (left, sum("energy_full", "charge_full", "voltage_now")) {
            (Some(l), Some(f)) if f > 0.0 => Some((l / f * 100.0).round().min(100.0) as u32),
            _ => battery_percent_at(dir),
        }
    };
    Some(Batteries { percent, watts: sum("power_now", "current_now", "voltage_now"), left })
}

/// Calls `then` once, when the charger has been out for a minute (moving from
/// the desk to the sofa with the other charger there is not worth stopping
/// for). Looks until what it returns is dropped.
#[must_use]
pub fn when_unplugged(then: impl FnOnce() + Send + 'static) -> Unplugged {
    watch_for(on_battery, std::time::Duration::from_secs(20), then)
}

pub struct Unplugged(Option<std::sync::mpsc::Sender<()>>);

impl Drop for Unplugged {
    fn drop(&mut self) {
        self.0.take();
    }
}

fn watch_for(out: impl Fn() -> bool + Send + 'static, every: std::time::Duration, then: impl FnOnce() + Send + 'static) -> Unplugged {
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let mut times = 0;
        while matches!(rx.recv_timeout(every), Err(std::sync::mpsc::RecvTimeoutError::Timeout)) {
            times = if out() { times + 1 } else { 0 };
            if times >= 3 {
                return then();
            }
        }
    });
    Unplugged(Some(tx))
}

/// May work nobody is waiting for run now? Not on a battery that is getting low.
pub fn battery_is_low() -> bool {
    on_battery() && battery_percent().is_some_and(|p| p < 30)
}

/// Who keeps the computer from falling asleep by itself, and why, from
/// logind's list (busctl's JSON). Each once; what only delays sleep for a
/// moment, or minds the lid, keeps nothing awake.
pub fn kept_awake(json: &str) -> Vec<(String, String)> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    for i in v["data"][0].as_array().into_iter().flatten() {
        let t = |n: usize| i[n].as_str().unwrap_or("").to_string();
        if t(3) == "block" && t(0).split(':').any(|w| matches!(w, "sleep" | "idle")) && !out.contains(&(t(1), t(2))) {
            out.push((t(1), t(2)));
        }
    }
    out
}

/// Why a background update should wait, if it should.
pub fn background_blocker(root: &Path) -> Option<&'static str> {
    if on_battery() {
        return Some("the computer is running on battery");
    }
    if on_metered_connection() && !hotspot_updates(root) {
        return Some("the connection is a phone hotspot or otherwise metered (allow it with: discovery hotspot-updates on)");
    }
    if apps_still_setting_up(root) {
        return Some("the apps picked for this computer are still being set up, and they come first");
    }
    None
}

/// A background update that did not finish (the connection dropped, the lid
/// was closed while it downloaded) gets one more go a few hours later
/// instead of waiting a week (5.56). True when this failure is the one to
/// try again after; `marker` remembers it, so a failure that repeats is
/// left for next week's run. Packages already downloaded are kept, so the
/// second go only fetches what is missing.
pub fn retry_once(marker: &Path, now: i64) -> bool {
    const AGAIN_AFTER: i64 = 5 * 86_400;
    let before = std::fs::read_to_string(marker).ok().and_then(|t| t.trim().parse::<i64>().ok());
    if before.is_some_and(|t| now >= t && now - t < AGAIN_AFTER) {
        return false;
    }
    // A marker that cannot be written means no second go, never an endless row of them.
    crate::util::write_atomic(marker, format!("{now}\n").as_bytes(), 0o644).is_ok()
}

/// True while picked apps (not the big offline library copies, which can
/// take a day) still wait to be set up (5.44). Background updates and
/// store updates then wait, so a new computer's first hours go to its apps
/// and two installs never compete for the connection.
pub fn apps_still_setting_up(root: &Path) -> bool {
    let Some(q) = crate::catalog::Queue::load(&root.join("var/lib/discovery/setup-queue.json")) else { return false };
    q.jobs.iter().any(|j| !j.done && j.attempts < crate::setup::MAX_ATTEMPTS && !j.actions.run.iter().any(|r| r.starts_with("zim:")))
}

// ------------------------------------------------------------------ signing in once

pub const GREETER_FILE: &str = "etc/greetd/cosmic-greeter.toml";
const ONCE_NOTE: &str = "# Discovery OS: go straight to the desktop after the drive is unlocked.";
/// The sign-in rules for signing in once (build 5.2). greetd's own rules
/// would register the desktop as a text console, so the lock button, which
/// only locks graphical sessions, did nothing.
pub const ONCE_SERVICE: &str = "discovery-sign-in-once";
pub const ONCE_SERVICE_FILE: &str = "etc/pam.d/discovery-sign-in-once";

/// Who is signed in automatically at startup, if anyone.
pub fn signs_in_automatically(greeter: &str) -> Option<String> {
    let mut inside = false;
    for line in greeter.lines().map(|l| l.trim()) {
        if line.starts_with('[') {
            inside = line == "[initial_session]";
        } else if inside {
            if let Some(v) = line.strip_prefix("user") {
                return Some(v.trim_start_matches([' ', '=']).trim().trim_matches('"').to_string());
            }
        }
    }
    None
}

/// Marks the line that remembers the sign-in rules [general] used before
/// signing in once was turned on, so turning it off puts them back.
const WAS_MARK: &str = "# Discovery OS: before signing in once, service was ";

/// The sign-in screen's settings with "go straight to the desktop" turned
/// on for one person, or turned off. Everything else in the file is kept.
///
/// greetd 0.10.3 (the current release) ignores `service` under
/// [initial_session] and signs in with the [general] rules, which register
/// the desktop as a text console; the lock button then does nothing. So while
/// signing in once is on, [general] uses Discovery's rules too (greetd's own
/// rules plus "this is a Wayland desktop"; the sign-in screen tells the
/// system that by itself, so signing in there is unchanged).
pub fn greeter_with_auto_sign_in(text: &str, user: Option<&str>) -> String {
    // First take out what an earlier "on" added, restoring [general].
    let mut out: Vec<String> = Vec::new();
    let mut skipping = false;
    let mut section = String::new();
    let mut was: Option<String> = None;
    for line in text.lines() {
        let t = line.trim();
        if t == ONCE_NOTE {
            continue;
        }
        if t.starts_with('[') {
            skipping = t == "[initial_session]";
            section = t.to_string();
        }
        if skipping {
            continue;
        }
        if let Some(v) = t.strip_prefix(WAS_MARK) {
            was = Some(v.to_string());
            continue;
        }
        if section == "[general]" && was.is_some() && t.starts_with("service") {
            let v = was.take().unwrap();
            if v != "(none)" {
                out.push(format!("service = {v}"));
            }
            continue;
        }
        out.push(line.to_string());
    }
    // An empty [general] that "on" added goes again.
    if let Some(i) = out.iter().position(|l| l.trim() == "[general]") {
        let empty = out[i + 1..].iter().take_while(|l| !l.trim().starts_with('[')).all(|l| l.trim().is_empty());
        if empty && text.contains(&format!("{WAS_MARK}(none)")) {
            let end = out[i + 1..].iter().position(|l| l.trim().starts_with('[')).map(|p| i + 1 + p).unwrap_or(out.len());
            out.drain(i..end);
        }
    }
    let mut s = out.join("\n").trim_end().to_string();
    s.push('\n');
    let Some(u) = user else { return s };

    // Point [general] at Discovery's rules, remembering what it had.
    let mut lines: Vec<String> = s.lines().map(str::to_string).collect();
    let general = lines.iter().position(|l| l.trim() == "[general]");
    let mine = format!("service = \"{ONCE_SERVICE}\"");
    match general {
        Some(g) => {
            let end = lines[g + 1..].iter().position(|l| l.trim().starts_with('[')).map(|p| g + 1 + p).unwrap_or(lines.len());
            match (g + 1..end).find(|&i| lines[i].trim().starts_with("service")) {
                Some(i) => {
                    let old = lines[i].trim().split_once('=').map(|x| x.1).unwrap_or("").trim().to_string();
                    lines[i] = mine;
                    lines.insert(i, format!("{WAS_MARK}{old}"));
                }
                None => {
                    lines.insert(g + 1, mine);
                    lines.insert(g + 1, format!("{WAS_MARK}(none)"));
                }
            }
        }
        None => {
            let at = lines.iter().position(|l| l.trim() == "[default_session]").unwrap_or(lines.len());
            lines.splice(at..at, [String::from("[general]"), format!("{WAS_MARK}(none)"), mine, String::new()]);
        }
    }
    let mut s = lines.join("\n").trim_end().to_string();
    s.push('\n');
    s.push_str(&format!("\n{ONCE_NOTE}\n[initial_session]\ncommand = \"start-cosmic\"\nuser = \"{u}\"\nservice = \"{ONCE_SERVICE}\"\n"));
    s
}

/// For computers set up before build 5.2: the same automatic sign-in, now
/// through Discovery's own sign-in rules. None when nothing needs changing.
pub fn greeter_upgraded(text: &str) -> Option<String> {
    let user = signs_in_automatically(text)?;
    let new = greeter_with_auto_sign_in(text, Some(&user));
    (new != text).then_some(new)
}

// ------------------------------------------------------------------ fingerprint

pub fn fingerprint_is_on(pam_text: &str) -> bool {
    pam_text.lines().any(|l| l.contains(FINGER_MARK))
}

/// A sign-in rule file with the fingerprint line added or removed. The line
/// goes before the first "auth" rule and is marked, so that turning it off
/// removes exactly what was added. A missing fingerprint program is ignored
/// by the leading "-", so the password always keeps working.
pub fn pam_with_fingerprint(text: &str, on: bool) -> String {
    let mut out: Vec<&str> = text.lines().filter(|l| !l.contains(FINGER_MARK)).collect();
    if on {
        let at = out
            .iter()
            .position(|l| {
                let t = l.trim_start().trim_start_matches('-');
                t.starts_with("auth") && t[4..].starts_with(|c: char| c.is_whitespace())
            })
            .unwrap_or(out.len());
        out.insert(at, FINGER_LINE);
    }
    let mut s = out.join("\n");
    s.push('\n');
    s
}

/// Heads a sign-in rule file that is a copy of its program's own.
const FINGER_COPY: &str = "# DiscoveryOS: a copy of /usr/lib/pam.d/";

/// Turn fingerprint sign-in on or off. Returns the services changed.
///
/// polkit (the desktop's administrator prompt) keeps its rules in
/// /usr/lib/pam.d, where one in /etc goes before it. It was skipped until
/// 5.164, so that prompt never took a finger. It gets a copy in /etc with the
/// line added, which goes again when this is turned off.
pub fn set_fingerprint(root: &Path, on: bool) -> Result<Vec<String>> {
    let mut changed = Vec::new();
    for svc in FINGER_SERVICES {
        let p = root.join("etc/pam.d").join(svc);
        let copied = |t: &str| t.starts_with(FINGER_COPY);
        let own = fs::read_to_string(&p).ok();
        if !on && own.as_deref().is_some_and(copied) {
            fs::remove_file(&p)?;
            changed.push(svc.to_string());
            continue;
        }
        let vendor = || fs::read_to_string(root.join("usr/lib/pam.d").join(svc)).ok();
        let text = match own {
            // Copied afresh, in case the program's own changed since.
            Some(t) if copied(&t) => vendor().map(|v| format!("{FINGER_COPY}{svc}\n{v}")).unwrap_or(t),
            Some(t) => t,
            None if on => match vendor() {
                Some(v) => format!("{FINGER_COPY}{svc}\n{v}"),
                None => continue,
            },
            None => continue,
        };
        let new = pam_with_fingerprint(&text, on);
        if new != text {
            util::write_atomic(&p, new.as_bytes(), 0o644)?;
        }
        changed.push(svc.to_string());
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn long_work_ends_when_the_charger_is_out_for_good() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let tick = std::time::Duration::from_millis(5);
        let ran = |pattern: &'static [bool]| {
            let (n, hit) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicBool::new(false)));
            let (a, b) = (n.clone(), hit.clone());
            let w = watch_for(move || *pattern.get(a.fetch_add(1, SeqCst)).unwrap_or(&false), tick, move || b.store(true, SeqCst));
            while n.load(SeqCst) <= pattern.len() && !hit.load(SeqCst) {
                std::thread::sleep(tick);
            }
            drop(w);
            hit.load(SeqCst)
        };
        assert!(ran(&[false, true, true, true]));
        assert!(!ran(&[true, true, false, true, true, false]), "back in time");
    }

    #[test]
    fn who_keeps_it_awake() {
        let j = r#"{"type":"a(ssssuu)","data":[[["sleep","NetworkManager","NetworkManager needs to turn off networks","delay",0,500],["handle-lid-switch","cosmic-comp","External output connected","block",1000,900],["idle:sleep","Local AI","Working on an answer","block",1000,901],["idle:sleep","Local AI","Working on an answer","block",1000,902],["idle","Zen","video-playing","block",1000,903]]]}"#;
        assert_eq!(kept_awake(j), [("Local AI".into(), "Working on an answer".into()), ("Zen".to_string(), "video-playing".to_string())]);
        assert!(kept_awake("").is_empty() && kept_awake(r#"{"data":[[]]}"#).is_empty());
    }

    #[test]
    fn a_background_update_that_fails_is_tried_once_more_not_for_ever() {
        let dir = std::env::temp_dir().join(format!("discovery-retry-once-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("background-update-retried");
        let now = 1_800_000_000;
        assert!(super::retry_once(&marker, now), "the first failure is tried again");
        assert!(!super::retry_once(&marker, now + 3 * 3600), "the second, three hours later, is left for next week");
        assert!(!super::retry_once(&marker, now + 4 * 86_400));
        assert!(super::retry_once(&marker, now + 7 * 86_400), "next week's run gets its own second go");
        std::fs::write(&marker, "not a time").unwrap();
        assert!(super::retry_once(&marker, now), "a damaged marker counts as none");
        assert!(!super::retry_once(&dir.join("no/such/../\0folder/marker"), now), "a marker that cannot be kept means no second go");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn background_updates_wait_for_picked_apps_but_not_for_offline_library_copies() {
        use crate::catalog::{Actions, Job, Queue};
        let root = std::env::temp_dir().join(format!("discovery-apps-first-{}", std::process::id()));
        let dir = root.join("var/lib/discovery");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!apps_still_setting_up(&root), "no list: nothing to wait for");
        let zim = Job::new("library/wtop", "Wikipedia", Actions { run: vec!["zim:wikipedia/wikipedia_en_top_maxi".into()], ..Default::default() });
        let mut steam = Job::new("games/steam", "Steam", Actions { pacman: vec!["steam".into()], ..Default::default() });
        let write = |jobs: Vec<Job>| std::fs::write(dir.join("setup-queue.json"), serde_json::to_string(&Queue { user: String::new(), jobs, build: String::new() }).unwrap()).unwrap();
        write(vec![zim.clone(), steam.clone()]);
        assert!(apps_still_setting_up(&root));
        steam.done = true;
        write(vec![zim.clone(), steam.clone()]);
        assert!(!apps_still_setting_up(&root), "only a big offline copy is left");
        steam.done = false;
        steam.attempts = crate::setup::MAX_ATTEMPTS;
        write(vec![zim, steam]);
        assert!(!apps_still_setting_up(&root), "a failed app doesn't hold updates back");
        let _ = std::fs::remove_dir_all(&root);
    }

    use super::*;

    #[test]
    fn metered() {
        assert!(metered_from("u 1\n"));
        assert!(metered_from("u 3"));
        assert!(!metered_from("u 2"));
        assert!(!metered_from("u 4"));
        assert!(!metered_from(""));
    }

    #[test]
    fn fingerprint_line() {
        let sudo = "#%PAM-1.0\nauth\t\tinclude\t\tsystem-auth\naccount\t\tinclude\t\tsystem-auth\nsession\t\tinclude\t\tsystem-auth\n";
        let on = pam_with_fingerprint(sudo, true);
        let lines: Vec<&str> = on.lines().collect();
        assert_eq!(lines[0], "#%PAM-1.0");
        assert!(lines[1].contains("pam_fprintd.so") && lines[1].starts_with("-auth"));
        assert_eq!(lines[2], "auth\t\tinclude\t\tsystem-auth");
        assert!(fingerprint_is_on(&on));
        // Turning it on twice adds one line; turning it off restores the file exactly.
        assert_eq!(pam_with_fingerprint(&on, true), on);
        assert_eq!(pam_with_fingerprint(&on, false), sudo);
        assert!(!fingerprint_is_on(sudo));
        // "authentication" in a comment is not an auth rule.
        let odd = "# authentication rules\naccount required pam_unix.so\n";
        assert!(pam_with_fingerprint(odd, true).ends_with("# discovery-fingerprint\n"));
    }

    #[test]
    fn a_finger_works_at_the_administrator_prompt_too() {
        let r = std::env::temp_dir().join(format!("discovery-finger-{}", std::process::id()));
        let _ = fs::remove_dir_all(&r);
        fs::create_dir_all(r.join("etc/pam.d")).unwrap();
        fs::create_dir_all(r.join("usr/lib/pam.d")).unwrap();
        let polkit = "#%PAM-1.0\n\nauth       include      system-auth\naccount    include      system-auth\n";
        fs::write(r.join("usr/lib/pam.d/polkit-1"), polkit).unwrap();
        fs::write(r.join("etc/pam.d/sudo"), "auth include system-auth\n").unwrap();
        let here = r.join("etc/pam.d/polkit-1");
        // Off with nothing on: no file appears.
        assert_eq!(set_fingerprint(&r, false).unwrap(), ["sudo"]);
        assert!(!here.exists());
        for _ in 0..2 {
            assert_eq!(set_fingerprint(&r, true).unwrap(), ["sudo", "polkit-1"]);
            let t = fs::read_to_string(&here).unwrap();
            assert_eq!(t.matches("pam_fprintd.so").count(), 1);
            assert!(t.find("pam_fprintd.so") < t.find("system-auth"), "{t}");
            assert!(t.ends_with(polkit.split_once("\n\n").unwrap().1));
        }
        assert_eq!(set_fingerprint(&r, false).unwrap(), ["sudo", "polkit-1"]);
        assert!(!here.exists(), "the program's own rules count again");
        assert_eq!(fs::read_to_string(r.join("etc/pam.d/sudo")).unwrap(), "auth include system-auth\n");
        let _ = fs::remove_dir_all(&r);
    }

    #[test]
    fn signing_in_once() {
        let stock = "[terminal]\nvt = 1\n\n[default_session]\ncommand = \"cosmic-comp cosmic-greeter\"\nuser = \"cosmic-greeter\"\n";
        assert_eq!(signs_in_automatically(stock), None);
        let on = greeter_with_auto_sign_in(stock, Some("al"));
        assert!(on.starts_with("[terminal]\nvt = 1\n\n[general]\n"), "{on}");
        // Turning it on twice leaves one block; turning it off restores the file.
        assert_eq!(greeter_with_auto_sign_in(&on, Some("al")), on);
        assert_eq!(greeter_with_auto_sign_in(&on, None), stock);
        assert_eq!(signs_in_automatically(&greeter_with_auto_sign_in(&on, Some("sam"))).as_deref(), Some("sam"));
        assert!(on.contains("service = \"discovery-sign-in-once\""));
        assert_eq!(greeter_upgraded(&on), None, "already up to date");
        assert_eq!(greeter_upgraded(stock), None, "nobody signs in automatically");
        let old = format!("{stock}\n# Discovery OS: go straight to the desktop after the drive is unlocked.\n[initial_session]\ncommand = \"start-cosmic\"\nuser = \"al\"\n");
        assert_eq!(greeter_upgraded(&old).as_deref(), Some(on.as_str()));
        // [general] signs in with Discovery's rules while it is on (greetd 0.10.3
        // ignores the [initial_session] service), and gets its own back after.
        let arch = "[terminal]\nvt = 1\n\n[general]\nservice = \"login\"\n\n[default_session]\ncommand = \"cosmic-greeter-start\"\nuser = \"cosmic-greeter\"\n";
        let on = greeter_with_auto_sign_in(arch, Some("al"));
        assert!(on.contains("[general]\n# Discovery OS: before signing in once, service was \"login\"\nservice = \"discovery-sign-in-once\"\n"), "{on}");
        assert_eq!(greeter_with_auto_sign_in(&on, Some("al")), on);
        assert_eq!(greeter_with_auto_sign_in(&on, None), arch);
        assert!(on.contains("[general]") && stock_general(&greeter_with_auto_sign_in(stock, Some("al"))));
        // A 5.2 to 5.4 setup (service only under [initial_session]) is moved over.
        let v52 = format!("{arch}\n# Discovery OS: go straight to the desktop after the drive is unlocked.\n[initial_session]\ncommand = \"start-cosmic\"\nuser = \"al\"\nservice = \"discovery-sign-in-once\"\n");
        assert_eq!(greeter_upgraded(&v52).as_deref(), Some(on.as_str()));
        assert_eq!(greeter_upgraded(&on), None);
    }

    fn stock_general(on: &str) -> bool {
        on.contains("[general]\n# Discovery OS: before signing in once, service was (none)\nservice = \"discovery-sign-in-once\"\n")
    }

    #[test]
    fn hotspot_switch() {
        let d = std::env::temp_dir().join(format!("discovery-policy-{}", std::process::id()));
        std::fs::create_dir_all(d.join("etc/discovery")).unwrap();
        assert!(!hotspot_updates(&d));
        set_hotspot_updates(&d, true).unwrap();
        assert!(hotspot_updates(&d));
        set_hotspot_updates(&d, false).unwrap();
        assert!(!hotspot_updates(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod power_tests {
    use super::*;

    #[test]
    fn watts_from_either_kind_of_battery() {
        assert_eq!(watts_from(Some("12000000\n"), None, None), Some(12.0));
        let w = watts_from(None, Some("800000"), Some("15400000")).unwrap();
        assert!((w - 12.32).abs() < 1e-9);
        assert_eq!(watts_from(None, Some("800000"), None), None);
        assert_eq!(watts_from(Some("garbage"), None, None), None);
    }

    #[test]
    fn on_battery_only_without_a_charger() {
        let t = std::env::temp_dir().join(format!("discovery-onbattery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let mk = |name: &str, files: &[(&str, &str)]| {
            fs::create_dir_all(t.join(name)).unwrap();
            for (f, v) in files {
                fs::write(t.join(name).join(f), v).unwrap();
            }
        };
        mk("BAT1", &[("type", "Battery\n"), ("status", "Discharging\n")]);
        mk("hidpp_battery_0", &[("type", "Battery\n"), ("scope", "Device\n")]);
        assert!(on_battery_at(&t), "no charger listed, battery running down");
        mk("BAT1", &[("capacity", "70\n")]);
        mk("BAT2", &[("type", "Battery\n"), ("present", "0\n"), ("capacity", "0\n")]);
        assert_eq!(battery_percent_at(&t), Some(70), "an empty battery bay is not a flat battery");
        assert!(!system_battery_at(&t.join("BAT2")));
        mk("ucsi0", &[("type", "USB\n"), ("online", "0\n")]);
        assert!(on_battery_at(&t));
        mk("ucsi0", &[("type", "USB\n"), ("online", "1\n")]);
        assert!(!on_battery_at(&t));
        // A USB-C charger on a programmable voltage reports 2, and is still a charger.
        mk("ucsi0", &[("type", "USB\n"), ("online", "2\n")]);
        assert!(!on_battery_at(&t));
        // One port empty, the other charging.
        mk("ucsi1", &[("type", "USB\n"), ("online", "0\n")]);
        assert!(!on_battery_at(&t));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn two_batteries_are_taken_together() {
        let t = std::env::temp_dir().join(format!("discovery-batteries-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let mk = |name: &str, files: &[(&str, &str)]| {
            fs::create_dir_all(t.join(name)).unwrap();
            for (f, v) in files {
                fs::write(t.join(name).join(f), v).unwrap();
            }
        };
        mk("hidpp_battery_0", &[("type", "Battery\n"), ("scope", "Device\n"), ("capacity", "5\n")]);
        assert_eq!(batteries_at(&t), None, "a mouse's battery is not the computer's");
        // One battery: its own percentage, as the desktop shows it.
        mk("BAT0", &[("type", "Battery\n"), ("capacity", "80\n"), ("energy_now", "19000000\n"), ("energy_full", "25000000\n"), ("power_now", "0\n")]);
        assert_eq!(batteries_at(&t), Some(Batteries { percent: Some(80), watts: Some(0.0), left: Some(19.0) }));
        // A second one in use while the first rests.
        mk("BAT1", &[("type", "Battery\n"), ("capacity", "8\n"), ("energy_now", "6000000\n"), ("energy_full", "75000000\n"), ("power_now", "10000000\n")]);
        assert_eq!(batteries_at(&t), Some(Batteries { percent: Some(25), watts: Some(10.0), left: Some(25.0) }));
        // One that does not say: no sum that leaves it out.
        fs::remove_file(t.join("BAT0/energy_now")).unwrap();
        assert_eq!(batteries_at(&t), Some(Batteries { percent: Some(8), watts: Some(10.0), left: None }));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn power_saver_switch_is_on_unless_turned_off() {
        let t = std::env::temp_dir().join(format!("discovery-power-{}", std::process::id()));
        assert!(power_saver_auto(&t));
        set_power_saver_auto(&t, false).unwrap();
        assert!(!power_saver_auto(&t));
        set_power_saver_auto(&t, true).unwrap();
        assert!(power_saver_auto(&t));
        let _ = fs::remove_dir_all(&t);
    }
}
