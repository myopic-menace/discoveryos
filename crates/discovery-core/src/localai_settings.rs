//! The computer's everyday settings, for Local AI: how each one stands now,
//! and changing it at once, without clicking through the screens. Each can be
//! put back (localai_undo.rs). What isn't here has its page in Settings.
//!
//! COSMIC keeps its settings as small files, one per setting, which its parts
//! watch: a changed file counts at once, as if it was changed in Settings.

use crate::util;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What a setting can be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Switch,
    Percent,
    OneOf(&'static [&'static str]),
    /// Minutes, or never.
    Minutes,
    Picture,
    Browser,
}

pub struct Setting {
    pub id: &'static str,
    /// As the person reads it: "Bluetooth is on."
    pub name: &'static str,
    /// What people call it. The first ones are told to the model too.
    pub called: &'static [&'static str],
    pub kind: Kind,
}

pub const ALL: [Setting; 16] = [
    Setting { id: "look", name: "The look", called: &["look", "appearance", "mode", "theme", "color scheme", "colour scheme"], kind: Kind::OneOf(&["light", "dark", "automatic"]) },
    Setting { id: "volume", name: "The volume", called: &["volume", "sound volume", "speaker volume", "sound level"], kind: Kind::Percent },
    Setting { id: "sound", name: "The sound", called: &["sound", "audio", "speakers", "speaker"], kind: Kind::Switch },
    Setting { id: "microphone", name: "The microphone", called: &["microphone", "mic"], kind: Kind::Switch },
    Setting { id: "brightness", name: "The screen's brightness", called: &["brightness", "screen brightness", "display brightness"], kind: Kind::Percent },
    Setting { id: "bluetooth", name: "Bluetooth", called: &["bluetooth"], kind: Kind::Switch },
    Setting { id: "wifi", name: "Wi-Fi", called: &["wifi", "wi fi", "wireless"], kind: Kind::Switch },
    Setting { id: "power", name: "The power mode", called: &["power mode", "power profile", "power"], kind: Kind::OneOf(&["battery saver", "balanced", "performance"]) },
    Setting { id: "do_not_disturb", name: "Do not disturb", called: &["do not disturb", "dnd", "focus mode"], kind: Kind::Switch },
    Setting { id: "tiling", name: "Window tiling", called: &["tiling", "window tiling", "auto tiling", "autotiling", "tile windows"], kind: Kind::Switch },
    Setting { id: "clock_24h", name: "The 24-hour clock", called: &["24 hour clock", "24 hour time", "24h clock", "military time", "screen clock", "clock format", "time format", "clock display"], kind: Kind::Switch },
    Setting { id: "screen_off", name: "Turning the screen off", called: &["screen off time", "screen timeout", "screen off"], kind: Kind::Minutes },
    Setting { id: "sleep_plugged_in", name: "Sleep when plugged in", called: &["sleep when plugged in", "sleep time", "sleep"], kind: Kind::Minutes },
    Setting { id: "sleep_on_battery", name: "Sleep on battery", called: &["sleep on battery"], kind: Kind::Minutes },
    Setting { id: "wallpaper", name: "The wallpaper", called: &["wallpaper", "desktop background", "background picture", "background"], kind: Kind::Picture },
    Setting { id: "browser", name: "The default browser", called: &["default browser", "default web browser", "browser"], kind: Kind::Browser },
];

/// The setting these words name.
pub fn named(words: &str) -> Option<&'static Setting> {
    let w = flat(words);
    let w = w.trim_start_matches("the ").trim_start_matches("my ").trim_end_matches(" setting").trim_end_matches(" settings");
    ALL.iter().find(|s| flat(s.id) == w || s.called.contains(&w))
}

/// Small letters and numbers, one blank between words.
pub fn flat(t: &str) -> String {
    t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Runs a program: (it worked, what it printed). None: it isn't here.
pub type Ask<'a> = &'a dyn Fn(&[&str]) -> Option<(bool, String)>;

/// The computer the settings are on; something else in tests.
pub struct Here<'a> {
    pub ask: Ask<'a>,
    pub home: PathBuf,
    /// Where COSMIC keeps what a setting is until somebody changes it.
    pub sys: PathBuf,
}

