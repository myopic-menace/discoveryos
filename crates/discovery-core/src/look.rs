//! The desktop's look: Frostline (5.96).
//!
//! New accounts get Frostline from /etc/skel. Accounts made before 5.96 still
//! have the Noctilucent theme files COSMIC wrote for them, so the first
//! session after the upgrade moves them over once, unless the person changed
//! the theme or the panel themselves. Their old files are kept, so
//! `discovery look classic` puts them back.
//!
//! From 5.99 the apps that keep their own colours follow too: GTK 4 and
//! libadwaita apps (a gtk.css in dark mode only, which Flatpak apps can read
//! through a system-wide override) and COSMIC Terminal (a Frostline colour
//! scheme). These files are only ever added where none is there yet, and
//! only removed again while they are still as shipped.

use crate::util::{self, Result};
use std::path::{Path, PathBuf};

/// The Frostline theme and panel files, laid out like ~/.config/cosmic.
pub const SHARE: &str = "/usr/share/discovery/look/frostline";

/// COSMIC's dark theme (what apps read) and the builder (what Settings edits).
const THEME_DIRS: [&str; 2] = ["com.system76.CosmicTheme.Dark/v2", "com.system76.CosmicTheme.Dark.Builder/v2"];
const PANEL_DIR: &str = "com.system76.CosmicPanel.Panel/v1";
/// The panel settings Frostline changes: floating, 12px from the edges,
/// radius 20, a 1px lit edge, a little see-through for the frost.
pub const PANEL_KEYS: [&str; 5] = ["anchor_gap", "margin", "border_radius_override", "border_width", "opacity"];
/// App files that follow Frostline, laid out like ~/.config (in the share
/// under config/). Kept in step with /etc/skel/.config.
pub const APP_FILES: [&str; 3] = ["gtk-4.0/gtk.css", TERM_SCHEMES, TERM_PICK];
const TERM_SCHEMES: &str = "cosmic/com.system76.CosmicTerm/v1/color_schemes_dark";
const TERM_PICK: &str = "cosmic/com.system76.CosmicTerm/v1/syntax_theme_dark";
/// Kept as the person has them: their icons and cursor.
const KEEP: [&str; 2] = ["icon_theme", "cursor_theme"];

fn cosmic(home: &Path) -> PathBuf {
    home.join(".config/cosmic")
}

fn backup_dir(home: &Path) -> PathBuf {
    home.join(".local/state/discovery/look-before-frostline")
}

fn read(p: &Path) -> String {
    util::read_opt(p).unwrap_or_default()
}

/// True while the account still has DiscoveryOS's Noctilucent theme as
/// shipped before 5.96 (dark navy, aqua accent, the old container colour).
pub fn has_old_theme(home: &Path) -> bool {
    let b = cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2");
    read(&b.join("bg_color")).contains("#0F1626")
        && read(&b.join("accent")).contains("#A8E4F2")
        && read(&b.join("primary_container_bg")).contains("#172136")
}

/// True while the panel is as DiscoveryOS shipped it: along the bottom edge,
/// touching it.
fn has_old_panel(home: &Path) -> bool {
    let p = cosmic(home).join(PANEL_DIR);
    let margin = read(&p.join("margin"));
    let gap = read(&p.join("anchor_gap"));
    (margin.trim().is_empty() || margin.trim() == "0") && gap.trim() != "true" && read(&p.join("anchor")).trim() != "Top"
}

