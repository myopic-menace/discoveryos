//! Mouse buttons (5.25): what the extra buttons of a mouse do, for the mice
//! Discovery knows how to draw: the Logitech MX Master 3 and MX Master 4
//! (through Solaar's rules) and the Logitech Pebble (through keyd).
//!
//! Ground Control › Settings › Mouse buttons and `discovery mouse` both work
//! from one small file, ~/.config/discovery/mouse.conf. Applying it:
//! - MX mice: Discovery's button rules are written into Solaar's own
//!   ~/.config/solaar/rules.yaml (any other rules there are kept as they are),
//!   each changed button is diverted with `solaar config`, and Solaar is
//!   restarted hidden so it reads them. Nothing needs the password.
//! - Pebble: /etc/keyd/pebble.conf, as root (`discovery mouse keyd ...`).
//!
//! The first time, the file is made from what is already there: the rules
//! in rules.yaml and /etc/keyd/pebble.conf, so nothing changes until the
//! person changes it.

use crate::util::{self, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CONF: &str = ".config/discovery/mouse.conf";
pub const RULES: &str = ".config/solaar/rules.yaml";
pub const KEYD_CONF: &str = "/etc/keyd/pebble.conf";
const SOLAAR: &str = "/usr/bin/solaar";

/// The mice Discovery can show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Model {
    Mx3,
    Mx4,
    Pebble,
}

pub const MODELS: [Model; 3] = [Model::Mx3, Model::Mx4, Model::Pebble];

/// One button that can be changed: its id in mouse.conf, its name, where it
/// is (as on the picture), and Solaar's name for it (MX mice).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Button {
    pub id: &'static str,
    pub name: &'static str,
    pub place: &'static str,
    pub solaar: &'static str,
    /// Can be held and moved for four more actions (Solaar's Mouse Gestures).
    pub gestures: bool,
}

const fn b(id: &'static str, name: &'static str, place: &'static str, solaar: &'static str, gestures: bool) -> Button {
    Button { id, name, place, solaar, gestures }
}

const MX3_BUTTONS: [Button; 5] = [
    b("middle", "Wheel click", "Press the scroll wheel", "Middle Button", false),
    b("shift", "Behind the wheel", "The small button behind the wheel", "Smart Shift", false),
    b("fwd", "Front side button", "Side, the front one of the pair", "Forward Button", false),
    b("back", "Back side button", "Side, the back one of the pair", "Back Button", false),
    b("gesture", "Thumb rest", "Press down on the thumb rest", "Mouse Gesture Button", true),
];
const MX4_BUTTONS: [Button; 5] = [
    b("middle", "Wheel click", "Press the scroll wheel", "Middle Button", false),
    b("shift", "Behind the wheel", "The small button behind the wheel", "Smart Shift", false),
    b("gesture", "Front side button", "Side, the front one of the three small buttons", "Mouse Gesture Button", true),
    b("fwd", "Middle side button", "Side, the middle small button", "Forward Button", false),
    b("back", "Back side button", "Side, the back small button", "Back Button", false),
];
const PEBBLE_BUTTONS: [Button; 1] = [b("middle", "Wheel click", "Press the scroll wheel", "middlemouse", false)];

impl Model {
    pub fn id(self) -> &'static str {
        match self {
            Model::Mx3 => "mx3",
            Model::Mx4 => "mx4",
            Model::Pebble => "pebble",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Model::Mx3 => "MX Master 3",
            Model::Mx4 => "MX Master 4",
            Model::Pebble => "Pebble",
        }
    }
    pub fn from_id(s: &str) -> Option<Model> {
        MODELS.into_iter().find(|m| m.id() == s.trim().to_lowercase() || m.name().eq_ignore_ascii_case(s.trim()))
    }
    pub fn solaar(self) -> bool {
        matches!(self, Model::Mx3 | Model::Mx4)
    }
    /// The buttons that can be changed, in the order of the numbers on the picture.
    pub fn buttons(self) -> Vec<Button> {
        match self {
            Model::Mx3 => MX3_BUTTONS.to_vec(),
            Model::Mx4 => MX4_BUTTONS.to_vec(),
            Model::Pebble => PEBBLE_BUTTONS.to_vec(),
        }
    }
    pub fn button(self, id: &str) -> Option<Button> {
        self.buttons().into_iter().find(|b| b.id == id)
    }
    /// Which model a Logitech product id is (lowercase hex, as in
    /// /proc/bus/input/devices). A mouse on a Unifying or Bolt receiver has
    /// its own wireless id there, not the receiver's. Used when the kernel
    /// could not read the mouse's name and calls it "Logitech Wireless
    /// Device PID:4082" (5.35).
    pub fn from_product_id(vendor: &str, product: &str) -> Option<Model> {
        if !vendor.eq_ignore_ascii_case("046d") {
            return None;
        }
        match product.to_lowercase().as_str() {
            // MX Master 3 (receiver, Bluetooth), 3 for Business, 3S. (4093 is
            // not one: that is the PRO X Wireless, a gaming mouse.)
            "4082" | "b023" | "b028" | "b034" => Some(Model::Mx3),
            "b042" => Some(Model::Mx4),
            // The receiver, Bluetooth.
            "4080" | "b021" => Some(Model::Pebble),
            _ => None,
        }
    }

    /// Which model a device name (from the kernel or Solaar) is.
    pub fn from_device_name(name: &str) -> Option<Model> {
        // Spaces left out: the MX Master 3 for Mac calls itself "MX Master3 Mac".
        let n: String = name.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
        if n.contains("mxmaster4") {
            Some(Model::Mx4)
        } else if n.contains("mxmaster3") {
            Some(Model::Mx3)
        } else if n.contains("pebble") {
            Some(Model::Pebble)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------- actions

/// What a button does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// What it does out of the box.
    Default,
    /// Press these keys together, written "Ctrl+Super+Down".
    Keys(String),
    /// Start or stop dictation (`discovery dictate`).
    Dictate,
    /// Dictate while held: starts on press, stops on release (Solaar only).
    DictateHold,
    /// Hold the button and move the mouse: up, down, left, right.
    Gestures(Vec<Action>),
}

/// Ready-made actions: what people see, and the keys. Copy and Paste use the
/// Insert keys, which also work in the terminal (the owner's choice).
pub const PRESETS: [(&str, &str); 19] = [
    ("Copy", "Ctrl+Insert"),
    ("Paste", "Shift+Insert"),
    ("Undo", "Ctrl+Z"),
    ("Enter", "Enter"),
    ("Back, in a browser or Files", "Alt+Left"),
    ("Forward, in a browser or Files", "Alt+Right"),
    ("Next workspace", "Ctrl+Super+Down"),
    ("Previous workspace", "Ctrl+Super+Up"),
    ("Move window to the next workspace", "Ctrl+Super+Shift+Down"),
    ("Move window to the previous workspace", "Ctrl+Super+Shift+Up"),
    ("Workspaces overview", "Super+W"),
    ("App launcher", "Super"),
    ("Close the window", "Super+Q"),
    ("Play or pause", "Play"),
    ("Next track", "Next"),
    ("Mute", "Mute"),
    ("Volume up", "VolumeUp"),
    ("Volume down", "VolumeDown"),
    ("Screenshot", "Print"),
];

pub const DIRECTIONS: [&str; 4] = ["Up", "Down", "Left", "Right"];

impl Action {
    /// A short name for people.
    pub fn label(&self) -> String {
        match self {
            Action::Default => "What it does normally".into(),
            Action::Keys(k) => match PRESETS.iter().find(|p| p.1 == k) {
                Some((name, _)) => (*name).to_string(),
                None => k.clone(),
            },
            Action::Dictate => "Dictation, press to start and stop".into(),
            Action::DictateHold => "Dictation, hold to talk".into(),
            Action::Gestures(_) => "Gestures: hold and move".into(),
        }
    }

    /// As written in mouse.conf.
    pub fn to_conf(&self) -> String {
        match self {
            Action::Default => "default".into(),
            Action::Keys(k) => format!("keys {k}"),
            Action::Dictate => "dictate".into(),
            Action::DictateHold => "dictate-hold".into(),
            Action::Gestures(g) => format!("gestures {}", g.iter().map(|a| a.to_conf()).collect::<Vec<_>>().join(" ; ")),
        }
    }

    pub fn from_conf(s: &str) -> Option<Action> {
        let s = s.trim();
        let (word, rest) = s.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((s, ""));
        Some(match word {
            "default" => Action::Default,
            "dictate" => Action::Dictate,
            "dictate-hold" => Action::DictateHold,
            "keys" => Action::Keys(normalize(rest)?),
            "gestures" => {
                let mut g: Vec<Action> = rest.split(';').map(|p| Action::from_conf(p).filter(|a| !matches!(a, Action::Gestures(_))).unwrap_or(Action::Default)).collect();
                g.resize(4, Action::Default);
                g.truncate(4);
                Action::Gestures(g)
            }
            _ => return None,
        })
    }
}

/// One key Discovery knows: how people write it, X11's name (Solaar) and keyd's name.
struct Key {
    name: &'static str,
    x11: &'static str,
    keyd: &'static str,
}

const MODS: [Key; 4] = [
    Key { name: "Ctrl", x11: "Control_L", keyd: "C" },
    Key { name: "Super", x11: "Super_L", keyd: "M" },
    Key { name: "Shift", x11: "Shift_L", keyd: "S" },
    Key { name: "Alt", x11: "Alt_L", keyd: "A" },
];

const KEYS: [Key; 26] = [
    Key { name: "Up", x11: "Up", keyd: "up" },
    Key { name: "Down", x11: "Down", keyd: "down" },
    Key { name: "Left", x11: "Left", keyd: "left" },
    Key { name: "Right", x11: "Right", keyd: "right" },
    Key { name: "Enter", x11: "Return", keyd: "enter" },
    Key { name: "Insert", x11: "Insert", keyd: "insert" },
    Key { name: "Delete", x11: "Delete", keyd: "delete" },
    Key { name: "Home", x11: "Home", keyd: "home" },
    Key { name: "End", x11: "End", keyd: "end" },
    Key { name: "PageUp", x11: "Prior", keyd: "pageup" },
    Key { name: "PageDown", x11: "Next", keyd: "pagedown" },
    Key { name: "Tab", x11: "Tab", keyd: "tab" },
    Key { name: "Esc", x11: "Escape", keyd: "esc" },
    Key { name: "Space", x11: "space", keyd: "space" },
    Key { name: "Backspace", x11: "BackSpace", keyd: "backspace" },
    Key { name: "Print", x11: "Print", keyd: "sysrq" },
    Key { name: "Play", x11: "XF86_AudioPlay", keyd: "playpause" },
    Key { name: "Next", x11: "XF86_AudioNext", keyd: "nextsong" },
    Key { name: "Previous", x11: "XF86_AudioPrev", keyd: "previoussong" },
    Key { name: "Mute", x11: "XF86_AudioMute", keyd: "mute" },
    Key { name: "VolumeUp", x11: "XF86_AudioRaiseVolume", keyd: "volumeup" },
    Key { name: "VolumeDown", x11: "XF86_AudioLowerVolume", keyd: "volumedown" },
    Key { name: "Minus", x11: "minus", keyd: "minus" },
    Key { name: "Plus", x11: "plus", keyd: "equal" },
    Key { name: "Comma", x11: "comma", keyd: "comma" },
    Key { name: "Period", x11: "period", keyd: "dot" },
];

/// One part of a combo: a modifier, a named key, a letter or digit, or F1 to F12.
fn part(p: &str) -> Option<(String, String, String, bool)> {
    let p = p.trim();
    let low = p.to_lowercase();
    let alias = match low.as_str() {
        "control" => "ctrl",
        "meta" | "win" | "logo" => "super",
        "return" => "enter",
        "escape" => "esc",
        "ins" => "insert",
        "del" => "delete",
        "printscreen" | "prtsc" => "print",
        "playpause" => "play",
        other => other,
    };
    if let Some(k) = MODS.iter().find(|k| k.name.to_lowercase() == alias) {
        return Some((k.name.into(), k.x11.into(), k.keyd.into(), true));
    }
    if let Some(k) = KEYS.iter().find(|k| k.name.to_lowercase() == alias) {
        return Some((k.name.into(), k.x11.into(), k.keyd.into(), false));
    }
    if alias.len() == 1 && alias.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some((alias.to_uppercase(), alias.to_string(), alias.to_string(), false));
    }
    if let Some(n) = alias.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n)) {
        return Some((format!("F{n}"), format!("F{n}"), format!("f{n}"), false));
    }
    None
}

/// Tidy a combo as people type it ("ctrl + super+down" -> "Ctrl+Super+Down"):
/// modifiers first, in a fixed order, then one key. None if it isn't one.
pub fn normalize(combo: &str) -> Option<String> {
    let parts: Vec<_> = combo.split('+').map(str::trim).filter(|p| !p.is_empty()).map(part).collect::<Option<Vec<_>>>()?;
    let mods: Vec<&str> = MODS.iter().map(|m| m.name).filter(|m| parts.iter().any(|p| p.3 && p.0 == *m)).collect();
    let keys: Vec<&String> = parts.iter().filter(|p| !p.3).map(|p| &p.0).collect();
    match (mods.len(), keys.len()) {
        (0, 0) | (_, 2..) => None,
        // A modifier on its own (Super opens the launcher).
        (1, 0) => Some(mods[0].to_string()),
        (_, 0) => None,
        _ => Some(mods.iter().map(|m| m.to_string()).chain([keys[0].clone()]).collect::<Vec<_>>().join("+")),
    }
}