fn ask_for_real(argv: &[&str]) -> Option<(bool, String)> {
    if cfg!(test) || !util::have(argv[0]) {
        return None;
    }
    let o = util::run_env(&[&["timeout", "-k", "2", "12"], argv].concat(), &[("LC_ALL", "C.UTF-8")], None).ok()?;
    Some((o.code == 0, o.out))
}

const DAEMON: [&str; 3] = ["com.system76.CosmicSettingsDaemon", "/com/system76/CosmicSettingsDaemon", "com.system76.CosmicSettingsDaemon"];
const SINK: &str = "@DEFAULT_SINK@";
const SOURCE: &str = "@DEFAULT_SOURCE@";
const NOT_HERE: &str = "this computer doesn't have that setting";

impl Here<'_> {
    pub fn real(home: &Path) -> Here<'static> {
        // The jobs with real models have a made-up desktop in their home.
        Here { ask: &ask_for_real, home: home.into(), sys: if cfg!(test) { home.join("cosmic") } else { "/usr/share/cosmic".into() } }
    }

    fn say(&self, argv: &[&str]) -> Option<String> {
        (self.ask)(argv).filter(|o| o.0).map(|o| o.1.trim().to_string())
    }

    fn does(&self, argv: &[&str]) -> Result<(), String> {
        match (self.ask)(argv) {
            Some((true, _)) => Ok(()),
            Some(_) => Err("the system didn't take the change".into()),
            None => Err(NOT_HERE.into()),
        }
    }

    fn file(&self, part: &str, key: &str) -> PathBuf {
        self.home.join(".config/cosmic").join(part).join("v1").join(key)
    }

    /// One of COSMIC's settings: the person's own, or what it is at first.
    fn cosmic(&self, part: &str, key: &str) -> Option<String> {
        util::read_opt(&self.file(part, key)).or_else(|| util::read_opt(&self.sys.join(part).join("v1").join(key))).map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }

    fn set_cosmic(&self, part: &str, key: &str, to: &str) -> Result<(), String> {
        // Not a COSMIC desktop: writing its files would change nothing.
        if !self.sys.is_dir() && !self.home.join(".config/cosmic").is_dir() {
            return Err(NOT_HERE.into());
        }
        let f = self.file(part, key);
        std::fs::create_dir_all(f.parent().expect("a folder")).map_err(|e| e.to_string())?;
        util::write_atomic(&f, to.as_bytes(), 0o644).map_err(|e| e.to_string())
    }

    fn cosmic_switch(&self, part: &str, key: &str, first: bool) -> Option<String> {
        self.sys.is_dir().then(|| on_off(self.cosmic(part, key).map_or(first, |t| t == "true")))
    }

    fn minutes(&self, key: &str, first: u32) -> Option<String> {
        if !self.sys.is_dir() {
            return None;
        }
        let t = self.cosmic("com.system76.CosmicIdle", key).unwrap_or_else(|| format!("Some({})", first * 60_000));
        Some(match t.strip_prefix("Some(").and_then(|t| t.strip_suffix(')')).and_then(|n| n.trim().parse::<u32>().ok()) {
            Some(ms) => minutes_words(ms.div_ceil(60_000)),
            None => "never".into(),
        })
    }

    fn mute(&self, what: &str, of: &str) -> Option<String> {
        self.say(&["pactl", what, of]).map(|t| on_off(!t.contains("yes")))
    }

    fn light(&self) -> Option<(i64, i64)> {
        let one = |p: &str| self.say(&["busctl", "--user", "get-property", DAEMON[0], DAEMON[1], DAEMON[2], p])?.strip_prefix("i ")?.trim().parse::<i64>().ok();
        Some((one("DisplayBrightness")?, one("MaxDisplayBrightness")?)).filter(|(now, most)| *now >= 0 && *most > 0)
    }

    /// Where the wallpaper's settings are: newer versions of COSMIC keep one
    /// for the light look and one for the dark.
    fn papers(&self) -> Vec<String> {
        const ONE: &str = "com.system76.CosmicBackground";
        let two: Vec<String> = ["Dark", "Light"].iter().map(|m| format!("{ONE}.{m}")).filter(|p| self.home.join(".config/cosmic").join(p).is_dir() || self.sys.join(p).is_dir()).collect();
        if two.is_empty() { vec![ONE.into()] } else { two }
    }

    /// How a setting stands now, in the words `set` takes. None: it isn't here.
    pub fn get(&self, id: &str) -> Option<String> {
        const MODE: &str = "com.system76.CosmicTheme.Mode";
        Some(match id {
            "look" => {
                if self.cosmic_switch(MODE, "auto_switch", false)? == "on" {
                    return Some("automatic".into());
                }
                if self.cosmic_switch(MODE, "is_dark", true)? == "on" { "dark".into() } else { "light".into() }
            }
            "volume" => format!("{}%", self.say(&["pactl", "get-sink-volume", SINK])?.split('/').map(str::trim).find_map(|p| p.strip_suffix('%'))?.trim().parse::<u32>().ok()?),
            "sound" => self.mute("get-sink-mute", SINK)?,
            "microphone" => self.mute("get-source-mute", SOURCE)?,
            "brightness" => {
                let (now, most) = self.light()?;
                format!("{}%", (now * 100 + most / 2) / most)
            }
            "bluetooth" => {
                let t = self.say(&["bluetoothctl", "show"]).filter(|t| t.contains("Powered:"))?;
                on_off(t.contains("Powered: yes"))
            }
            "wifi" => {
                // A computer without a Wi-Fi chip says "enabled" too.
                if !self.say(&["nmcli", "-t", "-f", "TYPE", "device"])?.lines().any(|l| l.trim() == "wifi") {
                    return None;
                }
                on_off(self.say(&["nmcli", "radio", "wifi"])? == "enabled")
            }
            "power" => match self.say(&["powerprofilesctl", "get"])?.as_str() {
                "power-saver" => "battery saver".into(),
                x => x.into(),
            },
            "do_not_disturb" => self.cosmic_switch("com.system76.CosmicNotifications", "do_not_disturb", false)?,
            "tiling" => self.cosmic_switch("com.system76.CosmicComp", "autotile", false)?,
            "clock_24h" => self.cosmic_switch("com.system76.CosmicAppletTime", "military_time", false)?,
            "screen_off" => self.minutes("screen_off_time", 15)?,
            "sleep_plugged_in" => self.minutes("suspend_on_ac_time", 30)?,
            "sleep_on_battery" => self.minutes("suspend_on_battery_time", 15)?,
            "wallpaper" => {
                // The one of the look that is on.
                let dark = self.cosmic_switch(MODE, "is_dark", true)? == "on";
                let all = self.papers();
                let part = if all.len() > 1 && !dark { &all[1] } else { &all[0] };
                crate::bringback::wallpaper_file(&self.cosmic(part, "all")?)?
            }
            "browser" => self.say(&["xdg-mime", "query", "default", "x-scheme-handler/https"])?.trim_end_matches(".desktop").to_string(),
            _ => return None,
        })
    }

    /// Change one. `to` is a value `get` gives, or one `meant` made.
    pub fn set(&self, id: &str, to: &str) -> Result<(), String> {
        const MODE: &str = "com.system76.CosmicTheme.Mode";
        let on = to == "on";
        let percent = || to.trim_end_matches('%').parse::<i64>().ok().filter(|n| (0..=100).contains(n)).ok_or_else(|| "that isn't between 0% and 100%".to_string());
        let idle = |key: &str| {
            let ms = if to == "never" { "None".to_string() } else { format!("Some({})", to.split(' ').next().and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=1440).contains(n)).ok_or("that isn't a number of minutes")? * 60_000) };
            self.set_cosmic("com.system76.CosmicIdle", key, &ms)
        };
        match id {
            "look" => {
                // First the switch: with it on, the sun decides.
                self.set_cosmic(MODE, "auto_switch", if to == "automatic" { "true" } else { "false" })?;
                if to == "automatic" { Ok(()) } else { self.set_cosmic(MODE, "is_dark", if to == "dark" { "true" } else { "false" }) }
            }
            "volume" => self.does(&["pactl", "set-sink-volume", SINK, &format!("{}%", percent()?)]),
            "sound" => self.does(&["pactl", "set-sink-mute", SINK, if on { "0" } else { "1" }]),
            "microphone" => self.does(&["pactl", "set-source-mute", SOURCE, if on { "0" } else { "1" }]),
            "brightness" => {
                let (_, most) = self.light().ok_or("this screen's brightness can only be changed with its own buttons")?;
                self.does(&["busctl", "--user", "set-property", DAEMON[0], DAEMON[1], DAEMON[2], "DisplayBrightness", "i", &((percent()? * most + 50) / 100).max(1).to_string()])
            }
            "bluetooth" => {
                if on {
                    let _ = self.does(&["rfkill", "unblock", "bluetooth"]);
                    if !cfg!(test) {
                        std::thread::sleep(Duration::from_millis(800));
                    }
                }
                self.does(&["bluetoothctl", "power", to])
            }
            "wifi" => self.does(&["nmcli", "radio", "wifi", to]),
            "power" => self.does(&["powerprofilesctl", "set", if to == "battery saver" { "power-saver" } else { to }]),
            "do_not_disturb" => self.set_cosmic("com.system76.CosmicNotifications", "do_not_disturb", yes_no(on)),
            "tiling" => self.set_cosmic("com.system76.CosmicComp", "autotile", yes_no(on)),
            "clock_24h" => self.set_cosmic("com.system76.CosmicAppletTime", "military_time", yes_no(on)),
            "screen_off" => idle("screen_off_time"),
            "sleep_plugged_in" => idle("suspend_on_ac_time"),
            "sleep_on_battery" => idle("suspend_on_battery_time"),
            "wallpaper" => {
                if !Path::new(to).is_file() || to.contains(['"', '\\', '\n']) {
                    return Err("that picture isn't there".into());
                }
                if self.papers().iter().any(|p| self.cosmic(p, "same-on-all").as_deref() == Some("false")) {
                    return Err("each screen has a wallpaper of its own, which is changed on the Wallpaper page of Settings".into());
                }
                for part in self.papers() {
                    let now = self.cosmic(&part, "all").unwrap_or_default();
                    let new = with_picture(&now, to).ok_or("how the wallpaper is set can't be read here")?;
                    self.set_cosmic(&part, "all", &new)?;
                }
                Ok(())
            }
            "browser" => {
                let entry = format!("{to}.desktop");
                self.does(&["xdg-mime", "default", &entry, "x-scheme-handler/https", "x-scheme-handler/http"])
            }
            _ => Err(NOT_HERE.into()),
        }
    }

    /// A reason to ask first, although it was asked for: the mouse and the
    /// keyboard may hang on it.
    pub fn careful(&self, id: &str, to: &str) -> Option<String> {
        if id != "bluetooth" || to != "off" {
            return None;
        }
        let list = self.say(&["bluetoothctl", "devices", "Connected"])?;
        let on_it: Vec<String> = list.lines().filter_map(|l| l.trim().strip_prefix("Device ")?.split_once(' ')).filter(|(a, _)| self.say(&["bluetoothctl", "info", a]).is_some_and(|t| ["input-mouse", "input-keyboard", "input-tablet"].iter().any(|k| t.contains(k)))).map(|(_, n)| n.to_string()).collect();
        (!on_it.is_empty()).then(|| format!("{} {} connected over Bluetooth and will stop working", on_it.join(" and "), if on_it.len() == 1 { "is" } else { "are" }))
    }
}

