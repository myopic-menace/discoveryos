//! The desktop's look: Duskfall (5.120, 2.0 since 5.121), after Moonglass (5.115), Skyglass
//! (5.114), Northlight (5.101 to 5.113) and Frostline (5.96 to 5.100).
//!
//! Duskfall has one palette and no theme picker; its files are in
//! /usr/share/discovery/look/duskfall and new accounts get them from
//! /etc/skel. Accounts that still have a Moonglass palette as shipped move to
//! Duskfall once, the panel too while it is still Moonglass's. `discovery
//! look selenite|moonstone|holo` keeps Moonglass available, its files as
//! 5.115 shipped them, and `discovery look duskfall` comes back.
//!
//! Moonglass (5.115):
//! Moonglass comes in three palettes, Selenite (the default), Moonstone and
//! Holo, each a full set of files in /usr/share/discovery/look/<palette>.
//! New accounts get Selenite from /etc/skel. Accounts that still have
//! Skyglass as shipped move to Selenite once, the panel too while it is still
//! Skyglass's. `discovery look moonstone` or `holo` switches palette, and our
//! own apps (Ground Control, Local AI) follow the desktop's palette
//! (`palette`). `discovery look skyglass` keeps Skyglass available.
//!
//! Skyglass (5.114):
//! From 5.114 new accounts get Skyglass from /etc/skel: a floating dock (one
//! pill holding everything), a blue accent and panel marker, a light violet
//! edge on the focused window, Inter for the interface. Accounts that still
//! have Northlight as shipped move to Skyglass once, the panel too while it
//! is still Northlight's. The wallpaper stays. `discovery look northlight`
//! keeps Northlight available, its files exactly as 5.113 shipped them.
//!
//! Northlight (5.101):
//! From 5.101 new accounts get Northlight from /etc/skel, and accounts that still
//! have Frostline as shipped move to Northlight once (theme, panel, terminal and
//! GTK colours), unless the person changed the colours. The wallpaper stays.
//! `discovery look frostline` keeps Frostline available; its files stay in
//! /usr/share/discovery/look/frostline exactly as 5.100 shipped them.
//!
//! Before that:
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

/// The current look's (Duskfall's) theme and panel files, laid out like
/// ~/.config/cosmic, with the app files under config/.
pub const SHARE: &str = "/usr/share/discovery/look/duskfall";
/// Where every look's files are, each in a folder of its own.
pub const LOOKS: &str = "/usr/share/discovery/look";
/// Moonglass's three palettes: what `discovery look` calls them, their name,
/// and the accent that tells them apart on the desktop (the palette's second
/// colour). Selenite is the default. Offer no others.
pub const PALETTES: [(&str, &str, &str); 3] = [("selenite", "Selenite", "#B4C0FF"), ("moonstone", "Moonstone", "#A9C4FF"), ("holo", "Holo", "#C3B5FF")];
/// The container colour that tells Duskfall apart (its accent is Selenite's).
const DUSKFALL_BOX: &str = "#131620";
/// Skyglass's, kept as 5.114 shipped them.
pub const SKYGLASS: &str = "/usr/share/discovery/look/skyglass";
/// Northlight's, kept as 5.113 shipped them.
pub const NORTHLIGHT: &str = "/usr/share/discovery/look/northlight";
/// Frostline's, kept as 5.100 shipped them.
pub const FROSTLINE: &str = "/usr/share/discovery/look/frostline";


/// COSMIC's dark theme (what apps read) and the builder (what Settings edits).
const THEME_DIRS: [&str; 2] = ["com.system76.CosmicTheme.Dark/v2", "com.system76.CosmicTheme.Dark.Builder/v2"];
const PANEL_DIR: &str = "com.system76.CosmicPanel.Panel/v1";
/// The panel settings the look changes: floating, 12px from the edges,
/// rounded (20 in Frostline, 24 in Northlight, a full pill in Skyglass), a
/// 1px edge, see-through for the frost (0.82 in Frostline, 0.65 since
/// Northlight), and from Skyglass only as wide as what it holds. Since 5.187
/// Duskfall's reaches the screen's edges, with no gap and no corners. A look
/// without a file for one of these leaves it as it is.
pub const PANEL_KEYS: [&str; 6] = ["anchor_gap", "margin", "border_radius_override", "border_width", "opacity", "expand_to_edges"];
/// App files that follow the look, laid out like ~/.config (in the share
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

/// True when the account's theme already is Northlight.
pub fn is_northlight(home: &Path) -> bool {
    read(&cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).contains("#131A2E")
}

/// The Moonglass palette the desktop uses (`selenite`, `moonstone` or
/// `holo`), told by its accent; Selenite when it has none of them (another
/// look, or colours the person chose), so our apps show the default.
pub fn palette(home: &Path) -> &'static str {
    let accent = read(&cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2/accent")).to_uppercase();
    PALETTES.iter().find(|p| accent.contains(p.2)).map(|p| p.0).unwrap_or("selenite")
}

/// True when the account's theme is Duskfall.
pub fn is_duskfall(home: &Path) -> bool {
    read(&cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).to_uppercase().contains(DUSKFALL_BOX)
}

/// True when the account's theme is Moonglass, in any of its palettes.
pub fn is_moonglass(home: &Path) -> bool {
    let bg = read(&cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).to_uppercase();
    ["#161A28", "#141A2A", "#181A26"].iter().any(|c| bg.contains(c))
}

/// The share folder of one of Moonglass's palettes, by its id.
pub fn palette_share(id: &str) -> Option<PathBuf> {
    PALETTES.iter().find(|p| p.0 == id).map(|p| Path::new(LOOKS).join(p.0))
}

/// True when the account's theme already is Skyglass.
pub fn is_skyglass(home: &Path) -> bool {
    read(&cosmic(home).join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).contains("#121833")
}

/// The other looks' shipped files, beside this one (Moonglass's palettes,
/// skyglass, northlight and frostline under the same folder), so a file still as one of them shipped
/// it can be swapped for this look's.
fn siblings(share: &Path) -> Vec<PathBuf> {
    let Some(up) = share.parent() else { return Vec::new() };
    ["duskfall", "selenite", "moonstone", "holo", "skyglass", "northlight", "frostline"].iter().map(|n| up.join(n)).filter(|p| p.as_path() != share).collect()
}

