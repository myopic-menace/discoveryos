//! Why there is no internet, in words the person can act on (5.187).
//!
//! An update, an upgrade or an app that can't be downloaded used to say "no
//! internet connection?" whatever the reason was. NetworkManager knows more:
//! a hotel's sign-in page, Wi-Fi switched off, a router with nothing behind
//! it. And a VPN app's kill switch that outlived its VPN, which blocks
//! everything on purpose and looks like a broken computer.

use crate::util;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Trouble {
    /// Wi-Fi or all networking is switched off, and no cable is in use.
    Off,
    NotConnected,
    /// A hotel's or cafe's page comes first.
    SignIn,
    /// A VPN app's kill switch is on and its VPN isn't.
    KillSwitch,
    /// Joined, and nothing behind it.
    NothingBehind,
}

impl Trouble {
    /// A sentence without its full stop.
    pub fn say(self) -> &'static str {
        match self {
            Trouble::Off => "There is no internet: Wi-Fi is switched off (airplane mode does that too)",
            Trouble::NotConnected => "There is no internet: the computer isn't connected to a network",
            Trouble::SignIn => "There is no internet yet: this network wants you to sign in first. Open the browser and its page comes up",
            Trouble::KillSwitch => "There is no internet: the VPN's kill switch is blocking it. Connect the VPN again, or switch its kill switch off in the VPN app",
            Trouble::NothingBehind => "The network is connected, but it has no internet right now",
        }
    }
}

