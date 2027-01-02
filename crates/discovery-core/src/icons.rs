//! The icon theme: Discovery's own icons, or COSMIC's. Each account keeps its
//! choice in COSMIC's own setting, which COSMIC Settings › Appearance › Icons
//! also changes, and COSMIC apps follow it straight away.

use crate::util::{self, Result};
use std::path::{Path, PathBuf};

pub const DISCOVERY: &str = "Discovery";
pub const COSMIC: &str = "Cosmic";
pub const NEBULA: &str = "Discovery-Nebula";
/// Where to look for more icon sets: the KDE Store's Full Icon Themes, best rated first.
pub const FIND_MORE_URL: &str = "https://store.kde.org/browse/cat/132/ord/rating";

/// The icon sets DiscoveryOS comes with: (theme folder, the name people see,
/// one line about it). The names live only here (chosen 2026-12-07:
/// Starlight is the default; Nebula was drawn as "Opal"). COSMIC's own set is last.
pub const SETS: [(&str, &str, &str); 3] = [
    (DISCOVERY, "Starlight", "Discovery's own, the default. Apps without one keep COSMIC's."),
    (NEBULA, "Nebula", "Starlight's colourful sibling: the same folders and files, livelier apps."),
    (COSMIC, "COSMIC", "COSMIC's own, as on any COSMIC desktop."),
];

/// The name people see for a theme folder: one of Discovery's sets, an added
/// set's own name, or the folder name.
pub fn display_name(home: &Path, id: &str) -> String {
    if let Some((_, name, _)) = SETS.iter().find(|(t, _, _)| *t == id) {
        return name.to_string();
    }
    added(home).into_iter().find(|a| a.id == id).map(|a| a.name).unwrap_or_else(|| id.to_string())
}

/// A theme folder from what someone typed: a set's name or folder, any case
/// ("starlight", "discovery", "nebula", "cosmic").
pub fn find_set(word: &str) -> Option<&'static str> {
    SETS.iter().find(|(t, n, _)| t.eq_ignore_ascii_case(word) || n.eq_ignore_ascii_case(word)).map(|(t, _, _)| *t)
}

/// Where the theme is installed (relative to the system root).
pub const THEME_INDEX: &str = "usr/share/icons/Discovery/index.theme";

const THEME_NAMES: [&str; 4] = ["com.system76.CosmicTheme.Dark", "com.system76.CosmicTheme.Light", "com.system76.CosmicTheme.Dark.Builder", "com.system76.CosmicTheme.Light.Builder"];

pub fn setting_path(home: &Path) -> PathBuf {
    home.join(".config/cosmic/com.system76.CosmicTk/v1/icon_theme")
}

/// The icon theme this account uses: what COSMIC's theme setting for the
/// current mode (dark or light) says, which is what COSMIC draws with;
/// otherwise the older CosmicTk setting. No setting means COSMIC's default.
pub fn current(home: &Path) -> String {
    let read = |p: &Path| util::read_opt(p).map(|t| t.trim().trim_matches('"').to_string()).filter(|t| !t.is_empty());
    let light = util::read_opt(&home.join(".config/cosmic/com.system76.CosmicTheme.Mode/v1/is_dark")).map_or(false, |t| t.trim() == "false");
    let mode = if light { "com.system76.CosmicTheme.Light/" } else { "com.system76.CosmicTheme.Dark/" };
    // The newest version folder of that theme that has the setting.
    let mut used: Vec<PathBuf> = theme_setting_paths(home).into_iter().filter(|p| p.to_string_lossy().contains(mode) && p.exists()).collect();
    used.sort_by_key(|p| p.parent().and_then(|v| v.file_name()).and_then(|v| v.to_str()).and_then(|v| v[1..].parse::<u32>().ok()).unwrap_or(0));
    used.last().and_then(|p| read(p)).or_else(|| read(&setting_path(home))).unwrap_or_else(|| COSMIC.to_string())
}

/// COSMIC's theme settings (dark, light and their builders) also carry an
/// `icon_theme`; newer COSMIC reads it from there instead of CosmicTk. Every
/// version folder that exists is returned.
pub fn theme_setting_paths(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in THEME_NAMES {
        let Ok(rd) = std::fs::read_dir(home.join(".config/cosmic").join(name)) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with('v') && n[1..].chars().all(|c| c.is_ascii_digit()) && e.path().is_dir() {
                out.push(e.path().join("icon_theme"));
            }
        }
    }
    out.sort();
    out
}

/// Switch the icons: written everywhere COSMIC looks, so every version of
/// COSMIC (and COSMIC Settings' own picker) agrees.
pub fn set(home: &Path, theme: &str) -> Result<()> {
    let value = format!("\"{theme}\"");
    util::write_atomic(&setting_path(home), value.as_bytes(), 0o644)?;
    // COSMIC keeps these under v1 or v2 depending on its version, and may only
    // make the folder later: both are written, plus any other that exists.
    let mut paths = theme_setting_paths(home);
    for name in THEME_NAMES {
        for v in ["v1", "v2"] {
            paths.push(home.join(".config/cosmic").join(name).join(v).join("icon_theme"));
        }
    }
    paths.sort();
    paths.dedup();
    for p in paths {
        util::write_atomic(&p, value.as_bytes(), 0o644)?;
    }
    Ok(())
}

/// Restart the panel, dock, app library and launcher so they draw the new
/// icons now (COSMIC's session starts them again by itself within a second).
/// Open app windows pick up the change when reopened.
pub fn refresh_desktop() {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return;
    }
    HeldPanel::hold().start_again();
    let mine = processes(Path::new("/proc"), unsafe { libc::getuid() });
    for p in mine.iter().filter(|p| ["cosmic-app-library", "cosmic-launcher"].iter().any(|n| p.is(n))) {
        signal(p.pid, libc::SIGTERM);
    }
}

