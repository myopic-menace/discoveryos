//! What a computer was like, written beside its backup, so a new one can be
//! set up the same way (bringback.rs reads it).
//!
//! `Discovery backup/<computer>/about-this-computer.json` holds the apps and
//! use cases that were picked, what was added on top, and for each person
//! the small settings files listed in `kept` below: the desktop's look, the
//! wallpaper, the icons, the panel and the mouse buttons. Only files named
//! there are ever read, so nothing secret can end up in it: no passwords,
//! keys, Wi-Fi networks or browser data.
//!
//! It is read back from a drive that anyone may have written to, so nothing
//! in it is trusted: names are checked, sizes are limited, and what is not
//! known is left out.

use crate::catalog::{Catalog, Queue};
use crate::layout::Layout;
use crate::util;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const FILE: &str = "about-this-computer.json";
/// A later format that this build can't read says so with a higher number.
pub const VERSION: u32 = 1;
/// No settings file is larger, and neither is a whole description.
const SETTING_MAX: u64 = 64 << 10;
const FILE_MAX: u64 = 4 << 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    pub version: u32,
    /// Which computer wrote it: a random word made up for this, nothing of
    /// the computer's own (see `own_id`).
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub made: i64,
    #[serde(default)]
    pub build: String,
    /// Picks from the installer's list, by their names there.
    #[serde(default)]
    pub apps: Vec<String>,
    #[serde(default)]
    pub parts: Vec<String>,
    /// App Store apps that are not on that list: ID and name.
    #[serde(default)]
    pub other_apps: Vec<(String, String)>,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub people: BTreeMap<String, Person>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Person {
    #[serde(default)]
    pub name: String,
    /// Settings files: their place in the home folder, and what they hold.
    #[serde(default)]
    pub settings: BTreeMap<String, String>,
}

const COSMIC: &str = ".config/cosmic/com.system76.";

/// The wallpaper setting, which names a file.
pub const WALLPAPER: &str = ".config/cosmic/com.system76.CosmicBackground/v1/all";

/// May this file be in a description? The keyboard and the clock are not:
/// they are chosen in the installer. Nor is anything that starts a program
/// or names a screen of the old computer.
pub fn kept(rel: &str) -> bool {
    if matches!(rel, crate::mouse::CONF | ".config/discovery/backup.json") {
        return true;
    }
    let Some(rest) = rel.strip_prefix(COSMIC) else { return false };
    let f: Vec<&str> = rest.split('/').collect();
    let [part, v, key] = f[..] else { return false };
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    if !word(key) || !v.strip_prefix('v').is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
        return false;
    }
    match part {
        "CosmicTheme.Dark" | "CosmicTheme.Dark.Builder" | "CosmicTheme.Light" | "CosmicTheme.Light.Builder" | "CosmicTheme.Mode" | "CosmicTk" | "CosmicPanel" | "CosmicAppList" => true,
        "CosmicPanel.Panel" | "CosmicPanel.Dock" => key != "output",
        "CosmicBackground" => matches!(key, "all" | "same-on-all"),
        "CosmicComp" => matches!(key, "autotile" | "autotile_behavior" | "focus_follows_cursor" | "cursor_follows_focus" | "active_hint" | "edge_snap_threshold" | "input_default" | "input_touchpad"),
        _ => false,
    }
}

/// The settings files of one home folder that belong in a description.
fn settings_of(home: &Path) -> BTreeMap<String, String> {
    let mut rels: Vec<String> = vec![crate::mouse::CONF.into(), ".config/discovery/backup.json".into()];
    let list = |d: &Path| -> Vec<String> { fs::read_dir(d).map(|r| r.flatten().filter_map(|e| e.file_name().into_string().ok()).collect()).unwrap_or_default() };
    let base = home.join(".config/cosmic");
    for part in list(&base).into_iter().filter(|p| p.starts_with("com.system76.Cosmic")) {
        for v in list(&base.join(&part)) {
            for key in list(&base.join(&part).join(&v)) {
                rels.push(format!(".config/cosmic/{part}/{v}/{key}"));
            }
        }
    }
    rels.into_iter().filter(|r| kept(r)).filter_map(|r| Some((r.clone(), small_file(&home.join(&r), SETTING_MAX)?))).take(500).collect()
}