/// True when the account's theme already is Frostline.
pub fn is_frostline(home: &Path) -> bool {
    read(&cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).contains("#151F32")
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| e.path().is_file()).filter_map(|e| e.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Copies one setting from the Frostline set into the account, keeping the
/// old one in the backup folder first (only the first time).
fn put(home: &Path, share: &Path, rel: &str, name: &str) -> Result<()> {
    let src = share.join(rel).join(name);
    let Ok(data) = std::fs::read(&src) else { return Ok(()) };
    let dst = cosmic(home).join(rel).join(name);
    let keep = backup_dir(home).join(rel).join(name);
    if !keep.exists() {
        std::fs::create_dir_all(keep.parent().unwrap_or(home))?;
        match std::fs::read(&dst) {
            Ok(old) => std::fs::write(&keep, old)?,
            // Not set before: an empty marker says "remove it to go back".
            Err(_) => std::fs::write(keep.with_extension("absent"), b"")?,
        }
    }
    std::fs::create_dir_all(dst.parent().unwrap_or(home))?;
    util::write_atomic(&dst, &data, 0o644)
}

/// Gives the account the Frostline look. The person's icons and cursor stay;
/// their font stays unless it is COSMIC's default. With `panel`, the panel
/// floats too. Returns what changed, in words.
pub fn apply(home: &Path, share: &Path, panel: bool) -> Result<Vec<&'static str>> {
    let mut done = Vec::new();
    if !share.join(THEME_DIRS[1]).join("bg_color").exists() {
        return Err("the Frostline theme files are not on this computer".into());
    }
    let font_default = {
        let f = read(&cosmic(home).join(THEME_DIRS[1]).join("font"));
        f.is_empty() || f.contains("\"Open Sans\"")
    };
    for rel in THEME_DIRS {
        for name in files_in(&share.join(rel)) {
            if KEEP.contains(&name.as_str()) || (name == "font" && !font_default) {
                continue;
            }
            put(home, share, rel, &name)?;
        }
    }
    done.push("theme");
    if panel {
        for k in PANEL_KEYS {
            put(home, share, PANEL_DIR, k)?;
        }
        done.push("panel");
    }
    Ok(done)
}

fn config(home: &Path) -> PathBuf {
    home.join(".config")
}

/// Gives GTK apps and the terminal the Frostline colours, wherever the
/// person has no file of their own there. Returns true when anything was added.
pub fn apply_apps(home: &Path, share: &Path) -> Result<bool> {
    let src = share.join("config");
    let mut any = false;
    // With COSMIC's "Apply current theme to GNOME apps" on, COSMIC writes
    // GTK's file itself (from the Frostline theme) and would push ours aside.
    let cosmic_does_gtk = read(&cosmic(home).join("com.system76.CosmicTk/v1/apply_theme_global")).trim() == "true";
    for rel in ["gtk-4.0/gtk.css", TERM_SCHEMES] {
        if rel.starts_with("gtk") && cosmic_does_gtk {
            continue;
        }
        let Ok(data) = std::fs::read(src.join(rel)) else { continue };
        let dst = config(home).join(rel);
        if dst.exists() || dst.is_symlink() {
            continue; // theirs (or COSMIC's own "apply to GNOME apps"): left alone
        }
        std::fs::create_dir_all(dst.parent().unwrap_or(home))?;
        util::write_atomic(&dst, &data, 0o644)?;
        any = true;
    }
    // The terminal uses the scheme only while it is the one there and the
    // person kept COSMIC's own pick.
    let pick = config(home).join(TERM_PICK);
    let ours = std::fs::read(src.join(TERM_SCHEMES)).ok();
    let schemes_ours = ours.is_some() && std::fs::read(config(home).join(TERM_SCHEMES)).ok() == ours;
    let picked = read(&pick);
    if schemes_ours && (picked.trim().is_empty() || picked.trim() == "\"COSMIC Dark\"") {
        if let Ok(data) = std::fs::read(src.join(TERM_PICK)) {
            if std::fs::read(&pick).ok().as_deref() != Some(&data[..]) {
                std::fs::create_dir_all(pick.parent().unwrap_or(home))?;
                util::write_atomic(&pick, &data, 0o644)?;
                any = true;
            }
        }
    }
    Ok(any)
}

/// Takes the Frostline app files away again, each only while it is exactly
/// as shipped. Returns true when anything was removed.
pub fn restore_apps(home: &Path, share: &Path) -> bool {
    let mut any = false;
    for rel in APP_FILES {
        let dst = config(home).join(rel);
        let same = match (std::fs::read(&dst), std::fs::read(share.join("config").join(rel))) {
            (Ok(a), Ok(b)) => a == b,
            _ => false,
        };
        if same && std::fs::remove_file(&dst).is_ok() {
            any = true;
        }
    }
    any
}

/// Once per account, after the upgrade to 5.96: Frostline, unless the person
/// chose their own colours. The panel only moves if it is still as shipped.
/// Returns true when anything changed.
pub fn upgrade_once(home: &Path, share: &Path) -> bool {
    if !has_old_theme(home) {
        return false;
    }
    let panel = has_old_panel(home);
    apply(home, share, panel).map(|d| !d.is_empty()).unwrap_or(false)
}

