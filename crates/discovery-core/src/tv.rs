//! Watching Jellyfin on a TV without a router (5.168): this computer makes
//! its own Wi-Fi, the TV joins it, and the TV's Jellyfin app plays from here.
//! `discovery tv` and Ground Control both use it.
//!
//! - The hotspot is a NetworkManager connection that belongs to the person,
//!   so switching it on and off asks for no password.
//! - It has its own firewall zone (discovery-tv). NetworkManager's zone for
//!   hotspots turns away everything but addresses and names, Jellyfin too.
//! - Its address is always the same, so the TV has to be told only once.
//! - Jellyfin is asked over its own port, so it doesn't matter whether it is
//!   the package, a container or a store app.
//! - Kiwix's books, when there are any, are at a steady address of their own
//!   (5.170). They are served from here: Kiwix's own app doesn't have to be
//!   open, and another program that uses the same port isn't let through.

use crate::bail;
use crate::tv_services::{KIWIX, KIWIX_INSIDE};
use crate::util::{self, Result};
use serde_json::Value;
use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the connection is called in NetworkManager.
const NAME: &str = "TV hotspot";
const ZONE: &str = "discovery-tv";
const ZONE_FILE: &str = "/usr/lib/firewalld/zones/discovery-tv.xml";
/// The computer's own address on the hotspot.
pub const ADDRESS: &str = "10.42.0.1";
const NET: &str = "10.42.0.";
pub const PORT: u16 = 8096;
const UNIT: &str = "jellyfin.service";
const SERVER_APP: &str = "org.jellyfin.JellyfinServer";
const AWAKE: &str = "discovery-tv-awake";
/// Switched off after this long with nothing on it.
const IDLE_MINUTES: u64 = 60;
pub const FIRST_NAME: &str = "DiscoveryOS TV";

/// What is typed on the TV when its app doesn't find the server by itself.
pub fn typed_address() -> String {
    format!("http://{ADDRESS}:{PORT}")
}

/// Kiwix's address for a phone's or tablet's browser: a bookmark that stays right.
pub fn kiwix_address() -> String {
    format!("http://{ADDRESS}:{KIWIX}")
}

/// A Wi-Fi chip.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Radio {
    pub dev: String,
    /// Can it make a Wi-Fi of its own?
    pub hotspot: bool,
    pub five: bool,
    /// On another Wi-Fi now, which stops while the hotspot is on.
    pub on_wifi: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum Jellyfin {
    /// It answers; the name it gives itself.
    Running(String),
    /// Here, but not running.
    Stopped,
    #[default]
    Missing,
}

/// The hotspot as set up.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hotspot {
    uuid: String,
    pub name: String,
    pub password: String,
    /// Kept on the older 2.4 GHz band, for a TV that can't see the faster one.
    pub older: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub radio: Option<Radio>,
    pub hotspot: Option<Hotspot>,
    pub on: bool,
    /// Devices on the hotspot, and whether one has Jellyfin open.
    pub devices: usize,
    pub watching: bool,
    pub jellyfin: Jellyfin,
    /// Kiwix's books can be read over it now.
    pub kiwix: bool,
}

/// Why it can't be switched on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Problem {
    NoWifi,
    NoHotspot,
    /// The part that hands out addresses isn't installed.
    NoDnsmasq,
}

impl Problem {
    pub fn say(self) -> &'static str {
        match self {
            Problem::NoWifi => "No Wi-Fi was found in this computer. A small USB Wi-Fi adapter works too.",
            Problem::NoHotspot => "This computer's Wi-Fi can't make a hotspot of its own. A small USB Wi-Fi adapter that can do \"AP mode\" works too.",
            Problem::NoDnsmasq => "A part the hotspot needs (dnsmasq) is missing. It comes with the next update, or now with: sudo pacman -S dnsmasq",
        }
    }
}