/// An ordinary file of up to `max` bytes, as text. Links are not followed.
pub(crate) fn small_file(p: &Path, max: u64) -> Option<String> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(p).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.len() > max {
        return None;
    }
    let mut t = String::new();
    f.take(max).read_to_string(&mut t).ok()?;
    Some(t)
}

/// A small settings file in someone's home, read for them by the system's own
/// services. It may be a link (people keep settings elsewhere), but never a
/// pipe or a device, which would be waited on for ever.
pub(crate) fn small_plain(p: &Path, max: u64) -> Option<String> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let f = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY).open(p).ok()?;
    if !f.metadata().is_ok_and(|m| m.is_file() && m.len() <= max) {
        return None;
    }
    let mut t = Vec::new();
    f.take(max).read_to_end(&mut t).ok()?;
    Some(String::from_utf8_lossy(&t).into_owned())
}

/// Packages that belong to the computer they are on, not to the person.
fn of_the_hardware(p: &str) -> bool {
    ["linux", "nvidia", "lib32-nvidia", "opencl-nvidia", "vulkan-", "lib32-vulkan-", "xf86-video-", "broadcom-wl"].iter().any(|x| p.starts_with(x)) || p.ends_with("-ucode") || p.ends_with("-dkms")
}

/// A name that may be handed to the package manager. One that starts with a
/// hyphen is not a package but an option for it.
pub fn package_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() < 100 && !name.starts_with(['-', '.']) && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+@".contains(c))
}

/// What is installed, as the tools on this computer list it.
#[derive(Debug, Default, Clone)]
pub struct Installed {
    /// Store apps: ID, name, where from.
    pub store: Vec<(String, String, String)>,
    pub packages: Vec<String>,
    /// Those asked for by name, without the ones built on this computer.
    pub explicit: Vec<String>,
}

impl Installed {
    /// None when a list could not be made: half a list would later look as
    /// if the rest had never been there.
    pub fn now() -> Option<Installed> {
        let lines = |argv: &[&str]| util::run(argv).ok().filter(|o| o.code == 0).map(|o| o.out);
        let words = |t: String| t.split_whitespace().map(String::from).collect::<Vec<_>>();
        let store = lines(&["flatpak", "list", "--system", "--app", "--columns=application,name,origin"])?;
        let store = store.lines().map(|l| l.split('\t').map(|x| x.trim().to_string()).collect::<Vec<_>>()).filter(|f| f.len() == 3).map(|f| (f[0].clone(), f[1].clone(), f[2].clone())).collect();
        let packages = words(lines(&["pacman", "-Qq"])?);
        // Answers 1 when there are none.
        let built_here = util::run(&["pacman", "-Qqm"]).map(|o| words(o.out)).unwrap_or_default();
        let explicit = words(lines(&["pacman", "-Qqe"])?).into_iter().filter(|p| !built_here.contains(p)).collect();
        Some(Installed { store, packages, explicit })
    }
}

