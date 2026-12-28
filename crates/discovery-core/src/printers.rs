//! "Add this printer?" (5.149), only where something is missing.
//!
//! Most printers need no setting up here. One that speaks today's standards
//! (AirPrint, IPP Everywhere; anything sold since about 2015) shows up in
//! every print window by itself, over the network through CUPS and avahi and
//! over USB through ipp-usb. An older USB printer is set up by Print
//! Settings' own helper when it is plugged in. A notice about those would be
//! noise.
//!
//! What is left are older network printers: they say they are there, but only
//! in the old way (a raw print port), so no print window lists them. Those
//! are offered, each one once ever, and only
//!   - to administrators, who may add printers;
//!   - on a home network: Wi-Fi with a password or a cable, not metered (a
//!     phone's hotspot), and used on three different days;
//!   - where there are few printers, so never in an office;
//!   - when a driver that is already here fits.
//!
//! Every name in here comes from the network. It reaches CUPS as one argument
//! (no shell), and the queue's name and address are made from scratch.

use crate::notice::one_line;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

/// The kinds of service asked about: the old raw port, and today's.
pub const RAW: &str = "_pdl-datastream._tcp";
pub const KINDS: [&str; 3] = [RAW, "_ipp._tcp", "_ipps._tcp"];
/// More printers than this is an office, a school or a café.
const MANY: usize = 5;
/// Different days on a network before it counts as home.
const DAYS: usize = 3;

// ---------------------------------------------------------------- the network

/// Is this connection one of the person's own? `kind` is NetworkManager's,
/// `conn` and `dev` are `nmcli -t` lines (NAME:value).
fn homely(kind: &str, conn: &str, dev: &str) -> bool {
    let value = |text: &str, key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix(':')).unwrap_or("").trim().to_string();
    // A phone's hotspot, or a connection paid by the megabyte.
    if !value(dev, "GENERAL.METERED").starts_with("no") {
        return false;
    }
    // Shared by this computer: its own hotspot.
    if value(conn, "ipv4.method") != "auto" && value(conn, "ipv4.method") != "manual" {
        return false;
    }
    match kind {
        // A password everyone at home shares; not open, not a company's sign-in.
        "802-11-wireless" => ["wpa-psk", "sae"].contains(&value(conn, "802-11-wireless-security.key-mgmt").as_str()) && ["", "infrastructure"].contains(&value(conn, "802-11-wireless.mode").as_str()),
        "802-3-ethernet" => value(conn, "802-1x.eap").is_empty(),
        _ => false,
    }
}

/// The days each network was used, by a name nothing can be read from.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Networks(BTreeMap<String, Vec<i64>>);

impl Networks {
    /// Used today (days since 1970): is it one the person keeps coming back to?
    fn used(&mut self, key: &str, day: i64) -> bool {
        self.0.retain(|_, d| d.last().is_some_and(|l| (day - l).abs() < 200));
        let days = self.0.entry(key.to_string()).or_default();
        if !days.contains(&day) {
            days.push(day);
        }
        // Only the last ones are needed.
        let spare = days.len().saturating_sub(DAYS);
        days.drain(..spare);
        days.len() == DAYS
    }
}

/// The network ports that lead to a home network used often enough.
fn home_ports(nets: &mut Networks) -> BTreeSet<String> {
    let ask = |argv: &[&str]| util::run(argv).ok().filter(|o| o.code == 0).map(|o| o.out).unwrap_or_default();
    let mut out = BTreeSet::new();
    for l in ask(&["nmcli", "-t", "-f", "UUID,TYPE,DEVICE", "connection", "show", "--active"]).lines() {
        let mut f = l.splitn(3, ':');
        let (Some(uuid), Some(kind), Some(port)) = (f.next(), f.next(), f.next()) else { continue };
        if !["802-11-wireless", "802-3-ethernet"].contains(&kind) {
            continue;
        }
        let conn = ask(&["nmcli", "-t", "-f", "802-11-wireless-security.key-mgmt,802-11-wireless.mode,802-1x.eap,ipv4.method", "connection", "show", "uuid", uuid]);
        let dev = ask(&["nmcli", "-t", "-f", "GENERAL.METERED,IP4.GATEWAY", "device", "show", port]);
        let Some(gw) = dev.lines().find_map(|l| l.strip_prefix("IP4.GATEWAY:")).map(str::trim).filter(|g| g.parse::<IpAddr>().is_ok()) else { continue };
        if !homely(kind, &conn, &dev) {
            continue;
        }
        // The router tells one cable from another: the connection is the same everywhere.
        let router = ask(&["ip", "neigh", "show", gw, "dev", port]);
        let Some(mac) = router.split_whitespace().skip_while(|w| *w != "lladdr").nth(1) else { continue };
        if nets.used(&short_hash(&format!("{uuid} {mac}")), util::now_unix().div_euclid(86_400)) {
            out.insert(port.to_string());
        }
    }
    out
}