impl State {
    pub fn problem(&self) -> Option<Problem> {
        match &self.radio {
            None => return Some(Problem::NoWifi),
            Some(r) if !r.hotspot => return Some(Problem::NoHotspot),
            _ => {}
        }
        (!util::have("dnsmasq")).then_some(Problem::NoDnsmasq)
    }
}

// ---------------------------------------------------------------- asking

fn ask(argv: &[&str]) -> String {
    util::run(argv).ok().filter(|o| o.code == 0).map(|o| o.out).unwrap_or_default()
}

/// A line of `nmcli -t`, where a ":" inside a value is written "\:".
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.last_mut().unwrap().extend(chars.next()),
            ':' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// The Wi-Fi chips in `nmcli -t -f DEVICE,TYPE,STATE,CONNECTION device`.
fn wifis(text: &str) -> Vec<(String, Option<String>)> {
    text.lines()
        .map(fields)
        .filter(|f| f.len() >= 4 && f[1] == "wifi" && f[2] != "unmanaged")
        .map(|f| (f[0].clone(), (f[2].starts_with("connected") && f[3] != NAME && !f[3].is_empty()).then(|| f[3].clone())))
        .collect()
}

/// (can make a hotspot, has the 5 GHz band), from `nmcli -t -f WIFI-PROPERTIES device show`.
fn can(text: &str) -> (bool, bool) {
    let yes = |key: &str| text.lines().any(|l| l.strip_prefix("WIFI-PROPERTIES.").is_some_and(|l| l == format!("{key}:yes")));
    (yes("AP"), yes("5GHZ"))
}

/// The best chip for it: one that can, and that isn't in use if there is one.
fn best(mut all: Vec<Radio>) -> Option<Radio> {
    all.sort_by_key(|r| (!r.hotspot, r.on_wifi.is_some(), !r.five));
    all.into_iter().next()
}

fn radio() -> Option<Radio> {
    let all = wifis(&ask(&["nmcli", "-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"]));
    best(
        all.into_iter()
            .map(|(dev, on_wifi)| {
                let (hotspot, five) = can(&ask(&["nmcli", "-t", "-f", "WIFI-PROPERTIES", "device", "show", &dev]));
                Radio { dev, hotspot, five, on_wifi }
            })
            .collect(),
    )
}

/// (its uuid, the chip it runs on now), from `nmcli -t -f NAME,UUID,TYPE,DEVICE connection show`.
fn ours(text: &str) -> Option<(String, Option<String>)> {
    let f = text.lines().map(fields).find(|f| f.len() >= 4 && f[0] == NAME && f[2] == "802-11-wireless")?;
    Some((f[1].clone(), Some(f[3].clone()).filter(|d| !d.is_empty() && d != "--")))
}

fn find() -> Option<(String, Option<String>)> {
    ours(&ask(&["nmcli", "-t", "-f", "NAME,UUID,TYPE,DEVICE", "connection", "show"]))
}

fn details(uuid: &str) -> Hotspot {
    let text = ask(&["nmcli", "-s", "-e", "no", "-g", "802-11-wireless.ssid,802-11-wireless-security.psk", "connection", "show", "uuid", uuid]);
    let mut l = text.lines().map(str::to_string);
    let (name, password) = (l.next().unwrap_or_default(), l.next().unwrap_or_default());
    // The connection's own band is written before each start (go), so what
    // the person chose is in a file.
    Hotspot { uuid: uuid.into(), name, password, older: older_file().is_some_and(|f| f.exists()) }
}

/// Devices in `ip -4 neigh show dev X` that haven't been found gone.
fn neighbours(text: &str) -> BTreeSet<String> {
    let near = |l: &&str| l.starts_with(NET) && l.contains("lladdr") && !["FAILED", "INCOMPLETE"].iter().any(|s| l.contains(s));
    text.lines().filter(near).filter_map(|l| l.split_whitespace().next()).map(String::from).collect()
}