/// The description, without the people.
pub fn describe(c: &Catalog, q: Option<&Queue>, here: &Installed, base_packages: Option<&str>) -> About {
    let ids: Vec<String> = here.store.iter().map(|x| x.0.clone()).collect();
    let mut apps = c.apps_present(&ids, &here.packages);
    // What is still on its way counts as picked.
    for j in q.iter().flat_map(|q| &q.jobs).filter(|j| !j.done) {
        if let Some(a) = j.id.strip_prefix("app/").filter(|a| c.apps().any(|x| x.id == *a)) {
            if !apps.iter().any(|x| x == a) {
                apps.push(a.to_string());
            }
        }
    }
    let fixed: BTreeSet<&str> = c.apps().filter(|a| a.fixed).map(|a| a.id.as_str()).collect();
    apps.retain(|a| !fixed.contains(a.as_str()));
    let parts = c.parts_present(q, &ids, &here.packages);
    // What those bring along is not listed a second time.
    let all: Vec<String> = c.apps().map(|a| a.id.clone()).collect();
    let covered = c.queue("", &all, &parts);
    let has = |f: &dyn Fn(&crate::catalog::Actions) -> &Vec<String>, x: &String| covered.jobs.iter().any(|j| f(&j.actions).contains(x));
    let other_apps = here.store.iter().filter(|(id, _, from)| from == "flathub" && crate::perms::valid_id(id) && !has(&|a| &a.flatpak, id)).filter(|(id, _, _)| !c.apps().any(|a| a.flatpak == *id)).map(|(id, n, _)| (id.clone(), tidy_name(n, id))).collect();
    let packages = match base_packages {
        Some(base) => {
            let base: BTreeSet<&str> = base.split_whitespace().collect();
            here.explicit.iter().filter(|p| !base.contains(p.as_str()) && package_name_ok(p) && !of_the_hardware(p) && !has(&|a| &a.pacman, p)).cloned().collect()
        }
        // No record of what it started with: nothing can be told apart.
        None => Vec::new(),
    };
    About { version: VERSION, apps, parts, other_apps, packages, ..Default::default() }
}

/// A name to show: one short line, never empty.
pub(crate) fn tidy_name(n: &str, or: &str) -> String {
    let t: String = n.chars().filter(|c| !c.is_control()).take(60).collect();
    let t = t.trim();
    if t.is_empty() { or.rsplit('.').next().unwrap_or(or).chars().filter(|c| !c.is_control()).take(60).collect() } else { t.to_string() }
}

fn id_file(l: &Layout) -> PathBuf {
    l.state.join("backup-id")
}

/// This computer's word for itself on a backup drive: random, made the first
/// time. A computer set up afresh has a new one, whatever its name is.
pub fn own_id(l: &Layout) -> String {
    let ok = |t: &str| t.len() == 32 && t.chars().all(|c| c.is_ascii_hexdigit());
    if let Some(t) = util::read_opt(&id_file(l)).map(|t| t.trim().to_string()).filter(|t| ok(t)) {
        return t;
    }
    let mut b = [0u8; 16];
    let read = fs::File::open("/dev/urandom").and_then(|mut f| std::io::Read::read_exact(&mut f, &mut b));
    let id: String = b.iter().map(|x| format!("{x:02x}")).collect();
    if read.is_err() || fs::create_dir_all(&l.state).is_err() || util::write_atomic(&id_file(l), id.as_bytes(), 0o644).is_err() {
        return String::new();
    }
    id
}

/// Write the description beside a backup that has just been made. `people`:
/// whose files are in it, with their homes. Never spoils the backup: when it can't be written,
/// that is only noted.
pub fn write(l: &Layout, folder: &Path, people: &[(String, PathBuf)], now: i64) {
    let mut a = match Installed::now() {
        Some(here) => {
            let q = Queue::load(&crate::setup::queue_file(l));
            let base = util::read_opt(&l.state.join("base-packages"));
            describe(&Catalog::load(), q.as_ref(), &here, base.as_deref())
        }
        None => {
            util::log("backup: the apps could not be listed, so the list from last time stays");
            read(folder).unwrap_or(About { version: VERSION, ..Default::default() })
        }
    };
    a.id = own_id(l);
    a.made = now;
    a.build = crate::release::Release::load().version;
    a.people = people.iter().map(|(user, home)| (user.clone(), person(user, home))).collect();
    let done = serde_json::to_string_pretty(&a).map_err(util::Error::from).and_then(|t| util::write_atomic(&folder.join(FILE), t.as_bytes(), 0o644));
    if let Err(e) = done {
        util::log(&format!("backup: the description of this computer could not be written: {e}"));
    }
}