/// X11 key names for Solaar's KeyPress.
fn x11(combo: &str) -> Vec<String> {
    combo.split('+').filter_map(part).map(|p| solaar_key(&p.1)).collect()
}

/// A key name the way Solaar has to find it in rules.yaml: the media keys
/// with its underscore, and a digit in quotes (without them YAML reads a
/// number, which is no key name). Solaar ignores the whole KeyPress otherwise.
fn solaar_key(k: &str) -> String {
    match k.strip_prefix("XF86Audio") {
        Some(rest) => format!("XF86_Audio{rest}"),
        None if k.len() == 1 && k.as_bytes()[0].is_ascii_digit() => format!("'{k}'"),
        None => k.to_string(),
    }
}

/// keyd's way of writing it: "C-M-down", "enter", "leftmeta".
pub fn keyd(combo: &str) -> Option<String> {
    let parts: Vec<_> = combo.split('+').map(part).collect::<Option<Vec<_>>>()?;
    let keys: Vec<&(String, String, String, bool)> = parts.iter().filter(|p| !p.3).collect();
    let mods: Vec<&str> = MODS.iter().filter(|m| parts.iter().any(|p| p.3 && p.0 == m.name)).map(|m| m.keyd).collect();
    match keys.first() {
        None if mods.len() == 1 => Some(match mods[0] {
            "C" => "leftcontrol",
            "M" => "leftmeta",
            "S" => "leftshift",
            _ => "leftalt",
        }
        .into()),
        None => None,
        Some(k) => Some(mods.iter().map(|m| format!("{m}-")).collect::<String>() + &k.2),
    }
}

/// Back from keyd's form to Discovery's ("C-M-down" -> "Ctrl+Super+Down").
fn from_keyd(v: &str) -> Option<String> {
    let v = v.trim();
    let mut parts: Vec<&str> = v.split('-').collect();
    let key = parts.pop()?;
    let mut out = Vec::new();
    for m in parts {
        out.push(MODS.iter().find(|k| k.keyd == m)?.name.to_string());
    }
    let k = KEYS.iter().find(|k| k.keyd == key).map(|k| k.name.to_string()).or_else(|| match key {
        "leftmeta" => Some("Super".into()),
        "leftcontrol" => Some("Ctrl".into()),
        "leftshift" => Some("Shift".into()),
        "leftalt" => Some("Alt".into()),
        k if k.len() == 1 => Some(k.to_uppercase()),
        k if k.starts_with('f') && k[1..].parse::<u8>().is_ok() => Some(k.to_uppercase()),
        _ => None,
    })?;
    out.push(k);
    normalize(&out.join("+"))
}

// ---------------------------------------------------------------- the settings file

/// Every mouse Discovery has seen, and what each of its buttons does.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conf {
    pub mice: BTreeMap<Model, BTreeMap<String, Action>>,
}

impl Conf {
    pub fn get(&self, m: Model, button: &str) -> Action {
        self.mice.get(&m).and_then(|b| b.get(button)).cloned().unwrap_or(Action::Default)
    }

    pub fn set(&mut self, m: Model, button: &str, a: Action) {
        self.mice.entry(m).or_default().insert(button.to_string(), a);
    }

    /// Know about a mouse (so its rules are written), with every button as it is.
    pub fn add(&mut self, m: Model) {
        let e = self.mice.entry(m).or_default();
        for b in m.buttons() {
            e.entry(b.id.to_string()).or_insert(Action::Default);
        }
    }

    /// A mouse seen for the first time: the other MX mouse's buttons, when
    /// there is one, and every other button as it is.
    fn meet(&mut self, m: Model) {
        if self.mice.contains_key(&m) {
            return;
        }
        let twin = match m {
            Model::Mx3 => self.mice.get(&Model::Mx4).cloned(),
            Model::Mx4 => self.mice.get(&Model::Mx3).cloned(),
            Model::Pebble => None,
        };
        for (k, v) in twin.unwrap_or_default() {
            if m.button(&k).is_some() {
                self.set(m, &k, v);
            }
        }
        self.add(m);
    }

    pub fn parse(text: &str) -> Conf {
        let mut c = Conf::default();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let Some((k, v)) = line.split_once('=') else { continue };
            let Some((m, btn)) = k.trim().split_once('.') else { continue };
            let (Some(m), Some(a)) = (Model::from_id(m), Action::from_conf(v)) else { continue };
            if m.button(btn.trim()).is_some() {
                c.set(m, btn.trim(), a);
            }
        }
        c
    }

    pub fn render(&self) -> String {
        let mut s = String::from("# What the mouse buttons do. Ground Control › Settings › Mouse buttons writes\n# this file, and 'discovery mouse' reads it.\n");
        for (m, buttons) in &self.mice {
            for b in m.buttons() {
                let a = buttons.get(b.id).cloned().unwrap_or(Action::Default);
                s.push_str(&format!("{}.{} = {}\n", m.id(), b.id, a.to_conf()));
            }
        }
        s
    }

    /// The saved settings, or None when there are none yet.
    pub fn load(home: &Path) -> Option<Conf> {
        util::read_opt(&home.join(CONF)).map(|t| Conf::parse(&t))
    }

    /// Save, keeping the settings before as the one step Undo goes back to.
    pub fn save(&self, home: &Path) -> Result<()> {
        let f = home.join(CONF);
        match std::fs::read(&f) {
            // Saved again with nothing changed: Undo keeps its step.
            Ok(old) if old == self.render().as_bytes() => {}
            Ok(old) => util::write_atomic(&f.with_extension("conf.before"), &old, 0o644)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(e) => return Err(e.into()),
        }
        self.write(home)
    }

    /// Save without touching the step Undo goes back to: for what Discovery
    /// adds by itself (a mouse it just met), which nobody would want to undo.
    fn write(&self, home: &Path) -> Result<()> {
        util::write_atomic(&home.join(CONF), self.render().as_bytes(), 0o644)
    }
}

/// The settings to show: the saved ones, or (the first time) what Solaar's
/// rules and keyd already do, for every mouse that is connected now.
pub fn current(home: &Path, connected: &[Model]) -> Conf {
    let mut c = Conf::load(home).unwrap_or_else(|| import(home));
    // Also the MX mice Solaar has met: one on a Bolt receiver may never show
    // up by name in the kernel's list, and was then left without its
    // buttons (5.77). Only once some mouse has settings, so nothing changes
    // for someone who never set any.
    let mut all: Vec<Model> = connected.to_vec();
    if !c.mice.is_empty() {
        for m in solaar_known(home) {
            if !all.contains(&m) {
                all.push(m);
            }
        }
    }
    for m in all {
        c.meet(m);
    }
    c
}

// ------------------------------------------------- what Solaar has saved

/// Solaar's own saved settings, with each device it has met.
pub const SOLAAR_CONF: &str = ".config/solaar/config.yaml";

/// One MX mouse in Solaar's config.yaml: which model, and what each button
/// is set to there (HID++ control id -> 0 normal, 1 diverted, 2 gestures).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SolaarSaved {
    pub mice: Vec<(Model, BTreeMap<u16, u8>)>,
    /// What Solaar calls each of them ("MX Master 3S").
    pub names: Vec<(Model, String)>,
}

/// The HID++ control id of each button Discovery can change.
fn control_id(button: &str) -> Option<u16> {
    Some(match button {
        "middle" => 0x52,
        "back" => 0x53,
        "fwd" => 0x56,
        "gesture" => 0xC3,
        "shift" => 0xC4,
        _ => return None,
    })
}

pub fn parse_solaar_conf(text: &str) -> SolaarSaved {
    let mut out = SolaarSaved::default();
    // Devices are top-level list items ("- _NAME: ..."), their settings indented under them.
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    for line in text.lines() {
        if line.starts_with("- ") {
            blocks.push(vec![line.trim_start_matches("- ")]);
        } else if line.starts_with("  ") {
            if let Some(b) = blocks.last_mut() {
                b.push(line.trim());
            }
        }
    }
    for b in blocks {
        let get = |k: &str| b.iter().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().trim_matches(|c| c == '\'' || c == '"').to_string());
        let by_id = get("_wpid:").and_then(|w| Model::from_product_id("046d", &w)).or_else(|| get("_modelId:").and_then(|m| m.get(..4).and_then(|p| Model::from_product_id("046d", p))));
        let Some(m) = by_id.or_else(|| get("_NAME:").and_then(|n| Model::from_device_name(&n))).filter(|m| m.solaar()) else { continue };
        // Only a name that says which mouse it is, so its rules are known again.
        if let Some(n) = get("_NAME:").filter(|n| Model::from_device_name(n) == Some(m)) {
            out.names.push((m, n));
        }
        let mut divert = BTreeMap::new();
        if let Some(v) = get("divert-keys:") {
            for kv in v.trim_matches(|c| c == '{' || c == '}').split(',') {
                if let Some((k, v)) = kv.split_once(':') {
                    if let (Ok(k), Ok(v)) = (k.trim().parse::<u16>(), v.trim().parse::<u8>()) {
                        divert.insert(k, v);
                    }
                }
            }
        }
        if !out.mice.iter().any(|(x, _)| *x == m) {
            out.mice.push((m, divert));
        }
    }
    out
}

fn solaar_saved(home: &Path) -> SolaarSaved {
    util::read_opt(&home.join(SOLAAR_CONF)).map(|t| parse_solaar_conf(&t)).unwrap_or_default()
}

/// The MX mice Solaar has met on this account.
pub fn solaar_known(home: &Path) -> Vec<Model> {
    solaar_saved(home).mice.into_iter().map(|(m, _)| m).collect()
}

/// The MX mice whose buttons Solaar has saved differently from the settings
/// (a mouse never set up, or set up while asleep). Buttons Solaar hasn't
/// saved at all are left out: those it has never been able to read.
pub fn not_set_up(c: &Conf, saved: &SolaarSaved) -> Vec<Model> {
    saved
        .mice
        .iter()
        .filter(|(m, divert)| {
            c.mice.contains_key(m)
                && m.buttons().iter().any(|b| {
                    let want = match c.get(*m, b.id) {
                        Action::Default => 0,
                        Action::Gestures(_) => 2,
                        _ => 1,
                    };
                    control_id(b.id).and_then(|id| divert.get(&id)).map(|have| *have != want).unwrap_or(false)
                })
        })
        .map(|(m, _)| *m)
        .collect()
}

// ---------------------------------------------------------------- finding mice

/// The supported mice connected now, with the name the kernel gives each,
/// and the Pebble's id for keyd ("046d:b021").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub mice: Vec<(Model, String)>,
    pub pebble_id: Option<String>,
}

pub fn find() -> Found {
    parse_devices(&util::read_opt(Path::new("/proc/bus/input/devices")).unwrap_or_default())
}

fn parse_devices(text: &str) -> Found {
    let mut f = Found::default();
    for block in text.split("\n\n") {
        let name = block.lines().find_map(|l| l.strip_prefix("N: Name=")).map(|n| n.trim().trim_matches('"').to_string());
        let Some(name) = name else { continue };
        // Solaar's own pretend keyboard, and keyd's, are not mice.
        if name.to_lowercase().contains("solaar") || name.to_lowercase().contains("keyd") {
            continue;
        }
        let ids = block.lines().find(|l| l.starts_with("I:")).and_then(|i| {
            let get = |k: &str| i.split_whitespace().find_map(|w| w.strip_prefix(k)).map(|s| s.to_lowercase());
            Some((get("Vendor=")?, get("Product=")?))
        });
        // By name first; then by id, for a mouse whose name the kernel
        // could not read (it is then shown and given to Solaar by its model name).
        let by_name = Model::from_device_name(&name);
        let Some(m) = by_name.or_else(|| ids.as_ref().and_then(|(v, p)| Model::from_product_id(v, p))) else { continue };
        if m == Model::Pebble && f.pebble_id.is_none() {
            // Not the empty ids of a Bluetooth mouse that was just paired
            // (see Nameless): keyd would be told to look for 0000:0000, and
            // lose the Pebble as soon as it came back as itself.
            if let Some((v, p)) = ids.as_ref().filter(|(v, _)| v != "0000") {
                f.pebble_id = Some(format!("{v}:{p}"));
            }
        }
        if !f.mice.iter().any(|(x, _)| *x == m) {
            let shown = if by_name.is_some() { name.trim_start_matches("Logitech ").trim_end_matches(" Mouse").trim().to_string() } else { m.name().to_string() };
            f.mice.push((m, shown));
        }
    }
    f.mice.sort_by_key(|(m, _)| *m);
    f
}

pub fn solaar_installed() -> bool {
    Path::new(SOLAAR).exists()
}

pub fn keyd_installed() -> bool {
    Path::new("/usr/bin/keyd").exists()
}

// ---------------------------------------------------------------- Solaar's rules

