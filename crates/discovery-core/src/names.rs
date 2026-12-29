//! Shorter app names in the app list (5.26): "COSMIC Settings" is
//! just "Settings", "Tweaks for COSMIC" is "Tweaks", and so on.
//!
//! Each renamed app gets a copy of its own desktop file in the account's
//! ~/.local/share/applications, which comes first when the desktop looks for
//! an app, with only its name changed. The copies carry a marker line and are
//! made again from the original whenever it changes, so app updates (new
//! commands, new icons) still come through; when the app goes away its copy
//! goes too. A desktop file there without the marker is someone's own and is
//! never touched.

use crate::util::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const MARK: &str = "# Discovery OS: shorter name. Made from ";

/// Where apps' desktop files come from, in the order the desktop reads them
/// (Flatpak's exports come before the system's folders).
pub const SOURCES: [&str; 3] = ["/var/lib/flatpak/exports/share/applications", "/usr/local/share/applications", "/usr/share/applications"];

/// The shorter name for an app name, if it gets one.
pub fn shorter(name: &str) -> Option<String> {
    let n = name.trim();
    let fixed = match n {
        "Advanced Network Configuration" | "Advanced Network Configurator" => Some("Network Configurator"),
        "System76 Keyboard Configurator" => Some("Keyboard Configurator"),
        "Tweaks for COSMIC" | "COSMIC Tweaks" => Some("Tweaks"),
        _ => None,
    };
    if let Some(f) = fixed {
        return Some(f.to_string());
    }
    let s = n.strip_prefix("COSMIC ").or_else(|| n.strip_suffix(" for COSMIC")).map(str::trim)?;
    (!s.is_empty()).then(|| s.to_string())
}

fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut in_entry = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_entry = t == "[Desktop Entry]";
            continue;
        }
        if in_entry {
            if let Some(v) = t.strip_prefix(key).and_then(|r| r.strip_prefix('=')) {
                return Some(v.trim());
            }
        }
    }
    None
}

fn shown(text: &str) -> bool {
    !matches!(field(text, "NoDisplay"), Some("true")) && !matches!(field(text, "Hidden"), Some("true"))
}