/// The devices on it. One that left stays listed until something is sent to
/// it, so each is sent a word; it is gone from the list some 8 seconds later.
fn devices(dev: &str) -> usize {
    let all = neighbours(&ask(&["ip", "-4", "neigh", "show", "dev", dev]));
    if let Ok(s) = std::net::UdpSocket::bind((ADDRESS, 0)) {
        for a in &all {
            let _ = s.send_to(b"", (a.as_str(), 9));
        }
    }
    all.len()
}

/// One of them talks to Jellyfin, in `ss -Htn state established`.
fn plays(text: &str) -> bool {
    text.lines().any(|l| {
        let mut w = l.split_whitespace().skip(2).map(|a| a.replace("[::ffff:", "").replace(']', ""));
        w.next().is_some_and(|a| a == format!("{ADDRESS}:{PORT}")) && w.next().is_some_and(|a| a.starts_with(NET) && !a.starts_with(&format!("{ADDRESS}:")))
    })
}

/// Jellyfin's name for itself, if something on this computer answers as it.
fn answers(port: u16) -> Option<String> {
    let mut s = TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(3))).ok()?;
    s.write_all(b"GET /System/Info/Public HTTP/1.0\r\nHost: localhost\r\nConnection: close\r\n\r\n").ok()?;
    let mut said = Vec::new();
    // Whatever came before a fault or the time limit is looked at.
    let _ = s.take(64 * 1024).read_to_end(&mut said);
    server_name(&String::from_utf8_lossy(&said))
}

fn server_name(said: &str) -> Option<String> {
    let body = said.split_once("\r\n\r\n")?.1;
    let v: Value = serde_json::from_str(body.get(body.find('{')?..=body.rfind('}')?)?).ok()?;
    // Only Jellyfin says both. Its name can be empty.
    v.get("Version")?;
    let name = v.get("ServerName")?.as_str()?.trim();
    Some(if name.is_empty() { "Jellyfin".into() } else { name.into() })
}

fn has_unit() -> bool {
    ["/usr/lib/systemd/system", "/etc/systemd/system"].iter().any(|d| Path::new(d).join(UNIT).exists())
}

fn has_app() -> bool {
    util::flatpak_app_installed(Path::new("/"), std::env::var_os("HOME").map(PathBuf::from).as_deref(), SERVER_APP)
}

pub fn has_jellyfin() -> bool {
    has_unit() || has_app() || answers(PORT).is_some()
}

fn jellyfin() -> Jellyfin {
    match answers(PORT) {
        Some(name) => Jellyfin::Running(name),
        None if has_unit() || has_app() => Jellyfin::Stopped,
        None => Jellyfin::Missing,
    }
}

/// How everything is right now. Takes up to a few seconds.
pub fn state() -> State {
    let mine = find();
    let dev = mine.as_ref().and_then(|(_, d)| d.clone());
    let mut s = State { radio: radio(), hotspot: mine.map(|(uuid, _)| details(&uuid)), on: dev.is_some(), jellyfin: jellyfin(), ..State::default() };
    if let Some(d) = dev {
        s.devices = devices(&d);
        s.kiwix = TcpStream::connect_timeout(&SocketAddr::from(([10, 42, 0, 1], KIWIX_INSIDE)), Duration::from_millis(300)).is_ok();
        s.watching = plays(&ask(&["ss", "-Htn", "state", "established"]));
    }
    s
}

// ---------------------------------------------------------------- doing

/// A password that is easy to type with a TV's remote: small letters only,
/// in pairs that can be said out loud. 12 letters, about 38 bits.
fn new_password() -> Result<String> {
    // 16 and 4 letters, so each byte picks evenly; none that look alike.
    const A: &[u8; 16] = b"bcdfghjkmnprstvz";
    const B: &[u8; 4] = b"aeou";
    let mut r = [0u8; 12];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut r)?;
    Ok(r.chunks(2).flat_map(|p| [A[p[0] as usize % 16] as char, B[p[1] as usize % 4] as char]).collect())
}

/// A name Wi-Fi allows: 1 to 32 bytes, on one line.
pub fn name_ok(name: &str) -> bool {
    (1..=32).contains(&name.len()) && name.trim() == name && !name.chars().any(char::is_control)
}