/// One rule document of rules.yaml, as lines: "Key: [Back Button, pressed]".
type Doc = Vec<String>;

/// Split rules.yaml into documents, each a list of its items ("- Name: value",
/// with any indented lines under it joined on). The header is left out.
fn docs(text: &str) -> Vec<(Doc, String)> {
    let mut out = Vec::new();
    let mut cur: Option<(Doc, String)> = None;
    for line in text.lines() {
        let t = line.trim_end();
        if t == "---" {
            if let Some(d) = cur.take() {
                out.push(d);
            }
            cur = Some((Vec::new(), String::new()));
            continue;
        }
        if t == "..." {
            if let Some(d) = cur.take() {
                out.push(d);
            }
            continue;
        }
        // The first rules may come without a "---" (written by hand, or saved
        // by another program): they are rules all the same. Only the header
        // and what stands between two documents is left out (5.147).
        if cur.is_none() && (t.trim().is_empty() || t.starts_with('%') || t.trim_start().starts_with('#')) {
            continue;
        }
        let (items, raw) = cur.get_or_insert_with(Default::default);
        raw.push_str(line);
        raw.push('\n');
        if let Some(item) = t.strip_prefix("- ") {
            items.push(item.trim().to_string());
        } else if !t.trim().is_empty() {
            if let Some(last) = items.last_mut() {
                last.push(' ');
                last.push_str(t.trim());
            }
        }
    }
    if let Some(d) = cur.take() {
        out.push(d);
    }
    out.retain(|(items, raw)| !items.is_empty() || !raw.trim().is_empty());
    out
}

/// The scalars in a value: "[Back Button, pressed]" -> ["Back Button", "pressed"];
/// block-style "- [Control_L, Insert] - click" works too.
fn scalars(v: &str) -> Vec<String> {
    v.replace(['[', ']'], ",")
        .split([',', '\n'])
        .map(|s| s.trim().trim_start_matches("- ").trim().trim_matches(|c| c == '\'' || c == '"').to_string())
        .filter(|s| !s.is_empty() && s != "-")
        .collect()
}

/// What one rule does, when it is one Discovery writes or understands.
#[derive(Debug, Clone, PartialEq)]
struct Known {
    device: Option<String>,
    /// A button's Solaar name, or a gesture ("Mouse Up").
    trigger: String,
    released: bool,
    action: RuleAction,
    /// What `discovery dictate` is told: "start", "stop", or nothing (toggle).
    how: String,
}

#[derive(Debug, Clone, PartialEq)]
enum RuleAction {
    Keys(String),
    Dictate,
}

fn known(items: &Doc) -> Option<Known> {
    let mut device = None;
    let mut trigger = None;
    let mut released = false;
    let mut action = None;
    let mut how = String::new();
    for it in items {
        let (name, value) = it.split_once(':').map(|(a, b)| (a.trim(), b.trim()))?;
        match name {
            "Device" => device = scalars(value).first().cloned(),
            "Key" => {
                let v = scalars(value);
                trigger = Some(v.first()?.clone());
                released = v.get(1).map(|s| s == "released").unwrap_or(false);
                if v.get(1).map(|s| s != "pressed" && s != "released").unwrap_or(true) {
                    return None;
                }
            }
            "MouseGesture" => {
                let v = scalars(value);
                if v.len() != 1 || !v[0].starts_with("Mouse ") {
                    return None;
                }
                trigger = Some(v[0].clone());
            }
            "KeyPress" => {
                let mut v = scalars(value);
                if v.last().map(|s| s == "click").unwrap_or(false) {
                    v.pop();
                }
                let names: Vec<String> = v.iter().map(|x| from_x11(x)).collect::<Option<Vec<_>>>()?;
                action = Some(RuleAction::Keys(normalize(&names.join("+"))?));
            }
            "Execute" => {
                let v = scalars(value);
                let told = v.get(2).map(|s| s.as_str()).unwrap_or("");
                if (2..=3).contains(&v.len()) && v[0].ends_with("discovery") && v[1] == "dictate" && ["", "start", "stop"].contains(&told) {
                    action = Some(RuleAction::Dictate);
                    how = told.to_string();
                } else {
                    return None;
                }
            }
            _ => return None,
        }
    }
    Some(Known { device, trigger: trigger?, released, action: action?, how })
}

fn from_x11(k: &str) -> Option<String> {
    let k = k.trim();
    for m in &MODS {
        if m.x11 == k || m.x11.replace("_L", "_R") == k {
            return Some(m.name.into());
        }
    }
    // Also the media keys as they were written before (see solaar_key).
    let named = solaar_key(k);
    if let Some(x) = KEYS.iter().find(|x| x.x11 == named) {
        return Some(x.name.into());
    }
    if k.len() == 1 || (k.starts_with('F') && k[1..].parse::<u8>().is_ok()) {
        return Some(k.to_uppercase());
    }
    None
}

const GESTURE_NAMES: [&str; 4] = ["Mouse Up", "Mouse Down", "Mouse Left", "Mouse Right"];

/// Make the settings from what is already set up (the first time only).
pub fn import(home: &Path) -> Conf {
    let mut c = Conf::default();
    if let Some(text) = util::read_opt(&home.join(RULES)) {
        import_rules(&mut c, &text);
    }
    if let Some(text) = util::read_opt(Path::new(KEYD_CONF)) {
        if let Some(a) = import_keyd(&text) {
            c.add(Model::Pebble);
            c.set(Model::Pebble, "middle", a);
        }
    }
    c
}

fn import_rules(c: &mut Conf, text: &str) {
    let rules: Vec<Known> = docs(text).iter().filter_map(|(d, _)| known(d)).collect();
    if rules.is_empty() {
        return;
    }
    for m in [Model::Mx3, Model::Mx4] {
        let mine = |r: &&Known| r.device.as_deref().map(|d| Model::from_device_name(d) == Some(m)).unwrap_or(true);
        let mut any = false;
        for btn in m.buttons() {
            let press = rules.iter().filter(mine).find(|r| r.trigger == btn.solaar && !r.released);
            let release = rules.iter().filter(mine).find(|r| r.trigger == btn.solaar && r.released);
            let a = match (press.map(|r| &r.action), release.map(|r| &r.action)) {
                (Some(RuleAction::Dictate), Some(RuleAction::Dictate)) => Action::DictateHold,
                (Some(RuleAction::Dictate), _) => Action::Dictate,
                (Some(RuleAction::Keys(k)), _) => Action::Keys(k.clone()),
                _ => Action::Default,
            };
            if a != Action::Default {
                any = true;
                c.set(m, btn.id, a);
            }
            if btn.gestures && c.get(m, btn.id) == Action::Default {
                let g: Vec<Action> = GESTURE_NAMES
                    .iter()
                    .map(|n| match rules.iter().filter(mine).find(|r| r.trigger == *n).map(|r| &r.action) {
                        Some(RuleAction::Keys(k)) => Action::Keys(k.clone()),
                        Some(RuleAction::Dictate) => Action::Dictate,
                        None => Action::Default,
                    })
                    .collect();
                if g.iter().any(|a| *a != Action::Default) {
                    any = true;
                    c.set(m, btn.id, Action::Gestures(g));
                }
            }
        }
        if any {
            c.add(m);
        }
    }
}

fn import_keyd(text: &str) -> Option<Action> {
    let mut main = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            main = line == "[main]";
            continue;
        }
        if !main {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "middlemouse" {
                let k = from_keyd(v)?;
                return Some(if k == "Super+H" { Action::Dictate } else { Action::Keys(k) });
            }
        }
    }
    None
}

/// The rule documents for the MX mice. A button set the same way on both
/// mice gets one rule for any mouse (as Solaar rules usually are); one set
/// differently gets a rule for each, naming the mouse.
pub fn rules(c: &Conf) -> Vec<String> {
    let mx: Vec<Model> = [Model::Mx3, Model::Mx4].into_iter().filter(|m| c.mice.contains_key(m)).collect();
    let mut out = Vec::new();
    let mut ids: Vec<(&'static str, &'static str)> = Vec::new();
    for m in &mx {
        for b in m.buttons() {
            if !ids.iter().any(|(id, _)| *id == b.id) {
                ids.push((b.id, b.solaar));
            }
        }
    }
    for (id, solaar) in ids {
        let acts: Vec<(Model, Action)> = mx.iter().filter(|m| m.button(id).is_some()).map(|m| (*m, c.get(*m, id))).collect();
        let same = acts.windows(2).all(|w| w[0].1 == w[1].1);
        for (i, (m, a)) in acts.iter().enumerate() {
            if same && i > 0 {
                break;
            }
            let device = if same { None } else { Some(m.name()) };
            out.extend(rule_docs(device, solaar, a));
        }
    }
    out
}

fn rule_docs(device: Option<&str>, solaar: &str, a: &Action) -> Vec<String> {
    let head = |trigger: String| -> String {
        let mut d = String::new();
        if let Some(dev) = device {
            d.push_str(&format!("- Device: {dev}\n"));
        }
        d.push_str(&trigger);
        d
    };
    let act = |a: &Action| -> Option<String> {
        match a {
            Action::Keys(k) => Some(format!("- KeyPress: [{}]\n", x11(k).join(", "))),
            Action::Dictate | Action::DictateHold => Some("- Execute: [discovery, dictate]\n".into()),
            _ => None,
        }
    };
    match a {
        Action::Default => vec![],
        Action::Keys(_) | Action::Dictate => act(a).map(|x| vec![head(format!("- Key: [{solaar}, pressed]\n")) + &x]).unwrap_or_default(),
        // The press and the release each say what they mean (5.112). Both
        // used to run plain `discovery dictate`, a toggle, and one that
        // didn't take left the microphone on with the button up.
        Action::DictateHold => vec![
            head(format!("- Key: [{solaar}, pressed]\n")) + "- Execute: [discovery, dictate, start]\n",
            head(format!("- Key: [{solaar}, released]\n")) + "- Execute: [discovery, dictate, stop]\n",
        ],
        Action::Gestures(g) => g
            .iter()
            .zip(GESTURE_NAMES)
            .filter_map(|(a, n)| act(a).map(|x| head(format!("- MouseGesture: {n}\n")) + &x))
            .collect(),
    }
}

/// Whether a rule Discovery understands is about a button or gesture it sets
/// itself. One for any other key (a keyboard's, a button Discovery doesn't
/// offer) is someone's own: it was never brought into the settings, so
/// leaving it out of rules.yaml lost it at the first save.
fn ours(k: &Known) -> bool {
    // Nor is a rule that names a mouse Discovery has no settings for.
    if k.device.as_deref().is_some_and(|d| Model::from_device_name(d).is_none()) {
        return false;
    }
    GESTURE_NAMES.contains(&k.trigger.as_str()) || MX3_BUTTONS.iter().chain(&MX4_BUTTONS).any(|b| b.solaar == k.trigger)
}

/// The two halves of a hold-to-talk button in rules.yaml: for each, its
/// place among the documents and whether it says what 5.112 has it say
/// (`dictate start` on the press, `dictate stop` on the release).
fn hold_halves(all: &[(Doc, String)]) -> Vec<(usize, Known, bool)> {
    let rules: Vec<Option<Known>> = all.iter().map(|(d, _)| known(d)).collect();
    let half = |k: &Known| k.action == RuleAction::Dictate && !GESTURE_NAMES.contains(&k.trigger.as_str());
    rules
        .iter()
        .enumerate()
        .filter_map(|(i, k)| k.as_ref().map(|k| (i, k)))
        .filter(|(_, k)| half(k) && rules.iter().flatten().any(|o| half(o) && o.device == k.device && o.trigger == k.trigger && o.released != k.released))
        .map(|(i, k)| (i, k.clone(), k.how == if k.released { "stop" } else { "start" }))
        .collect()
}

/// Does rules.yaml hold a hold-to-talk button the way it was written before
/// 5.112 (plain `discovery dictate` on the press and on the release)?
pub fn old_hold_rules(text: &str) -> bool {
    hold_halves(&docs(text)).iter().any(|(_, _, new)| !new)
}

/// rules.yaml with every hold-to-talk button written the 5.112 way, and
/// everything else exactly as it was. None when there is nothing to change.
pub fn with_new_hold_rules(old: &str) -> Option<String> {
    let all = docs(old);
    let halves = hold_halves(&all);
    if halves.iter().all(|(_, _, new)| *new) {
        return None;
    }
    let mut s = String::from("%YAML 1.3\n");
    for (i, (_, raw)) in all.iter().enumerate() {
        s.push_str("---\n");
        match halves.iter().find(|(at, _, _)| *at == i) {
            Some((_, k, _)) => s.push_str(&rule_docs(k.device.as_deref(), &k.trigger, &Action::DictateHold)[k.released as usize]),
            None => {
                s.push_str(raw.trim_end_matches('\n'));
                s.push('\n');
            }
        }
        s.push_str("...\n");
    }
    Some(s)
}

/// rules.yaml with the keys Discovery wrote in a way Solaar can't read (see
/// solaar_key) put right. Only the one-line form Discovery writes is looked at.
fn with_readable_keys(old: &str) -> String {
    old.split_inclusive('\n')
        .map(|l| match l.strip_prefix("- KeyPress: [").and_then(|r| r.split_once(']')) {
            Some((keys, rest)) => format!("- KeyPress: [{}]{rest}", keys.split(", ").map(solaar_key).collect::<Vec<_>>().join(", ")),
            None => l.to_string(),
        })
        .collect()
}

