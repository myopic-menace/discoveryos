//! AppArmor (build 5.1).
//!
//! AppArmor gives a program a list of what it may touch. Discovery turns it on
//! the safe way:
//! - It is switched on in the kernel settings of the *next* system version
//!   (an update or an upgrade), never in the running one, so if it ever kept
//!   a computer from starting, the automatic fallback would undo it.
//! - Only a few network services that talk to other devices are held to
//!   their profile (`ENFORCED`). Every other profile only watches and writes
//!   down what it would have blocked (complain mode), so nothing breaks.
//! - Profiles marked "unconfined" (browsers, Steam, Flatpak and others in
//!   AppArmor 4) are left exactly as shipped: they only allow, never block.
//!
//! Off switch: the file /etc/discovery/apparmor-off (`discovery apparmor off`).

use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};

const OFF_SWITCH: &str = "etc/discovery/apparmor-off";
const ENFORCE_LIST: &str = "etc/discovery/apparmor-enforce";
const PROFILES_DIR: &str = "/etc/apparmor.d";
const KERNEL_ON: &str = "/sys/module/apparmor/parameters/enabled";
const LOADED: &str = "/sys/kernel/security/apparmor/profiles";
const REMOVE: &str = "/sys/kernel/security/apparmor/.remove";
const LSM_NOW: &str = "/sys/kernel/security/lsm";
/// Arch's own list, used when the running kernel's list cannot be read.
const FALLBACK_LSM: &str = "landlock,lockdown,yama,integrity,apparmor,bpf";
/// Only one of these can be active, and AppArmor is the one Discovery uses.
const EXCLUSIVE: &[&str] = &["selinux", "smack", "tomoyo"];

/// Held to their profile: services that answer other devices on the network
/// (printer and device discovery, and the hotspot's address service).
pub const ENFORCED: &[&str] = &["usr.sbin.avahi-daemon", "usr.sbin.dnsmasq"];

fn root() -> PathBuf {
    std::env::var_os("DISCOVERY_ROOT").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"))
}

/// Wanted in this system (or in the version at `root`), unless switched off.
pub fn wanted_in(root: &Path) -> bool {
    !root.join(OFF_SWITCH).exists()
}

pub fn wanted() -> bool {
    wanted_in(&root())
}

/// True when the running kernel has AppArmor switched on.
pub fn kernel_on() -> bool {
    fs::read_to_string(KERNEL_ON).map(|s| s.trim() == "Y").unwrap_or(false)
}

/// The `lsm=` list: the running kernel's own list with AppArmor added before
/// bpf (where Arch puts it), so nothing that is on today is turned off.
pub fn lsm_value(current: Option<&str>) -> String {
    let src = current.map(str::trim).filter(|c| !c.is_empty()).unwrap_or(FALLBACK_LSM);
    let mut out: Vec<String> = src
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty() && *x != "capability" && *x != "apparmor" && !EXCLUSIVE.contains(x))
        .map(String::from)
        .collect();
    let at = out.iter().position(|x| x == "bpf").unwrap_or(out.len());
    out.insert(at, "apparmor".into());
    out.join(",")
}

/// A kernel command line with AppArmor on or off, leaving the rest alone.
pub fn set_cmdline(text: &str, on: bool, current_lsm: Option<&str>) -> String {
    let mut toks: Vec<String> = text.split_whitespace().filter(|t| !t.starts_with("lsm=")).map(String::from).collect();
    if on {
        toks.push(format!("lsm={}", lsm_value(current_lsm)));
    }
    toks.join(" ") + "\n"
}

/// The command line for the system version at `root`: AppArmor is on when
/// that version has AppArmor installed and it is not switched off.
pub fn cmdline_for(root: &Path, text: &str) -> String {
    let on = wanted_in(root) && root.join("usr/bin/apparmor_parser").exists();
    let now = fs::read_to_string(LSM_NOW).ok();
    set_cmdline(text, on, now.as_deref())
}

/// A profile that only allows (AppArmor 4 ships these for browsers, Steam,
/// Flatpak and others, so they may use user namespaces).
pub fn is_unconfined(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim_start();
        !l.starts_with('#') && l.contains("flags=(") && l.contains("unconfined")
    })
}

/// The profile files that should only watch.
pub fn watch_list(dir: &Path) -> Vec<PathBuf> {
    watch_list_keeping(dir, &[])
}

/// Profiles the owner wants held to their rules as well: one file name from
/// /etc/apparmor.d per line in /etc/discovery/apparmor-enforce. Discovery
/// then leaves those exactly as AppArmor loaded them.
pub fn local_enforced(root: &Path) -> Vec<String> {
    fs::read_to_string(root.join(ENFORCE_LIST))
        .map(|t| t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty() && !l.starts_with('#')).collect())
        .unwrap_or_default()
}

pub fn watch_list_keeping(dir: &Path, keep: &[String]) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().map(|t| t.is_file()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !name.is_empty()
                && !name.starts_with('.')
                && !name.ends_with('~')
                && !name.ends_with(".pacnew")
                && !name.ends_with(".pacsave")
                && !ENFORCED.contains(&name)
                && !keep.iter().any(|k| k == name)
                && !dir.join("disable").join(name).exists()
        })
        .filter(|p| fs::read_to_string(p).map(|t| !is_unconfined(&t)).unwrap_or(false))
        .collect();
    out.sort();
    out
}