fn short_hash(text: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in text.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

// ---------------------------------------------------------------- what is out there

/// One line of `avahi-browse -rptk`.
#[derive(Debug, Clone, Default, PartialEq)]
struct Seen {
    port: String,
    name: String,
    kind: String,
    host: String,
    addr: String,
    txt: HashMap<String, String>,
}

/// avahi writes a letter it doesn't trust as \DDD, a byte in decimal, and "." and "\" as "\." and "\\".
fn unescape(s: &str) -> Option<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' {
            out.push(b[i]);
            i += 1;
        } else if let Some(n) = b.get(i + 1..i + 4).filter(|d| d.iter().all(u8::is_ascii_digit)) {
            out.push(u8::try_from(n.iter().fold(0u32, |a, d| a * 10 + (d - b'0') as u32)).ok()?);
            i += 4;
        } else {
            out.push(*b.get(i + 1)?);
            i += 2;
        }
    }
    String::from_utf8(out).ok()
}

/// The TXT record: "key=value" "key=value", with \" and \\ inside.
fn txt(s: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut cur: Option<String> = None;
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (&mut cur, c) {
            (None, '"') => cur = Some(String::new()),
            (None, _) => {}
            (Some(t), '\\') => t.extend(it.next()),
            (Some(t), '"') => {
                if let Some((k, v)) = t.split_once('=') {
                    out.entry(k.to_lowercase()).or_insert_with(|| v.to_string());
                }
                cur = None;
            }
            (Some(t), c) => t.push(c),
        }
    }
    out
}

fn parse_browse(out: &str) -> Vec<Seen> {
    let near = |a: &str| match a.parse::<IpAddr>() {
        Ok(IpAddr::V4(a)) => a.is_private() || a.is_link_local(),
        Ok(IpAddr::V6(a)) => (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        Err(_) => false,
    };
    out.lines()
        .filter(|l| l.len() < 20_000)
        .filter_map(|l| {
            let f: Vec<&str> = l.splitn(10, ';').collect();
            if f.len() < 9 || f[0] != "=" {
                return None;
            }
            let host = f[6].trim_end_matches('.').to_lowercase();
            // A name DNS itself allows, on this network only.
            let fine = !host.is_empty() && host.len() <= 100 && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.') && host.ends_with(".local");
            let name = unescape(f[3]).filter(|n| !n.is_empty() && n.len() <= 63 && !n.contains('\0'))?;
            (fine && near(f[7]) && KINDS.contains(&f[4]) && f[5] == "local").then(|| Seen {
                port: f[1].to_string(),
                name,
                kind: f[4].to_string(),
                host,
                addr: f[7].to_string(),
                txt: txt(f.get(9).unwrap_or(&"")),
            })
        })
        .collect()
}

/// Does CUPS list it in print windows by itself? The same test as CUPS' own
/// (cups/dest.c): over IPP, and it takes PDF or one of the standard pictures.
fn listed_already(s: &Seen) -> bool {
    s.kind != RAW && s.txt.get("pdl").map_or(true, |p| p.split(',').any(|f| ["application/pdf", "image/pwg-raster", "image/urf"].contains(&f.trim().to_lowercase().as_str())))
}

// ---------------------------------------------------------------- what to offer

/// A printer that can be added as it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    /// The printer itself, whatever it calls itself today; only ever kept as a hash.
    pub key: String,
    /// For the notice and for print windows.
    pub title: String,
    pub queue: String,
    pub uri: String,
    /// CUPS' names of the drivers that fit, best first.
    drivers: Vec<&'static str>,
}

