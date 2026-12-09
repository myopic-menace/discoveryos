//! The unlock screen shown at startup: which designs exist and which is in use.

use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};

pub const THEMES_DIR: &str = "usr/share/plymouth/themes";
pub const CONF: &str = "etc/plymouth/plymouthd.conf";
/// On the boot partition: the design to use, read inside the startup image
/// (systemd-boot passes loader/credentials/*.cred to every system version).
pub const PICK_FILE: &str = "loader/credentials/discovery-unlock.cred";
/// Left by the mkinitcpio hook when a version's startup image holds every
/// design and the picker, so switching needs no rebuild.
pub const IN_IMAGE_MARK: &str = "etc/discovery/unlock-designs-in-image";

/// The designs that ship with DiscoveryOS: (short name, folder, description).
pub const DESIGNS: &[(&str, &str, &str)] = &[
    ("orbit", "discovery-orbit", "A ring; each key adds a dot around it"),
    ("horizon", "discovery", "A star on the horizon under night clouds"),
    ("koi", "discovery-koi", "Stars drift home as you type; two koi appear once it unlocks"),
];

/// True for a theme folder that belongs to DiscoveryOS.
pub fn is_ours(dir: &Path) -> bool {
    let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
    DESIGNS.iter().any(|d| d.1 == name) && dir.join(format!("{name}.plymouth")).is_file()
}

pub fn folder_for(short: &str) -> Option<&'static str> {
    DESIGNS.iter().find(|d| d.0 == short).map(|d| d.1)
}

pub fn short_for(folder: &str) -> Option<&'static str> {
    DESIGNS.iter().find(|d| d.1 == folder).map(|d| d.0)
}

/// Designs installed under `root`.
pub fn installed(root: &Path) -> Vec<&'static str> {
    DESIGNS.iter().filter(|d| is_ours(&root.join(THEMES_DIR).join(d.1))).map(|d| d.0).collect()
}

/// The folder name of the theme set in plymouthd.conf.
pub fn current(root: &Path) -> Option<String> {
    let text = fs::read_to_string(root.join(CONF)).ok()?;
    text.lines().find_map(|l| l.trim().strip_prefix("Theme=").map(|v| v.trim().to_string()))
}

/// Rewrite plymouthd.conf to use another theme, keeping its other settings.
pub fn conf_with_theme(old: &str, folder: &str) -> String {
    let mut out = Vec::new();
    let mut done = false;
    let mut in_daemon = false;
    for line in old.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if in_daemon && !done {
                out.push(format!("Theme={folder}"));
                done = true;
            }
            in_daemon = t == "[Daemon]";
        }
        if in_daemon && t.starts_with("Theme=") {
            if !done {
                out.push(format!("Theme={folder}"));
                done = true;
            }
            continue;
        }
        out.push(line.to_string());
    }
    if !done {
        if !in_daemon {
            out.push("[Daemon]".to_string());
        }
        out.push(format!("Theme={folder}"));
    }
    out.join("\n") + "\n"
}

pub fn set(root: &Path, short: &str) -> Result<PathBuf> {
    let folder = folder_for(short).ok_or_else(|| util::Error(format!("there is no unlock screen called '{short}'")))?;
    if !is_ours(&root.join(THEMES_DIR).join(folder)) {
        return Err(util::Error(format!("the '{short}' unlock screen is not installed")));
    }
    let conf = root.join(CONF);
    let old = fs::read_to_string(&conf).unwrap_or_default();
    util::write_atomic(&conf, conf_with_theme(&old, folder).as_bytes(), 0o644)?;
    Ok(conf)
}

/// Point the startup images at a design without rebuilding them. Versions
/// whose image lacks the picker just keep the design built into them.
pub fn pick_at_startup(esp: &Path, short: &str) -> Result<()> {
    let folder = folder_for(short).ok_or_else(|| util::Error(format!("there is no unlock screen called '{short}'")))?;
    let file = esp.join(PICK_FILE);
    fs::create_dir_all(file.parent().unwrap())?;
    util::write_atomic(&file, format!("{folder}\n").as_bytes(), 0o644)
}

/// True when the system at `root` was built with startup images that can
/// switch designs by themselves.
pub fn image_can_switch(root: &Path) -> bool {
    root.join(IN_IMAGE_MARK).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conf_edit() {
        assert_eq!(conf_with_theme("[Daemon]\nTheme=discovery\nShowDelay=0\nDeviceTimeout=8\n", "discovery-orbit"), "[Daemon]\nTheme=discovery-orbit\nShowDelay=0\nDeviceTimeout=8\n");
        assert_eq!(conf_with_theme("", "discovery-glass"), "[Daemon]\nTheme=discovery-glass\n");
        assert_eq!(conf_with_theme("[Daemon]\nShowDelay=0\n", "discovery"), "[Daemon]\nShowDelay=0\nTheme=discovery\n");
        assert_eq!(conf_with_theme("[Daemon]\nShowDelay=0\n[Other]\nTheme=x\n", "discovery"), "[Daemon]\nShowDelay=0\nTheme=discovery\n[Other]\nTheme=x\n");
    }

    #[test]
    fn names() {
        assert_eq!(folder_for("orbit"), Some("discovery-orbit"));
        assert_eq!(short_for("discovery"), Some("horizon"));
        assert_eq!(folder_for("nope"), None);
    }

    #[test]
    fn set_and_read() {
        let root = std::env::temp_dir().join(format!("discovery-unlock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for d in DESIGNS.iter().take(2) {
            let dir = root.join(THEMES_DIR).join(d.1);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join(format!("{}.plymouth", d.1)), "x").unwrap();
        }
        fs::create_dir_all(root.join("etc/plymouth")).unwrap();
        fs::write(root.join(CONF), "[Daemon]\nTheme=discovery-orbit\nShowDelay=0\n").unwrap();
        assert_eq!(installed(&root), vec!["orbit", "horizon"]);
        set(&root, "horizon").unwrap();
        assert_eq!(current(&root).as_deref(), Some("discovery"));
        assert!(fs::read_to_string(root.join(CONF)).unwrap().contains("ShowDelay=0"));
        assert!(set(&root, "koi").is_err()); // not installed in this scratch tree
        assert!(set(&root, "nope").is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