pub fn password_ok(p: &str) -> bool {
    (8..=63).contains(&p.len()) && p.bytes().all(|b| (0x20..0x7f).contains(&b)) && p.trim() == p
}

fn my_folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?).join(".local/state/discovery"))
}
/// There when the older band was chosen.
fn older_file() -> Option<PathBuf> {
    my_folder().map(|d| d.join("tv-older-band"))
}
/// The Wi-Fi the computer was on before.
fn before_file() -> Option<PathBuf> {
    my_folder().map(|d| d.join("tv-wifi-before"))
}
fn write(file: Option<PathBuf>, text: &str) {
    if let Some(f) = file {
        let _ = f.parent().map(std::fs::create_dir_all);
        let _ = util::write_atomic(&f, text.as_bytes(), 0o600);
    }
}

fn set_up(user: Option<&str>) -> Result<Hotspot> {
    if let Some((uuid, _)) = find() {
        return Ok(details(&uuid));
    }
    let psk = new_password()?;
    let address = format!("{ADDRESS}/24");
    let owner = user.map(|u| format!("user:{u}")).unwrap_or_default();
    util::run_ok(&[
        "nmcli", "connection", "add", "type", "wifi", "ifname", "*", "con-name", NAME, "ssid", FIRST_NAME,
        "connection.autoconnect", "no", "connection.permissions", &owner, "connection.zone", ZONE,
        "802-11-wireless.mode", "ap", "802-11-wireless.cloned-mac-address", "permanent",
        // Plain WPA2: TVs a few years old don't join anything newer.
        "802-11-wireless-security.key-mgmt", "wpa-psk", "802-11-wireless-security.proto", "rsn", "802-11-wireless-security.pairwise", "ccmp",
        "802-11-wireless-security.group", "ccmp", "802-11-wireless-security.pmf", "disable", "802-11-wireless-security.psk", &psk,
        "ipv4.method", "shared", "ipv4.addresses", &address, "ipv6.method", "disabled",
    ])?;
    let Some((uuid, _)) = find() else { bail!("the hotspot was made, but NetworkManager doesn't list it") };
    Ok(details(&uuid))
}

/// (band, channel, width) to try, best first. The width NetworkManager picks
/// by itself is the narrowest, too slow for the biggest films; and many chips
/// may not start the faster band by themselves.
fn ways(five: bool, older: bool) -> Vec<[&'static str; 3]> {
    let mut v = Vec::new();
    if five && !older {
        v.extend([["a", "36", "80mhz"], ["a", "36", "auto"]]);
    }
    v.push(["bg", "6", "auto"]);
    v
}

fn go(h: &Hotspot, r: &Radio) -> Result<()> {
    let mut why = String::new();
    for [band, channel, width] in ways(r.five, h.older) {
        // Where the faster band may not be started nothing says so: it just
        // never comes up, so the wait for it is short.
        let wait = if band == "a" { "15" } else { "25" };
        // One change, so that no in-between state is refused.
        util::run_ok(&["nmcli", "connection", "modify", "uuid", &h.uuid, "802-11-wireless.band", band, "802-11-wireless.channel", channel, "802-11-wireless.channel-width", width])?;
        let o = util::run(&["nmcli", "--wait", wait, "connection", "up", "uuid", &h.uuid, "ifname", &r.dev])?;
        if o.code == 0 {
            return Ok(());
        }
        why = o.err.trim().lines().next().unwrap_or_default().to_string();
    }
    bail!("the hotspot didn't start: {why}")
}