/// The general drivers CUPS brings along, for what the printer says it reads.
fn drivers(t: &HashMap<String, String>) -> Vec<&'static str> {
    let get = |k: &str| t.get(k).map(|s| s.to_lowercase()).unwrap_or_default();
    let (pdl, cmd) = (get("pdl"), get("usb_cmd"));
    let reads = |mime: &[&str], words: &[&str]| pdl.split(',').any(|p| mime.contains(&p.trim())) || cmd.split(',').any(|c| words.contains(&c.trim()));
    let mut out = Vec::new();
    if reads(&["application/postscript"], &["postscript", "ps", "ps3"]) {
        out.push("Generic PostScript Printer");
    }
    // Inkjets call something else PCL, which these drivers would print as pages of letters.
    let what = format!("{} {} {}", get("ty"), get("product"), get("usb_mdl"));
    if ["deskjet", "officejet", "photosmart", "psc", "envy", "inkjet", "designjet"].iter().any(|w| what.contains(w)) {
        return out;
    }
    if reads(&["application/vnd.hp-pclxl"], &["pclxl", "pcl6"]) {
        if get("color") == "t" {
            out.push("HP Color LaserJet Series PCL 6 CUPS");
        }
        out.push("HP LaserJet Series PCL 6 CUPS");
    }
    if reads(&["application/vnd.hp-pcl"], &["pcl", "pcl5", "pcl5e", "pcl5c"]) {
        out.push("Generic PCL Laser Printer");
    }
    out
}

/// A dnssd address: CUPS looks the printer up by name each time, so it still
/// prints after the router gives it another number.
fn address(name: &str) -> String {
    let safe: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("dnssd://{safe}.{RAW}.local/")
}

/// The printers worth a notice in `avahi-browse`'s answer. `queues` is what
/// `lpstat -v` says (what is set up already).
fn offers(browse: &str, ports: &BTreeSet<String>, queues: &str) -> Vec<Offer> {
    let seen: Vec<Seen> = parse_browse(browse).into_iter().filter(|s| ports.contains(&s.port)).collect();
    if seen.iter().map(|s| s.host.as_str()).collect::<BTreeSet<_>>().len() > MANY || seen.iter().map(|s| s.name.as_str()).collect::<BTreeSet<_>>().len() > MANY {
        return Vec::new();
    }
    let queues = queues.to_lowercase();
    // Whole words of the addresses, so 192.168.1.2 isn't found in 192.168.1.20.
    let set_up: BTreeSet<&str> = queues.split(|c: char| c.is_whitespace() || "/:@?=&".contains(c)).collect();
    let mut out: Vec<Offer> = Vec::new();
    for s in seen.iter().filter(|s| s.kind == RAW) {
        if seen.iter().any(|o| listed_already(o) && (o.name == s.name || o.host == s.host || o.addr == s.addr)) {
            continue;
        }
        let uri = address(&s.name);
        let encoded = uri.trim_start_matches("dnssd://").split("._").next().unwrap_or("").to_lowercase();
        // Also added by hand, or by Print Settings, as another kind of address.
        if set_up.contains(s.addr.as_str()) || set_up.contains(s.host.as_str()) || set_up.iter().any(|q| q.split("._").next() == Some(encoded.as_str())) {
            continue;
        }
        let d = drivers(&s.txt);
        let title = one_line(s.txt.get("ty").map(String::as_str).filter(|t| !one_line(t, 40).is_empty()).unwrap_or(&s.name), 40);
        if d.is_empty() || title.is_empty() {
            continue;
        }
        let mut queue: String = title.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        queue = queue.split('_').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("_");
        if queue.is_empty() {
            queue = "Printer".into();
        }
        let key = short_hash(s.txt.get("uuid").filter(|u| u.len() >= 30).unwrap_or(&s.host));
        if !out.iter().any(|o| o.key == key) {
            out.push(Offer { key, title, queue, uri, drivers: d });
        }
    }
    out
}

/// The first of the wanted drivers that is here, from `lpinfo -m` ("MODEL Make and name").
fn driver_here(wanted: &[&str], lpinfo: &str) -> Option<String> {
    wanted.iter().find_map(|w| lpinfo.lines().filter_map(|l| l.split_once(' ')).find(|(_, n)| n.trim() == *w).map(|(m, _)| m.to_string()))
}

/// A queue's name that isn't taken, from `lpstat -v` ("device for NAME: ...").
fn free_name(want: &str, queues: &str) -> String {
    let taken: BTreeSet<String> = queues.lines().filter_map(|l| l.strip_prefix("device for ")).filter_map(|l| l.split(':').next()).map(str::to_lowercase).collect();
    (1..100).map(|n| if n == 1 { want.to_string() } else { format!("{want}_{n}") }).find(|n| !taken.contains(&n.to_lowercase())).unwrap_or_else(|| format!("{want}_{}", util::now_unix()))
}