fn signal(pid: i32, signal: i32) {
    // SAFETY: a plain call; the number is one process of this account.
    unsafe { libc::kill(pid, signal) };
}

/// This account's panels, held still until this is dropped.
pub(crate) struct HeldPanel(Vec<(i32, Vec<i32>)>);

impl HeldPanel {
    pub(crate) fn hold() -> Self {
        let held = panels(&processes(Path::new("/proc"), unsafe { libc::getuid() }));
        held.iter().for_each(|(panel, _)| signal(*panel, libc::SIGSTOP));
        Self(held)
    }

    /// COSMIC's session starts them anew, with the settings as they are now.
    pub(crate) fn start_again(self) {
        for (panel, parts) in &self.0 {
            // The buttons in the panel first, while it is held still so it can't
            // start them again. Left behind by their panel, all fifteen or so
            // crashed, and each crash was written to the drive (5.164).
            parts.iter().for_each(|p| signal(*p, libc::SIGTERM));
            signal(*panel, libc::SIGTERM);
        }
    }
}

impl Drop for HeldPanel {
    fn drop(&mut self) {
        self.0.iter().for_each(|(panel, _)| signal(*panel, libc::SIGCONT));
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Proc {
    pid: i32,
    parent: i32,
    name: String,
}

impl Proc {
    /// The system keeps 15 letters of a program's name.
    fn is(&self, program: &str) -> bool {
        self.name == program.chars().take(15).collect::<String>()
    }
}

/// The programs account `uid` runs (`proc`: /proc).
fn processes(proc: &Path, uid: u32) -> Vec<Proc> {
    let read = |d: &Path| {
        let text = std::fs::read_to_string(d.join("status")).ok()?;
        let get = |k: &str| text.lines().find_map(|l| l.strip_prefix(k)).map(str::trim);
        let own = get("Uid:")?.split_whitespace().next()?.parse::<u32>().ok()? == uid;
        let pid = get("Pid:")?.parse().ok().filter(|p| *p > 1)?;
        own.then_some(Proc { pid, parent: get("PPid:")?.parse().ok()?, name: get("Name:")?.to_string() })
    };
    std::fs::read_dir(proc).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit())).filter_map(|e| read(&e.path())).collect()
}

/// Each panel, with the parts of it that run as programs of their own. An app
/// opened from the panel is never one of them.
fn panels(all: &[Proc]) -> Vec<(i32, Vec<i32>)> {
    let part = |p: &Proc| p.name.starts_with("cosmic-applet") || p.is("cosmic-app-list") || p.is("cosmic-panel-button");
    all.iter().filter(|p| p.is("cosmic-panel")).map(|panel| (panel.pid, all.iter().filter(|p| p.parent == panel.pid && part(p)).map(|p| p.pid).collect())).collect()
}

/// Which apps are pinned in the panel.
const PINNED: &str = ".config/cosmic/com.system76.CosmicAppList/v1/favorites";

/// `list` (COSMIC's own notation) without the app `id`. None: it isn't in it.
fn without_pin(list: &str, id: &str) -> Option<String> {
    let want = format!("\"{id}\"");
    let at = list.find(&want)?;
    // With its comma, and the line it was on.
    let rest = list[at + want.len()..].trim_start();
    let rest = rest.strip_prefix(',').unwrap_or(rest);
    Some(format!("{}{}", list[..at].trim_end_matches([' ', '\t', '\n']), if rest.starts_with(['\n', ']']) { rest.to_string() } else { format!(" {}", rest.trim_start()) }))
}

/// The Firefox of the USB stick is pinned for every new account and goes once
/// Zen is there (setup::usb_firefox_goes). Its pin stayed, as a blank grey
/// icon that opened nothing (5.164). True once there is nothing left to do.
pub fn unpin_gone_firefox(home: &Path, root: &Path) -> bool {
    let apps = [root.join("usr/share/applications"), root.join("usr/local/share/applications"), home.join(".local/share/applications")];
    if root.join(crate::setup::USB_FIREFOX.trim_start_matches('/')).exists() || apps.iter().any(|d| d.join("firefox.desktop").exists()) {
        return false;
    }
    let file = home.join(PINNED);
    match util::read_opt(&file).as_deref().and_then(|t| without_pin(t, "firefox")) {
        Some(t) => util::write_atomic(&file, t.as_bytes(), 0o644).is_ok(),
        None => true,
    }
}

/// Zen comes down after the first sign-in, so new accounts start without its
/// place in the panel: pinned from the start it was a grey cogwheel that
/// opened nothing, and stayed one until the next sign-in (5.177). Once Zen is
/// here it gets the first place; `waits` is the note new accounts have until
/// then. True when the panel changed.
pub fn pin_zen_once_here(home: &Path, root: &Path, waits: &Path) -> bool {
    const ZEN: &str = "app.zen_browser.zen";
    if !waits.exists() || !["var/lib/flatpak/exports/share/applications", "usr/share/applications"].iter().any(|d| root.join(d).join(format!("{ZEN}.desktop")).exists()) {
        return false;
    }
    let file = home.join(PINNED);
    let list = util::read_opt(&file).unwrap_or_default();
    let changed = match with_pin_first(&list, ZEN) {
        Some(t) if util::write_atomic(&file, t.as_bytes(), 0o644).is_err() => return false,
        Some(_) => true,
        None => false,
    };
    let _ = std::fs::remove_file(waits);
    changed
}

/// `list` with the app `id` in front. None: it is in it, or this is no list.
fn with_pin_first(list: &str, id: &str) -> Option<String> {
    let rest = list.trim_start().strip_prefix('[')?;
    if list.contains(&format!("\"{id}\"")) {
        return None;
    }
    Some(format!("[\n    \"{id}\",{}{rest}", if rest.starts_with('\n') { "" } else { "\n" }))
}