/// rules.yaml with Discovery's rules for one mouse also under the name
/// Solaar has for it: its Device rule wants the exact name, and an MX Master
/// 3S is not "MX Master 3" there, so its buttons did nothing at all. None
/// when there is nothing to add.
fn with_solaar_names(old: &str, names: &[(Model, String)]) -> Option<String> {
    let all = docs(old);
    let mut s = String::from("%YAML 1.3\n");
    let mut added = false;
    for (items, raw) in &all {
        let mut out = vec![raw.clone()];
        if let Some(k) = known(items).filter(ours) {
            // (Solaar knows the plain MX Master 3 by its short name too.)
            for (m, n) in names.iter().filter(|(m, n)| k.device.as_deref() == Some(m.name()) && n != m.name() && *n != format!("{} Wireless Mouse", m.name())) {
                let copy = raw.replacen(&format!("Device: {}", m.name()), &format!("Device: {n}"), 1);
                if !out.contains(&copy) && !all.iter().any(|(_, r)| *r == copy) {
                    out.push(copy);
                    added = true;
                }
            }
        }
        for d in out {
            s.push_str(&format!("---\n{}\n...\n", d.trim_end_matches('\n')));
        }
    }
    added.then_some(s)
}

/// Bring rules Discovery wrote in an earlier version up to date (hold to
/// talk from before 5.112, keys and mouse names Solaar can't match), and
/// start Solaar over so it reads them. Run at sign-in (`discovery mouse
/// watch`): the settings themselves don't change, only how the rules say
/// it. True when something was changed.
pub fn update_rules(home: &Path) -> Result<bool> {
    let file = home.join(RULES);
    let Some(old) = util::read_opt(&file) else { return Ok(false) };
    let mut new = with_readable_keys(&old);
    new = with_new_hold_rules(&new).unwrap_or(new);
    new = with_solaar_names(&new, &solaar_saved(home).names).unwrap_or(new);
    if new == old {
        return Ok(false);
    }
    util::write_atomic(&file.with_extension("yaml.before"), old.as_bytes(), 0o644)?;
    util::write_atomic(&file, new.as_bytes(), 0o644)?;
    say("the mouse button rules were brought up to date");
    restart_solaar(false)?;
    Ok(true)
}

/// rules.yaml with Discovery's rules in place of the button rules it
/// understands; every other rule stays exactly as it was, after them.
pub fn merged_rules(old: &str, c: &Conf) -> String {
    let mut s = String::from("%YAML 1.3\n");
    for d in rules(c) {
        s.push_str("---\n");
        s.push_str(&d);
        s.push_str("...\n");
    }
    for (items, raw) in docs(old) {
        if known(&items).map(|k| ours(&k)).unwrap_or(false) {
            continue;
        }
        s.push_str("---\n");
        s.push_str(raw.trim_end_matches('\n'));
        s.push_str("\n...\n");
    }
    s
}

/// What Solaar's Key/Button Diversion should be for each button.
fn diversion(a: &Action) -> &'static str {
    match a {
        Action::Default => "Regular",
        Action::Gestures(_) => "Mouse Gestures",
        _ => "Diverted",
    }
}

/// Write the MX mice's rules, divert their buttons and restart Solaar so it
/// reads them. Returns what was done, for people. Needs no password.
pub fn apply_solaar(home: &Path, c: &Conf, found: &Found) -> Result<String> {
    if ![Model::Mx3, Model::Mx4].iter().any(|m| c.mice.contains_key(m)) {
        return Ok(String::new());
    }
    if !solaar_installed() {
        crate::bail!("Solaar isn't installed. Add it in Ground Control \u{203a} Your apps");
    }
    let file = home.join(RULES);
    let old = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let new = merged_rules(&old, c);
    let new = with_solaar_names(&new, &solaar_saved(home).names).unwrap_or(new);
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if !old.is_empty() {
        let first = file.with_extension("yaml.before-discovery");
        if !first.exists() {
            util::write_atomic(&first, old.as_bytes(), 0o644)?;
        }
        util::write_atomic(&file.with_extension("yaml.before"), old.as_bytes(), 0o644)?;
    }
    util::write_atomic(&file, new.as_bytes(), 0o644)?;
    // Solaar reads its rules when it starts, and keeps its settings while it
    // runs, so it is stopped while the buttons are diverted, then started hidden.
    stop_solaar();
    let mut missed = Vec::new();
    // Each MX mouse in the settings, by the name the kernel gives it when it
    // is connected (Solaar is asked anyway when it isn't seen there).
    for m in [Model::Mx3, Model::Mx4].into_iter().filter(|m| c.mice.contains_key(m)) {
        let seen = found.mice.iter().find(|(x, _)| *x == m).map(|(_, n)| n.clone());
        // The kernel's name first, then the model name, in case Solaar spells
        // it differently ("MX Master3 Mac" from the receiver) (5.35).
        let mut names = vec![seen.clone().unwrap_or_else(|| m.name().to_string())];
        if names[0] != m.name() {
            names.push(m.name().to_string());
        }
        for b in m.buttons() {
            let want = diversion(&c.get(m, b.id));
            let ok = names.iter().any(|name| util::run(&[SOLAAR, "config", name, "divert-keys", b.solaar, want]).map(|o| o.code == 0).unwrap_or(false));
            if !ok && seen.is_some() {
                missed.push(format!("{} on the {}", b.name, m.name()));
            }
        }
    }
    restart_solaar(false)?;
    Ok(if missed.is_empty() { "Saved. The buttons work the new way now.".into() } else { format!("Saved, but Solaar could not change {} (is the mouse on?).", missed.join(", ")) })
}

/// This account's processes: (pid, command line).
fn my_processes() -> Vec<(u32, String)> {
    use std::os::unix::fs::MetadataExt;
    let me = unsafe { libc::getuid() };
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        if e.metadata().map(|m| m.uid() != me).unwrap_or(true) {
            continue;
        }
        if let Ok(raw) = std::fs::read(e.path().join("cmdline")) {
            out.push((pid, String::from_utf8_lossy(&raw).replace('\0', " ").trim().to_string()));
        }
    }
    out
}

pub fn solaar_pids() -> Vec<u32> {
    my_processes().into_iter().filter(|(_, c)| c.split_whitespace().take(2).any(|w| w.ends_with("bin/solaar") || w == "solaar")).map(|(p, _)| p).collect()
}

pub fn solaar_running() -> bool {
    !solaar_pids().is_empty()
}

fn stop_solaar() {
    let pids = solaar_pids();
    for p in &pids {
        unsafe { libc::kill(*p as i32, libc::SIGTERM) };
    }
    for _ in 0..30 {
        if solaar_pids().is_empty() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    for p in solaar_pids() {
        unsafe { libc::kill(p as i32, libc::SIGKILL) };
    }
}

/// The desktop's settings (display, session bus) that Solaar needs, taken
/// from a program of the signed-in desktop. Started by udev or after sleep,
/// Discovery itself runs outside the desktop and lacks them.
pub(crate) fn session_env() -> Option<Vec<(String, String)>> {
    const WANT: [&str; 6] = ["WAYLAND_DISPLAY", "DISPLAY", "XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS", "XDG_SESSION_TYPE", "XDG_CURRENT_DESKTOP"];
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return Some(WANT.iter().filter_map(|k| std::env::var(k).ok().map(|v| (k.to_string(), v))).collect());
    }
    let processes = my_processes();
    for name in ["cosmic-panel", "cosmic-comp", "cosmic-session", "cosmic-launcher"] {
        for (pid, cmd) in &processes {
            if !cmd.split_whitespace().next().map(|w| w.ends_with(name)).unwrap_or(false) {
                continue;
            }
            let Ok(raw) = std::fs::read(format!("/proc/{pid}/environ")) else { continue };
            let env: Vec<(String, String)> = raw
                .split(|b| *b == 0)
                .filter_map(|kv| std::str::from_utf8(kv).ok()?.split_once('=').map(|(k, v)| (k.to_string(), v.to_string())))
                .filter(|(k, _)| WANT.contains(&k.as_str()))
                .collect();
            if env.iter().any(|(k, _)| k == "WAYLAND_DISPLAY") {
                return Some(env);
            }
        }
    }
    None
}

// ------------------------------------------------- Bluetooth mice without ids

/// A Bluetooth mouse that arrived without its maker's ids: a BlueZ bug (5.88,
/// github.com/bluez/bluez/issues/2940) gives Bluetooth LE mice vendor and
/// product 0000:0000 on their first connection after pairing. Solaar then
/// skips the mouse, may not open it, and keyd's Pebble id no longer matches.
/// Disconnecting and connecting again once gives it the right ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nameless {
    pub name: String,
    /// The mouse's Bluetooth address, when the kernel was told it.
    pub address: Option<String>,
}

/// Mice worth reconnecting: Logitech's names, as the kernel shows them.
fn looks_logitech(name: &str) -> bool {
    let n = name.to_lowercase();
    ["mx master", "mx anywhere", "mx ergo", "mx vertical", "pebble", "logi", "lift"].iter().any(|w| n.contains(w))
}

fn parse_hid_uevent(text: &str) -> Option<Nameless> {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
    let id = get("HID_ID=")?.to_uppercase();
    if id != "0005:00000000:00000000" {
        return None;
    }
    let name = get("HID_NAME=")?;
    if !looks_logitech(&name) {
        return None;
    }
    let address = get("HID_UNIQ=").map(|a| a.to_uppercase()).filter(|a| a.len() == 17 && a.matches(':').count() == 5);
    Some(Nameless { name, address })
}

/// Whether a Logitech mouse, keyboard or receiver is connected right now
/// (over USB or Bluetooth), or a Bluetooth mouse that arrived without its
/// ids. The same devices the udev rule 92-discovery-mice.rules reacts to.
pub fn logitech_connected() -> bool {
    logitech_in(Path::new("/sys/class/hidraw"))
}

fn logitech_in(hidraw: &Path) -> bool {
    // When the list cannot be read, act as before.
    let Ok(rd) = std::fs::read_dir(hidraw) else { return true };
    rd.flatten().any(|e| {
        let Some(text) = util::read_opt(&e.path().join("device/uevent")) else { return false };
        // HID_ID=BUS:VENDOR:PRODUCT, each in capitals, the vendor eight digits long.
        let vendor = text.lines().find_map(|l| l.strip_prefix("HID_ID=")).and_then(|id| id.split(':').nth(1).map(|v| v.trim().to_uppercase()));
        vendor.as_deref() == Some("0000046D") || parse_hid_uevent(&text).is_some()
    })
}

/// Bluetooth mice connected now without their ids.
pub fn nameless_bluetooth() -> Vec<Nameless> {
    let mut out: Vec<Nameless> = Vec::new();
    let Ok(rd) = std::fs::read_dir("/sys/class/hidraw") else { return out };
    for e in rd.flatten() {
        if let Some(n) = util::read_opt(&e.path().join("device/uevent")).as_deref().and_then(parse_hid_uevent) {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

/// The address of a connected Bluetooth device with this name, from bluetoothctl.
fn address_by_name(name: &str) -> Option<String> {
    let o = util::run(&["bluetoothctl", "devices", "Connected"]).ok()?;
    parse_bt_devices(&o.out, name)
}

fn parse_bt_devices(text: &str, name: &str) -> Option<String> {
    let want = name.to_lowercase();
    text.lines().find_map(|l| {
        let mut w = l.splitn(3, ' ');
        (w.next()? == "Device").then_some(())?;
        let addr = w.next()?.to_uppercase();
        let n = w.next().unwrap_or("").trim().to_lowercase();
        (n == want || n.contains(&want) || want.contains(&n) && !n.is_empty()).then_some(addr)
    })
}

/// True once a Bluetooth device with this name (or the MX Master's short
/// name) is back with Logitech's id.
fn logitech_bluetooth_back(name: &str) -> bool {
    let Ok(rd) = std::fs::read_dir("/sys/class/hidraw") else { return false };
    rd.flatten().any(|e| util::read_opt(&e.path().join("device/uevent")).map(|t| logitech_bt_named(&t, name)).unwrap_or(false))
}

fn logitech_bt_named(text: &str, name: &str) -> bool {
    let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_lowercase());
    let (Some(id), Some(n)) = (get("HID_ID="), get("HID_NAME=")) else { return false };
    let want = name.to_lowercase();
    id.starts_with("0005:0000046d:") && (n.contains(&want) || want.contains(&n))
}

/// Reconnected recently: address and time, one per line, so a mouse that
/// keeps coming back without ids is tried once every ten minutes at most.
fn reconnect_log() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| Path::new(&h).join(".local/state/discovery/mouse-reconnect"))
}

fn tried_recently(log: &str, addr: &str, now: i64) -> bool {
    log.lines().any(|l| {
        let mut w = l.split_whitespace();
        w.next() == Some(addr) && w.next().and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| (0..600).contains(&now.saturating_sub(t)))
    })
}