// ---------------------------------------------------------------- remembered

#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    #[serde(default)]
    networks: Networks,
    /// Printers offered before: never again, whatever the answer was.
    #[serde(default)]
    offered: BTreeSet<String>,
    #[serde(default)]
    last: i64,
}

fn file(home: &Path) -> PathBuf {
    home.join(".local/state/discovery/printers.json")
}

impl Kept {
    fn load(home: &Path) -> Kept {
        util::read_opt(&file(home)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn save(&self, home: &Path) -> util::Result<()> {
        if let Some(d) = file(home).parent() {
            fs::create_dir_all(d)?;
        }
        util::write_atomic(&file(home), serde_json::to_string(self).unwrap_or_default().as_bytes(), 0o600)
    }
}

/// One look around, from the hourly notices: a printer to offer now, if any.
/// Asks the network once and only at home; at most one printer a day.
pub fn look(home: &Path) -> Option<(Offer, String)> {
    if !["avahi-browse", "lpadmin", "nmcli", "ip"].iter().all(|p| util::have(p)) || !util::run(&["id", "-nG"]).is_ok_and(|o| o.out.split_whitespace().any(|g| g == "wheel")) {
        return None;
    }
    let mut kept = Kept::load(home);
    let ports = home_ports(&mut kept.networks);
    kept.save(home).ok()?;
    if ports.is_empty() || (0..86_400).contains(&(util::now_unix() - kept.last)) {
        return None;
    }
    let mut seen = String::new();
    for k in KINDS {
        // Without the answer about today's kind, an old one can't be told apart.
        let o = util::run(&["timeout", "20", "avahi-browse", "-rptk", k]).ok().filter(|o| o.code == 0)?;
        seen.push_str(&o.out);
        if k == RAW && !o.out.lines().any(|l| l.starts_with('=')) {
            return None;
        }
    }
    let queues = queues()?;
    let models = util::run(&["lpinfo", "-m"]).map(|o| o.out).unwrap_or_default();
    offers(&seen, &ports, &queues).into_iter().filter(|o| !kept.offered.contains(&o.key)).find_map(|o| driver_here(&o.drivers, &models).map(|m| (o, m)))
}

/// What is set up; None when the print service doesn't answer.
fn queues() -> Option<String> {
    let o = util::run(&["lpstat", "-v"]).ok()?;
    (o.code == 0 || o.err.contains("No destinations")).then_some(o.out)
}

/// The notice was shown: whatever the answer, not again.
pub fn offered(home: &Path, o: &Offer) {
    let mut kept = Kept::load(home);
    kept.offered.insert(o.key.clone());
    kept.last = util::now_unix();
    let _ = kept.save(home);
}

/// Add it. An administrator needs no password for this; where CUPS wants one
/// after all, the desktop asks.
pub fn add(o: &Offer, model: &str) -> bool {
    let name = free_name(&o.queue, &queues().unwrap_or_default());
    let args = ["lpadmin", "-p", &name, "-D", &o.title, "-v", &o.uri, "-m", model, "-E"];
    let done = |argv: &[&str]| util::run(argv).is_ok_and(|r| r.code == 0);
    done(&args) || (util::have("pkexec") && done(&[&["pkexec"], &args[..]].concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    // From avahi 0.8, with a stand-in printer whose name is an attack.
    const LASER: &str = r#"+;v0;IPv4;HP\032LaserJet\0324\059\032\036\040touch\032\047tmp\047pwn\041\032\034q\034\032\.local;_pdl-datastream._tcp;local
=;v0;IPv4;HP\032LaserJet\0324\059\032\036\040touch\032\047tmp\047pwn\041\032\034q\034\032\.local;_pdl-datastream._tcp;local;npi12ab.local;192.168.77.20;9100;"note=a;b\"c" "pdl=application/postscript,application/vnd.hp-PCL" "usb_MDL=LaserJet 4000" "usb_MFG=HP" "product=(HP LaserJet 4000)" "ty=HP LaserJet 4000" "txtvers=1"
=;lo;IPv4;HP\032LaserJet\0324\059\032\036\040touch\032\047tmp\047pwn\041\032\034q\034\032\.local;_pdl-datastream._tcp;local;npi12ab.local;127.0.0.1;9100;"ty=HP LaserJet 4000" "pdl=application/postscript"
"#;
    const MODERN: &str = r#"=;v0;IPv4;Driverless\032Inkjet;_ipp._tcp;local;vm.local;192.168.77.1;8631;"URF=RS600" "UUID=c1d6a6d8-5b0e-3f6c-7c1a-1a2b3c4d5e6f" "pdl=application/pdf,image/urf,image/pwg-raster" "ty=Test Printer" "rp=ipp/print" "txtvers=1"
=;v0;IPv4;Driverless\032Inkjet;_pdl-datastream._tcp;local;vm.local;192.168.77.1;9100;"ty=Test Printer" "pdl=application/postscript"
"#;

    fn ports() -> BTreeSet<String> {
        ["v0".to_string()].into()
    }

    fn raw(name: &str, host: &str, addr: &str, txt: &str) -> String {
        format!("=;v0;IPv4;{name};{RAW};local;{host};{addr};9100;{txt}\n")
    }

    #[test]
    fn an_old_laser_is_offered_and_its_name_is_harmless() {
        let o = offers(LASER, &ports(), "");
        assert_eq!(o.len(), 1, "{o:?}");
        assert_eq!((o[0].title.as_str(), o[0].queue.as_str()), ("HP LaserJet 4000", "HP_LaserJet_4000"));
        assert_eq!(o[0].uri, "dnssd://HP%20LaserJet%204%3B%20%24%28touch%20%2Ftmp%2Fpwn%29%20%22q%22%20%2Elocal._pdl-datastream._tcp.local/");
        assert_eq!(o[0].drivers, ["Generic PostScript Printer", "Generic PCL Laser Printer"]);
        // Not from a port that isn't home: a VPN, this computer itself.
        assert!(offers(LASER, &["wg0".to_string()].into(), "").is_empty());
    }

    #[test]
    fn printers_that_work_already_are_not_offered() {
        assert!(offers(MODERN, &ports(), "").is_empty());
        // Its old and new services may go by different names on one device.
        let other = MODERN.replacen("Driverless", "Other", 1);
        assert!(offers(&other, &ports(), "").is_empty());
        // IPP alone isn't enough: without PDF or a standard picture CUPS leaves it out.
        let old = MODERN.replace("application/pdf,image/urf,image/pwg-raster", "application/postscript");
        assert_eq!(offers(&old, &ports(), "").len(), 1);
    }

    #[test]
    fn printers_that_are_set_up_are_not_offered() {
        for q in [
            "device for Laser: socket://192.168.77.20:9100",
            "device for Laser: lpd://NPI12AB.local/queue",
            "device for x: dnssd://HP%20LaserJet%204%3B%20%24%28touch%20%2Ftmp%2Fpwn%29%20%22q%22%20%2Elocal._pdl-datastream._tcp.local/?uuid=1",
        ] {
            assert!(offers(LASER, &ports(), q).is_empty(), "{q}");
        }
        // Another printer, with an address that starts the same.
        assert_eq!(offers(LASER, &ports(), "device for Laser: socket://192.168.77.201:9100").len(), 1);
    }

    #[test]
    fn an_office_is_left_alone() {
        let many: String = (0..20).map(|i| raw(&format!("P{i}"), &format!("p{i}.local"), &format!("10.0.0.{}", i + 1), "\"ty=Laser\" \"pdl=application/postscript\"")).collect();
        assert!(offers(&many, &ports(), "").is_empty());
        // One device with twenty names, too.
        let names: String = (0..20).map(|i| raw(&format!("P{i}"), "p.local", "10.0.0.1", "\"pdl=application/postscript\"")).collect();
        assert!(offers(&names, &ports(), "").is_empty());
    }

    #[test]
    fn nonsense_from_the_network_is_dropped() {
        let ps = "\"ty=Laser\" \"pdl=application/postscript\"";
        assert_eq!(offers(&raw("A", "a.local", "192.168.1.2", ps), &ports(), "").len(), 1);
        for (host, addr) in [("a.example.com", "192.168.1.2"), ("a$(x).local", "192.168.1.2"), ("a.local", "8.8.8.8"), ("a.local", "x"), ("", "192.168.1.2"), ("-", "192.168.1.2")] {
            assert!(offers(&raw("A", host, addr, ps), &ports(), "").is_empty(), "{host} {addr}");
        }
        for name in ["", "\\999", "a\\", "\\000", "\\255\\255", &"x".repeat(100)] {
            assert!(offers(&raw(name, "a.local", "192.168.1.2", ps), &ports(), "").is_empty(), "{name}");
        }
        for junk in ["=", "=;;;;;;;;;", "=;v0;IPv4", "\u{0}\u{1b}[2J", &"=;".repeat(50_000)] {
            assert!(offers(junk, &ports(), "").is_empty());
        }
        // Names of only control letters or option-like words give a plain queue.
        let o = offers(&raw("--help\\027\\010x", "a.local", "192.168.1.2", "\"pdl=application/postscript\""), &ports(), "");
        assert_eq!((o[0].title.as_str(), o[0].queue.as_str()), ("--help x", "help_x"));
        let o = offers(&raw("\\228\\184\\173", "a.local", "192.168.1.2", "\"pdl=application/postscript\" \"ty=\u{1b}\u{7}\""), &ports(), "");
        assert_eq!((o[0].title.as_str(), o[0].queue.as_str()), ("\u{4e2d}", "Printer"));
        assert!(txt("\"a=b").is_empty() && txt("\"a=b\\").is_empty());
    }

    #[test]
    fn only_printers_with_a_driver_here() {
        let t = |s: &str| drivers(&txt(s));
        assert!(t("\"ty=Brother HL-2030\" \"pdl=application/x-brother\"").is_empty());
        assert!(t("\"ty=HP Deskjet 5550\" \"pdl=application/vnd.hp-PCL\"").is_empty());
        assert!(t("").is_empty());
        assert_eq!(t("\"usb_CMD=PJL,PCLXL,POSTSCRIPT\" \"Color=T\""), ["Generic PostScript Printer", "HP Color LaserJet Series PCL 6 CUPS", "HP LaserJet Series PCL 6 CUPS"]);
        let here = "drv:///sample.drv/generpcl.ppd Generic PCL Laser Printer\ndrv:///sample.drv/generic.ppd Generic PostScript Printer\nraw Raw Queue\n";
        assert_eq!(driver_here(&["Generic PostScript Printer", "Generic PCL Laser Printer"], here).as_deref(), Some("drv:///sample.drv/generic.ppd"));
        assert_eq!(driver_here(&["HP LaserJet Series PCL 6 CUPS"], here), None);
    }

    #[test]
    fn queue_names_do_not_clash() {
        assert_eq!(free_name("Laser", ""), "Laser");
        assert_eq!(free_name("Laser", "device for laser: socket://x\ndevice for Laser_2: socket://y\n"), "Laser_3");
    }

    #[test]
    fn home_is_a_network_with_a_password_and_no_meter() {
        let wifi = |key: &str| format!("802-11-wireless-security.key-mgmt:{key}\n802-11-wireless.mode:infrastructure\nipv4.method:auto\n");
        let (free, w) = ("GENERAL.METERED:no (guessed)\nIP4.GATEWAY:192.168.1.1\n", "802-11-wireless");
        assert!(homely(w, &wifi("wpa-psk"), free) && homely(w, &wifi("sae"), free));
        // Open, a company's sign-in, a hotspot, or not known.
        for k in ["", "owe", "wpa-eap", "none"] {
            assert!(!homely(w, &wifi(k), free), "{k}");
        }
        for m in ["yes", "yes (guessed)", "unknown", ""] {
            assert!(!homely(w, &wifi("wpa-psk"), &format!("GENERAL.METERED:{m}\n")), "{m}");
        }
        assert!(!homely(w, &wifi("wpa-psk").replace("infrastructure", "ap"), free));
        assert!(!homely(w, &wifi("wpa-psk").replace("auto", "shared"), free));
        assert!(homely("802-3-ethernet", "ipv4.method:auto\n", free));
        assert!(!homely("802-3-ethernet", "802-1x.eap:tls\nipv4.method:auto\n", free));
        assert!(!homely("tun", "ipv4.method:auto\n", free));
    }

    #[test]
    fn a_network_is_home_from_the_third_day() {
        let mut n = Networks::default();
        assert!(!n.used("a", 100) && !n.used("a", 100) && !n.used("a", 101) && !n.used("b", 102));
        assert!(n.used("a", 105) && n.used("a", 105) && n.used("a", 150));
        assert!(!n.used("b", 500), "forgotten after half a year");
        assert_eq!(n.0.len(), 1);
    }
}