fn start_jellyfin(mut said: impl FnMut(&str)) -> Result<()> {
    if answers(PORT).is_some() {
        return Ok(());
    }
    said("Starting Jellyfin");
    if ask(&["systemctl", "is-active", UNIT]).trim().starts_with("activ") {
        // It is on its way already, or answers in a moment.
    } else if has_unit() {
        // No password is asked: polkit-1/rules.d/50-discovery.rules.
        util::run_ok(&["systemctl", "start", UNIT])?;
    } else if has_app() {
        util::run_ok(&["systemd-run", "--user", "--quiet", "--collect", "--unit=discovery-tv-jellyfin", "flatpak", "run", SERVER_APP])?;
    } else {
        bail!("Jellyfin's server isn't on this computer. Add it in Ground Control \u{203a} Your apps, under Sharing and home server");
    }
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(90) {
        if answers(PORT).is_some() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    bail!("Jellyfin was started but doesn't answer at port {PORT}. Restart the computer and try again")
}

/// Holds sleep off for as long as the hotspot is on, whoever ends it, and
/// ends it once it was left alone long enough (watch).
fn stay_awake() {
    let _ = util::run(&["systemctl", "--user", "stop", AWAKE]);
    let _ = util::run(&[
        "systemd-run", "--user", "--quiet", "--collect", &format!("--unit={AWAKE}"),
        "systemd-inhibit", "--what=idle:sleep", "--who=TV hotspot", "--why=A TV can play from this computer", "/usr/bin/discovery", "tv", "watch", &IDLE_MINUTES.to_string(),
    ]);
}

/// Runs beside the hotspot: returns when it is off, and switches it off when
/// no device was on it for so many minutes.
pub fn watch(minutes: u64) -> Result<()> {
    // Ends with this program, as the whole unit does.
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        std::thread::spawn(move || crate::library::share(&home, ADDRESS, KIWIX_INSIDE));
    }
    std::thread::spawn(crate::tv_services::serve);
    let (mut seen, mut missed) = (Instant::now(), 0);
    loop {
        match find() {
            Some((_, Some(dev))) => {
                missed = 0;
                devices(&dev);
                // Long enough to find out who doesn't answer any more.
                std::thread::sleep(Duration::from_secs(12));
                if devices(&dev) > 0 {
                    seen = Instant::now();
                } else if seen.elapsed() >= Duration::from_secs(minutes * 60) {
                    util::log("tv: nothing on the hotspot for a while, switched off");
                    return off();
                }
            }
            // It is gone for a moment while its name or password changes.
            _ if missed < 2 => missed += 1,
            _ => return Ok(()),
        }
        std::thread::sleep(Duration::from_secs(18));
    }
}

/// What a phone's camera reads to join the hotspot.
pub fn code(h: &Hotspot) -> String {
    let plain = |t: &str| t.chars().flat_map(|c| ['\\', ';', ',', ':', '"'].contains(&c).then_some('\\').into_iter().chain([c])).collect::<String>();
    format!("WIFI:T:WPA;S:{};P:{};;", plain(&h.name), plain(&h.password))
}

/// Switch it on: Jellyfin, then the hotspot. `said` hears each step.
pub fn on(user: Option<&str>, mut said: impl FnMut(&str)) -> Result<State> {
    if ask(&["nmcli", "radio", "wifi"]).trim() == "disabled" {
        said("Switching Wi-Fi on");
        util::run_ok(&["nmcli", "radio", "wifi", "on"])?;
        std::thread::sleep(Duration::from_secs(3));
    }
    let now = state();
    if let Some(p) = now.problem() {
        bail!("{}", p.say());
    }
    // It is for the person's other services too, so it needs no Jellyfin.
    if now.jellyfin != Jellyfin::Missing {
        start_jellyfin(&mut said)?;
    }
    let Some(r) = now.radio else { bail!("{}", Problem::NoWifi.say()) };
    if !now.on {
        said("Starting the Wi-Fi for the TV");
        if !Path::new(ZONE_FILE).exists() {
            bail!("the firewall's rules for the hotspot are missing ({ZONE_FILE}). The next DiscoveryOS upgrade brings them back");
        }
        let h = set_up(user)?;
        let before = r.on_wifi.as_ref().map(|_| ask(&["nmcli", "-g", "GENERAL.CON-UUID", "device", "show", &r.dev]).trim().to_string()).unwrap_or_default();
        write(before_file(), &before);
        if let Err(e) = go(&h, &r) {
            go_back(&r.dev);
            return Err(e);
        }
        stay_awake();
    } else if !ask(&["systemctl", "--user", "is-active", AWAKE]).trim().starts_with("activ") {
        // Switched on from COSMIC's own network list, or cut off before it got
        // here: it had no start page and would never have switched itself off.
        stay_awake();
    }
    // Right after it starts, NetworkManager now and then tells everything but
    // the password, which was then shown as an empty line.
    let mut s = state();
    for _ in 0..6 {
        if s.hotspot.as_ref().is_none_or(|h| !h.password.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(700));
        s = state();
    }
    Ok(s)
}