/// The pinned apps know only the programs there were when the panel started.
/// The panel starts them again by itself.
pub fn refresh_pins() {
    for p in processes(Path::new("/proc"), unsafe { libc::getuid() }).iter().filter(|p| p.is("cosmic-app-list")) {
        // SAFETY: a plain call; the number is one process of this account.
        unsafe { libc::kill(p.pid, libc::SIGTERM) };
    }
}

/// An icon set the person added themselves, in their own icons folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Added {
    /// The folder name, which is what COSMIC's setting stores.
    pub id: String,
    /// The name the set gives itself (index.theme's Name=).
    pub name: String,
    pub dir: PathBuf,
}

/// Where a person's own icon sets live; COSMIC and GTK look in both.
pub fn user_dirs(home: &Path) -> [PathBuf; 2] {
    [home.join(".local/share/icons"), home.join(".icons")]
}

/// The name of the icon set in `dir`, when it is one: an index.theme with an
/// [Icon Theme] section that lists folders of icons. A cursor set has no
/// Directories= and is not an icon set.
pub fn theme_name(dir: &Path) -> Option<String> {
    let index = dir.join("index.theme");
    // Plain files only (or a link to one): a pipe, or a link to an endless
    // device, in a downloaded set would be waited on or read for ever.
    if !index.is_file() {
        return None;
    }
    let text = std::fs::read_to_string(index).ok()?;
    let mut in_section = false;
    let (mut name, mut dirs) = (None, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_section = line == "[Icon Theme]";
            continue;
        }
        if !in_section {
            continue;
        }
        if let Some(v) = line.strip_prefix("Name=") {
            name.get_or_insert_with(|| v.trim().to_string());
        } else if let Some(v) = line.strip_prefix("Directories=") {
            dirs |= !v.trim().is_empty();
        }
    }
    let fallback = dir.file_name()?.to_string_lossy().to_string();
    dirs.then(|| name.filter(|n| !n.is_empty()).unwrap_or(fallback))
}

fn reserved(id: &str) -> bool {
    let id = id.to_lowercase();
    ["default", "discovery", "cosmic", "hicolor"].contains(&id.as_str()) || SETS.iter().any(|(t, _, _)| t.to_lowercase() == id)
}

/// The icon sets this account added, by name.
pub fn added(home: &Path) -> Vec<Added> {
    let mut out: Vec<Added> = Vec::new();
    for base in user_dirs(home) {
        let Ok(rd) = std::fs::read_dir(&base) else { continue };
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            if id.starts_with('.') || reserved(&id) || out.iter().any(|a| a.id == id) {
                continue;
            }
            if let Some(name) = theme_name(&e.path()) {
                out.push(Added { id, name, dir: e.path() });
            }
        }
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Folders below `dir` (and `dir` itself) that hold an icon set, a few levels deep.
fn find_sets(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    if theme_name(dir).is_some() {
        out.push(dir.to_path_buf());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subs: Vec<PathBuf> = rd.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false)).map(|e| e.path()).collect();
    subs.sort();
    for d in subs {
        find_sets(&d, depth - 1, out);
    }
}

/// The kind of archive an icon set can come in, by the end of its name.
fn archive_suffix(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    [".tar.xz", ".tar.gz", ".tar.zst", ".tar.bz2", ".tgz", ".txz", ".tbz2", ".tar", ".zip"].into_iter().find(|suffix| lower.ends_with(suffix))
}

/// The working folder used while a set is added: this name, then the number
/// of the program adding it.
const STAGE: &str = ".discovery-adding-";

/// A set being replaced waits in the working folder under this name, then
/// its own folder name, until the new one is in place.
const REPLACED: &str = ".replaced-";

/// Give the person write access to everything in a working folder. Some sets
/// come with read-only folders: those can be neither moved into place nor
/// deleted, so adding one failed and left its files behind, unseen, for good.
/// (chmod -R never follows links it finds on the way.)
fn make_ours(dir: &Path) {
    let _ = std::process::Command::new("chmod").args(["-R", "u+rwX"]).arg(dir).stderr(std::process::Stdio::null()).status();
}