/// Disconnect and connect each Bluetooth mouse that arrived without its ids,
/// so it comes back as itself. With `force`, also mice tried in the last ten
/// minutes. Says what it did, one line per mouse; empty when nothing needed it.
pub fn reconnect_nameless(force: bool) -> Vec<String> {
    let mut said = Vec::new();
    let log_path = reconnect_log();
    let mut log = log_path.as_deref().and_then(util::read_opt).unwrap_or_default();
    for n in nameless_bluetooth() {
        let Some(addr) = n.address.clone().or_else(|| address_by_name(&n.name)) else {
            said.push(format!("The {} arrived over Bluetooth without its ids, and its address could not be found. Turn it off and on again.", n.name));
            continue;
        };
        let now = util::now_unix();
        if !force && tried_recently(&log, &addr, now) {
            continue;
        }
        log = log.lines().filter(|l| {
            let mut w = l.split_whitespace();
            w.next().is_some_and(|a| a != addr)
                && w.next().and_then(|t| t.parse::<i64>().ok()).is_some_and(|t| (0..600).contains(&now.saturating_sub(t)))
        }).map(|l| format!("{l}\n")).collect::<String>() + &format!("{addr} {now}\n");
        if let Some(p) = &log_path {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = util::write_atomic(p, log.as_bytes(), 0o600);
        }
        let _ = util::run(&["bluetoothctl", "disconnect", &addr]);
        std::thread::sleep(std::time::Duration::from_secs(3));
        let _ = util::run(&["bluetoothctl", "connect", &addr]);
        let mut fixed = false;
        for _ in 0..20 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            if logitech_bluetooth_back(&n.name) {
                fixed = true;
                break;
            }
        }
        say(&format!("reconnected {} ({addr}) for its ids: {}", n.name, if fixed { "fixed" } else { "not yet" }));
        said.push(if fixed {
            format!("Reconnected the {} over Bluetooth, so it now shows up as a Logitech mouse.", n.name)
        } else {
            format!("Reconnected the {} over Bluetooth, but it still has no ids. Turn it off and on, or remove and pair it again in Settings › Bluetooth.", n.name)
        });
    }
    said
}

// ------------------------------------------- mice coming back over Bluetooth

/// A Bluetooth mouse coming back from another computer (Easy-Switch to a
/// desktop's receiver and back) gives no sign Solaar or udev can see: BlueZ
/// keeps the mouse's input device while it is away (HoG), so nothing is
/// "added". The mouse has forgotten its diverted buttons meanwhile. So
/// Discovery watches Bluetooth itself and starts Solaar over when a Logitech
/// mouse reconnects. The address of a device that just connected, from one
/// line of `gdbus monitor --system --dest org.bluez`.
pub fn bluez_connected(line: &str) -> Option<String> {
    let (path, rest) = line.split_once(": ")?;
    if !rest.contains("PropertiesChanged ('org.bluez.Device1'") {
        return None;
    }
    if !(rest.contains("'Connected': <true>") || rest.contains("'ServicesResolved': <true>")) {
        return None;
    }
    let dev = path.trim().rsplit('/').next()?.strip_prefix("dev_")?;
    let addr = dev.replace('_', ":").to_uppercase();
    (addr.len() == 17).then_some(addr)
}

fn bt_name(addr: &str) -> Option<String> {
    let o = util::run(&["bluetoothctl", "info", addr]).ok()?;
    o.out.lines().find_map(|l| l.trim().strip_prefix("Name:").map(|n| n.trim().to_string()))
}

/// A line about what was done for a mouse. The automatic starts run from
/// the account's own services, which have no log file: there (systemd sets
/// JOURNAL_STREAM) the line goes to the journal, where Report a bug finds
/// it. Anywhere else it stays out of the way.
fn say(msg: &str) {
    util::log(&format!("mouse: {msg}"));
    if std::env::var_os("JOURNAL_STREAM").is_some() {
        eprintln!("mouse: {msg}");
    }
}