fn person(user: &str, home: &Path) -> Person {
    let passwd = util::read_opt(Path::new("/etc/passwd")).unwrap_or_default();
    let name = passwd.lines().find(|l| l.split(':').next() == Some(user)).and_then(|l| l.split(':').nth(4)).map(|g| tidy_name(g.split(',').next().unwrap_or(""), user)).unwrap_or_else(|| user.to_string());
    // Read with the person's own rights: a link they left there must not
    // lead to a file only the system may read.
    let settings = util::folder_owner(home).and_then(|(u, g)| util::AsUser::enter(u, g).ok()).map(|_as| settings_of(home)).unwrap_or_default();
    Person { name, settings }
}

/// The description in a computer's folder on a backup drive, with everything
/// left out that has no business there. None when there is none (a backup
/// made before 5.153), or none this build can read.
pub fn read(folder: &Path) -> Option<About> {
    let mut a: About = serde_json::from_str(&small_file(&folder.join(FILE), FILE_MAX)?).ok()?;
    if a.version == 0 || a.version > VERSION {
        return None;
    }
    let c = Catalog::load();
    a.id.retain(|x| x.is_ascii_hexdigit());
    a.apps.retain(|x| c.apps().any(|k| k.id == *x && !k.fixed));
    a.parts.retain(|x| c.extras.iter().any(|e| e.parts.iter().any(|p| *x == format!("{}/{}", e.id, p.id))));
    a.other_apps.retain(|(id, _)| crate::perms::valid_id(id));
    a.other_apps.truncate(500);
    for (id, n) in &mut a.other_apps {
        *n = tidy_name(n, id);
    }
    a.packages.retain(|p| package_name_ok(p));
    a.packages.truncate(500);
    a.people.retain(|n, _| crate::backup::account_name(n));
    for (user, p) in &mut a.people {
        p.name = tidy_name(&p.name, user);
        p.settings.retain(|k, v| kept(k) && v.len() as u64 <= SETTING_MAX);
    }
    Some(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-about-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn only_harmless_settings_are_kept() {
        for yes in [WALLPAPER, ".config/cosmic/com.system76.CosmicTheme.Dark/v2/accent", ".config/cosmic/com.system76.CosmicTk/v1/icon_theme", ".config/discovery/mouse.conf", ".config/cosmic/com.system76.CosmicPanel.Panel/v1/anchor"] {
            assert!(kept(yes), "{yes}");
        }
        for no in [
            ".config/discovery/claude.key",
            ".config/discovery/keys/mail.json",
            ".config/discovery/app-permissions.json",
            ".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom",
            ".config/cosmic/com.system76.CosmicComp/v1/xkb_config",
            ".config/cosmic/com.system76.CosmicPanel.Panel/v1/output",
            ".config/cosmic/com.system76.CosmicTheme.Dark/v2/../../../../.bashrc",
            ".config/cosmic/com.system76.CosmicTheme.Dark/v2/a/b",
            ".config/cosmic/com.system76.CosmicTheme.Dark/v/x",
            ".ssh/id_ed25519",
            "/etc/shadow",
            "",
        ] {
            assert!(!kept(no), "{no}");
        }
    }

    #[test]
    fn a_computer_is_described_by_what_was_added() {
        let c = Catalog::built_in();
        let store = |id: &str, from: &str| (id.to_string(), String::new(), from.to_string());
        let signal = c.apps().find(|a| a.id == "signal").unwrap().flatpak.clone();
        let here = Installed {
            store: vec![store(&signal, "flathub"), store("org.example.Chess", "flathub"), store("org.example.Private", "somewhere-else"), store("app.zen_browser.zen", "flathub")],
            packages: ["solaar", "htop", "base"].map(String::from).to_vec(),
            explicit: ["base", "htop", "solaar", "nvidia-open", "linux-lts", "amd-ucode"].map(String::from).to_vec(),
        };
        let mut q = c.queue("al", &["vlc".into(), "gimp".into()], &["games/steam".into()]);
        q.jobs.iter_mut().find(|j| j.id == "app/gimp").unwrap().done = true; // removed since
        let a = describe(&c, Some(&q), &here, Some("base cosmic"));
        let mut apps = a.apps.clone();
        apps.sort();
        assert_eq!(apps, ["signal", "solaar", "vlc"], "installed, or still on its way; not one removed since, nor the browser everyone has");
        assert_eq!(a.parts, ["games/steam"]);
        assert_eq!(a.other_apps, [("org.example.Chess".to_string(), "Chess".to_string())]);
        assert_eq!(a.packages, ["htop"], "nothing that belongs to the hardware or comes with a pick");
        assert!(describe(&c, None, &here, None).packages.is_empty(), "no record of the start: no guesses");
    }

    #[test]
    fn a_description_from_a_drive_is_not_trusted() {
        let d = folder("read");
        assert_eq!(read(&d), None, "a backup made by an older build");
        let bad = serde_json::json!({
            "version": 1, "id": "../../ab12", "apps": ["signal", "zen", "../x", "--rm"], "parts": ["games/steam", "x/y"],
            "other_apps": [["org.example.Chess", "Che\u{7}ss\nand more"], ["--system", "x"]], "packages": ["htop", "--overwrite=*", "a b", "/etc/x"],
            "people": { "al": { "name": "Al", "settings": { ".config/discovery/mouse.conf": "x", ".bashrc": "rm -rf ~", "../../etc/passwd": "x" } }, "../x": {}, "..": {} },
            "something": "from a later build"
        });
        fs::write(d.join(FILE), bad.to_string()).unwrap();
        let a = read(&d).unwrap();
        assert_eq!((a.id.as_str(), a.apps.clone(), a.parts.clone(), a.packages.clone()), ("ab12", vec!["signal".to_string()], vec!["games/steam".to_string()], vec!["htop".to_string()]));
        assert_eq!(a.other_apps, [("org.example.Chess".to_string(), "Chessand more".to_string())]);
        assert_eq!(a.people.keys().collect::<Vec<_>>(), ["al"]);
        assert_eq!(a.people["al"].settings.keys().collect::<Vec<_>>(), [".config/discovery/mouse.conf"]);
        // A later format, nonsense, a link and something huge: as if there were none.
        for t in [r#"{"version":99}"#.to_string(), "{}".into(), "nonsense".into(), " ".repeat(FILE_MAX as usize + 1)] {
            fs::write(d.join(FILE), t).unwrap();
            assert_eq!(read(&d), None);
        }
        fs::write(d.join("real"), r#"{"version":1}"#).unwrap();
        fs::remove_file(d.join(FILE)).unwrap();
        std::os::unix::fs::symlink(d.join("real"), d.join(FILE)).unwrap();
        assert_eq!(read(&d), None, "never through a link");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn settings_are_read_without_following_links_and_the_id_stays() {
        let d = folder("home");
        let put = |rel: &str, t: &str| {
            fs::create_dir_all(d.join(rel).parent().unwrap()).unwrap();
            fs::write(d.join(rel), t).unwrap();
        };
        put(WALLPAPER, "(source: 1)");
        put(".config/discovery/claude.key", "secret");
        put(".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom", "secret");
        put("elsewhere", "secret");
        std::os::unix::fs::symlink(d.join("elsewhere"), d.join(".config/cosmic/com.system76.CosmicBackground/v1/same-on-all")).unwrap();
        assert_eq!(settings_of(&d).into_iter().collect::<Vec<_>>(), [(WALLPAPER.to_string(), "(source: 1)".to_string())]);
        let l = Layout { top: d.clone(), esp: d.clone(), state: d.join("state"), logdir: d.clone(), run: d.clone() };
        let id = own_id(&l);
        assert!(id.len() == 32 && own_id(&l) == id);
        let _ = fs::remove_dir_all(&d);
    }
}