/// After AppArmor has loaded its profiles at startup: everything except
/// `ENFORCED` (and the allow-only profiles) goes to watch-only mode.
pub fn apply() -> Result<()> {
    if !kernel_on() || !wanted() {
        return Ok(());
    }
    let files = watch_list_keeping(Path::new(PROFILES_DIR), &local_enforced(&root()));
    if files.is_empty() {
        return Ok(());
    }
    let mut argv: Vec<&str> = vec!["apparmor_parser", "--replace", "--Complain", "--skip-cache", "--quiet"];
    argv.extend(files.iter().map(|p| util::path_str(p)));
    let o = util::run(&argv)?;
    if o.code != 0 {
        // Some profiles are for programs that are not installed; the rest still load.
        util::log(&format!("apparmor: {} of {} profiles could not be set to watch-only", o.err.lines().filter(|l| !l.trim().is_empty()).count(), files.len()));
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq)]
pub struct Status {
    pub enforce: usize,
    pub complain: usize,
}

/// Count loaded profiles by mode, from the kernel's list ("name (mode)").
pub fn count(list: &str) -> Status {
    let mut s = Status::default();
    for l in list.lines() {
        if l.ends_with("(enforce)") {
            s.enforce += 1;
        } else if l.ends_with("(complain)") {
            s.complain += 1;
        }
    }
    s
}

pub fn status() -> Option<Status> {
    kernel_on().then(|| count(&fs::read_to_string(LOADED).unwrap_or_default()))
}

/// Turn it on or off for good. Off takes effect now (every profile is
/// unloaded); the kernel setting follows with the next system version.
pub fn set(on: bool) -> Result<()> {
    let switch = root().join(OFF_SWITCH);
    if on {
        let _ = fs::remove_file(&switch);
        let _ = util::run(&["systemctl", "enable", "apparmor.service", "discovery-apparmor.service"]);
        if kernel_on() {
            let _ = util::run(&["systemctl", "restart", "apparmor.service"]);
            let _ = util::run(&["systemctl", "start", "discovery-apparmor.service"]);
        }
    } else {
        util::write_atomic(&switch, b"# DiscoveryOS: AppArmor is off (discovery apparmor on undoes this).\n", 0o644)?;
        let _ = util::run(&["systemctl", "disable", "apparmor.service", "discovery-apparmor.service"]);
        if kernel_on() {
            for line in fs::read_to_string(LOADED).unwrap_or_default().lines() {
                if let Some((name, _)) = line.rsplit_once(" (") {
                    let _ = fs::write(REMOVE, name);
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lsm_list_adds_apparmor_once_before_bpf() {
        assert_eq!(lsm_value(Some("capability,landlock,lockdown,yama,integrity,bpf\n")), "landlock,lockdown,yama,integrity,apparmor,bpf");
        assert_eq!(lsm_value(Some("capability,landlock,lockdown,yama,integrity,apparmor,bpf")), "landlock,lockdown,yama,integrity,apparmor,bpf");
        assert_eq!(lsm_value(Some("capability,yama,selinux")), "yama,apparmor");
        assert_eq!(lsm_value(None), FALLBACK_LSM);
    }

    #[test]
    fn command_line_on_and_off() {
        let base = "root=UUID=f rootflags=subvol=@sys/1 rw quiet\n";
        let on = set_cmdline(base, true, Some("capability,landlock,yama,bpf"));
        assert_eq!(on, "root=UUID=f rootflags=subvol=@sys/1 rw quiet lsm=landlock,yama,apparmor,bpf\n");
        assert_eq!(set_cmdline(&on, true, Some("capability,landlock,yama,apparmor,bpf")), on, "the same the second time");
        assert_eq!(set_cmdline(&on, false, None), base);
    }

    #[test]
    fn watch_list_skips_enforced_allow_only_and_disabled() {
        let d = std::env::temp_dir().join(format!("discovery-aa-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("disable")).unwrap();
        fs::create_dir_all(d.join("abstractions")).unwrap();
        fs::write(d.join("usr.sbin.avahi-daemon"), "profile avahi /usr/bin/avahi-daemon {}\n").unwrap();
        fs::write(d.join("steam"), "profile steam /usr/lib/steam/steam flags=(unconfined) {\n userns,\n}\n").unwrap();
        fs::write(d.join("bin.ping"), "profile ping /usr/bin/ping {}\n").unwrap();
        fs::write(d.join("usr.sbin.smbd"), "profile smbd /usr/bin/smbd {}\n").unwrap();
        fs::write(d.join("disable/usr.sbin.smbd"), "").unwrap();
        fs::write(d.join("bin.ping.pacnew"), "").unwrap();
        let names: Vec<String> = watch_list(&d).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["bin.ping"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn counts_profiles_by_mode() {
        let list = "avahi-daemon (enforce)\nping (complain)\nsteam (unconfined)\ndnsmasq (enforce)\n";
        assert_eq!(count(list), Status { enforce: 2, complain: 1 });
    }
}