/// Runs until Bluetooth monitoring can't start (then the service tries again).
pub fn watch_bluetooth() -> Result<()> {
    use std::io::BufRead;
    let mut child = std::process::Command::new("gdbus")
        .args(["monitor", "--system", "--dest", "org.bluez"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()?;
    let out = child.stdout.take().ok_or("gdbus gave no output")?;
    let mut last: BTreeMap<String, std::time::Instant> = BTreeMap::new();
    for line in std::io::BufReader::new(out).lines() {
        let Ok(line) = line else { break };
        let Some(addr) = bluez_connected(&line) else { continue };
        let seen = std::time::SystemTime::now();
        // Connected and ServicesResolved come a moment apart: act once.
        if last.get(&addr).map(|t| t.elapsed().as_secs() < 20).unwrap_or(false) {
            continue;
        }
        let Some(name) = bt_name(&addr) else { continue };
        if !looks_logitech(&name) {
            continue;
        }
        last.insert(addr.clone(), std::time::Instant::now());
        // Let the mouse finish connecting before Solaar talks to it.
        std::thread::sleep(std::time::Duration::from_secs(3));
        say(&format!("{name} ({addr}) came back over Bluetooth, starting Solaar over"));
        // The mouse's own arrival (udev) may have started Solaar over in
        // the meantime: once is enough.
        if let Err(e) = restart_solaar_since(false, Some(seen)) {
            say(&e.0);
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    crate::bail!("Bluetooth monitoring stopped")
}

// ------------------------------------------------ keeping Solaar ready (5.77)

/// Whether any MX mouse button is set to do something other than normal:
/// only then does Solaar need to be running and set up.
pub fn needs_solaar(c: &Conf) -> bool {
    [Model::Mx3, Model::Mx4].iter().any(|m| c.mice.get(m).map(|b| b.values().any(|a| *a != Action::Default)).unwrap_or(false))
}

/// The MX mouse Solaar could not set up because the mouse was asleep (or
/// still waking) when Solaar first asked it about its buttons: Solaar then
/// treats it as a mouse without changeable buttons until it is started over,
/// and the buttons stay dead (Solaar 1.1.20, github.com/pwr-Solaar/Solaar/issues/3377;
/// hit most by the MX Master 4 at sign-in, after sleep and after a dock).
/// From the log Solaar keeps while it runs.
pub fn missed_mx(log: &str) -> Option<Model> {
    log.lines()
        .filter(|l| l.contains("has no REPROG_CONTROLS"))
        .find_map(|l| {
            // "<Device(2,B042,MX Master 4,SERIAL)>": the name is "?" when the
            // mouse was too sleepy to say it, so its id is looked at too.
            let inner = l.split("<Device(").nth(1)?.split(")>").next()?;
            let f: Vec<&str> = inner.split(',').map(str::trim).collect();
            let by_name = f.get(2).and_then(|n| Model::from_device_name(n));
            by_name.or_else(|| f.get(1).and_then(|id| Model::from_product_id("046d", id))).filter(|m| m.solaar())
        })
}

/// The log of a running Solaar: it writes its warnings to a temporary file
/// (/tmp/Solaar_...) that it keeps open, read here through the open file.
fn solaar_log(pid: u32) -> Option<String> {
    let rd = std::fs::read_dir(format!("/proc/{pid}/fd")).ok()?;
    for e in rd.flatten() {
        let Ok(target) = std::fs::read_link(e.path()) else { continue };
        if target.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with("Solaar_")).unwrap_or(false) {
            return std::fs::read(e.path()).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        }
    }
    None
}

/// Solaar itself, running in the background: not a `solaar config` or
/// `solaar show` that runs for a moment (Save in Ground Control runs those).
fn solaar_app_pids() -> Vec<u32> {
    my_processes().into_iter().filter(|(_, c)| is_solaar_app(c)).map(|(p, _)| p).collect()
}

fn is_solaar_app(command: &str) -> bool {
    const COMMANDS: [&str; 7] = ["show", "config", "probe", "pair", "unpair", "profiles", "rules"];
    let w: Vec<&str> = command.split_whitespace().collect();
    let Some(i) = w.iter().take(2).position(|x| x.ends_with("bin/solaar") || *x == "solaar") else { return false };
    !w[i + 1..].iter().any(|x| COMMANDS.contains(x))
}

/// Whether the Solaar found before is still there. Looks at that program
/// only, not at all that run.
fn still_solaar(pids: &[u32]) -> bool {
    !pids.is_empty() && pids.iter().all(|p| std::fs::read(format!("/proc/{p}/cmdline")).is_ok_and(|c| is_solaar_app(&String::from_utf8_lossy(&c).replace('\0', " "))))
}

/// How long to wait before starting Solaar over again for a sleeping mouse:
/// often at first (the mouse wakes as soon as it is touched), then less so.
pub fn retry_wait(tries: u32) -> u64 {
    match tries {
        0..=5 => 20,
        6..=15 => 60,
        _ => 120,
    }
}

/// Left by Dictation's set-up on a new account: the first MX Master seen
/// gets hold to talk on its middle button (5.135).
const HOLD_TO_TALK: &str = ".config/discovery/hold-to-talk";

/// Dictation was just set up for someone new to it: ask for hold to talk on
/// the middle button of an MX Master, unless they have button settings.
pub fn offer_hold_to_talk(home: &Path) -> Result<()> {
    if home.join(CONF).exists() || !import(home).mice.is_empty() {
        return Ok(());
    }
    let mark = home.join(HOLD_TO_TALK);
    if let Some(d) = mark.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(&mark, b"", 0o644)
}

/// The settings to make for that, once an MX Master is connected. The
/// mark goes with them: it is offered once.
fn take_hold_to_talk(home: &Path, connected: &[Model]) -> Option<Conf> {
    let mark = home.join(HOLD_TO_TALK);
    if !mark.exists() {
        return None;
    }
    if home.join(CONF).exists() || !import(home).mice.is_empty() {
        let _ = std::fs::remove_file(&mark);
        return None;
    }
    let mx: Vec<Model> = connected.iter().copied().filter(|m| *m != Model::Pebble).collect();
    if mx.is_empty() {
        return None;
    }
    let mut c = Conf::default();
    for m in mx {
        c.add(m);
        c.set(m, "middle", Action::DictateHold);
    }
    let _ = std::fs::remove_file(&mark);
    Some(c)
}

/// Runs alongside `discovery mouse watch`: every few seconds, makes sure
/// Solaar is running when an MX mouse has custom buttons and a Logitech
/// mouse or receiver is connected (the MX Master 4 keeps its buttons
/// diverted to Solaar, so without Solaar they do nothing), and starts it
/// over when it missed a sleeping MX mouse. Never returns.
pub fn keep_solaar_ready(home: PathBuf) {
    let mut tries: u32 = 0;
    let mut next = std::time::Instant::now();
    let mut missing_since: Option<std::time::Instant> = None;
    let mut last_apply: Option<std::time::Instant> = None;
    let mut pids: Vec<u32> = Vec::new();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        if home.join(HOLD_TO_TALK).exists() && solaar_installed() && session_env().is_some() {
            let connected: Vec<Model> = find().mice.iter().map(|(m, _)| *m).collect();
            if let Some(c) = take_hold_to_talk(&home, &connected) {
                match c.save(&home) {
                    Ok(()) => {
                        let _ = std::process::Command::new("notify-send").args(["-a", "DiscoveryOS", "Hold to talk", "Hold the mouse's middle button, speak, and let go: your words are typed. Change it in Ground Control, Settings, Mouse buttons."]).status();
                    }
                    Err(e) => say(&e.0),
                }
            }
        }
        let wanted = Conf::load(&home).map(|c| needs_solaar(&c)).unwrap_or(false);
        // Every program that runs is looked through only until Solaar is
        // found: this goes round every five seconds, all day.
        let found = still_solaar(&pids);
        if !wanted || !solaar_installed() || !logitech_connected() || (!found && session_env().is_none()) {
            missing_since = None;
            tries = 0;
            continue;
        }
        if !found {
            pids = solaar_app_pids();
        }
        if pids.is_empty() {
            // Give a start that is under way (sign-in, a dock) time to finish.
            let since = *missing_since.get_or_insert_with(std::time::Instant::now);
            if since.elapsed().as_secs() >= 15 {
                say("Solaar wasn't running, so the mouse buttons did nothing: starting it");
                if let Err(e) = restart_solaar(true) {
                    say(&e.0);
                }
                missing_since = None;
            }
            continue;
        }
        missing_since = None;
        // A mouse that has no settings yet, or whose buttons Solaar has
        // saved differently (it was never set up): the settings are saved
        // with it and its buttons handed to Solaar (5.77). Again at most
        // every ten minutes while it keeps failing (the mouse asleep or away).
        let now_found = find();
        let connected: Vec<Model> = now_found.mice.iter().map(|(m, _)| *m).collect();
        let c = current(&home, &connected);
        let saved = Conf::load(&home);
        let behind = not_set_up(&c, &solaar_saved(&home));
        if (saved.as_ref() != Some(&c) || !behind.is_empty()) && last_apply.map(|t| t.elapsed().as_secs() >= 600).unwrap_or(true) {
            last_apply = Some(std::time::Instant::now());
            let names: Vec<&str> = if behind.is_empty() { c.mice.keys().filter(|m| saved.as_ref().map(|s| !s.mice.contains_key(m)).unwrap_or(true)).map(|m| m.name()).collect() } else { behind.iter().map(|m| m.name()).collect() };
            say(&format!("setting up the buttons of the {}", names.join(" and ")));
            if saved.as_ref() != Some(&c) {
                if let Err(e) = c.write(&home) {
                    say(&e.0);
                }
            }
            match apply_solaar(&home, &c, &now_found) {
                Ok(m) => say(&m),
                Err(e) => say(&e.0),
            }
            continue;
        }
        let missed = pids.iter().find_map(|p| solaar_log(*p).as_deref().and_then(missed_mx));
        let Some(m) = missed else {
            // Only once the wait since the last start over has passed: a
            // Solaar that has just started hasn't asked the mouse yet, so its
            // log is still clean, and counting from nothing again here made
            // every try the first one (the waits never grew longer).
            if std::time::Instant::now() >= next {
                tries = 0;
            }
            continue;
        };
        if std::time::Instant::now() < next {
            continue;
        }
        tries += 1;
        next = std::time::Instant::now() + std::time::Duration::from_secs(retry_wait(tries));
        say(&format!("the {} was asleep when Solaar started, so its buttons weren't set up: starting Solaar over (try {tries})", m.name()));
        if let Err(e) = restart_solaar(false) {
            say(&e.0);
        }
    }
}

/// Start Solaar over, hidden, so it finds every receiver and mouse afresh
/// and uses the button rules again. With `only_if_missing`, only start it
/// when it isn't running. Waits up to half a minute for the desktop (when
/// started at sign-in, before the desktop is up). Nothing to do without Solaar.
pub fn restart_solaar(only_if_missing: bool) -> Result<()> {
    restart_solaar_since(only_if_missing, None)
}

/// Where the moment Solaar was last started over is noted: in this
/// account's run folder, which is emptied at sign-out.
fn started_note() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(|d| PathBuf::from(d).join("discovery-solaar-started"))
}

/// Was Solaar started over after `since`? Then it has already found
/// everything that was connected at `since`.
pub fn started_after(note: &Path, since: std::time::SystemTime) -> bool {
    std::fs::metadata(note).and_then(|m| m.modified()).map(|t| t > since).unwrap_or(false)
}

/// Like `restart_solaar`, for the automatic starts (a mouse or receiver
/// appeared at `since`): one mouse coming back over Bluetooth is noticed
/// twice, by its device appearing and by Bluetooth itself, and waking from
/// sleep adds a third. When Solaar was already started over after `since`
/// and is running, it is left alone instead of being stopped mid-way
/// through setting the mouse up (build 5.49).
pub fn restart_solaar_since(only_if_missing: bool, since: Option<std::time::SystemTime>) -> Result<()> {
    // A Bluetooth mouse without its ids would be skipped: reconnect it first.
    for line in reconnect_nameless(false) {
        say(&line);
    }
    if !solaar_installed() {
        return Ok(());
    }
    if let Some(h) = std::env::var_os("HOME").filter(|h| !h.is_empty()) {
        ensure_autostart(Path::new(&h));
    }
    let mut env = session_env();
    for _ in 0..30 {
        if env.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        env = session_env();
    }
    let Some(env) = env else { crate::bail!("the desktop isn't running, so Solaar was left alone") };
    if only_if_missing && solaar_running() {
        return Ok(());
    }
    let note = started_note();
    if let (Some(t), Some(n)) = (since, &note) {
        if started_after(n, t) && solaar_running() {
            say("Solaar was already started over a moment ago, left as it is");
            return Ok(());
        }
    }
    stop_solaar();
    if let Some(n) = &note {
        let _ = std::fs::write(n, b"");
    }
    let mut cmd = std::process::Command::new("setsid");
    cmd.args(["-f", SOLAAR, "--window=hide"]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let st = cmd.status()?;
    if !st.success() {
        crate::bail!("Solaar could not be started. Sign out and in again, then press Reconnect mice");
    }
    say("Solaar started over");
    Ok(())
}

/// Solaar starts hidden at sign-in, with no window: this account's own entry,
/// which takes the place of the package's (that one may open the window).
fn ensure_autostart(home: &Path) {
    let f = home.join(".config/autostart/solaar.desktop");
    let want = "[Desktop Entry]\nType=Application\nName=Solaar\nComment=Mouse buttons, hidden in the background (Discovery)\nExec=solaar --window=hide\nIcon=solaar\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n";
    // One the person wrote or switched off themselves stays theirs (5.135).
    match std::fs::read_to_string(&f) {
        Ok(t) if t == want || !(t.contains("(Discovery)") || t.trim().is_empty()) => return,
        Ok(t) if t.lines().any(|l| matches!(l.trim(), "Hidden=true" | "X-GNOME-Autostart-enabled=false")) => return,
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return,
        _ => {}
    }
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(&f, want);
}

// ---------------------------------------------------------------- keyd (Pebble)

/// What the Pebble's keyd file holds: its id, and its wheel click.
pub fn keyd_text(id: &str, a: &Action) -> Option<String> {
    let v = match a {
        Action::Keys(k) => keyd(k)?,
        // keyd runs as root, so dictation goes through its shortcut, Super + H.
        Action::Dictate | Action::DictateHold => "M-h".into(),
        _ => return None,
    };
    Some(format!("# The Pebble's wheel click. Written by Discovery: Ground Control › Settings ›\n# Mouse buttons, or 'discovery mouse'.\n[ids]\nm:{id}\n\n[main]\nmiddlemouse = {v}\n"))
}

/// The id in the keyd file already there.
pub fn keyd_id(text: &str) -> Option<String> {
    text.lines().map(str::trim).find_map(|l| l.strip_prefix("m:")).map(|s| s.trim().to_string())
}

/// As root: write (or remove) /etc/keyd/pebble.conf and reload keyd.
pub fn apply_keyd(a: &Action, found: &Found) -> Result<String> {
    let path = Path::new(KEYD_CONF);
    if *a == Action::Default {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        if keyd_installed() {
            util::run_ok(&["systemctl", "restart", "keyd.service"])
                .map_err(|e| util::Error(format!("The mapping was removed, but keyd could not reload: {e}. Try again or restart the computer.")))?;
        }
        return Ok("The Pebble's wheel click is back to a normal middle click.".into());
    }
    let id = found.pebble_id.clone().or_else(|| util::read_opt(path).and_then(|t| keyd_id(&t)).filter(|id| !id.starts_with("0000:")));
    let Some(id) = id else {
        // Connected, but without its ids yet (just paired over Bluetooth).
        if found.mice.iter().any(|(m, _)| *m == Model::Pebble) {
            crate::bail!("the Pebble isn't ready yet. Turn it off and on, then try again");
        }
        crate::bail!("turn the Pebble on first, so Discovery can find it")
    };
    let Some(text) = keyd_text(&id, a) else { crate::bail!("that can't be done with the Pebble") };
    if !keyd_installed() {
        let o = crate::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "keyd"])?;
        if o.code != 0 {
            crate::bail!("keyd could not be installed: {}", o.err.lines().last().unwrap_or("").trim());
        }
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(path, text.as_bytes(), 0o644)?;
    util::run_ok(&["systemctl", "enable", "keyd.service"])
        .map_err(|e| util::Error(format!("The mapping was saved, but keyd could not be enabled: {e}")))?;
    util::run_ok(&["systemctl", "restart", "keyd.service"])
        .map_err(|e| util::Error(format!("The mapping was saved, but keyd could not reload: {e}. Try again or restart the computer.")))?;
    Ok(format!("The Pebble's wheel click now does: {}.", a.label()))
}

/// Undo: the settings and rules from before the last save.
pub fn previous(home: &Path) -> Option<Conf> {
    let mut c = util::read_opt(&home.join(CONF).with_extension("conf.before")).map(|t| Conf::parse(&t))?;
    // A mouse met since then isn't in there: left out, its buttons would
    // keep doing what the undone save had them do.
    for m in Conf::load(home).unwrap_or_default().mice.into_keys() {
        c.meet(m);
    }
    Some(c)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_sleeping_mx_mouse_missed_by_solaar_is_noticed() {
        let log = "2026-12-10 08:01:02,123    ERROR [MainThread] logitech_receiver.hidpp20: Trying to read keys on device <Device(2,B042,MX Master 4,ABCD1234)> which has no REPROG_CONTROLS(_VX) support.\n";
        assert_eq!(missed_mx(log), Some(Model::Mx4));
        let mx3 = log.replace("B042,MX Master 4", "4082,MX Master3 Mac");
        assert_eq!(missed_mx(&mx3), Some(Model::Mx3));
        let kb = log.replace("B042,MX Master 4", "B35B,MX Keys");
        assert_eq!(missed_mx(&kb), None, "another device that really has none");
        let sleepy = log.replace("B042,MX Master 4", "B042,?");
        assert_eq!(missed_mx(&sleepy), Some(Model::Mx4), "no name, known by its id");
        assert_eq!(missed_mx("2026-12-10 08:01:02,123 WARNING [MainThread] solaar: MX Master 4: feature request failure\n"), None);
        assert_eq!(retry_wait(1), 20);
        assert_eq!(retry_wait(10), 60);
        assert_eq!(retry_wait(40), 120);
    }

    const SOLAAR_CONF_SAMPLE: &str = "- 1.1.20
- _NAME: Wireless Touch Keyboard K400 Plus
  _absent: [hi-res-scroll, lowres-scroll-mode,
    reprogrammable-keys]
  _wpid: 404D
  divert-keys: {1: 0, 2: 0, 3: 0}
- _NAME: MX Master 3 Wireless Mouse
  _absent: [hi-res-scroll, lowres-scroll-mode]
  _modelId: B02340820000
  divert-keys: {82: 1, 83: 1, 86: 1, 195: 1, 196: 1}
  dpi: 1000
- _NAME: MX Master 4
  _modelId: B04200000000
  _wpid: B042
  divert-keys: {82: 0, 83: 0, 86: 0, 195: 0, 196: 0, 416: 0}
  haptic-level: 60
";

    #[test]
    fn an_mx_master_4_on_a_bolt_receiver_gets_the_mx_3s_buttons() {
        let saved = parse_solaar_conf(SOLAAR_CONF_SAMPLE);
        assert_eq!(saved.mice.iter().map(|(m, _)| *m).collect::<Vec<_>>(), vec![Model::Mx3, Model::Mx4]);
        assert_eq!(saved.mice[1].1.get(&0xC3), Some(&0));
        let d = std::env::temp_dir().join(format!("discovery-solaar-conf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".config/solaar")).unwrap();
        std::fs::create_dir_all(d.join(".config/discovery")).unwrap();
        std::fs::write(d.join(SOLAAR_CONF), SOLAAR_CONF_SAMPLE).unwrap();
        std::fs::write(d.join(CONF), "mx3.middle = dictate\nmx3.shift = keys Ctrl+Super+Up\nmx3.fwd = keys Shift+Insert\nmx3.back = keys Ctrl+Insert\nmx3.gesture = keys Enter\n").unwrap();
        // The kernel lists no MX mouse (the MX 4's Bolt receiver gives it no device of its own).
        let c = current(&d, &[]);
        assert_eq!(c.get(Model::Mx4, "middle"), Action::Dictate);
        assert_eq!(c.get(Model::Mx4, "gesture"), Action::Keys("Enter".into()));
        assert_eq!(not_set_up(&c, &saved), vec![Model::Mx4], "the MX 3 is set up, the MX 4 isn't");
        // Same buttons on both: one rule each, for any mouse.
        assert!(!rules(&c).iter().any(|r| r.contains("Device")));
        // Nothing saved yet: nothing is added.
        std::fs::remove_file(d.join(CONF)).unwrap();
        std::fs::remove_file(d.join(SOLAAR_CONF)).unwrap();
        assert!(current(&d, &[]).mice.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn solaar_is_needed_only_for_changed_mx_buttons() {
        let mut c = Conf::default();
        c.add(Model::Mx4);
        c.add(Model::Pebble);
        c.set(Model::Pebble, "middle", Action::Dictate);
        assert!(!needs_solaar(&c));
        c.set(Model::Mx4, "back", Action::Keys("Ctrl+Insert".into()));
        assert!(needs_solaar(&c));
    }

    #[test]
    fn a_connected_logitech_device_is_seen_without_asking_anything() {
        let d = std::env::temp_dir().join(format!("discovery-hidraw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |name: &str, uevent: &str| {
            std::fs::create_dir_all(d.join(name).join("device")).unwrap();
            std::fs::write(d.join(name).join("device/uevent"), uevent).unwrap();
        };
        put("hidraw0", "DRIVER=hid-generic\nHID_ID=0018:000093A:00000274\nHID_NAME=PIXA3854:00 093A:0274\n");
        put("hidraw1", "HID_ID=0003:00003384:00000001\nHID_NAME=System76 Launch Configurable Keyboard\n");
        assert!(!logitech_in(&d), "a touchpad and another maker's keyboard");
        put("hidraw2", "HID_ID=0003:0000046D:0000C52B\nHID_NAME=Logitech USB Receiver\n");
        assert!(logitech_in(&d), "a Unifying receiver");
        std::fs::remove_dir_all(d.join("hidraw2")).unwrap();
        put("hidraw3", "HID_ID=0005:0000046D:0000B034\nHID_NAME=MX Master 3S\n");
        assert!(logitech_in(&d), "a Bluetooth mouse");
        std::fs::remove_dir_all(d.join("hidraw3")).unwrap();
        put("hidraw4", "HID_ID=0005:00000000:00000000\nHID_NAME=MX Master 3S\nHID_UNIQ=aa:bb:cc:dd:ee:ff\n");
        assert!(logitech_in(&d), "a Bluetooth mouse that arrived without its ids");
        assert!(logitech_in(&d.join("missing")), "when it cannot be read, as before");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_start_over_a_moment_ago_counts_for_what_was_connected_before_it() {
        let note = std::env::temp_dir().join(format!("discovery-solaar-note-{}", std::process::id()));
        let _ = std::fs::remove_file(&note);
        let before = std::time::SystemTime::now() - std::time::Duration::from_secs(5);
        assert!(!started_after(&note, before), "never started over: nothing to count");
        std::fs::write(&note, b"").unwrap();
        assert!(started_after(&note, before), "started over after the mouse appeared: once is enough");
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        assert!(!started_after(&note, later), "a mouse that appears afterwards still gets its own start");
        let _ = std::fs::remove_file(&note);
    }

    #[test]
    fn reconnect_cooldown_survives_clock_corrections() {
        assert!(tried_recently("AA 1000", "AA", 1050));
        assert!(!tried_recently("AA 1000", "AA", 900));
        assert!(!tried_recently("AA 1000", "AA", 1600));
        assert!(!tried_recently("AAA 1000", "AA", 1050));
    }

    #[test]
    fn a_failed_mouse_backup_leaves_the_original_configuration() {
        let home = std::env::temp_dir().join(format!("discovery-mouse-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let file = home.join(CONF);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "original").unwrap();
        std::fs::create_dir(file.with_extension("conf.before")).unwrap();
        assert!(Conf::default().save(&home).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "original");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn bluetooth_reconnect_lines() {
        let on = "/org/bluez/hci0/dev_F1_E2_D3_C4_B5_A6: org.freedesktop.DBus.Properties.PropertiesChanged ('org.bluez.Device1', {'Connected': <true>}, @as [])";
        assert_eq!(bluez_connected(on).as_deref(), Some("F1:E2:D3:C4:B5:A6"));
        let ready = "/org/bluez/hci0/dev_f1_e2_d3_c4_b5_a6: org.freedesktop.DBus.Properties.PropertiesChanged ('org.bluez.Device1', {'ServicesResolved': <true>}, @as [])";
        assert_eq!(bluez_connected(ready).as_deref(), Some("F1:E2:D3:C4:B5:A6"));
        let off = "/org/bluez/hci0/dev_F1_E2_D3_C4_B5_A6: org.freedesktop.DBus.Properties.PropertiesChanged ('org.bluez.Device1', {'Connected': <false>}, @as [])";
        assert_eq!(bluez_connected(off), None);
        let battery = "/org/bluez/hci0/dev_F1_E2_D3_C4_B5_A6: org.freedesktop.DBus.Properties.PropertiesChanged ('org.bluez.Battery1', {'Percentage': <byte 0x50>}, @as [])";
        assert_eq!(bluez_connected(battery), None);
        assert_eq!(bluez_connected("/org/bluez/hci0: org.freedesktop.DBus.Properties.PropertiesChanged ('org.bluez.Device1', {'Connected': <true>}, @as [])"), None);
    }

    #[test]
    fn bluetooth_mouse_without_ids_is_found() {
        let bad = "DRIVER=hid-generic\nHID_ID=0005:00000000:00000000\nHID_NAME=MX Master 4\nHID_PHYS=aa:bb:cc:dd:ee:ff\nHID_UNIQ=f1:e2:d3:c4:b5:a6\n";
        assert_eq!(parse_hid_uevent(bad), Some(Nameless { name: "MX Master 4".into(), address: Some("F1:E2:D3:C4:B5:A6".into()) }));
        let good = "HID_ID=0005:0000046D:0000B042\nHID_NAME=MX Master 4\n";
        assert_eq!(parse_hid_uevent(good), None);
        let other = "HID_ID=0005:00000000:00000000\nHID_NAME=Some Headphones\n";
        assert_eq!(parse_hid_uevent(other), None);
        let no_addr = "HID_ID=0005:00000000:00000000\nHID_NAME=Pebble M350\nHID_UNIQ=\n";
        assert_eq!(parse_hid_uevent(no_addr).unwrap().address, None);
    }

    #[test]
    fn bluetooth_address_by_name_and_recent_tries() {
        let list = "Device F1:E2:D3:C4:B5:A6 MX Master 4\nDevice 11:22:33:44:55:66 Pebble M350\n";
        assert_eq!(parse_bt_devices(list, "MX Master 4").as_deref(), Some("F1:E2:D3:C4:B5:A6"));
        assert_eq!(parse_bt_devices(list, "pebble m350").as_deref(), Some("11:22:33:44:55:66"));
        assert_eq!(parse_bt_devices(list, "MX Keys"), None);
        let log = "F1:E2:D3:C4:B5:A6 1000\n";
        assert!(tried_recently(log, "F1:E2:D3:C4:B5:A6", 1300));
        assert!(!tried_recently(log, "F1:E2:D3:C4:B5:A6", 1700));
        assert!(!tried_recently(log, "11:22:33:44:55:66", 1300));
        assert!(!tried_recently(log, "F1:E2:D3:C4:B5:A6", 400), "noted while the clock was ahead: not held back until it catches up");
        assert!(tried_recently(log, "F1:E2:D3:C4:B5:A6", 1000));
        assert!(logitech_bt_named("HID_ID=0005:0000046D:0000B042\nHID_NAME=MX Master 4\n", "MX Master 4"));
        assert!(!logitech_bt_named("HID_ID=0005:00000000:00000000\nHID_NAME=MX Master 4\n", "MX Master 4"));
    }

    use super::*;

    #[test]
    fn combos_are_tidied_and_translated() {
        assert_eq!(normalize("super + ctrl+down").as_deref(), Some("Ctrl+Super+Down"));
        assert_eq!(normalize("Ctrl+Insert").as_deref(), Some("Ctrl+Insert"));
        assert_eq!(normalize("super").as_deref(), Some("Super"));
        assert_eq!(normalize("a+b"), None);
        assert_eq!(normalize("Ctrl+Shift"), None);
        assert_eq!(normalize("Ctrl+Bogus"), None);
        assert_eq!(keyd("Ctrl+Super+Down").as_deref(), Some("C-M-down"));
        assert_eq!(keyd("Super").as_deref(), Some("leftmeta"));
        assert_eq!(from_keyd("C-M-down").as_deref(), Some("Ctrl+Super+Down"));
        assert_eq!(x11("Ctrl+Super+Shift+Down"), vec!["Control_L", "Super_L", "Shift_L", "Down"]);
    }

    #[test]
    fn conf_round_trips() {
        let mut c = Conf::default();
        c.add(Model::Mx3);
        c.set(Model::Mx3, "back", Action::Keys("Ctrl+Insert".into()));
        c.set(Model::Mx3, "middle", Action::DictateHold);
        c.set(Model::Mx3, "gesture", Action::Gestures(vec![Action::Keys("Super+W".into()), Action::Default, Action::Dictate, Action::Default]));
        let back = Conf::parse(&c.render());
        assert_eq!(back, c);
    }

    // The owner's laptop (2026-12-07), as Solaar writes it.
    #[test]
    fn hold_to_talk_is_set_up_once_and_only_for_someone_new() {
        let home = std::env::temp_dir().join(format!("hold-to-talk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        offer_hold_to_talk(&home).unwrap();
        assert!(take_hold_to_talk(&home, &[]).is_none(), "waits for the mouse");
        assert!(take_hold_to_talk(&home, &[Model::Pebble]).is_none(), "a Pebble has no such button");
        let c = take_hold_to_talk(&home, &[Model::Mx4]).unwrap();
        assert_eq!(c.get(Model::Mx4, "middle"), Action::DictateHold);
        assert!(!c.mice.contains_key(&Model::Mx3));
        assert!(take_hold_to_talk(&home, &[Model::Mx4]).is_none(), "once");
        // Someone with settings of their own keeps them.
        c.save(&home).unwrap();
        offer_hold_to_talk(&home).unwrap();
        assert!(!home.join(HOLD_TO_TALK).exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    const LAPTOP_RULES: &str = "%YAML 1.3\n---\n- Key: [Back Button, pressed]\n- KeyPress: [Control_L, Insert]\n...\n---\n- Key: [Forward Button, pressed]\n- KeyPress: [Shift_L, Insert]\n...\n---\n- Key: [Smart Shift, pressed]\n- KeyPress: [Control_L, Super_L, Down]\n...\n---\n- Key: [Mouse Gesture Button, pressed]\n- KeyPress:\n  - [Control_L, Super_L, Shift_L, Down]\n  - click\n...\n---\n- Key: [Middle Button, pressed]\n- Execute: [discovery, dictate]\n...\n---\n- Key: [Middle Button, released]\n- Execute: [discovery, dictate]\n...\n---\n- Rule: [Test: thumb_wheel_up, KeyPress: XF86_AudioRaiseVolume]\n...\n";

    #[test]
    fn rules_already_there_are_brought_in_and_written_back() {
        let mut c = Conf::default();
        import_rules(&mut c, LAPTOP_RULES);
        for m in [Model::Mx3, Model::Mx4] {
            assert_eq!(c.get(m, "back"), Action::Keys("Ctrl+Insert".into()));
            assert_eq!(c.get(m, "fwd"), Action::Keys("Shift+Insert".into()));
            assert_eq!(c.get(m, "shift"), Action::Keys("Ctrl+Super+Down".into()));
            assert_eq!(c.get(m, "gesture"), Action::Keys("Ctrl+Super+Shift+Down".into()));
            assert_eq!(c.get(m, "middle"), Action::DictateHold);
        }
        let out = merged_rules(LAPTOP_RULES, &c);
        // Same on both mice: one rule each, for any mouse; the rule Discovery doesn't know stays.
        assert!(!out.contains("Device:"), "{out}");
        assert_eq!(out.matches("Key: [Back Button, pressed]").count(), 1, "{out}");
        // Hold to talk says what each half means (5.112), not a toggle twice.
        assert!(out.contains("- Key: [Middle Button, pressed]\n- Execute: [discovery, dictate, start]\n"), "{out}");
        assert!(out.contains("- Key: [Middle Button, released]\n- Execute: [discovery, dictate, stop]\n"), "{out}");
        assert!(!out.contains("Execute: [discovery, dictate]"), "{out}");
        assert!(out.contains("- Rule: [Test: thumb_wheel_up, KeyPress: XF86_AudioRaiseVolume]"), "{out}");
        assert!(out.starts_with("%YAML 1.3\n---\n"));
        // Reading it again gives the same settings.
        let mut again = Conf::default();
        import_rules(&mut again, &out);
        assert_eq!(again, c);
    }

    #[test]
    fn rules_without_a_first_line_of_dashes_are_kept() {
        let own = "- Key: [Dictation, pressed]\n- Execute: [notify-send, hello]\n";
        for head in ["", "%YAML 1.3\n", "# mine\n\n"] {
            let out = merged_rules(&format!("{head}{own}"), &Conf::default());
            assert_eq!(out, format!("%YAML 1.3\n---\n{own}...\n"), "{head:?}");
        }
    }

    #[test]
    fn someones_own_rules_for_other_keys_are_kept() {
        // Rules made in Solaar itself, of the same simple shape as Discovery's:
        // a keyboard's key, and a button Discovery doesn't offer.
        let own = "- Key: [Dictation, pressed]\n- Execute: [discovery, dictate]\n";
        let other = "- Key: [Haptic, pressed]\n- KeyPress: [Control_L, z]\n";
        // And a button of another mouse altogether.
        let away = "- Device: MX Anywhere 3\n- Key: [Back Button, pressed]\n- KeyPress: [Control_L, w]\n";
        let old = format!("{LAPTOP_RULES}---\n{own}...\n---\n{other}...\n---\n{away}...\n");
        let mut c = Conf::default();
        import_rules(&mut c, &old);
        let out = merged_rules(&old, &c);
        assert!(out.contains(&format!("---\n{own}...\n")), "{out}");
        assert!(out.contains(&format!("---\n{other}...\n")), "{out}");
        // Discovery's own buttons are still written once, however often it is saved.
        let again = merged_rules(&out, &c);
        assert_eq!(again, out);
        assert_eq!(again.matches("Execute: [discovery, dictate").count(), 3, "{again}");
        // A button put back to normal loses its rule; the others' rules stay.
        c.set(Model::Mx3, "back", Action::Default);
        c.set(Model::Mx4, "back", Action::Default);
        let out = merged_rules(&again, &c);
        assert!(out.contains(away));
        assert!(!out.replace(away, "").contains("Back Button") && out.contains("[Dictation, pressed]") && out.contains("[Haptic, pressed]"), "{out}");
    }

    #[test]
    fn hold_to_talk_from_before_5_112_is_brought_up_to_date_and_nothing_else() {
        assert!(old_hold_rules(LAPTOP_RULES));
        let new = with_new_hold_rules(LAPTOP_RULES).unwrap();
        // Only the two halves of the hold-to-talk button changed, in place.
        let want = LAPTOP_RULES
            .replace("- Key: [Middle Button, pressed]\n- Execute: [discovery, dictate]\n", "- Key: [Middle Button, pressed]\n- Execute: [discovery, dictate, start]\n")
            .replace("- Key: [Middle Button, released]\n- Execute: [discovery, dictate]\n", "- Key: [Middle Button, released]\n- Execute: [discovery, dictate, stop]\n");
        assert_eq!(new, want);
        // Done once: nothing left to change, and the settings read the same.
        assert!(!old_hold_rules(&new));
        assert_eq!(with_new_hold_rules(&new), None);
        let (mut a, mut b) = (Conf::default(), Conf::default());
        import_rules(&mut a, LAPTOP_RULES);
        import_rules(&mut b, &new);
        assert_eq!(a, b);
        assert_eq!(b.get(Model::Mx3, "middle"), Action::DictateHold);
        // A button that starts and stops with a press each is a toggle, and stays one.
        let press = "%YAML 1.3\n---\n- Key: [Middle Button, pressed]\n- Execute: [discovery, dictate]\n...\n";
        assert!(!old_hold_rules(press));
        assert_eq!(with_new_hold_rules(press), None);
        // One for a single mouse keeps naming it.
        let named = "%YAML 1.3\n---\n- Device: MX Master 4\n- Key: [Back Button, pressed]\n- Execute: [discovery, dictate]\n...\n---\n- Device: MX Master 4\n- Key: [Back Button, released]\n- Execute: [discovery, dictate]\n...\n";
        let new = with_new_hold_rules(named).unwrap();
        assert!(new.contains("- Device: MX Master 4\n- Key: [Back Button, pressed]\n- Execute: [discovery, dictate, start]\n"), "{new}");
        assert!(new.contains("- Device: MX Master 4\n- Key: [Back Button, released]\n- Execute: [discovery, dictate, stop]\n"), "{new}");
        assert_eq!(with_new_hold_rules(""), None);
    }

    #[test]
    fn a_mouse_is_behind_only_where_solaar_saved_its_buttons_differently() {
        let mut c = Conf::default();
        c.add(Model::Mx4);
        c.set(Model::Mx4, "gesture", Action::Gestures(vec![Action::Keys("Super+W".into()), Action::Default, Action::Default, Action::Default]));
        c.set(Model::Mx4, "back", Action::Dictate);
        let with = |keys: &str| parse_solaar_conf(&format!("- 1.1.20\n- _NAME: MX Master 4\n  _wpid: B042\n  divert-keys: {{{keys}}}\n- _NAME: MX Master 3 Wireless Mouse\n  _modelId: B02340820000\n  divert-keys: {{82: 0, 83: 0}}\n"));
        // Gestures are 2 in Solaar's file, any other change 1. The MX Master 3
        // is in Solaar's file only, not in the settings: never behind.
        assert!(not_set_up(&c, &with("82: 0, 83: 1, 86: 0, 195: 2, 196: 0")).is_empty());
        assert_eq!(not_set_up(&c, &with("82: 0, 83: 1, 86: 0, 195: 1, 196: 0")), vec![Model::Mx4], "diverted, but not for gestures");
        assert_eq!(not_set_up(&c, &with("82: 0, 83: 0, 86: 0, 195: 2, 196: 0")), vec![Model::Mx4]);
        // A button Solaar has saved nothing for is left out.
        assert!(not_set_up(&c, &with("82: 0, 86: 0, 195: 2, 196: 0")).is_empty());
    }

    #[test]
    fn a_pebble_just_paired_without_its_ids_is_not_given_to_keyd() {
        let bad = "I: Bus=0005 Vendor=0000 Product=0000 Version=0000\nN: Name=\"Logitech Pebble Mouse\"\n";
        let f = parse_devices(bad);
        assert_eq!(f.mice, vec![(Model::Pebble, "Pebble".to_string())], "still shown");
        assert_eq!(f.pebble_id, None, "0000:0000 would stop matching once it reconnects");
        // The same Pebble listed again with its ids (after reconnecting) gives them.
        let both = format!("{bad}\nI: Bus=0005 Vendor=046d Product=b021 Version=0001\nN: Name=\"Logitech Pebble Mouse\"\n");
        assert_eq!(parse_devices(&both).pebble_id.as_deref(), Some("046d:b021"));
    }

    #[test]
    fn different_buttons_on_each_mouse_name_the_mouse() {
        let mut c = Conf::default();
        c.add(Model::Mx3);
        c.add(Model::Mx4);
        c.set(Model::Mx3, "back", Action::Keys("Ctrl+Insert".into()));
        c.set(Model::Mx4, "gesture", Action::Gestures(vec![Action::Keys("Ctrl+Super+Up".into()), Action::Keys("Ctrl+Super+Down".into()), Action::Default, Action::Default]));
        let out = merged_rules("", &c);
        assert!(out.contains("---\n- Device: MX Master 3\n- Key: [Back Button, pressed]\n- KeyPress: [Control_L, Insert]\n...\n"), "{out}");
        assert!(out.contains("- Device: MX Master 4\n- MouseGesture: Mouse Up\n- KeyPress: [Control_L, Super_L, Up]\n"), "{out}");
        assert!(!out.contains("Mouse Left"));
        let mut again = Conf::default();
        import_rules(&mut again, &out);
        assert_eq!(again.get(Model::Mx3, "back"), Action::Keys("Ctrl+Insert".into()));
        assert_eq!(again.get(Model::Mx4, "back"), Action::Default);
        assert_eq!(again.get(Model::Mx4, "gesture"), c.get(Model::Mx4, "gesture"));
        assert_eq!(diversion(&c.get(Model::Mx4, "gesture")), "Mouse Gestures");
    }

    #[test]
    fn keys_are_written_the_way_solaar_reads_them() {
        let mut c = Conf::default();
        c.add(Model::Mx4);
        c.set(Model::Mx4, "back", Action::Keys("Mute".into()));
        c.set(Model::Mx4, "fwd", Action::Keys("Super+1".into()));
        let out = merged_rules("", &c);
        assert!(out.contains("- KeyPress: [XF86_AudioMute]\n") && out.contains("- KeyPress: [Super_L, '1']\n"), "{out}");
        // As they were written before: put right at sign-in, and still known.
        let old = out.replace("XF86_", "XF86").replace("'1'", "1");
        assert_eq!(with_readable_keys(&old), out);
        assert_eq!(with_readable_keys(&out), out);
        for text in [&old, &out] {
            let mut again = Conf::default();
            import_rules(&mut again, text);
            assert_eq!(again.get(Model::Mx4, "back"), Action::Keys("Mute".into()));
            assert_eq!(again.get(Model::Mx4, "fwd"), Action::Keys("Super+1".into()));
            assert_eq!(merged_rules(text, &c), out);
        }
        // Someone's own command is not a key press.
        let own = "---\n- Key: [Haptic, pressed]\n- Execute: [wtype, -k, XF86AudioPlay]\n...\n";
        assert_eq!(with_readable_keys(own), own);
    }

    #[test]
    fn an_mx_master_3s_gets_the_rules_meant_for_it() {
        let names = parse_solaar_conf("- 1.1.20\n- _NAME: MX Master 3S\n  _wpid: B034\n- _NAME: MX Master 4\n  _wpid: B042\n").names;
        let mut c = Conf::default();
        c.add(Model::Mx3);
        c.add(Model::Mx4);
        c.set(Model::Mx3, "back", Action::Keys("Ctrl+Insert".into()));
        let plain = merged_rules("", &c);
        let out = with_solaar_names(&plain, &names).unwrap();
        assert!(out.contains("---\n- Device: MX Master 3S\n- Key: [Back Button, pressed]\n- KeyPress: [Control_L, Insert]\n...\n"), "{out}");
        assert!(out.contains("- Device: MX Master 3\n"), "{out}");
        assert_eq!(with_solaar_names(&out, &names), None, "once");
        // Saved again they are replaced, not piled up, and they read the same.
        assert_eq!(merged_rules(&out, &c), plain);
        let mut again = Conf::default();
        import_rules(&mut again, &out);
        assert_eq!(again.get(Model::Mx3, "back"), Action::Keys("Ctrl+Insert".into()));
        // The plain MX Master 3 needs nothing more.
        let mx3 = parse_solaar_conf(SOLAAR_CONF_SAMPLE).names;
        assert_eq!(with_solaar_names(&plain, &mx3), None);
    }

    #[test]
    fn undo_goes_back_past_what_discovery_added_itself() {
        let home = std::env::temp_dir().join(format!("discovery-mouse-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut c = Conf::default();
        c.add(Model::Pebble);
        c.save(&home).unwrap();
        // An MX mouse gets a button; saving the same again changes nothing.
        c.add(Model::Mx3);
        c.set(Model::Mx3, "back", Action::Keys("Ctrl+Insert".into()));
        c.save(&home).unwrap();
        c.save(&home).unwrap();
        // Discovery meets another mouse and writes it down.
        c.meet(Model::Mx4);
        assert_eq!(c.get(Model::Mx4, "back"), Action::Keys("Ctrl+Insert".into()));
        c.write(&home).unwrap();
        // Undo puts the button back to normal on both, not just forgets them.
        let before = previous(&home).unwrap();
        assert_eq!(before.mice.len(), 3);
        assert_eq!(before.get(Model::Mx3, "back"), Action::Default);
        assert_eq!(before.get(Model::Mx4, "back"), Action::Default);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_pebble_file_is_read_and_written() {
        let old = "[ids]\nm:046d:b021\n\n[main]\nmiddlemouse = C-M-down\n";
        assert_eq!(import_keyd(old), Some(Action::Keys("Ctrl+Super+Down".into())));
        assert_eq!(keyd_id(old).as_deref(), Some("046d:b021"));
        let t = keyd_text("046d:b021", &Action::Dictate).unwrap();
        assert!(t.contains("[ids]\nm:046d:b021\n") && t.contains("middlemouse = M-h"), "{t}");
        assert_eq!(import_keyd(&t), Some(Action::Dictate));
    }

    #[test]
    fn mice_are_found_by_name() {
        let dev = "I: Bus=0003 Vendor=046d Product=c548 Version=0111\nN: Name=\"Logitech MX Master 3\"\nH: Handlers=mouse0 event5\n\nI: Bus=0005 Vendor=046d Product=B021 Version=0001\nN: Name=\"Logitech Pebble\"\n\nI: Bus=0006 Vendor=0000 Product=0000\nN: Name=\"solaar-keyboard\"\n\nI: Bus=0005 Vendor=046d Product=b042\nN: Name=\"MX Master 4 Mouse\"\n";
        let f = parse_devices(dev);
        assert_eq!(f.mice, vec![(Model::Mx3, "MX Master 3".to_string()), (Model::Mx4, "MX Master 4".to_string()), (Model::Pebble, "Pebble".to_string())]);
        assert_eq!(f.pebble_id.as_deref(), Some("046d:b021"));
    }

    #[test]
    fn mice_without_a_name_are_found_by_id() {
        let dev = "I: Bus=0003 Vendor=046d Product=4082 Version=0111\nN: Name=\"Logitech Wireless Device PID:4082\"\n\nI: Bus=0003 Vendor=046d Product=c52b Version=0111\nN: Name=\"Logitech USB Receiver\"\n";
        let f = parse_devices(dev);
        assert_eq!(f.mice, vec![(Model::Mx3, "MX Master 3".to_string())]);
        let bt = "I: Bus=0005 Vendor=046d Product=b023 Version=0013\nN: Name=\"Logitech Mouse\"\n";
        assert_eq!(parse_devices(bt).mice, vec![(Model::Mx3, "MX Master 3".to_string())]);
        // A tester's mouse, on the receiver (5.35).
        let mac = "I: Bus=0003 Vendor=046d Product=4082 Version=0111\nN: Name=\"Logitech MX Master3 Mac\"\n";
        assert_eq!(parse_devices(mac).mice, vec![(Model::Mx3, "MX Master3 Mac".to_string())]);
        // A gaming mouse is not an MX Master.
        let pro = "I: Bus=0003 Vendor=046d Product=4093 Version=0111\nN: Name=\"Logitech PRO X Wireless\"\n";
        assert_eq!(parse_devices(pro).mice, vec![]);
    }

    #[test]
    fn a_solaar_found_before_is_known_until_it_ends() {
        assert!(is_solaar_app("/usr/bin/python3 /usr/bin/solaar --window=hide"));
        assert!(!is_solaar_app("/usr/bin/python3 /usr/bin/solaar config 1") && !is_solaar_app("nano solaar.txt"));
        assert!(!still_solaar(&[]), "nothing found yet: look");
        // Any program that goes by its name.
        let mut p = std::process::Command::new("bash").args(["-c", "exec -a solaar sleep 60"]).spawn().unwrap();
        let known = [p.id()];
        for _ in 0..200 {
            if still_solaar(&known) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(still_solaar(&known));
        p.kill().unwrap();
        p.wait().unwrap();
        assert!(!still_solaar(&known));
    }
}