/// True when `data` is exactly what one of the looks beside `share` ships at
/// `rel` (under config/).
fn shipped_elsewhere(share: &Path, rel: &str, data: &[u8]) -> bool {
    siblings(share).iter().any(|s| std::fs::read(s.join("config").join(rel)).ok().as_deref() == Some(data))
}

/// Changes the panel's settings with `f`, and lets COSMIC start the panel anew
/// when its shape changed. A running panel that changes its shape while a
/// window covers it left every see-through window undrawn until the next
/// sign-in (COSMIC 1.12, seen in 5.187's tests).
fn reshape<T>(home: &Path, f: impl FnOnce() -> T) -> T {
    let here = std::env::var_os("WAYLAND_DISPLAY").is_some() && std::env::var_os("HOME").is_some_and(|h| Path::new(&h) == home);
    if !here {
        return f();
    }
    let shape = || ["anchor_gap", "margin", "border_radius_override", "expand_to_edges"].map(|k| read(&cosmic(home).join(PANEL_DIR).join(k)).trim().to_string());
    let before = shape();
    let held = crate::icons::HeldPanel::hold();
    let done = f();
    if shape() != before {
        held.start_again();
    }
    done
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
            Ok(old) => util::write_atomic(&keep, &old, 0o644)?,
            // Not set before: an empty marker says "remove it to go back".
            Err(_) => std::fs::write(keep.with_extension("absent"), b"")?,
        }
    }
    std::fs::create_dir_all(dst.parent().unwrap_or(home))?;
    util::write_atomic(&dst, &data, 0o644)
}

/// Gives the account the look in `share`. The person's icons and cursor stay;
/// their font stays unless it is COSMIC's default or a look's. With `panel`, the panel
/// floats too. Returns what changed, in words.
pub fn apply(home: &Path, share: &Path, panel: bool) -> Result<Vec<&'static str>> {
    let mut done = Vec::new();
    if !share.join(THEME_DIRS[1]).join("bg_color").exists() {
        return Err("the look's theme files are not on this computer. The next DiscoveryOS upgrade brings them back".into());
    }
    // COSMIC's default font, or the one a DiscoveryOS look shipped, follows
    // the look; a font the person chose stays.
    let font_default = {
        let f = read(&cosmic(home).join(THEME_DIRS[1]).join("font"));
        f.is_empty() || ["\"Open Sans\"", "\"Noto Sans\"", "\"Sora\"", "\"Inter\"", "\"Bai Jamjuree\"", "\"Jost\""].iter().any(|n| f.contains(n))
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
        reshape(home, || PANEL_KEYS.iter().try_for_each(|k| put(home, share, PANEL_DIR, k)))?;
        done.push("panel");
    }
    Ok(done)
}

fn config(home: &Path) -> PathBuf {
    home.join(".config")
}