/// Working folders left by an add that was cut short (the window closed or
/// the power went half-way) are removed, so they never pile up unseen. One
/// whose program is still running is left alone. A set that was being
/// replaced when it stopped goes back first if nothing took its place, so
/// the only copy of it is never removed with the working folder.
fn clear_old_stages(icons: &Path) {
    let Ok(rd) = std::fs::read_dir(icons) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(pid) = name.strip_prefix(STAGE).and_then(|p| p.parse::<u32>().ok()) else { continue };
        if pid != std::process::id() && !Path::new("/proc").join(pid.to_string()).exists() {
            for old in std::fs::read_dir(e.path()).into_iter().flatten().flatten() {
                let n = old.file_name().to_string_lossy().to_string();
                let Some(id) = n.strip_prefix(REPLACED).filter(|id| !id.is_empty() && !id.starts_with('.')) else { continue };
                let dest = icons.join(id);
                if std::fs::symlink_metadata(&dest).is_err() {
                    let _ = std::fs::rename(old.path(), &dest);
                }
            }
            make_ours(&e.path());
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Add an icon set from a downloaded file (.tar.xz, .tar.gz, .tar.zst,
/// .tar.bz2, .tar or .zip) or a folder. Everything stays in this account's
/// ~/.local/share/icons; a set with the same folder name is replaced. Gives
/// the folder names added (an archive can hold more than one set, such as a
/// light and a dark one).
pub fn add_from(home: &Path, from: &Path) -> Result<Vec<String>> {
    let icons = home.join(".local/share/icons");
    std::fs::create_dir_all(&icons)?;
    clear_old_stages(&icons);
    let stage = icons.join(format!("{STAGE}{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let unpacked = stage.join(".unpacked");
    let result = (|| -> Result<Vec<String>> {
        if from.is_dir() {
            let mut sets = Vec::new();
            find_sets(from, 3, &mut sets);
            for s in &sets {
                let name = s.file_name().map(|n| n.to_os_string()).unwrap_or_else(|| "icons".into());
                let ok = std::process::Command::new("cp").arg("-r").arg("--no-preserve=ownership").arg(s).arg(stage.join(name)).status()?.success();
                make_ours(&stage);
                if !ok {
                    return Err(format!("could not copy {}", s.display()).into());
                }
            }
        } else {
            let name = from.file_name().unwrap_or_default().to_string_lossy();
            let Some(suffix) = archive_suffix(&name) else {
                return Err("choose an icon archive (.tar, compressed tar or .zip), or a folder".into());
            };
            // Unpacked into a folder of its own, never the working folder
            // itself: a set with index.theme at the archive's root is then a
            // folder that can be moved into place, and a set it replaces can
            // be set aside beside it, not inside it.
            std::fs::create_dir_all(&unpacked)?;
            let status = if suffix == ".zip" {
                std::process::Command::new("unzip").arg("-q").arg("-o").arg(from).arg("-d").arg(&unpacked).status()?
            } else {
                // GNU tar works out the compression, drops leading "/" and refuses "..".
                std::process::Command::new("tar").arg("-xf").arg(from).arg("-C").arg(&unpacked).args(["--no-same-owner", "--no-same-permissions"]).status()?
            };
            make_ours(&unpacked);
            if !status.success() {
                return Err("that file could not be unpacked".into());
            }
        }
        let mut sets = Vec::new();
        find_sets(&stage, 5, &mut sets);
        if sets.is_empty() {
            return Err("no icon set was found there (an icon set has an index.theme file)".into());
        }
        let mut names = Vec::new();
        // On the drive before a set of the same name goes.
        util::settle_on(&stage);
        for s in sets {
            let id = if s == unpacked {
                // index.theme at the archive's root: no folder to name the
                // set, so it is named after the archive ("Evening-icons.tar.xz").
                let name = from.file_name().unwrap_or_default().to_string_lossy();
                let suffix = archive_suffix(&name).unwrap_or("");
                name[..name.len() - suffix.len()].to_string()
            } else {
                s.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()
            };
            if id.is_empty() || reserved(&id) || id.starts_with('.') || names.contains(&id) {
                continue;
            }
            let dest = icons.join(&id);
            // A set of that name is moved aside, not deleted first: it goes
            // only once the new one is in its place (with the working folder,
            // below), and comes back if the new one cannot be put there.
            let old = stage.join(format!("{REPLACED}{id}"));
            let had = std::fs::symlink_metadata(&dest).is_ok();
            if had {
                std::fs::rename(&dest, &old)?;
            }
            if let Err(e) = std::fs::rename(&s, &dest) {
                if had {
                    let _ = std::fs::rename(&old, &dest);
                }
                return Err(e.into());
            }
            names.push(id);
        }
        if names.is_empty() {
            return Err("that icon set uses a name Discovery keeps for its own".into());
        }
        Ok(names)
    })();
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// Remove an added icon set. If it was in use, Discovery's icons come back.
pub fn remove(home: &Path, id: &str) -> Result<()> {
    if id.is_empty() || id.contains('/') || id.starts_with('.') || reserved(id) {
        return Err("that is not an added icon set".into());
    }
    let mut gone = false;
    for base in user_dirs(home) {
        let d = base.join(id);
        if theme_name(&d).is_some() {
            std::fs::remove_dir_all(&d)?;
            gone = true;
        }
    }
    if !gone {
        return Err("that icon set is not in your icons folder".into());
    }
    if current(home) == id {
        set(home, DISCOVERY)?;
    }
    Ok(())
}

/// When this account's icon set is no longer on the computer (Borealis after
/// 5.19, or an added set deleted by hand), go back to Starlight. COSMIC's own
/// set is never "missing". Returns true when it switched.
pub fn fix_missing(home: &Path, root: &Path) -> bool {
    let now = current(home);
    if now == COSMIC || now.eq_ignore_ascii_case("cosmic") {
        return false;
    }
    // /usr/local/share/icons too: COSMIC draws sets put there by hand.
    let here = root.join("usr/share/icons").join(&now).join("index.theme").exists()
        || root.join("usr/share/icons").join(&now).is_dir()
        || root.join("usr/local/share/icons").join(&now).is_dir()
        || user_dirs(home).iter().any(|d| d.join(&now).is_dir());
    !here && set(home, DISCOVERY).is_ok()
}

/// Archives in Downloads from the last two weeks whose names say they are
/// icons, newest first (at most three), so Ground Control can offer to add
/// one straight after it was downloaded.
pub fn icon_downloads(home: &Path) -> Vec<PathBuf> {
    let dir = crate::bug::downloads(home);
    let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
    let recent = std::time::SystemTime::now() - std::time::Duration::from_secs(14 * 86_400);
    let mut out: Vec<(std::time::SystemTime, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().to_lowercase();
            if archive_suffix(&n).is_none() || !n.contains("icon") {
                return None;
            }
            // A folder named like an archive (one unpacked by hand) is not one.
            let meta = e.path().metadata().ok()?;
            if !meta.is_file() {
                return None;
            }
            let m = meta.modified().ok()?;
            (m >= recent).then(|| (m, e.path()))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.into_iter().take(3).map(|(_, p)| p).collect()
}

/// A picture of `app` in an added set, for its preview: the app's own icon,
/// or the usual generic name for that kind of app. PNG at 48 or the closest
/// size first, then SVG.
pub fn preview_icon(dir: &Path, app: &str) -> Option<PathBuf> {
    let generic = match app {
        "com.system76.CosmicFiles" => "system-file-manager",
        "com.system76.CosmicTerm" => "utilities-terminal",
        "com.system76.CosmicEdit" => "accessories-text-editor",
        "com.system76.CosmicStore" => "system-software-install",
        _ => app,
    };
    let mut found: Vec<(u32, PathBuf)> = Vec::new();
    let Ok(sizes) = std::fs::read_dir(dir) else { return None };
    for size in sizes.flatten() {
        let sname = size.file_name().to_string_lossy().to_string();
        let px: u32 = sname.split(['x', '@']).next().and_then(|n| n.parse().ok()).unwrap_or(if sname == "scalable" { 1000 } else { 2000 });
        // Both layouts: 48x48/apps and apps/48.
        let mut places = vec![size.path().join("apps")];
        if sname == "apps" {
            if let Ok(rd) = std::fs::read_dir(size.path()) {
                for sub in rd.flatten() {
                    places.push(sub.path());
                }
            }
        }
        for place in places {
            for name in [app, generic] {
                for ext in ["png", "svg"] {
                    let f = place.join(format!("{name}.{ext}"));
                    if f.is_file() {
                        let sub_px = place.file_name().and_then(|n| n.to_str()).and_then(|n| n.parse::<u32>().ok()).unwrap_or(px);
                        let score = if ext == "png" { sub_px.abs_diff(48) } else { 500 + sub_px.abs_diff(48) } + if name == app { 0 } else { 1 };
                        found.push((score, f));
                    }
                }
            }
        }
    }
    found.sort();
    found.into_iter().next().map(|(_, f)| f)
}

fn marker(home: &Path) -> PathBuf {
    home.join(".local/state/discovery/icons-default")
}

/// Once per account, after an upgrade brings the theme in: switch to the
/// Discovery icons, unless the person already chose an icon theme themselves.
/// Returns true when it switched.
pub fn first_time_default(home: &Path, root: &Path) -> bool {
    if marker(home).exists() || !root.join(THEME_INDEX).exists() {
        return false;
    }
    // A theme file that still says COSMIC's default is not a choice.
    // A theme file that still says COSMIC's default is not a choice, and neither
    // is the "Discovery" a new account starts with (COSMIC may have written its
    // own default beside it at the first sign-in). Only another theme, or COSMIC
    // picked in the older setting, counts.
    let tk = util::read_opt(&setting_path(home)).map(|t| t.trim().trim_matches('"').to_string());
    let chose = tk.as_deref().map_or(false, |t| t != DISCOVERY)
        || theme_setting_paths(home).iter().any(|p| util::read_opt(p).map_or(false, |t| !t.contains("Cosmic") && !t.contains("Discovery")));
    let switched = !chose && set(home, DISCOVERY).is_ok();
    let _ = util::write_atomic(&marker(home), b"done\n", 0o644);
    switched
}

/// Once per account, after an upgrade brings the Dart cursors: a personal
/// "default" cursor file that still points at Adwaita (the old stock cursor)
/// is pointed at Discovery. Any other choice is left alone. Returns true when
/// it changed something.
pub fn cursor_first_time(home: &Path, root: &Path) -> bool {
    let mark = home.join(".local/state/discovery/cursor-default");
    if mark.exists() || !root.join("usr/share/icons/Discovery/cursors/default").exists() {
        return false;
    }
    let mut changed = false;
    for f in [home.join(".icons/default/index.theme"), home.join(".local/share/icons/default/index.theme")] {
        let Some(text) = util::read_opt(&f) else { continue };
        if text.lines().any(|l| l.trim() == "Inherits=Adwaita") {
            let new: Vec<String> = text.lines().map(|l| if l.trim() == "Inherits=Adwaita" { "Inherits=Discovery".to_string() } else { l.to_string() }).collect();
            changed |= util::write_atomic(&f, (new.join("\n") + "\n").as_bytes(), 0o644).is_ok();
        }
    }
    let _ = util::write_atomic(&mark, b"done\n", 0o644);
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_panel_goes_with_its_parts_and_nothing_else() {
        let p = |pid, parent, name: &str| Proc { pid, parent, name: name.into() };
        let all = [p(10, 5, "cosmic-panel"), p(11, 10, "cosmic-applet-b"), p(12, 10, "cosmic-app-list"), p(13, 10, "cosmic-panel-bu"), p(14, 10, "cosmic-term"), p(15, 5, "cosmic-applet-b"), p(16, 5, "cosmic-app-libr")];
        assert_eq!(panels(&all), vec![(10, vec![11, 12, 13])]);
        assert!(all[6].is("cosmic-app-library"), "found by the short name the system keeps");
        assert!(processes(Path::new("/proc"), unsafe { libc::getuid() }).iter().any(|p| p.pid == std::process::id() as i32));
    }

    #[test]
    fn the_usb_sticks_firefox_leaves_the_panel() {
        // As in iso/airootfs/etc/skel (the ISO build runs this without that folder).
        let shipped = r#"[
    "app.zen_browser.zen",
    "firefox",
    "com.system76.CosmicFiles",
    "com.system76.CosmicTerm",
    "com.system76.CosmicSettings",
]"#;
        let left = without_pin(shipped, "firefox").unwrap();
        assert_eq!(left, shipped.replace("    \"firefox\",\n", ""));
        assert_eq!(without_pin("[\"firefox\"]", "firefox").as_deref(), Some("[]"));
        assert_eq!(without_pin("[\"a\", \"firefox\", \"b\"]", "firefox").as_deref(), Some("[\"a\", \"b\"]"));
        assert_eq!(without_pin("[\"org.mozilla.firefox\"]", "firefox"), None);

        let d = std::env::temp_dir().join(format!("discovery-unpin-{}", std::process::id()));
        let (home, root) = (d.join("home"), d.join("root"));
        let file = home.join(PINNED);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::create_dir_all(root.join("etc/discovery")).unwrap();
        std::fs::write(&file, shipped).unwrap();
        std::fs::write(root.join("etc/discovery/usb-firefox"), "").unwrap();
        assert!(!unpin_gone_firefox(&home, &root), "still there: looked at again later");
        std::fs::remove_file(root.join("etc/discovery/usb-firefox")).unwrap();
        assert!(unpin_gone_firefox(&home, &root));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), left);
        assert!(unpin_gone_firefox(&home, &root));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn zen_is_pinned_once_it_is_here() {
        let d = std::env::temp_dir().join(format!("discovery-pin-{}", std::process::id()));
        let (home, root, waits) = (d.join("home"), d.join("root"), d.join("waits"));
        let (file, apps) = (home.join(PINNED), root.join("var/lib/flatpak/exports/share/applications"));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::create_dir_all(&apps).unwrap();
        fs::write(&file, "[\n    \"firefox\",\n    \"com.system76.CosmicFiles\",\n]").unwrap();
        fs::write(&waits, "").unwrap();
        assert!(!pin_zen_once_here(&home, &root, &waits) && waits.exists(), "not before it is here");
        fs::write(apps.join("app.zen_browser.zen.desktop"), "").unwrap();
        assert!(pin_zen_once_here(&home, &root, &waits));
        let now = fs::read_to_string(&file).unwrap();
        assert_eq!(now, "[\n    \"app.zen_browser.zen\",\n    \"firefox\",\n    \"com.system76.CosmicFiles\",\n]");
        // Once: someone who takes it out of the panel keeps it that way.
        fs::write(&file, "[]").unwrap();
        assert!(!pin_zen_once_here(&home, &root, &waits));
        assert_eq!(with_pin_first("[]", "a").as_deref(), Some("[\n    \"a\",\n]"));
        assert_eq!(with_pin_first("[\"b\", \"a\"]", "a"), None);
        assert_eq!(with_pin_first("", "a"), None);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn switches_once_and_respects_a_choice() {
        let t = std::env::temp_dir().join(format!("icons-{}", std::process::id()));
        let (home, root) = (t.join("home"), t.join("root"));
        fs::create_dir_all(&home).unwrap();
        assert_eq!(current(&home), COSMIC);
        // Not before the theme is installed.
        assert!(!first_time_default(&home, &root));
        fs::create_dir_all(root.join("usr/share/icons/Discovery")).unwrap();
        fs::write(root.join(THEME_INDEX), "[Icon Theme]\n").unwrap();
        assert!(first_time_default(&home, &root));
        assert_eq!(current(&home), DISCOVERY);
        assert_eq!(fs::read_to_string(setting_path(&home)).unwrap(), "\"Discovery\"");
        // COSMIC's theme settings get the same value.
        let dark = home.join(".config/cosmic/com.system76.CosmicTheme.Dark/v2");
        fs::create_dir_all(&dark).unwrap();
        fs::write(dark.join("icon_theme"), "\"Discovery\"").unwrap();
        // Going back to COSMIC sticks: it never switches again.
        set(&home, COSMIC).unwrap();
        assert!(!first_time_default(&home, &root));
        assert_eq!(current(&home), COSMIC);
        assert_eq!(fs::read_to_string(dark.join("icon_theme")).unwrap(), "\"Cosmic\"");
        // Someone who had already chosen a theme keeps it.
        let other = t.join("other");
        fs::create_dir_all(&other).unwrap();
        set(&other, "Papirus").unwrap();
        assert!(!first_time_default(&other, &root));
        assert_eq!(current(&other), "Papirus");
        // A new account: CosmicTk says Discovery (from skel) but COSMIC wrote its
        // own theme folder saying Cosmic. That is what shows, and it is fixed once.
        let fresh = t.join("fresh");
        fs::create_dir_all(setting_path(&fresh).parent().unwrap()).unwrap();
        fs::write(setting_path(&fresh), "\"Discovery\"").unwrap();
        let v1 = fresh.join(".config/cosmic/com.system76.CosmicTheme.Dark/v1");
        fs::create_dir_all(&v1).unwrap();
        fs::write(v1.join("icon_theme"), "\"Cosmic\"").unwrap();
        assert_eq!(current(&fresh), COSMIC);
        assert!(first_time_default(&fresh, &root));
        assert_eq!(current(&fresh), DISCOVERY);
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn points_an_old_personal_cursor_at_dart_once() {
        let t = std::env::temp_dir().join(format!("cursor-{}", std::process::id()));
        let (home, root) = (t.join("home"), t.join("root"));
        let f = home.join(".icons/default/index.theme");
        fs::create_dir_all(f.parent().unwrap()).unwrap();
        fs::write(&f, "[Icon Theme]\nInherits=Adwaita\n").unwrap();
        assert!(!cursor_first_time(&home, &root), "not before the cursors are installed");
        fs::create_dir_all(root.join("usr/share/icons/Discovery/cursors")).unwrap();
        fs::write(root.join("usr/share/icons/Discovery/cursors/default"), "x").unwrap();
        assert!(cursor_first_time(&home, &root));
        assert_eq!(fs::read_to_string(&f).unwrap(), "[Icon Theme]\nInherits=Discovery\n");
        // Choosing Adwaita again afterwards sticks.
        fs::write(&f, "[Icon Theme]\nInherits=Adwaita\n").unwrap();
        assert!(!cursor_first_time(&home, &root));
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn imports_an_archive_with_index_theme_at_the_root() {
        let t = std::env::temp_dir().join(format!("icons-flat-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let home = t.join("home");
        let icons = home.join(".local/share/icons");
        let pack = |dir: &Path, picture: &str, archive: &Path| {
            fs::create_dir_all(dir.join("48x48/apps")).unwrap();
            fs::write(dir.join("index.theme"), "[Icon Theme]\nName=Evening\nDirectories=48x48/apps\n").unwrap();
            fs::write(dir.join("48x48/apps").join(picture), b"png").unwrap();
            assert!(std::process::Command::new("tar").arg("-cf").arg(archive).arg("-C").arg(dir).arg(".").status().unwrap().success());
        };
        let archive = t.join("Evening-icons.TAR");
        pack(&t.join("v1"), "old.png", &archive);
        assert_eq!(add_from(&home, &archive).unwrap(), ["Evening-icons"]);
        assert_eq!(added(&home)[0].name, "Evening");
        assert!(icons.join("Evening-icons/48x48/apps/old.png").exists());
        // The same set again, newer: it replaces the first one cleanly, with
        // nothing of the old one or of the working folder inside it.
        let newer = t.join("newer/Evening-icons.tar");
        fs::create_dir_all(newer.parent().unwrap()).unwrap();
        pack(&t.join("v2"), "new.png", &newer);
        assert_eq!(add_from(&home, &newer).unwrap(), ["Evening-icons"]);
        assert!(icons.join("Evening-icons/48x48/apps/new.png").exists());
        assert!(!icons.join("Evening-icons/48x48/apps/old.png").exists());
        assert!(fs::read_dir(icons.join("Evening-icons")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')));
        assert_eq!(fs::read_dir(&icons).unwrap().count(), 1, "only the set itself is left");
        // A name Discovery keeps for its own is still refused.
        let reserved_name = t.join("Discovery.tar");
        fs::rename(&archive, &reserved_name).unwrap();
        assert!(add_from(&home, &reserved_name).is_err());
        assert!(add_from(&home, &t.join("notes.txt")).is_err());
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn a_read_only_set_is_added_and_leaves_nothing_behind() {
        use std::os::unix::fs::PermissionsExt;
        let t = std::env::temp_dir().join(format!("icons-readonly-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let home = t.join("home");
        let set = t.join("src/Neat");
        fs::create_dir_all(set.join("apps")).unwrap();
        fs::write(set.join("index.theme"), "[Icon Theme]\nName=Neat\nDirectories=apps\n").unwrap();
        let mode = |p: &Path, m: u32| fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
        mode(&set.join("apps"), 0o555);
        mode(&set, 0o555);
        let archive = t.join("Neat.tar");
        assert!(std::process::Command::new("tar").arg("-cf").arg(&archive).arg("-C").arg(t.join("src")).arg("Neat").status().unwrap().success());
        let icons = home.join(".local/share/icons");
        for from in [&archive, &set] {
            assert_eq!(add_from(&home, from).unwrap(), ["Neat"]);
            // The mode is looked at too: the administrator may move anything.
            for d in [icons.join("Neat"), icons.join("Neat/apps")] {
                assert_eq!(fs::metadata(&d).unwrap().permissions().mode() & 0o700, 0o700, "{}", d.display());
            }
            assert_eq!(fs::read_dir(&icons).unwrap().count(), 1, "only the set itself is left");
        }
        mode(&set, 0o755);
        mode(&set.join("apps"), 0o755);
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn an_index_that_is_not_a_file_is_not_read() {
        let t = std::env::temp_dir().join(format!("icons-odd-index-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(t.join("Pipe")).unwrap();
        fs::create_dir_all(t.join("Real")).unwrap();
        fs::create_dir_all(t.join("Linked")).unwrap();
        // Opening a pipe nobody writes to waits for ever.
        assert!(std::process::Command::new("mkfifo").arg(t.join("Pipe/index.theme")).status().unwrap().success());
        assert_eq!(theme_name(&t.join("Pipe")), None);
        // A link to an ordinary index still counts.
        fs::write(t.join("Real/index.theme"), "[Icon Theme]\nName=Real\nDirectories=apps\n").unwrap();
        std::os::unix::fs::symlink("../Real/index.theme", t.join("Linked/index.theme")).unwrap();
        assert_eq!(theme_name(&t.join("Linked")).as_deref(), Some("Real"));
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn replacing_a_set_keeps_nothing_old_and_leaves_no_working_folders() {
        let t = std::env::temp_dir().join(format!("icons-replace-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let home = t.join("home");
        let icons = home.join(".local/share/icons");
        let make = |dir: &Path, picture: &str| {
            fs::create_dir_all(dir.join("48x48/apps")).unwrap();
            fs::write(dir.join("index.theme"), "[Icon Theme]\nName=Neat\nDirectories=48x48/apps\n").unwrap();
            fs::write(dir.join("48x48/apps").join(picture), b"png").unwrap();
        };
        make(&t.join("v1/Neat"), "old.png");
        make(&t.join("v2/Neat"), "new.png");
        assert_eq!(add_from(&home, &t.join("v1/Neat")).unwrap(), vec!["Neat".to_string()]);
        // An add that was cut short earlier left its working folder behind
        // (no program has that number), and another is still at work (this one's parent).
        let dead = icons.join(format!("{STAGE}4999999"));
        let busy = icons.join(format!("{STAGE}{}", std::os::unix::process::parent_id()));
        fs::create_dir_all(dead.join("Half/48x48")).unwrap();
        // That add had already set an older set aside and never put the new
        // one in its place: the older set comes back.
        fs::create_dir_all(dead.join(format!("{REPLACED}Kept/48x48/apps"))).unwrap();
        fs::write(dead.join(format!("{REPLACED}Kept/index.theme")), "[Icon Theme]\nName=Kept\n").unwrap();
        fs::create_dir_all(&busy).unwrap();
        assert_eq!(add_from(&home, &t.join("v2/Neat")).unwrap(), vec!["Neat".to_string()]);
        assert!(icons.join("Neat/48x48/apps/new.png").exists());
        assert!(!icons.join("Neat/48x48/apps/old.png").exists(), "the old set is gone, not mixed in");
        assert!(!dead.exists(), "the leftover is cleared");
        assert!(icons.join("Kept/index.theme").exists(), "the set it was replacing is back");
        fs::remove_dir_all(icons.join("Kept")).unwrap();
        assert!(busy.exists(), "another add still running is left alone");
        fs::remove_dir_all(&busy).unwrap();
        assert_eq!(fs::read_dir(&icons).unwrap().count(), 1, "only the set itself is left");
        // Something that is not a folder under that name is replaced too.
        fs::remove_dir_all(icons.join("Neat")).unwrap();
        fs::write(icons.join("Neat"), b"not a folder").unwrap();
        assert_eq!(add_from(&home, &t.join("v1/Neat")).unwrap(), vec!["Neat".to_string()]);
        assert!(icons.join("Neat/48x48/apps/old.png").exists());
        // A set put in /usr/local/share/icons by hand is not "missing".
        let root = t.join("root");
        fs::create_dir_all(root.join("usr/local/share/icons/Handmade")).unwrap();
        set(&home, "Handmade").unwrap();
        assert!(!fix_missing(&home, &root));
        assert_eq!(current(&home), "Handmade");
        let _ = fs::remove_dir_all(&t);
    }

    #[test]
    fn adds_lists_and_removes_an_icon_set() {
        let t = std::env::temp_dir().join(format!("icons-add-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let home = t.join("home");
        fs::create_dir_all(&home).unwrap();
        // A download with a light and a dark set inside one top folder, plus a cursor set.
        let src = t.join("src/Neat-icons");
        for (d, n) in [("Neat", "Neat"), ("Neat-Dark", "Neat Dark")] {
            fs::create_dir_all(src.join(d).join("48x48/apps")).unwrap();
            fs::write(src.join(d).join("index.theme"), format!("[Icon Theme]\nName={n}\nDirectories=48x48/apps\n")).unwrap();
        }
        fs::write(src.join("Neat/48x48/apps/utilities-terminal.png"), b"png").unwrap();
        fs::create_dir_all(src.join("Pointer/cursors")).unwrap();
        fs::write(src.join("Pointer/index.theme"), "[Icon Theme]\nName=Pointer\n").unwrap();
        let tar = t.join("Neat-icons.tar.gz");
        assert!(std::process::Command::new("tar").arg("-czf").arg(&tar).arg("-C").arg(t.join("src")).arg("Neat-icons").status().unwrap().success());
        let names = add_from(&home, &tar).unwrap();
        assert_eq!(names, vec!["Neat".to_string(), "Neat-Dark".to_string()]);
        let list = added(&home);
        assert_eq!(list.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), vec!["Neat", "Neat Dark"]);
        assert!(preview_icon(&list[0].dir, "com.system76.CosmicTerm").unwrap().ends_with("utilities-terminal.png"));
        assert!(preview_icon(&list[0].dir, "com.system76.CosmicFiles").is_none());
        // No staging folder is left behind, and adding again replaces it.
        assert!(fs::read_dir(home.join(".local/share/icons")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')));
        assert_eq!(add_from(&home, &src).unwrap().len(), 2);
        // Not an icon set, and not an archive.
        fs::write(t.join("notes.txt"), "hi").unwrap();
        assert!(add_from(&home, &t.join("notes.txt")).is_err());
        assert!(add_from(&home, &src.join("Pointer")).is_err());
        // Removing the one in use brings Discovery's back.
        set(&home, "Neat").unwrap();
        remove(&home, "Neat").unwrap();
        assert_eq!(current(&home), DISCOVERY);
        assert!(remove(&home, "Discovery").is_err() && remove(&home, "Discovery-Nebula").is_err() && remove(&home, "../x").is_err());
        assert_eq!(find_set("starlight"), Some(DISCOVERY));
        assert_eq!(find_set("NEBULA"), Some(NEBULA));
        assert_eq!(find_set("discovery"), Some(DISCOVERY));
        assert_eq!(display_name(&home, NEBULA), "Nebula");
        // A set that is gone (Borealis after 5.19) falls back to Starlight; COSMIC and added ones stay.
        let root = t.join("root");
        fs::create_dir_all(root.join("usr/share/icons/Discovery")).unwrap();
        set(&home, "Discovery-Borealis").unwrap();
        assert!(fix_missing(&home, &root));
        assert_eq!(current(&home), DISCOVERY);
        set(&home, "Neat-Dark").unwrap();
        assert!(!fix_missing(&home, &root));
        set(&home, COSMIC).unwrap();
        assert!(!fix_missing(&home, &root));
        // Downloads that look like icon sets, newest first.
        let dl = home.join("Downloads");
        fs::create_dir_all(&dl).unwrap();
        fs::write(dl.join("Papirus-icons.tar.xz"), b"x").unwrap();
        fs::write(dl.join("holiday.zip"), b"x").unwrap();
        fs::write(dl.join("icon-notes.txt"), b"x").unwrap();
        fs::create_dir(dl.join("Extracted-icons.zip")).unwrap();
        fs::write(dl.join("Older-icons.tbz2"), b"x").unwrap();
        let found = icon_downloads(&home);
        assert_eq!(found.len(), 2);
        assert!(found.contains(&dl.join("Papirus-icons.tar.xz")));
        assert!(found.contains(&dl.join("Older-icons.tbz2")));
        assert_eq!(display_name(&home, "Neat-Dark"), "Neat Dark");
        assert_eq!(added(&home).len(), 1);
        let _ = fs::remove_dir_all(&t);
    }
}