/// Join the Wi-Fi from before again. NetworkManager mostly does by itself.
fn go_back(dev: &str) {
    let Some(f) = before_file() else { return };
    if let Some(uuid) = util::read_opt(&f).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        let _ = util::run(&["nmcli", "--wait", "20", "connection", "up", "uuid", &uuid, "ifname", dev]);
    }
    let _ = std::fs::remove_file(f);
}

/// Switch it off. Jellyfin goes on as before.
pub fn off() -> Result<()> {
    if let Some((uuid, Some(dev))) = find() {
        util::run_ok(&["nmcli", "connection", "down", "uuid", &uuid])?;
        go_back(&dev);
    }
    let _ = util::run(&["systemctl", "--user", "stop", AWAKE]);
    Ok(())
}

/// Change the name, the password, or the band. A hotspot that is on starts
/// again with it, and the TV has to join again.
pub fn change(user: Option<&str>, name: Option<&str>, password: Option<&str>, older: Option<bool>) -> Result<()> {
    if name.is_some_and(|n| !name_ok(n)) {
        bail!("a Wi-Fi name has 1 to 32 letters");
    }
    if password.is_some_and(|p| !password_ok(p)) {
        bail!("a Wi-Fi password has 8 to 63 plain letters, digits or signs");
    }
    let h = set_up(user)?;
    if let Some(n) = name {
        util::run_ok(&["nmcli", "connection", "modify", "uuid", &h.uuid, "802-11-wireless.ssid", n])?;
    }
    if let Some(p) = password {
        util::run_ok(&["nmcli", "connection", "modify", "uuid", &h.uuid, "802-11-wireless-security.psk", p])?;
    }
    match older {
        Some(true) => write(older_file(), ""),
        Some(false) => {
            let _ = older_file().map(std::fs::remove_file);
        }
        None => {}
    }
    if let (Some((uuid, Some(dev))), Some(mut r)) = (find(), radio()) {
        r.dev = dev;
        go(&details(&uuid), &r)?;
        stay_awake();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_and_what_they_can() {
        let t = "wlan0:wifi:connected:Home\\: upstairs\nwlan1:wifi:disconnected:\nenp3s0:ethernet:connected:Wired\np2p-dev-wlan0:wifi-p2p:disconnected:\nwlan2:wifi:unmanaged:\nwlan3:wifi:connected:TV hotspot\n";
        assert_eq!(wifis(t), [("wlan0".to_string(), Some("Home: upstairs".to_string())), ("wlan1".into(), None), ("wlan3".into(), None)]);
        assert_eq!(can("WIFI-PROPERTIES.AP:yes\nWIFI-PROPERTIES.2GHZ:yes\nWIFI-PROPERTIES.5GHZ:no\n"), (true, false));
        assert_eq!(can("WIFI-PROPERTIES.AP:no\nWIFI-PROPERTIES.5GHZ:yes\n"), (false, true));
        let r = |dev: &str, hotspot, five, on: bool| Radio { dev: dev.into(), hotspot, five, on_wifi: on.then(|| "Home".into()) };
        assert_eq!(best(vec![r("a", false, true, false), r("b", true, true, true), r("c", true, false, false)]).unwrap().dev, "c");
        assert_eq!(best(vec![r("a", false, true, false), r("b", true, true, true)]).unwrap().dev, "b");
        assert_eq!(best(vec![]), None);
    }

    #[test]
    fn the_hotspot_is_found_by_name() {
        let t = "Home:11:802-11-wireless:wlan0\nTV hotspot:22:802-11-wireless:\n";
        assert_eq!(ours(t), Some(("22".into(), None)));
        assert_eq!(ours("TV hotspot:22:802-11-wireless:wlan0\n"), Some(("22".into(), Some("wlan0".into()))));
        assert_eq!(ours("Home:11:802-11-wireless:wlan0\n"), None);
    }

    #[test]
    fn who_is_on_it() {
        assert_eq!(neighbours("10.42.0.57 lladdr aa:bb:cc:dd:ee:ff REACHABLE\n10.42.0.58 INCOMPLETE\n10.42.0.59 lladdr aa:bb:cc:dd:ee:01 STALE\n").len(), 2);
        assert!(neighbours("").is_empty());
        assert!(plays("0 0 [::ffff:10.42.0.1]:8096 [::ffff:10.42.0.57]:41822\n"));
        assert!(plays("0 0 10.42.0.1:8096 10.42.0.57:41822\n"));
        assert!(!plays("0 0 192.168.1.5:8096 192.168.1.9:41822\n0 0 10.42.0.1:22 10.42.0.57:41822\n0 0 10.42.0.1:8096 10.42.0.1:5555\n"));
    }

    #[test]
    fn jellyfin_and_nothing_else_is_jellyfin() {
        let page = |b: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{b}");
        assert_eq!(server_name(&page(r#"{"LocalAddress":"http://10.42.0.1:8096","ServerName":"den","Version":"10.11.5"}"#)).as_deref(), Some("den"));
        // Sent in pieces, with the pieces' lengths around it.
        assert_eq!(server_name(&page("3a\r\n{\"ServerName\":\"\",\"Version\":\"10.11.5\"}\r\n0\r\n\r\n")).as_deref(), Some("Jellyfin"));
        assert_eq!(server_name(&page("<html>hello</html>")), None);
        assert_eq!(server_name(&page(r#"{"name":"x"}"#)), None);
        assert_eq!(server_name(""), None);
    }

    #[test]
    fn a_phone_reads_the_code() {
        let h = Hotspot { name: "Den; TV".into(), password: r#"a:b\c"d"#.into(), ..Hotspot::default() };
        assert_eq!(code(&h), r#"WIFI:T:WPA;S:Den\; TV;P:a\:b\\c\"d;;"#);
        assert!(crate::qr::encode(&code(&h)).is_some());
    }

    #[test]
    fn passwords_and_names() {
        let (a, b) = (new_password().unwrap(), new_password().unwrap());
        assert!(a.len() == 12 && password_ok(&a) && a != b && a.bytes().all(|c| c.is_ascii_lowercase()));
        assert!(!password_ok("short") && !password_ok("caf\u{e9} caf\u{e9}") && !password_ok(" leading1") && password_ok("four words and more"));
        assert!(name_ok("Den TV") && !name_ok("") && !name_ok("a\nb") && !name_ok(&"x".repeat(33)));
    }

    #[test]
    fn the_faster_band_first_where_there_is_one() {
        assert_eq!(ways(true, false).iter().map(|w| w[0]).collect::<Vec<_>>(), ["a", "a", "bg"]);
        assert_eq!(ways(true, true).len(), 1);
        assert_eq!(ways(false, false), [["bg", "6", "auto"]]);
    }

    #[test]
    fn what_stands_in_the_way() {
        let r = Radio { dev: "wlan0".into(), hotspot: true, five: true, on_wifi: None };
        assert_eq!(State::default().problem(), Some(Problem::NoWifi));
        assert_eq!(State { radio: Some(Radio { hotspot: false, ..r.clone() }), ..State::default() }.problem(), Some(Problem::NoHotspot));
        // It works without Jellyfin too, for the person's other services.
        assert!(State { radio: Some(r), ..State::default() }.problem().is_none_or(|p| p == Problem::NoDnsmasq));
    }
}