/// Gives GTK apps and the terminal the look's colours, wherever the person
/// has no file of their own there (a file still as another look shipped it
/// counts as none). Returns true when anything was added.
pub fn apply_apps(home: &Path, share: &Path) -> Result<bool> {
    let src = share.join("config");
    let mut any = false;
    // With COSMIC's "Apply current theme to GNOME apps" on, COSMIC writes
    // GTK's file itself (from the desktop theme) and would push ours aside.
    let cosmic_does_gtk = read(&cosmic(home).join("com.system76.CosmicTk/v1/apply_theme_global")).trim() == "true";
    for rel in ["gtk-4.0/gtk.css", TERM_SCHEMES] {
        if rel.starts_with("gtk") && cosmic_does_gtk {
            continue;
        }
        let Ok(data) = std::fs::read(src.join(rel)) else { continue };
        let dst = config(home).join(rel);
        if dst.is_symlink() || std::fs::read(&dst).ok() == Some(data.clone()) {
            continue;
        }
        if dst.exists() && !std::fs::read(&dst).map(|d| shipped_elsewhere(share, rel, &d)).unwrap_or(false) {
            continue; // theirs (or COSMIC's own "apply to GNOME apps"): left alone
        }
        std::fs::create_dir_all(dst.parent().unwrap_or(home))?;
        util::write_atomic(&dst, &data, 0o644)?;
        any = true;
    }
    // The terminal uses the scheme only while it is the one there and the
    // person kept COSMIC's own pick or a look's.
    let pick = config(home).join(TERM_PICK);
    let ours = std::fs::read(src.join(TERM_SCHEMES)).ok();
    let schemes_ours = ours.is_some() && std::fs::read(config(home).join(TERM_SCHEMES)).ok() == ours;
    let picked = read(&pick);
    if schemes_ours && ["", "\"COSMIC Dark\"", "\"Frostline\"", "\"Northlight\"", "\"Skyglass\"", "\"Moonglass\"", "\"Duskfall\""].contains(&picked.trim()) {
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

/// Takes the looks' app files away again, each only while it is exactly as
/// this look or another one shipped it. Returns true when anything was removed.
pub fn restore_apps(home: &Path, share: &Path) -> bool {
    let mut any = false;
    for rel in APP_FILES {
        let dst = config(home).join(rel);
        let same = match (std::fs::read(&dst), std::fs::read(share.join("config").join(rel))) {
            (Ok(a), Ok(b)) => a == b || shipped_elsewhere(share, rel, &a),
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

/// True while the panel's look settings are exactly as `share` ships them
/// (the ones it ships: Northlight and Frostline have no expand_to_edges).
fn panel_as(home: &Path, share: &Path) -> bool {
    PANEL_KEYS.iter().all(|k| match std::fs::read(share.join(PANEL_DIR).join(k)) {
        Ok(theirs) => std::fs::read(cosmic(home).join(PANEL_DIR).join(k)).ok() == Some(theirs),
        Err(_) => true,
    })
}

/// Once per account, after the upgrade to 5.101: an account that still has
/// Frostline as shipped (its colours untouched) moves to Northlight, with the
/// panel and the app colours wherever those are still Frostline's too. The wallpaper stays as it is. Returns true when anything
/// changed.
pub fn northlight_once(home: &Path, share: &Path, frostline: &Path) -> bool {
    let b = cosmic(home).join(THEME_DIRS[1]);
    let untouched = is_frostline(home) && read(&b.join("accent")).contains("#A8E4F2") && read(&b.join("bg_color")).contains("#0F1626");
    if !untouched {
        return false;
    }
    let panel = panel_as(home, frostline);
    if apply(home, share, panel).is_err() {
        return false;
    }
    let _ = apply_apps(home, share);
    true
}

/// Once per account, after the upgrade to 5.114: an account that still has
/// Northlight as shipped (its colours untouched) moves to Skyglass, with the
/// panel and the app colours wherever those are still Northlight's too. The
/// wallpaper stays as it is. Returns true when anything changed.
pub fn skyglass_once(home: &Path, share: &Path, northlight: &Path) -> bool {
    let b = cosmic(home).join(THEME_DIRS[1]);
    let untouched = is_northlight(home)
        && read(&b.join("accent")).contains("#8DE3D4")
        && read(&b.join("window_hint")).contains("#8DE3D4")
        && read(&b.join("bg_color")).contains("#0E1427");
    if !untouched {
        return false;
    }
    let panel = panel_as(home, northlight);
    if apply(home, share, panel).is_err() {
        return false;
    }
    let _ = apply_apps(home, share);
    true
}

/// Once per account, after the upgrade to 5.115: an account that still has
/// Skyglass as shipped (its colours untouched) moves to Moonglass (`share`,
/// Selenite), with the panel and the app colours wherever those are still
/// Skyglass's too. The wallpaper stays as it is. Returns true when anything
/// changed.
pub fn moonglass_once(home: &Path, share: &Path, skyglass: &Path) -> bool {
    let b = cosmic(home).join(THEME_DIRS[1]);
    let untouched = is_skyglass(home)
        && read(&b.join("accent")).contains("#6FA8FF")
        && read(&b.join("window_hint")).contains("#CBB9FF")
        && read(&b.join("bg_color")).contains("#080C1C");
    if !untouched {
        return false;
    }
    let panel = panel_as(home, skyglass);
    if apply(home, share, panel).is_err() {
        return false;
    }
    let _ = apply_apps(home, share);
    true
}

/// Once per account, after the upgrade to 5.120: an account that still has
/// one of Moonglass's palettes as shipped (its colours untouched) moves to
/// Duskfall (`share`), with the panel and the app colours wherever those are
/// still Moonglass's too. The wallpaper stays as it is. `moonglass` is the
/// folder holding Moonglass's palettes. Returns true when anything changed.
pub fn duskfall_once(home: &Path, share: &Path, moonglass: &Path) -> bool {
    let b = cosmic(home).join(THEME_DIRS[1]);
    let shipped = PALETTES.iter().map(|p| moonglass.join(p.0)).find(|m| {
        let mb = m.join(THEME_DIRS[1]);
        ["accent", "window_hint", "bg_color", "primary_container_bg"].iter().all(|k| {
            let theirs = read(&mb.join(k));
            !theirs.is_empty() && read(&b.join(k)) == theirs
        })
    });
    let Some(was) = shipped else { return false };
    let panel = panel_as(home, &was);
    if apply(home, share, panel).is_err() {
        return false;
    }
    let _ = apply_apps(home, share);
    true
}

/// Duskfall 1.1's dock, as 5.120 shipped it (its files are not kept: 2.0
/// replaces it), in the order of `PANEL_KEYS`.
const DOCK_1_1: [&str; 6] = ["true", "14", "Some(14)", "0.0", "0.7", "false"];

/// Once per account, after the upgrade to 5.121: an account that has Duskfall
/// 1.1 as 5.120 shipped it (its colours and corners untouched) gets 2.0's
/// corners (`share`), and the panel today's shape and outline while it is
/// still 1.1's. Returns true when anything changed.
pub fn duskfall_2_once(home: &Path, share: &Path) -> bool {
    let (b, sb) = (cosmic(home).join(THEME_DIRS[1]), share.join(THEME_DIRS[1]));
    let same = ["accent", "window_hint", "bg_color", "primary_container_bg"].iter().all(|k| {
        let ours = read(&sb.join(k));
        !ours.is_empty() && read(&b.join(k)) == ours
    });
    let corners = read(&b.join("corner_radii"));
    let has = |k: &str, r: &str| corners.contains(&format!("{k}: ({r}, {r}, {r}, {r})"));
    if !same || !has("radius_xs", "7.0") || !has("radius_s", "12.0") || !has("radius_m", "14.0") || !has("radius_l", "22.0") {
        return false;
    }
    let p = cosmic(home).join(PANEL_DIR);
    let dock = PANEL_KEYS.iter().zip(DOCK_1_1).all(|(k, v)| read(&p.join(k)).trim() == v);
    apply(home, share, dock).is_ok()
}

/// The shape of Duskfall 2.0's floating dock, as 5.121 to 5.186 shipped it.
const DOCK_2: [(&str, &str); 4] = [("anchor_gap", "true"), ("margin", "14"), ("border_radius_override", "Some(22)"), ("expand_to_edges", "false")];

/// Once per account, after the upgrade to 5.187: a panel that still has the
/// floating dock's shape as shipped reaches the screen's edges like a new
/// account's (`share`). Whatever else the person changed (colours, how
/// see-through it is, where it sits, what it holds) stays. Returns true when
/// anything changed.
pub fn panel_edges_once(home: &Path, share: &Path) -> bool {
    let p = cosmic(home).join(PANEL_DIR);
    DOCK_2.iter().all(|(k, v)| read(&p.join(k)).trim() == *v) && reshape(home, || DOCK_2.iter().all(|(k, _)| put(home, share, PANEL_DIR, k).is_ok()))
}

/// Once per account: the light theme had COSMIC's own font while the dark one
/// has Jost. It gets Jost too, unless the person chose another font for
/// either. Returns true when anything changed.
pub fn light_font_once(home: &Path) -> bool {
    let font = |t: &str| cosmic(home).join(format!("com.system76.CosmicTheme.{t}/v2/font"));
    let ours = read(&font("Dark"));
    if !ours.contains("\"Jost\"") {
        return false;
    }
    let mut any = false;
    for t in ["Light", "Light.Builder"] {
        let f = font(t);
        if read(&f).contains("\"Open Sans\"") {
            any |= util::write_atomic(&f, ours.as_bytes(), 0o644).is_ok();
        }
    }
    any
}

/// Gives the account Duskfall (`duskfall`) or one of Moonglass's palettes:
/// theme, terminal and GTK colours. The panel comes too while it is still as
/// a look shipped it; one the person changed stays as it is. A font, icons or
/// a terminal pick of the person's own stay.
pub fn set_palette(home: &Path, id: &str) -> Result<()> {
    let share = if id == "duskfall" { Some(Path::new(SHARE).to_path_buf()) } else { palette_share(id) };
    let Some(share) = share else { return Err(format!("choose duskfall, {}", PALETTES.map(|p| p.0).join(", ")).into()) };
    let looks = Path::new(LOOKS);
    let panel = !(is_moonglass(home) || is_duskfall(home)) || ["duskfall", "selenite", "moonstone", "holo", "skyglass"].iter().any(|n| panel_as(home, &looks.join(n)));
    apply(home, &share, panel)?;
    apply_apps(home, &share)?;
    Ok(())
}

/// cosmic-comp 1.12 compares a new theme with the one it started with, not
/// with the one it shows: back in the colours of the last sign-in, borders
/// and title bars stay as they were in between. A theme by another name for a
/// moment is one it does take, and the name is back a second later. (Mended
/// in cosmic-comp after 1.12: this and discovery-theme-follow.* can go then.)
pub fn settle(home: &Path) -> Result<()> {
    settle_with(home, std::time::Duration::from_millis(1200))
}

fn settle_with(home: &Path, wait: std::time::Duration) -> Result<()> {
    let c = cosmic(home);
    let state = || {
        let mut all = read(&c.join("com.system76.CosmicTheme.Mode/v1/is_dark"));
        for t in ["Dark", "Light"] {
            for k in SETTLE_KEYS {
                all += &read(&c.join(format!("com.system76.CosmicTheme.{t}/v2")).join(k));
                all.push('\n');
            }
        }
        all
    };
    // Once more when something changed meanwhile, but never for ever.
    for _ in 0..5 {
        // COSMIC writes a theme file by file.
        std::thread::sleep(wait);
        let before = state();
        let light = before.lines().next().unwrap_or("").trim().starts_with("false");
        let file = c.join(if light { "com.system76.CosmicTheme.Light/v2/name" } else { "com.system76.CosmicTheme.Dark/v2/name" });
        let Ok(name) = std::fs::read_to_string(&file) else { return Ok(()) };
        let Some(open) = name.trim_end().strip_suffix('"') else { return Ok(()) };
        let plain = open.trim_end();
        util::write_atomic(&file, format!("{plain} \"").as_bytes(), 0o644)?;
        std::thread::sleep(wait);
        // Someone else's new name stays.
        if read(&file) == format!("{plain} \"") {
            util::write_atomic(&file, format!("{plain}\"").as_bytes(), 0o644)?;
        }
        if state() == before {
            break;
        }
    }
    Ok(())
}

/// What discovery-theme-follow.path watches, `name` left out on purpose.
const SETTLE_KEYS: [&str; 5] = ["accent", "background", "window_hint", "icon_theme", "corner_radii"];

/// Puts back the theme and panel the account had before Frostline.
/// Returns false when there is nothing to put back.
pub fn restore(home: &Path) -> Result<bool> {
    reshape(home, || restore_files(home))
}

fn restore_files(home: &Path) -> Result<bool> {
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

    #[test]
    fn settling_leaves_the_theme_as_it_was() {
        let home = std::env::temp_dir().join(format!("disc-settle-{}", std::process::id()));
        let c = cosmic(&home);
        let put = |rel: &str, t: &str| {
            std::fs::create_dir_all(c.join(rel).parent().unwrap()).unwrap();
            std::fs::write(c.join(rel), t).unwrap();
        };
        let (dark, light) = ("com.system76.CosmicTheme.Dark/v2/name", "com.system76.CosmicTheme.Light/v2/name");
        let quick = std::time::Duration::from_millis(60);
        // No theme of their own: nothing is made.
        settle_with(&home, quick).unwrap();
        assert!(!c.join(dark).exists());
        put(dark, "\"Duskfall\"");
        put(light, "\"Custom Light\"");
        put("com.system76.CosmicTheme.Mode/v1/is_dark", "true");
        // Another name in between, then its own again, also when it was cut off halfway before.
        for start in ["\"Duskfall\"", "\"Duskfall \""] {
            put(dark, start);
            let h = home.clone();
            let t = std::thread::spawn(move || settle_with(&h, quick));
            let mut seen = std::collections::BTreeSet::new();
            while !t.is_finished() {
                seen.insert(read(&c.join(dark)));
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            t.join().unwrap().unwrap();
            assert!(seen.contains("\"Duskfall \""), "{seen:?}");
            assert_eq!(read(&c.join(dark)), "\"Duskfall\"");
        }
        assert_eq!(read(&c.join(light)), "\"Custom Light\"");
        let _ = std::fs::remove_dir_all(&home);
    }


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

    /// Moonglass Selenite's shipped files (the default look from 5.115 to 5.119).
    fn moonglass() -> Option<PathBuf> {
        palette_dir("selenite")
    }

    fn skyglass() -> Option<PathBuf> {
        let share = repo().join("iso/airootfs").join(SKYGLASS.trim_start_matches('/'));
        share.exists().then_some(share)
    }

    fn palette_dir(id: &str) -> Option<PathBuf> {
        let share = repo().join("iso/airootfs/usr/share/discovery/look").join(id);
        share.exists().then_some(share)
    }

    fn northlight() -> Option<PathBuf> {
        let share = repo().join("iso/airootfs").join(NORTHLIGHT.trim_start_matches('/'));
        share.exists().then_some(share)
    }

    fn frostline() -> Option<PathBuf> {
        let share = repo().join("iso/airootfs").join(FROSTLINE.trim_start_matches('/'));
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
    fn the_shipped_look_files_match_what_new_accounts_get() {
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
        assert!(is_duskfall(&home) && !is_moonglass(&home));
        let c = home.join(".config/cosmic");
        // Icons are kept; the default font moves to Jost; the panel reaches the edges.
        assert_eq!(read(&c.join("com.system76.CosmicTheme.Dark/v2/icon_theme")), "\"Discovery-Nebula\"");
        assert!(read(&c.join("com.system76.CosmicTheme.Dark.Builder/v2/font")).contains("Jost"));
        assert_eq!(read(&c.join(PANEL_DIR).join("expand_to_edges")), "true");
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
        assert_eq!(std::fs::read(share.join("config/gtk-4.0/gtk.css")).unwrap(), std::fs::read(repo().join("data/theme/duskfall-gtk.css")).unwrap());
        let css = read(&share.join("config/gtk-4.0/gtk.css"));
        assert!(css.contains("@media (prefers-color-scheme: dark)"), "light mode keeps light apps");
        assert!(css.contains("--accent-bg-color: #B4C0FF;") && css.contains("--window-bg-color: #04091A;"));
        assert!(read(&share.join("config").join(TERM_SCHEMES)).contains("name: \"Duskfall\""));
        assert_eq!(read(&share.join("config").join(TERM_PICK)).trim(), "\"Duskfall\"");
        // Duskfall 2.0: Jost, 22 corners on cards and 12 on buttons, the accent
        // periwinkle, the lilac edge on the focused window, a panel
        // with an outline that reaches the screen's edges (5.187).
        let b = share.join(THEME_DIRS[1]);
        assert!(read(&b.join("font")).contains("\"Jost\""));
        assert!(read(&b.join("corner_radii")).contains("radius_s: (12.0") && read(&b.join("corner_radii")).contains("radius_m: (22.0"));
        assert!(read(&b.join("accent")).contains("#B4C0FF") && read(&b.join("window_hint")).contains("#E4C0F4"));
        assert!(read(&b.join("primary_container_bg")).contains(DUSKFALL_BOX));
        for (k, v) in PANEL_KEYS.iter().zip(["false", "0", "None", "1.0", "0.72", "true"]) {
            assert_eq!(read(&share.join(PANEL_DIR).join(k)), v, "{k}");
        }
        assert!(share.join(THEME_DIRS[0]).join("accent_button").exists());
        // Moonglass's files stay as 5.115 shipped them, for 'discovery look
        // selenite|moonstone|holo': each its own accent, the same dock, Bai
        // Jamjuree, 22 corners.
        let sel = moonglass().unwrap();
        assert_eq!(std::fs::read(sel.join("config/gtk-4.0/gtk.css")).unwrap(), std::fs::read(repo().join("data/theme/moonglass-selenite-gtk.css")).unwrap());
        assert_eq!(read(&sel.join("config").join(TERM_PICK)).trim(), "\"Moonglass\"");
        for (id, _, accent) in PALETTES {
            let p = palette_dir(id).unwrap();
            let b = p.join(THEME_DIRS[1]);
            assert!(read(&b.join("accent")).contains(accent), "{id}");
            assert!(read(&b.join("font")).contains("Bai Jamjuree"), "{id}");
            assert!(read(&b.join("corner_radii")).contains("radius_s: (22.0"), "{id}");
            assert!(p.join(THEME_DIRS[0]).join("accent_button").exists(), "{id}");
            for k in PANEL_KEYS {
                assert_eq!(std::fs::read(p.join(PANEL_DIR).join(k)).unwrap(), std::fs::read(sel.join(PANEL_DIR).join(k)).unwrap(), "{id} panel {k}");
            }
            assert!(read(&p.join("config/gtk-4.0/gtk.css")).contains(&format!("--accent-bg-color: {accent};")), "{id}");
        }
        // Skyglass's files stay as 5.114 shipped them, for 'discovery look skyglass'.
        let sg = skyglass().unwrap();
        assert_eq!(std::fs::read(sg.join("config/gtk-4.0/gtk.css")).unwrap(), std::fs::read(repo().join("data/theme/skyglass-gtk.css")).unwrap());
        assert_eq!(read(&sg.join("config").join(TERM_PICK)).trim(), "\"Skyglass\"");
        assert!(read(&sg.join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).contains("#121833"));
        // Northlight's files stay as 5.113 shipped them, for 'discovery look northlight'.
        let nl = northlight().unwrap();
        assert_eq!(std::fs::read(nl.join("config/gtk-4.0/gtk.css")).unwrap(), std::fs::read(repo().join("data/theme/northlight-gtk.css")).unwrap());
        assert_eq!(read(&nl.join("config").join(TERM_PICK)).trim(), "\"Northlight\"");
        assert!(read(&nl.join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).contains("#131A2E"));
        // Frostline's files stay as 5.100 shipped them, for 'discovery look frostline'.
        let fl = frostline().unwrap();
        assert_eq!(std::fs::read(fl.join("config/gtk-4.0/gtk.css")).unwrap(), std::fs::read(repo().join("data/theme/frostline-gtk.css")).unwrap());
        assert_eq!(read(&fl.join("config").join(TERM_PICK)).trim(), "\"Frostline\"");
        assert!(read(&fl.join("com.system76.CosmicTheme.Dark.Builder/v2/primary_container_bg")).contains("#151F32"));
    }

    #[test]
    fn apps_follow_only_where_nothing_of_the_persons_is_there() {
        let Some(share) = shipped() else { return };
        let home = scratch("apps");
        let cfg = home.join(".config");
        assert!(apply_apps(&home, &share).unwrap());
        assert!(read(&cfg.join("gtk-4.0/gtk.css")).contains("Duskfall"));
        assert_eq!(read(&cfg.join(TERM_PICK)).trim(), "\"Duskfall\"");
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

    /// An account as 5.96 to 5.100 left it: Frostline everywhere.
    fn frostline_account(home: &Path, fl: &Path) {
        old_account(home);
        assert!(upgrade_once(home, fl));
        apply_apps(home, fl).unwrap();
    }

    #[test]
    fn a_frostline_account_moves_to_northlight_once_and_frostline_stays_available() {
        let (Some(share), Some(fl)) = (northlight(), frostline()) else { return };
        let home = scratch("fl");
        frostline_account(&home, &fl);
        assert!(is_frostline(&home));
        assert!(northlight_once(&home, &share, &fl));
        assert!(is_northlight(&home));
        let c = home.join(".config/cosmic");
        assert_eq!(read(&c.join(PANEL_DIR).join("border_radius_override")), read(&share.join(PANEL_DIR).join("border_radius_override")));
        assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Northlight\"");
        assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Northlight"));
        assert!(read(&c.join("com.system76.CosmicTheme.Dark.Builder/v2/font")).contains("Sora"));
        // A second time does nothing.
        assert!(!northlight_once(&home, &share, &fl));
        // Frostline back, by choice: theme and apps.
        apply(&home, &fl, true).unwrap();
        apply_apps(&home, &fl).unwrap();
        assert!(is_frostline(&home));
        assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Frostline\"");
        assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Frostline"));
        // Classic still takes every look's app files away.
        assert!(restore_apps(&home, &share));
        assert!(!home.join(".config/gtk-4.0/gtk.css").exists());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn frostline_colours_the_person_changed_are_left_alone() {
        let (Some(share), Some(fl)) = (northlight(), frostline()) else { return };
        // Their own accent colour: no move at all.
        let home = scratch("fl-own");
        frostline_account(&home, &fl);
        w(home.join(".config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2/accent"), "Some(\"#FF8800FF\")");
        assert!(!northlight_once(&home, &share, &fl));
        assert!(is_frostline(&home));
        // Their own panel and terminal pick stay through the move.
        let home2 = scratch("fl-own2");
        frostline_account(&home2, &fl);
        let c = home2.join(".config/cosmic");
        w(c.join(PANEL_DIR).join("margin"), "4");
        w(home2.join(".config").join(TERM_PICK), "\"Tokyo Night\"");
        assert!(northlight_once(&home2, &share, &fl));
        assert!(is_northlight(&home2));
        assert_eq!(read(&c.join(PANEL_DIR).join("margin")), "4");
        assert_eq!(read(&home2.join(".config").join(TERM_PICK)), "\"Tokyo Night\"");
        for d in [home, home2] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// An account as 5.101 to 5.113 left it: Northlight everywhere.
    fn northlight_account(home: &Path, nl: &Path, fl: &Path) {
        frostline_account(home, fl);
        assert!(northlight_once(home, nl, fl));
        // Panels made from /etc/skel before 5.114 stretch edge to edge.
        w(home.join(".config/cosmic").join(PANEL_DIR).join("expand_to_edges"), "true");
    }

    #[test]
    fn a_northlight_account_moves_to_skyglass_once_and_northlight_stays_available() {
        let (Some(share), Some(nl), Some(fl)) = (skyglass(), northlight(), frostline()) else { return };
        let home = scratch("nl");
        northlight_account(&home, &nl, &fl);
        assert!(is_northlight(&home));
        assert!(skyglass_once(&home, &share, &nl));
        assert!(is_skyglass(&home));
        let c = home.join(".config/cosmic");
        let b = c.join("com.system76.CosmicTheme.Dark.Builder/v2");
        // Blue accent, light violet window edge, Inter, a floating dock.
        assert!(read(&b.join("accent")).contains("#6FA8FF"));
        assert!(read(&b.join("window_hint")).contains("#CBB9FF"));
        assert!(read(&b.join("font")).contains("Inter"));
        assert_eq!(read(&c.join(PANEL_DIR).join("expand_to_edges")), "false");
        assert_eq!(read(&c.join(PANEL_DIR).join("border_radius_override")), read(&share.join(PANEL_DIR).join("border_radius_override")));
        assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Skyglass\"");
        assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Skyglass"));
        // Icons are kept.
        assert_eq!(read(&c.join("com.system76.CosmicTheme.Dark/v2/icon_theme")), "\"Discovery-Nebula\"");
        // A second time does nothing.
        assert!(!skyglass_once(&home, &share, &nl));
        // Northlight back, by choice: theme and apps (the dock stays as it is,
        // as Northlight has no say over the panel's width).
        apply(&home, &nl, true).unwrap();
        apply_apps(&home, &nl).unwrap();
        assert!(is_northlight(&home));
        assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Northlight\"");
        // Classic still takes every look's app files away.
        assert!(restore_apps(&home, &share));
        assert!(!home.join(".config/gtk-4.0/gtk.css").exists());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn northlight_colours_or_a_panel_the_person_changed_are_left_alone() {
        let (Some(share), Some(nl), Some(fl)) = (skyglass(), northlight(), frostline()) else { return };
        // Their own focused-window colour: no move at all.
        let home = scratch("nl-own");
        northlight_account(&home, &nl, &fl);
        w(home.join(".config/cosmic/com.system76.CosmicTheme.Dark.Builder/v2/window_hint"), "Some(\"#FF8800FF\")");
        assert!(!skyglass_once(&home, &share, &nl));
        assert!(is_northlight(&home));
        // Their own panel stays through the move.
        let home2 = scratch("nl-own2");
        northlight_account(&home2, &nl, &fl);
        let c = home2.join(".config/cosmic");
        w(c.join(PANEL_DIR).join("opacity"), "0.9");
        assert!(skyglass_once(&home2, &share, &nl));
        assert!(is_skyglass(&home2));
        assert_eq!(read(&c.join(PANEL_DIR).join("opacity")), "0.9");
        assert_eq!(read(&c.join(PANEL_DIR).join("expand_to_edges")), "true");
        for d in [home, home2] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// An account as 5.114 left it: Skyglass everywhere.
    fn skyglass_account(home: &Path, sg: &Path, nl: &Path, fl: &Path) {
        northlight_account(home, nl, fl);
        assert!(skyglass_once(home, sg, nl));
    }

    #[test]
    fn a_skyglass_account_moves_to_moonglass_once_and_can_pick_a_palette() {
        let (Some(share), Some(sg), Some(nl), Some(fl)) = (moonglass(), skyglass(), northlight(), frostline()) else { return };
        let home = scratch("sg");
        skyglass_account(&home, &sg, &nl, &fl);
        assert!(is_skyglass(&home));
        assert!(moonglass_once(&home, &share, &sg));
        assert!(is_moonglass(&home) && !is_skyglass(&home));
        assert_eq!(palette(&home), "selenite");
        let c = home.join(".config/cosmic");
        let b = c.join(THEME_DIRS[1]);
        assert!(read(&b.join("accent")).contains("#B4C0FF"));
        assert!(read(&b.join("window_hint")).contains("#E3C2F2"));
        assert!(read(&b.join("font")).contains("Bai Jamjuree"));
        assert_eq!(read(&c.join(PANEL_DIR).join("expand_to_edges")), "false");
        assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Moonglass\"");
        assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Selenite"));
        assert_eq!(read(&c.join("com.system76.CosmicTheme.Dark/v2/icon_theme")), "\"Discovery-Nebula\"");
        // A second time does nothing.
        assert!(!moonglass_once(&home, &share, &sg));
        // The other palettes, and back: theme, terminal and GTK follow; a
        // panel of the person's own stays.
        if palette_dir("holo").is_some() {
            w(c.join(PANEL_DIR).join("opacity"), "0.9");
            let holo = palette_dir("holo").unwrap();
            apply(&home, &holo, false).unwrap();
            apply_apps(&home, &holo).unwrap();
            assert_eq!(palette(&home), "holo");
            assert!(is_moonglass(&home));
            assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Holo"));
            assert_eq!(read(&c.join(PANEL_DIR).join("opacity")), "0.9");
            let moon = palette_dir("moonstone").unwrap();
            apply(&home, &moon, false).unwrap();
            apply_apps(&home, &moon).unwrap();
            assert_eq!(palette(&home), "moonstone");
            assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Moonstone"));
        }
        // Skyglass back, by choice.
        apply(&home, &sg, true).unwrap();
        apply_apps(&home, &sg).unwrap();
        assert!(is_skyglass(&home));
        assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Skyglass\"");
        // Classic still takes every look's app files away.
        assert!(restore_apps(&home, &share));
        assert!(!home.join(".config/gtk-4.0/gtk.css").exists());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn skyglass_colours_or_a_panel_the_person_changed_are_left_alone() {
        let (Some(share), Some(sg), Some(nl), Some(fl)) = (moonglass(), skyglass(), northlight(), frostline()) else { return };
        let home = scratch("sg-own");
        skyglass_account(&home, &sg, &nl, &fl);
        w(home.join(".config/cosmic").join(THEME_DIRS[1]).join("accent"), "Some(\"#FF8800FF\")");
        assert!(!moonglass_once(&home, &share, &sg));
        assert!(is_skyglass(&home));
        assert_eq!(palette(&home), "selenite", "our apps show the default");
        let home2 = scratch("sg-own2");
        skyglass_account(&home2, &sg, &nl, &fl);
        let c = home2.join(".config/cosmic");
        w(c.join(PANEL_DIR).join("margin"), "4");
        assert!(moonglass_once(&home2, &share, &sg));
        assert_eq!(read(&c.join(PANEL_DIR).join("margin")), "4");
        for d in [home, home2] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    /// An account as 5.115 to 5.119 left it: Moonglass in the palette `id`.
    fn moonglass_account(home: &Path, id: &str, sg: &Path, nl: &Path, fl: &Path) {
        skyglass_account(home, sg, nl, fl);
        assert!(moonglass_once(home, &moonglass().unwrap(), sg));
        if id != "selenite" {
            let p = palette_dir(id).unwrap();
            apply(home, &p, false).unwrap();
            apply_apps(home, &p).unwrap();
        }
    }

    #[test]
    fn a_moonglass_account_moves_to_duskfall_once_in_any_palette_and_moonglass_stays_available() {
        let (Some(share), Some(sg), Some(nl), Some(fl)) = (shipped(), skyglass(), northlight(), frostline()) else { return };
        let looks = repo().join("iso/airootfs/usr/share/discovery/look");
        for id in ["selenite", "holo"] {
            let home = scratch(&format!("mg-{id}"));
            moonglass_account(&home, id, &sg, &nl, &fl);
            assert!(is_moonglass(&home) && !is_duskfall(&home));
            assert!(duskfall_once(&home, &share, &looks), "{id}");
            assert!(is_duskfall(&home) && !is_moonglass(&home), "{id}");
            let c = home.join(".config/cosmic");
            let b = c.join(THEME_DIRS[1]);
            assert!(read(&b.join("font")).contains("Jost"), "{id}");
            assert!(read(&b.join("window_hint")).contains("#E4C0F4"), "{id}");
            assert_eq!(read(&c.join(PANEL_DIR).join("border_radius_override")), "None", "{id}");
            assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Duskfall\"", "{id}");
            assert!(read(&home.join(".config/gtk-4.0/gtk.css")).contains("Duskfall"), "{id}");
            assert_eq!(read(&c.join("com.system76.CosmicTheme.Dark/v2/icon_theme")), "\"Discovery-Nebula\"");
            // A second time does nothing.
            assert!(!duskfall_once(&home, &share, &looks));
            // Moonglass back, by choice.
            let p = palette_dir(id).unwrap();
            apply(&home, &p, true).unwrap();
            apply_apps(&home, &p).unwrap();
            assert!(is_moonglass(&home));
            assert_eq!(palette(&home), id);
            assert_eq!(read(&home.join(".config").join(TERM_PICK)).trim(), "\"Moonglass\"");
            // Classic still takes every look's app files away.
            assert!(restore_apps(&home, &share));
            assert!(!home.join(".config/gtk-4.0/gtk.css").exists());
            let _ = std::fs::remove_dir_all(home);
        }
    }

    #[test]
    fn the_light_theme_gets_the_dark_ones_font_and_a_chosen_font_stays() {
        let home = scratch("light-font");
        let f = |t: &str| home.join(format!(".config/cosmic/com.system76.CosmicTheme.{t}/v2/font"));
        let (jost, open) = ("(\n    family: \"Jost\",\n)", "(\n    family: \"Open Sans\",\n)");
        w(f("Dark"), jost);
        w(f("Light"), open);
        w(f("Light.Builder"), open);
        assert!(light_font_once(&home));
        assert!(read(&f("Light")).contains("Jost") && read(&f("Light.Builder")).contains("Jost"));
        assert!(!light_font_once(&home), "only once");
        // One the person chose stays, and so does everything with another look.
        w(f("Light"), "(\n    family: \"Lora\",\n)");
        assert!(!light_font_once(&home) && read(&f("Light")).contains("Lora"));
        w(f("Dark"), "(\n    family: \"Inter\",\n)");
        w(f("Light"), open);
        assert!(!light_font_once(&home) && read(&f("Light")).contains("Open Sans"));
        // New accounts have it in both.
        let skel = repo().join("iso/airootfs/etc/skel/.config/cosmic");
        for t in ["Dark", "Dark.Builder", "Light", "Light.Builder"].into_iter().filter(|_| skel.exists()) {
            assert!(read(&skel.join(format!("com.system76.CosmicTheme.{t}/v2/font"))).contains("Jost"), "{t}");
        }
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_duskfall_1_1_account_gets_the_new_corners_once_and_own_changes_stay() {
        let Some(share) = shipped() else { return };
        let old = |tag: &str| {
            let home = scratch(tag);
            apply(&home, &share, true).unwrap();
            let c = home.join(".config/cosmic");
            for d in THEME_DIRS {
                let f = c.join(d).join("corner_radii");
                let t = read(&f).replace("radius_m: (22.0, 22.0, 22.0, 22.0)", "radius_m: (14.0, 14.0, 14.0, 14.0)");
                assert!(t.contains("radius_m: (14.0"), "{d}");
                w(f, &t);
            }
            for (k, v) in PANEL_KEYS.iter().zip(DOCK_1_1) {
                w(c.join(PANEL_DIR).join(k), v);
            }
            (home, c)
        };
        let (home, c) = old("d2");
        assert!(duskfall_2_once(&home, &share));
        for d in THEME_DIRS {
            assert_eq!(read(&c.join(d).join("corner_radii")), read(&share.join(d).join("corner_radii")));
        }
        assert_eq!(read(&c.join(PANEL_DIR).join("border_radius_override")), "None");
        assert!(!duskfall_2_once(&home, &share), "only once");
        // A dock the person changed stays; the corners still move.
        let (home2, c2) = old("d2-dock");
        w(c2.join(PANEL_DIR).join("margin"), "4");
        assert!(duskfall_2_once(&home2, &share));
        assert_eq!(read(&c2.join(PANEL_DIR).join("border_radius_override")), "Some(14)");
        // Colours or corners the person changed stay.
        let (home3, c3) = old("d2-own");
        w(c3.join(THEME_DIRS[1]).join("accent"), "Some(\"#FF8800FF\")");
        assert!(!duskfall_2_once(&home3, &share));
        for d in [home, home2, home3] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn a_floating_dock_as_shipped_reaches_the_edges_once_and_own_changes_stay() {
        let Some(share) = shipped() else { return };
        let old = |tag: &str| {
            let home = scratch(tag);
            apply(&home, &share, true).unwrap();
            let p = home.join(".config/cosmic").join(PANEL_DIR);
            for (k, v) in DOCK_2 {
                w(p.join(k), v);
            }
            (home, p)
        };
        // Colours and see-through of their own don't hold it back, and stay.
        let (home, p) = old("edges");
        w(p.join("opacity"), "0.9");
        assert!(panel_edges_once(&home, &share));
        for (k, v) in [("anchor_gap", "false"), ("margin", "0"), ("border_radius_override", "None"), ("expand_to_edges", "true"), ("opacity", "0.9")] {
            assert_eq!(read(&p.join(k)), v, "{k}");
        }
        assert!(!panel_edges_once(&home, &share), "only once");
        // A shape of their own stays whole.
        let (home2, p2) = old("edges-own");
        for (k, v) in [("margin", "4"), ("expand_to_edges", "true"), ("border_radius_override", "Some(8)")] {
            let was = read(&p2.join(k));
            w(p2.join(k), v);
            assert!(!panel_edges_once(&home2, &share), "{k}");
            assert_eq!((read(&p2.join(k)).as_str(), read(&p2.join("anchor_gap")).as_str()), (v, "true"));
            w(p2.join(k), &was);
        }
        for d in [home, home2] {
            let _ = std::fs::remove_dir_all(d);
        }
    }

    #[test]
    fn moonglass_colours_or_a_panel_the_person_changed_are_left_alone() {
        let (Some(share), Some(sg), Some(nl), Some(fl)) = (shipped(), skyglass(), northlight(), frostline()) else { return };
        let looks = repo().join("iso/airootfs/usr/share/discovery/look");
        let home = scratch("mg-own");
        moonglass_account(&home, "selenite", &sg, &nl, &fl);
        w(home.join(".config/cosmic").join(THEME_DIRS[1]).join("window_hint"), "Some(\"#FF8800FF\")");
        assert!(!duskfall_once(&home, &share, &looks));
        assert!(is_moonglass(&home));
        let home2 = scratch("mg-own2");
        moonglass_account(&home2, "moonstone", &sg, &nl, &fl);
        let c = home2.join(".config/cosmic");
        w(c.join(PANEL_DIR).join("margin"), "4");
        assert!(duskfall_once(&home2, &share, &looks));
        assert!(is_duskfall(&home2));
        assert_eq!(read(&c.join(PANEL_DIR).join("margin")), "4");
        for d in [home, home2] {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}