/// One line of `nmcli -t`: a ":" inside a name is written "\:".
pub fn fields(line: &str) -> Vec<String> {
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

/// The kill switch that holds everything back: (its uuid, its name), from
/// `nmcli -t -f UUID,TYPE,NAME,DEVICE connection show --active` and
/// `ip -o route get 1.1.1.1`. Proton VPN's is a connection of its own
/// ("pvpn-killswitch") that all traffic goes into. With a VPN up it does its
/// job; with NetworkManager looking for the internet by itself it holds
/// nothing back (Proton VPN switches that off; the hook 50-discovery-setup switches it on again).
pub fn kill_switch(active: &str, route: &str) -> Option<(String, String)> {
    let all: Vec<Vec<String>> = active.lines().map(fields).filter(|c| c.len() == 4).collect();
    if all.iter().any(|c| matches!(c[1].as_str(), "vpn" | "wireguard" | "tun")) {
        return None;
    }
    let mut words = route.split_whitespace();
    let into = words.find(|w| *w == "dev").and_then(|_| words.next())?;
    all.into_iter().find(|c| c[1] == "dummy" && c[3] == into).map(|c| (c[0].clone(), c[2].clone()))
}

/// `general`: `nmcli -t -f CONNECTIVITY,WIFI general`; `devices`:
/// `nmcli -t -f TYPE,STATE device`; `active` and `route` as for `kill_switch`.
fn from(general: &str, devices: &str, active: &str, route: &str) -> Option<Trouble> {
    let g = fields(general.trim());
    let (reach, radio) = (g.first().map(String::as_str)?, g.get(1).map(String::as_str).unwrap_or(""));
    // Before anything else: NetworkManager says "full" when it doesn't look.
    if kill_switch(active, route).is_some() {
        return Some(Trouble::KillSwitch);
    }
    if reach == "full" {
        return None;
    }
    if reach == "portal" {
        return Some(Trouble::SignIn);
    }
    let dev: Vec<Vec<String>> = devices.lines().map(fields).filter(|d| d.len() == 2).collect();
    let real = |t: &str| matches!(t, "wifi" | "ethernet" | "gsm" | "bt" | "cdma");
    if dev.iter().any(|d| real(&d[0]) && d[1].starts_with("connected")) {
        return matches!(reach, "limited" | "none").then_some(Trouble::NothingBehind);
    }
    if dev.iter().any(|d| d[0] == "wifi") && radio == "disabled" {
        return Some(Trouble::Off);
    }
    (reach == "none").then_some(Trouble::NotConnected)
}

/// What stands in the way of the internet, as NetworkManager sees it. None:
/// it sees nothing wrong, or can't be asked. Takes up to some ten seconds,
/// so it is for when something has already failed.
pub fn trouble() -> Option<Trouble> {
    if !util::have("nmcli") {
        return None;
    }
    let ask = |argv: &[&str]| util::run(&[&["timeout", "-k", "2", "10"], argv].concat()).ok().filter(|o| o.code == 0).map(|o| o.out);
    // What it knew may be minutes old.
    let _ = ask(&["nmcli", "networking", "connectivity", "check"]);
    let general = ask(&["nmcli", "-t", "-f", "CONNECTIVITY,WIFI", "general"])?;
    let devices = ask(&["nmcli", "-t", "-f", "TYPE,STATE", "device"]).unwrap_or_default();
    let active = ask(&["nmcli", "-t", "-f", "UUID,TYPE,NAME,DEVICE", "connection", "show", "--active"]).unwrap_or_default();
    let route = ask(&["ip", "-o", "route", "get", "1.1.1.1"]).unwrap_or_default();
    from(&general, &devices, &active, &route)
}

/// The reason in words, or `otherwise` when none is known.
pub fn why_or(otherwise: &str) -> String {
    trouble().map_or_else(|| otherwise.to_string(), |t| t.say().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_told_apart() {
        let wifi = "wifi:connected\nloopback:unmanaged\n";
        assert_eq!(from("full:enabled\n", wifi, "", ""), None);
        assert_eq!(from("portal:enabled\n", wifi, "", ""), Some(Trouble::SignIn));
        assert_eq!(from("limited:enabled\n", wifi, "", ""), Some(Trouble::NothingBehind));
        assert_eq!(from("none:disabled\n", "wifi:unavailable\nethernet:unavailable\n", "", ""), Some(Trouble::Off));
        assert_eq!(from("none:enabled\n", "wifi:disconnected\n", "", ""), Some(Trouble::NotConnected));
        // A desktop with Wi-Fi off and a cable that isn't plugged in says "off"; one without Wi-Fi doesn't.
        assert_eq!(from("none:disabled\n", "ethernet:unavailable\n", "", ""), Some(Trouble::NotConnected));
        // NetworkManager not asked to look, or not running.
        assert_eq!(from("unknown:enabled\n", wifi, "", ""), None);
        assert_eq!(from("", "", "", ""), None);
    }

    #[test]
    fn a_kill_switch_without_its_vpn() {
        let left = "u-1:802-11-wireless:Cafe\\: upstairs:wlan0\nu-2:dummy:pvpn-killswitch:pvpnksintrf0\n";
        let into = "1.1.1.1 via 100.85.0.1 dev pvpnksintrf0 src 100.85.0.1 uid 0 \\    cache\n";
        let out = "1.1.1.1 via 192.168.1.1 dev wlan0 src 192.168.1.7 uid 0 \\    cache\n";
        assert_eq!(kill_switch(left, into), Some(("u-2".into(), "pvpn-killswitch".into())));
        assert_eq!(kill_switch(left, out), None, "it is there and holds nothing back");
        assert_eq!(kill_switch(left, ""), None);
        assert_eq!(kill_switch(&format!("{left}u-3:wireguard:ProtonVPN US-CO#1:proton0\n"), into), None);
        for reach in ["full", "limited", "none"] {
            assert_eq!(from(&format!("{reach}:enabled\n"), "wifi:connected\ndummy:connected\n", left, into), Some(Trouble::KillSwitch));
        }
        assert_eq!(from("full:enabled\n", "wifi:connected\ndummy:connected\n", left, out), None);
    }

    #[test]
    fn every_reason_names_the_internet() {
        for t in [Trouble::Off, Trouble::NotConnected, Trouble::SignIn, Trouble::KillSwitch, Trouble::NothingBehind] {
            assert!(t.say().contains("internet") && !t.say().ends_with('.'), "{t:?}");
        }
    }
}