/// Puts back the theme and panel the account had before Frostline.
/// Returns false when there is nothing to put back.
pub fn restore(home: &Path) -> Result<bool> {
    let b = backup_dir(home);
    if !b.exists() {
        return Ok(false);
    }
    let mut any = false;
    for rel in THEME_DIRS.iter().copied().chain([PANEL_DIR]) {
        for name in files_in(&b.join(rel)) {
            let dst = cosmic(home).join(rel);
            if let Some(stem) = name.strip_suffix(".absent") {
                let _ = std::fs::remove_file(dst.join(stem));
            } else {
                let data = std::fs::read(b.join(rel).join(&name))?;
                std::fs::create_dir_all(&dst)?;
                util::write_atomic(&dst.join(&name), &data, 0o644)?;
            }
            any = true;
        }
    }
    // The backup is used up: Frostline again would take a fresh one.
    std::fs::remove_dir_all(&b)?;
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-look-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The shipped files, or None in the ISO build's copy of the source,
    /// which has no iso/ folder (these tests then have nothing to check).
    fn shipped() -> Option<PathBuf> {
        let share = repo().join("iso/airootfs").join(SHARE.trim_start_matches('/'));
        share.exists().then_some(share)
    }

    fn w(p: PathBuf, s: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, s).unwrap();
    }

    fn old_account(home: &Path) {
        let c = home.join(".config/cosmic");
        let b = c.join("com.system76.CosmicTheme.Dark.Builder/v2");
        w(b.join("bg_color"), "Some(\"#0F1626FF\")");
        w(b.join("accent"), "Some(\"#A8E4F2FF\")");
        w(b.join("primary_container_bg"), "Some(\"#172136FF\")");
        w(b.join("font"), "(\n    family: \"Open Sans\",\n)");
        w(b.join("icon_theme"), "\"Discovery-Nebula\"");
        w(c.join("com.system76.CosmicTheme.Dark/v2/icon_theme"), "\"Discovery-Nebula\"");
        w(c.join(PANEL_DIR).join("margin"), "0");
        w(c.join(PANEL_DIR).join("anchor_gap"), "false");
        w(c.join(PANEL_DIR).join("anchor"), "Bottom");
    }

    #[test]
    fn the_shipped_frostline_files_match_what_new_accounts_get() {
        let Some(share) = shipped() else { return };
        let skel = repo().join("iso/airootfs/etc/skel/.config/cosmic");
        for rel in THEME_DIRS {
            let names = files_in(&share.join(rel));
            assert!(!names.is_empty(), "{rel} is empty");
            for n in names {
                assert_eq!(std::fs::read(share.join(rel).join(&n)).unwrap(), std::fs::read(skel.join(rel).join(&n)).unwrap(), "{rel}/{n} differs from skel");
            }
        }
        for k in PANEL_KEYS {
            assert_eq!(std::fs::read(share.join(PANEL_DIR).join(k)).unwrap(), std::fs::read(skel.join(PANEL_DIR).join(k)).unwrap(), "panel {k} differs from skel");
        }
    }

    #[test]
    fn an_old_account_moves_over_once_and_can_go_back() {
        let Some(share) = shipped() else { return };
        let home = scratch("old");
        old_account(&home);
        assert!(has_old_theme(&home));
        assert!(upgrade_once(&home, &share));
        assert!(is_frostline(&home));
        let c = home.join(".config/cosmic");
        // Icons are kept; the default font moves to Noto Sans; the panel floats.
        assert_eq!(read(&c.join("com.system76.CosmicTheme.Dark/v2/icon_theme")), "\"Discovery-Nebula\"");
        assert!(read(&c.join("com.system76.CosmicTheme.Dark.Builder/v2/font")).contains("Noto Sans"));
        assert_eq!(read(&c.join(PANEL_DIR).join("margin")).trim(), "12");
        // A second time does nothing.
        assert!(!upgrade_once(&home, &share));
        // Classic puts every file back as it was, and removes what was not there.
        assert!(restore(&home).unwrap());
        assert!(has_old_theme(&home));
        assert_eq!(read(&c.join(PANEL_DIR).join("margin")), "0");
        assert!(!c.join(PANEL_DIR).join("border_width").exists());
        assert!(read(&c.join("com.system76.CosmicTheme.Dark.Builder/v2/font")).contains("Open Sans"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_shipped_app_files_match_what_new_accounts_get() {
        let Some(share) = shipped() else { return };
        let skel = repo().join("iso/airootfs/etc/skel/.config");
        for rel in [TERM_SCHEMES, TERM_PICK] {
            assert_eq!(std::fs::read(share.join("config").join(rel)).unwrap(), std::fs::read(skel.join(rel)).unwrap(), "{rel} differs from skel");
        }
        // New accounts have COSMIC's own GNOME-apps theming on (5.76), which
        // writes gtk.css itself: skel must not carry one for it to push aside.
        assert!(!skel.join("gtk-4.0/gtk.css").exists());
        assert_eq!(read(&skel.join("cosmic/com.system76.CosmicTk/v1/apply_theme_global")).trim(), "true");
        assert_eq!(std::fs::read(share.join("config/gtk-4.0/gtk.css")).unwrap(), std::fs::read(repo().join("data/theme/frostline-gtk.css")).unwrap());
        let css = read(&share.join("config/gtk-4.0/gtk.css"));
        assert!(css.contains("@media (prefers-color-scheme: dark)"), "light mode keeps light apps");
        assert!(css.contains("--accent-bg-color: #A8E4F2;") && css.contains("--window-bg-color: #151F32;"));
        assert!(read(&share.join("config").join(TERM_SCHEMES)).contains("name: \"Frostline\""));
        assert_eq!(read(&share.join("config").join(TERM_PICK)).trim(), "\"Frostline\"");
    }

    #[test]
    fn apps_follow_only_where_nothing_of_the_persons_is_there() {
        let Some(share) = shipped() else { return };
        let home = scratch("apps");
        let cfg = home.join(".config");
        assert!(apply_apps(&home, &share).unwrap());
        assert!(read(&cfg.join("gtk-4.0/gtk.css")).contains("Frostline"));
        assert_eq!(read(&cfg.join(TERM_PICK)).trim(), "\"Frostline\"");
        assert!(!apply_apps(&home, &share).unwrap(), "a second time changes nothing");
        assert!(restore_apps(&home, &share));
        for rel in APP_FILES {
            assert!(!cfg.join(rel).exists(), "{rel} taken away");
        }
        // Their own GTK file, colour schemes and terminal pick stay.
        let home2 = scratch("apps-own");
        let cfg2 = home2.join(".config");
        w(cfg2.join("gtk-4.0/gtk.css"), "@import url(\"cosmic/dark.css\");");
        w(cfg2.join(TERM_SCHEMES), "{ 1: (name: \"Mine\") }");
        w(cfg2.join(TERM_PICK), "\"Mine\"");
        assert!(!apply_apps(&home2, &share).unwrap());
        assert_eq!(read(&cfg2.join(TERM_PICK)), "\"Mine\"");
        assert!(!restore_apps(&home2, &share), "nothing of theirs is removed");
        assert!(cfg2.join("gtk-4.0/gtk.css").exists());
        // COSMIC's own GNOME-apps theming on: GTK is left to it.
        let home4 = scratch("apps-cosmic");
        w(home4.join(".config/cosmic/com.system76.CosmicTk/v1/apply_theme_global"), "true");
        apply_apps(&home4, &share).unwrap();
        assert!(!home4.join(".config/gtk-4.0/gtk.css").exists());
        assert!(home4.join(".config").join(TERM_SCHEMES).exists());
        let _ = std::fs::remove_dir_all(&home4);
        // A terminal pick of their own with no schemes file: the scheme is
        // added but their pick stays.
        let home3 = scratch("apps-pick");
        w(home3.join(".config").join(TERM_PICK), "\"Tokyo Night\"");
        apply_apps(&home3, &share).unwrap();
        assert_eq!(read(&home3.join(".config").join(TERM_PICK)), "\"Tokyo Night\"");
        for h in [home, home2, home3] {
            let _ = std::fs::remove_dir_all(h);
        }
    }

    #[test]
    fn colours_or_a_panel_the_person_chose_are_left_alone() {
        let Some(share) = shipped() else { return };
        let home = scratch("own");
        old_account(&home);
        let c = home.join(".config/cosmic");
        w(c.join(PANEL_DIR).join("margin"), "4");
        assert!(upgrade_once(&home, &share));
        assert_eq!(read(&c.join(PANEL_DIR).join("margin")), "4", "their panel stays");
        let home2 = scratch("own2");
        old_account(&home2);
        w(home2.join(".config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2/accent"), "Some(\"#FF8800FF\")");
        assert!(!upgrade_once(&home2, &share), "their own accent colour stays");
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&home2);
    }
}