/// The wallpaper's setting with another picture in it.
fn with_picture(now: &str, file: &str) -> Option<String> {
    let new = format!("source: Path(\"{file}\")");
    if now.trim().is_empty() {
        return Some(format!("(\n    output: \"all\",\n    {new},\n    filter_by_theme: false,\n    rotation_frequency: 900,\n    filter_method: Lanczos,\n    scaling_mode: Zoom,\n    sampling_method: Alphanumeric,\n)"));
    }
    let from = now.find("source:")?;
    // Up to the bracket that closes it: Path("...") or Color(Gradient((...))).
    let (mut deep, mut quoted, mut end) = (0, false, None);
    for (i, c) in now[from..].char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => deep += 1,
            ')' if !quoted => {
                deep -= 1;
                if deep == 0 {
                    end = Some(from + i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    Some(format!("{}{new}{}", &now[..from], &now[end?..]))
}

fn on_off(on: bool) -> String {
    if on { "on" } else { "off" }.into()
}

fn yes_no(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

fn minutes_words(n: u32) -> String {
    format!("{n} minute{}", if n == 1 { "" } else { "s" })
}

/// What a setting is to become, from the words a person or a model uses.
/// `now` is how it stands, for "up" and "down".
pub fn meant(s: &Setting, said: &str, now: Option<&str>) -> Result<String, String> {
    let t = said.trim().to_lowercase();
    let t = t.trim_start_matches("to ").trim_end_matches('.').trim();
    let number = || t.split(|c: char| !c.is_ascii_digit()).find(|w| !w.is_empty()).and_then(|n| n.parse::<u32>().ok());
    match s.kind {
        Kind::Switch => match t {
            "on" | "true" | "yes" | "enable" | "enabled" | "1" | "unmuted" | "unmute" => Ok("on".into()),
            "off" | "false" | "no" | "disable" | "disabled" | "0" | "muted" | "mute" => Ok("off".into()),
            "toggle" | "switch" => now.map(|n| on_off(n == "off")).ok_or_else(|| NOT_HERE.into()),
            // A small model names the clock it wants instead of on or off.
            _ if s.id == "clock_24h" && (number() == Some(24) || t.contains("military")) => Ok("on".into()),
            _ if s.id == "clock_24h" && (number() == Some(12) || t == "am/pm") => Ok("off".into()),
            _ => Err(format!("{} can be on or off", s.name)),
        },
        Kind::Percent => {
            let was = now.and_then(|n| n.trim_end_matches('%').parse::<i64>().ok());
            let step = number().map_or(10, i64::from);
            let to = match t.split(' ').next().unwrap_or("") {
                "up" | "more" | "higher" | "louder" | "brighter" | "increase" => was.ok_or(NOT_HERE)? + step,
                "down" | "less" | "lower" | "quieter" | "dimmer" | "darker" | "decrease" => was.ok_or(NOT_HERE)? - step,
                "max" | "maximum" | "full" => 100,
                "half" => 50,
                "min" | "minimum" => if s.id == "volume" { 0 } else { 1 },
                _ => {
                    let n = number().filter(|n| *n <= 100 && !t.starts_with('-')).ok_or_else(|| format!("{} goes from 0% to 100%", s.name))?;
                    i64::from(n)
                }
            };
            Ok(format!("{}%", to.clamp(if s.id == "brightness" { 1 } else { 0 }, 100)))
        }
        Kind::OneOf(all) => {
            let t = t.trim_end_matches(" mode").trim_end_matches(" theme").trim_end_matches(" look");
            let t = match t {
                "auto" | "automatically" => "automatic",
                "power saver" | "power-saver" | "saver" | "battery" | "low power" | "quiet" => "battery saver",
                "fast" | "high performance" | "full speed" => "performance",
                "normal" => "balanced",
                x => x,
            };
            all.iter().find(|x| **x == t).map(|x| x.to_string()).ok_or_else(|| format!("{} can be {}", s.name, all.join(", ")))
        }
        Kind::Minutes => {
            if matches!(t, "never" | "off" | "0" | "none") {
                return Ok("never".into());
            }
            let n = number().ok_or_else(|| format!("{} takes a number of minutes, or never", s.name))?;
            let n = if t.contains("hour") { n.saturating_mul(60) } else { n };
            if t.contains("second") || !(1..=1440).contains(&n) {
                return Err(format!("{} takes 1 minute to a day, or never", s.name));
            }
            Ok(minutes_words(n))
        }
        Kind::Picture | Kind::Browser => Ok(said.trim().to_string()),
    }
}

/// "Bluetooth is off now."
pub fn words(s: &Setting, to: &str) -> String {
    match (s.id, to) {
        ("look", "automatic") => "The look follows the sun now: light by day, dark at night.".into(),
        ("look", x) => format!("The {x} look is on."),
        ("sound", "off") => "The sound is muted.".into(),
        ("microphone", "off") => "The microphone is muted.".into(),
        ("power", x) => format!("The power mode is {x} now."),
        ("screen_off", "never") => "The screen stays on.".into(),
        ("screen_off", x) => format!("The screen turns off after {x}."),
        ("sleep_plugged_in", "never") => "The computer doesn't go to sleep while it's plugged in.".into(),
        ("sleep_plugged_in", x) => format!("Plugged in, the computer goes to sleep after {x}."),
        ("sleep_on_battery", "never") => "The computer doesn't go to sleep on battery.".into(),
        ("sleep_on_battery", x) => format!("On battery, the computer goes to sleep after {x}."),
        ("wallpaper", x) => format!("{} is your wallpaper now.", Path::new(x).file_name().map_or(x.into(), |n| n.to_string_lossy())),
        ("browser", x) => format!("{x} opens your links now."),
        (_, x) => format!("{} is {} now.", s.name, if matches!(s.kind, Kind::Percent) { format!("at {x}") } else { x.to_string() }),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashMap;

    /// A computer that isn't there, with its settings in a list.
    pub(crate) struct Toy(pub RefCell<HashMap<String, String>>, pub RefCell<Vec<String>>);
    impl Toy {
        pub(crate) fn new() -> Toy {
            Toy(RefCell::new([("vol", "40"), ("mute", "no"), ("bt", "yes"), ("wifi", "enabled"), ("light", "50"), ("power", "balanced"), ("browser", "firefox.desktop")].map(|(a, b)| (a.to_string(), b.to_string())).into()), RefCell::default())
        }
        pub(crate) fn run(&self, a: &[&str]) -> Option<(bool, String)> {
            self.1.borrow_mut().push(a.join(" "));
            let mut m = self.0.borrow_mut();
            let last = a[a.len() - 1].to_string();
            Some((true, match (a[0], a.get(1).copied().unwrap_or("")) {
                ("pactl", "get-sink-volume") => format!("Volume: front-left: 26214 /  {}% / -23.87 dB,   front-right: 26214 /  40% / -23.87 dB", m["vol"]),
                ("pactl", "set-sink-volume") => { m.insert("vol".into(), last.trim_end_matches('%').into()); String::new() }
                ("pactl", "get-sink-mute") => format!("Mute: {}", m["mute"]),
                ("pactl", "set-sink-mute") => { m.insert("mute".into(), if last == "1" { "yes" } else { "no" }.into()); String::new() }
                ("bluetoothctl", "show") => format!("Controller AA\n\tPowered: {}\n", m["bt"]),
                ("bluetoothctl", "power") => { m.insert("bt".into(), if last == "on" { "yes" } else { "no" }.into()); String::new() }
                ("bluetoothctl", "devices") => "Device AA:BB MX Master 3\nDevice CC:DD Headphones\n".into(),
                ("bluetoothctl", "info") => if last == "AA:BB" { "Icon: input-mouse".into() } else { "Icon: audio-headset".into() },
                ("nmcli", "-t") => "ethernet\nwifi\n".into(),
                ("nmcli", "radio") => if a.len() == 3 { m["wifi"].clone() } else { m.insert("wifi".into(), if last == "on" { "enabled" } else { "disabled" }.into()); String::new() },
                ("busctl", _) if a[2] == "get-property" => if last == "DisplayBrightness" { format!("i {}", m["light"]) } else { "i 200".into() },
                ("busctl", _) => { m.insert("light".into(), last); String::new() }
                ("powerprofilesctl", "get") => m["power"].clone(),
                ("powerprofilesctl", "set") => { m.insert("power".into(), last); String::new() }
                ("xdg-mime", "query") => m["browser"].clone(),
                ("xdg-mime", "default") => { m.insert("browser".into(), a[2].into()); String::new() }
                _ => return None,
            }))
        }
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sys")).unwrap();
        d
    }

    #[test]
    fn every_setting_is_read_changed_and_put_back() {
        let d = folder("all");
        std::fs::write(d.join("a b.jpg"), "x").unwrap();
        std::fs::write(d.join("first.png"), "x").unwrap();
        let paper = d.join("sys/com.system76.CosmicBackground/v1");
        std::fs::create_dir_all(&paper).unwrap();
        std::fs::write(paper.join("all"), format!("(output: \"all\", source: Path(\"{}\"), filter_by_theme: true, rotation_frequency: 300, scaling_mode: Zoom)", d.join("first.png").display())).unwrap();
        let toy = Toy::new();
        let ask = |a: &[&str]| toy.run(a);
        let h = Here { ask: &ask, home: d.join("home"), sys: d.join("sys") };
        for (id, first, to) in [("look", "dark", "light"), ("look", "dark", "automatic"), ("volume", "40%", "70%"), ("sound", "on", "off"), ("brightness", "25%", "60%"), ("bluetooth", "on", "off"), ("wifi", "on", "off"), ("power", "balanced", "battery saver"), ("do_not_disturb", "off", "on"), ("tiling", "off", "on"), ("clock_24h", "off", "on"), ("screen_off", "15 minutes", "never"), ("sleep_plugged_in", "30 minutes", "1 minute"), ("sleep_on_battery", "15 minutes", "45 minutes"), ("wallpaper", d.join("first.png").to_str().unwrap(), d.join("a b.jpg").to_str().unwrap()), ("browser", "firefox", "com.brave.Browser")] {
            assert_eq!(h.get(id).as_deref(), Some(first), "{id}");
            h.set(id, to).unwrap();
            assert_eq!(h.get(id).as_deref(), Some(to), "{id}");
            h.set(id, first).unwrap();
            assert_eq!(h.get(id).as_deref(), Some(first), "{id}");
        }
        // What else the wallpaper had is still there.
        let t = std::fs::read_to_string(d.join("home/.config/cosmic/com.system76.CosmicBackground/v1/all")).unwrap();
        assert!(t.contains("filter_by_theme: true") && t.contains("rotation_frequency: 300"), "{t}");
        assert!(h.set("wallpaper", "/nowhere.png").is_err() && h.set("volume", "300%").is_err() && h.set("nonsense", "on").is_err());
        assert!(h.careful("bluetooth", "off").unwrap().starts_with("MX Master 3 is connected") && h.careful("bluetooth", "on").is_none() && h.careful("wifi", "off").is_none());
        // Every one has a name of its own, and is found by it.
        for s in &ALL {
            assert!(s.called.iter().all(|c| named(c).unwrap().id == s.id && flat(c) == *c), "{}", s.id);
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_computer_without_it_says_so() {
        let d = folder("none");
        let none = |_: &[&str]| None;
        let h = Here { ask: &none, home: d.join("home"), sys: d.join("nothing") };
        for s in &ALL {
            assert_eq!(h.get(s.id), None, "{}", s.id);
            assert!(h.set(s.id, "on").is_err(), "{}", s.id);
        }
        assert!(!d.join("home").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn two_wallpapers_and_plain_colours() {
        let d = folder("two");
        for m in ["Dark", "Light"] {
            let p = d.join(format!("home/.config/cosmic/com.system76.CosmicBackground.{m}/v1"));
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("all"), "(output: \"all\", source: Color(Gradient((colors: [(0.1, 0.2, 0.3)], radius: 180.0))), filter_by_theme: false)").unwrap();
        }
        std::fs::write(d.join("x.png"), "x").unwrap();
        let none = |_: &[&str]| None;
        let h = Here { ask: &none, home: d.join("home"), sys: d.join("sys") };
        h.set("wallpaper", d.join("x.png").to_str().unwrap()).unwrap();
        for m in ["Dark", "Light"] {
            let t = std::fs::read_to_string(d.join(format!("home/.config/cosmic/com.system76.CosmicBackground.{m}/v1/all"))).unwrap();
            assert_eq!(t, format!("(output: \"all\", source: Path(\"{}\"), filter_by_theme: false)", d.join("x.png").display()));
        }
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn values_are_read_as_people_say_them() {
        let m = |id: &str, t: &str, now: &str| meant(named(id).unwrap(), t, Some(now));
        for (said, is) in [("clock_24h", "on"), ("24 hours", "on"), ("military time", "on"), ("12-hour", "off"), ("off", "off")] {
            assert_eq!(m("clock_24h", said, "off").as_deref(), Ok(is), "{said}");
        }
        assert!(m("clock_24h", "blue", "off").is_err());
        for (id, t, now, want) in [("volume", "30", "40%", "30%"), ("volume", "up", "95%", "100%"), ("volume", "down 20", "50%", "30%"), ("volume", "half", "", "50%"), ("brightness", "0%", "", "1%"), ("look", "dark mode", "", "dark"), ("look", "Auto", "", "automatic"), ("bluetooth", "toggle", "on", "off"), ("power", "power-saver", "", "battery saver"), ("screen_off", "10 min", "", "10 minutes"), ("screen_off", "1 hour", "", "60 minutes"), ("screen_off", "never", "", "never"), ("mic", "muted", "", "off")] {
            assert_eq!(m(id, t, now).as_deref(), Ok(want), "{id} {t}");
        }
        for (id, t) in [("volume", "300"), ("volume", "purple"), ("volume", "-5"), ("look", "pink"), ("bluetooth", "42"), ("screen_off", "30 seconds"), ("screen_off", "0.5 years of hours 9999")] {
            assert!(m(id, t, "x").is_err(), "{id} {t}");
        }
    }
}