/// The renamed copy of a desktop file: every Name line (also the translated
/// ones) that gets a shorter name is changed; nothing else is.
pub fn renamed(text: &str, from: &Path) -> String {
    let mut out = format!("{MARK}{}\n", from.display());
    let mut in_entry = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with('[') {
            in_entry = t.trim_end() == "[Desktop Entry]";
        }
        if in_entry && (t.starts_with("Name=") || t.starts_with("Name[")) {
            if let Some((k, v)) = t.split_once('=') {
                if let Some(s) = shorter(v) {
                    out.push_str(&format!("{k}={s}\n"));
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The desktop files the desktop would use: the first one found for each id.
fn effective(sources: &[PathBuf]) -> BTreeMap<String, PathBuf> {
    let mut found = BTreeMap::new();
    for dir in sources {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".desktop") {
                found.entry(name).or_insert_with(|| e.path());
            }
        }
    }
    found
}

/// Make, update and remove the renamed copies in `home`. Returns how many
/// copies changed. An app whose shorter name another app already has is left
/// as it is, so two apps never share a name.
pub fn apply(home: &Path, sources: &[PathBuf]) -> Result<usize> {
    let dest = home.join(".local/share/applications");
    let apps = effective(sources);
    // A personal launcher takes precedence over a system one with the
    // same ID. Count its actual name too, so shortening another app does
    // not create a pair of identical labels. Our own copies are different:
    // they follow their originals and may be removed when a name is taken.
    let mut taken: Vec<String> = Vec::new();
    let mut personal_ids = BTreeSet::new();
    for (id, path) in effective(&[dest.clone()]) {
        let text = fs::read_to_string(path).ok();
        if text.as_deref().is_some_and(|t| t.starts_with(MARK)) {
            continue;
        }
        personal_ids.insert(id);
        if let Some(name) = text.as_deref().filter(|t| shown(t)).and_then(|t| field(t, "Name")) {
            taken.push(name.to_lowercase());
        }
    }
    let mut wanted: Vec<(String, PathBuf, String, String)> = Vec::new();
    for (id, path) in &apps {
        if personal_ids.contains(id) {
            continue;
        }
        let Ok(text) = fs::read_to_string(path) else { continue };
        if !shown(&text) {
            continue;
        }
        let name = field(&text, "Name").unwrap_or_default().to_string();
        match shorter(&name) {
            Some(s) => wanted.push((id.clone(), path.clone(), s, text)),
            None => taken.push(name.to_lowercase()),
        }
    }
    let mut changed = 0;
    let mut keep: Vec<String> = Vec::new();
    for (id, path, short, text) in wanted {
        if taken.contains(&short.to_lowercase()) {
            continue;
        }
        taken.push(short.to_lowercase());
        let target = dest.join(&id);
        match fs::read_to_string(&target) {
            Ok(old) if old.starts_with(MARK) => {},
            Err(e) if e.kind() == std::io::ErrorKind::NotFound
                && matches!(fs::symlink_metadata(&target), Err(e) if e.kind() == std::io::ErrorKind::NotFound) => {},
            _ => continue, // someone's own file, or ownership cannot be established
        }
        keep.push(id.clone());
        let new = renamed(&text, &path);
        if fs::read_to_string(&target).ok().as_deref() != Some(new.as_str()) {
            fs::create_dir_all(&dest)?;
            crate::util::write_atomic(&target, new.as_bytes(), 0o644)?;
            changed += 1;
        }
    }
    // Copies whose app went away (or no longer gets a shorter name) go too.
    if let Ok(rd) = fs::read_dir(&dest) {
        for e in rd.flatten() {
            let id = e.file_name().to_string_lossy().to_string();
            if keep.contains(&id) || !id.ends_with(".desktop") {
                continue;
            }
            if fs::read_to_string(e.path()).map(|t| t.starts_with(MARK)).unwrap_or(false)
                && fs::remove_file(e.path()).is_ok() {
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// The usual places.
pub fn apply_default(home: &Path) -> Result<usize> {
    apply(home, &SOURCES.iter().map(PathBuf::from).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(shorter("COSMIC Settings").as_deref(), Some("Settings"));
        assert_eq!(shorter("COSMIC Media Player").as_deref(), Some("Media Player"));
        assert_eq!(shorter("Tweaks for COSMIC").as_deref(), Some("Tweaks"));
        assert_eq!(shorter("Advanced Network Configuration").as_deref(), Some("Network Configurator"));
        assert_eq!(shorter("System76 Keyboard Configurator").as_deref(), Some("Keyboard Configurator"));
        assert_eq!(shorter("COSMIC"), None);
        assert_eq!(shorter("Firefox"), None);
    }

    #[test]
    fn unreadable_personal_launchers_are_left_alone() {
        let d = std::env::temp_dir().join(format!("discovery-names-unreadable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let sys = d.join("sys");
        let home = d.join("home");
        let dest = home.join(".local/share/applications");
        fs::create_dir_all(&sys).unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(sys.join("a.desktop"), "[Desktop Entry]\nName=COSMIC Settings\nExec=a\n").unwrap();
        fs::write(sys.join("b.desktop"), "[Desktop Entry]\nName=COSMIC Terminal\nExec=b\n").unwrap();
        let personal = b"# caf\xe9";
        fs::write(dest.join("a.desktop"), personal).unwrap();
        std::os::unix::fs::symlink("missing", dest.join("b.desktop")).unwrap();
        assert_eq!(apply(&home, &[sys]).unwrap(), 0);
        assert_eq!(fs::read(dest.join("a.desktop")).unwrap(), personal);
        assert_eq!(fs::read_link(dest.join("b.desktop")).unwrap(), PathBuf::from("missing"));
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn personal_launcher_names_do_not_collide_with_shortened_names() {
        let d = std::env::temp_dir().join(format!("discovery-names-personal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let sys = d.join("sys");
        let home = d.join("home");
        let dest = home.join(".local/share/applications");
        fs::create_dir_all(&sys).unwrap();
        fs::create_dir_all(&dest).unwrap();
        let settings = dest.join("cosmic-settings.desktop");
        let personal = dest.join("my-settings.desktop");
        fs::write(sys.join("cosmic-settings.desktop"), "[Desktop Entry]\nName=COSMIC Settings\nExec=cosmic-settings\n").unwrap();
        assert_eq!(apply(&home, &[sys.clone()]).unwrap(), 1);
        assert!(settings.is_file());

        let own = "[Desktop Entry]\nName=Settings\nExec=custom-settings\n";
        fs::write(&personal, own).unwrap();
        assert_eq!(apply(&home, &[sys.clone()]).unwrap(), 1);
        assert!(!settings.exists(), "use the original name instead of duplicating the personal launcher");
        assert_eq!(fs::read_to_string(&personal).unwrap(), own);
        assert_eq!(apply(&home, &[sys.clone()]).unwrap(), 0);
        fs::remove_file(&personal).unwrap();
        assert_eq!(apply(&home, &[sys]).unwrap(), 1);
        assert!(settings.is_file());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn copies_follow_the_originals() {
        let d = std::env::temp_dir().join(format!("discovery-names-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let (flat, sys, home) = (d.join("flat"), d.join("sys"), d.join("home"));
        fs::create_dir_all(&flat).unwrap();
        fs::create_dir_all(&sys).unwrap();
        let w = |dir: &Path, id: &str, body: &str| fs::write(dir.join(id), format!("[Desktop Entry]\nType=Application\n{body}\n")).unwrap();
        w(&sys, "com.system76.CosmicSettings.desktop", "Name=COSMIC Settings\nName[de]=COSMIC Einstellungen\nExec=cosmic-settings\n[Desktop Action x]\nName=COSMIC Keep");
        w(&flat, "dev.edfloreshz.CosmicTweaks.desktop", "Name=Tweaks for COSMIC\nExec=flatpak run tweaks");
        w(&sys, "com.system76.CosmicScreenshot.desktop", "Name=COSMIC Screenshot\nExec=a");
        w(&sys, "other.screenshot.desktop", "Name=Screenshot\nExec=b");
        w(&sys, "hidden.desktop", "Name=COSMIC Hidden\nNoDisplay=true");
        let src = vec![flat.clone(), sys.clone()];
        let apps = home.join(".local/share/applications");
        assert_eq!(apply(&home, &src).unwrap(), 2);
        let s = fs::read_to_string(apps.join("com.system76.CosmicSettings.desktop")).unwrap();
        assert!(s.starts_with(MARK) && s.contains("\nName=Settings\n") && s.contains("Name[de]=Einstellungen\n") && s.contains("Exec=cosmic-settings"));
        assert!(s.contains("Name=COSMIC Keep"), "actions keep their names");
        assert!(fs::read_to_string(apps.join("dev.edfloreshz.CosmicTweaks.desktop")).unwrap().contains("Name=Tweaks\n"));
        assert!(!apps.join("com.system76.CosmicScreenshot.desktop").exists(), "never two apps called Screenshot");
        assert!(!apps.join("hidden.desktop").exists());
        assert_eq!(apply(&home, &src).unwrap(), 0, "nothing to do the second time");
        // The app updates: the copy follows.
        w(&sys, "com.system76.CosmicSettings.desktop", "Name=COSMIC Settings\nExec=cosmic-settings --new");
        assert_eq!(apply(&home, &src).unwrap(), 1);
        assert!(fs::read_to_string(apps.join("com.system76.CosmicSettings.desktop")).unwrap().contains("--new"));
        // Someone's own file is left alone; a removed app's copy goes.
        fs::write(apps.join("dev.edfloreshz.CosmicTweaks.desktop"), "[Desktop Entry]\nName=Mine\n").unwrap();
        fs::remove_file(sys.join("com.system76.CosmicSettings.desktop")).unwrap();
        apply(&home, &src).unwrap();
        assert!(!apps.join("com.system76.CosmicSettings.desktop").exists());
        assert_eq!(fs::read_to_string(apps.join("dev.edfloreshz.CosmicTweaks.desktop")).unwrap(), "[Desktop Entry]\nName=Mine\n");
        let _ = fs::remove_dir_all(&d);
    }
}
