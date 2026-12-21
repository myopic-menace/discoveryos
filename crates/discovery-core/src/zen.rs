//! Zen browser: the shorter right-click menu (build 5.15).
//!
//! Zen (like Firefox) shows up to twenty entries when a link or a picture is
//! right-clicked. A few are switched off by settings (see
//! /usr/share/discovery/zen/discovery.js); the rest can only be hidden by a
//! style sheet in each profile, `chrome/userChrome.css`. Discovery keeps its
//! rules in one marked block there, so anything else in the file is left
//! alone and the block can be taken out again.

use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};

pub const MENU_CSS: &str = "/usr/share/discovery/zen/menu.css";
/// Discovery's Zen settings, as `pref("name", value);` lines (5.26). Also
/// handed to Zen as system defaults, which its Flatpak does not always read,
/// so they are written into each profile too (see `apply_defaults`).
pub const DEFAULTS_JS: &str = "/usr/share/discovery/zen/discovery.js";
/// In each profile: the settings Discovery has already put there, one name a
/// line, so a setting the person later resets is not put back.
const APPLIED: &str = "discovery-defaults.txt";
const BEGIN: &str = "/* Discovery OS: shorter right-click menu (begin) */";
const END: &str = "/* Discovery OS: shorter right-click menu (end) */";

/// Every Zen profile folder of this account (the store app's, and a
/// plain install's).
pub fn profiles(home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for base in [".var/app/app.zen_browser.zen/config/zen", ".var/app/app.zen_browser.zen/.zen", ".zen", ".config/zen"] {
        let Ok(rd) = fs::read_dir(home.join(base)) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && (p.join("prefs.js").is_file() || p.join("times.json").is_file()) {
                out.push(p);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The style sheet text without Discovery's block.
pub fn without_block(text: &str) -> String {
    match (text.find(BEGIN), text.find(END)) {
        (Some(a), Some(b)) if b > a => {
            let mut out = text[..a].trim_end().to_string();
            let rest = text[b + END.len()..].trim_start_matches('\n');
            if !out.is_empty() && !rest.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(rest);
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out
        }
        _ => text.to_string(),
    }
}

/// The style sheet text with Discovery's block (once, at the end).
pub fn with_block(text: &str, block: &str) -> String {
    let mut out = without_block(text);
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(block.trim_end());
    out.push('\n');
    out
}

/// A file's text, empty when the file is not there yet. `None` when it is
/// there but cannot be read as text (not ours to open, or not plain text):
/// such a file is the person's own and must never be written over with less
/// than it held.
fn text_of(file: &Path) -> Option<String> {
    match fs::read_to_string(file) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(String::new()),
        Err(_) => None,
    }
}

pub fn is_short(profile: &Path) -> bool {
    fs::read_to_string(profile.join("chrome/userChrome.css")).map(|t| t.contains(BEGIN)).unwrap_or(false)
}

/// Switch the shorter menu on or off in every profile. Returns how many
/// profiles were changed. Zen reads the file when it starts.
pub fn set_short_menu(home: &Path, on: bool, block: &str) -> Result<usize> {
    let mut n = 0;
    for p in profiles(home) {
        let file = p.join("chrome/userChrome.css");
        let Some(old) = text_of(&file) else { continue };
        let new = if on { with_block(&old, block) } else { without_block(&old) };
        if new == old {
            continue;
        }
        if new.trim().is_empty() {
            let _ = fs::remove_file(&file);
        } else {
            util::write_atomic(&file, new.as_bytes(), 0o644)?;
        }
        n += 1;
    }
    Ok(n)
}

/// The `(name, value)` pairs of the `pref(...)` lines in a defaults file.
pub fn parse_defaults(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        let Some(rest) = l.strip_prefix("pref(\"") else { continue };
        let Some(q) = rest.find('"') else { continue };
        let name = &rest[..q];
        let after = rest[q + 1..].trim_start();
        let Some(after) = after.strip_prefix(',') else { continue };
        let Some(end) = after.find(");") else { continue };
        let value = after[..end].trim();
        if !name.is_empty() && !value.is_empty() {
            out.push((name.to_string(), value.to_string()));
        }
    }
    out
}

/// Zen holds this profile open (its lock link exists while it runs).
fn in_use(profile: &Path) -> bool {
    fs::symlink_metadata(profile.join("lock")).is_ok()
}

/// The new prefs.js text with every default that the profile does not set
/// yet and that was not put there before. `None` when nothing changes.
pub fn with_defaults(prefs: &str, applied: &str, defaults: &[(String, String)]) -> Option<(String, String)> {
    let done: Vec<&str> = applied.lines().map(str::trim).collect();
    let explicit: std::collections::BTreeSet<&str> = prefs.lines().filter_map(|line| {
        let rest = line.trim_start().strip_prefix("user_pref")?.trim_start().strip_prefix('(')?.trim_start().strip_prefix('"')?;
        let (name, after) = rest.split_once('"')?;
        after.trim_start().starts_with(',').then_some(name)
    }).collect();
    let mut prefs = prefs.to_string();
    let mut applied = applied.to_string();
    let mut changed = false;
    for (name, value) in defaults {
        if done.contains(&name.as_str()) {
            continue;
        }
        if !explicit.contains(name.as_str()) {
            if !prefs.is_empty() && !prefs.ends_with('\n') {
                prefs.push('\n');
            }
            prefs.push_str(&format!("user_pref(\"{name}\", {value});\n"));
        }
        if !applied.is_empty() && !applied.ends_with('\n') {
            applied.push('\n');
        }
        applied.push_str(name);
        applied.push('\n');
        changed = true;
    }
    changed.then_some((prefs, applied))
}

/// Write Discovery's Zen settings into every profile of this account that
/// Zen is not using right now. Runs at each sign-in, so a profile Zen made
/// for itself gets them too, and settings added by a later build arrive.
/// Anything the person set in Zen is left as it is. Returns how many
/// profiles were changed.
pub fn apply_defaults(home: &Path, defaults_js: &Path) -> usize {
    let Ok(text) = fs::read_to_string(defaults_js) else { return 0 };
    let defaults = parse_defaults(&text);
    let mut n = 0;
    for p in profiles(home) {
        if in_use(&p) {
            continue;
        }
        let (Some(prefs), Some(applied)) = (text_of(&p.join("prefs.js")), text_of(&p.join(APPLIED))) else { continue };
        if let Some((new_prefs, new_applied)) = with_defaults(&prefs, &applied, &defaults) {
            if util::write_atomic(&p.join("prefs.js"), new_prefs.as_bytes(), 0o644).is_ok() {
                let _ = util::write_atomic(&p.join(APPLIED), new_applied.as_bytes(), 0o644);
                n += 1;
            }
        }
    }
    n
}

/// Zen's accent colour as each look shipped it, oldest first: Northlight's
/// teal (5.101), Skyglass's blue (5.114), then Moonglass Selenite's
/// periwinkle (5.115), the palette's second colour.
pub const ACCENTS: [&str; 3] = ["#8de3d4", "#6fa8ff", "#b4c0ff"];

/// The looks' accents for Zen: Duskfall (5.120, the same periwinkle as
/// Selenite), then Moonglass's palettes, Selenite, Moonstone, Holo.
pub const PALETTE_ACCENTS: [(&str, &str); 4] = [("duskfall", "#b4c0ff"), ("selenite", "#b4c0ff"), ("moonstone", "#a9c4ff"), ("holo", "#c3b5ff")];

/// Moves Zen's accent colour to the current look's in every profile where it
/// is still exactly an earlier look's (set by `apply_defaults`), leaving a
/// colour the person chose alone. Returns false while a profile is open in
/// Zen and could not be looked at, so the caller can try again later.
pub fn follow_look_accent(home: &Path) -> bool {
    follow_accent(home, ACCENTS[ACCENTS.len() - 1])
}

/// Gives Zen the accent of a look (`duskfall`, or a Moonglass palette:
/// `selenite`, `moonstone` or `holo`) wherever its accent is still one DiscoveryOS set. False while Zen
/// has a profile open (it then keeps its colour until the next time).
pub fn follow_palette(home: &Path, palette: &str) -> bool {
    match PALETTE_ACCENTS.iter().find(|p| p.0 == palette) {
        Some(p) => follow_accent(home, p.1),
        None => true,
    }
}

fn follow_accent(home: &Path, to: &str) -> bool {
    let line = |c: &str| format!("user_pref(\"zen.theme.accent-color\", \"{c}\");");
    let new = line(to);
    let mut done = true;
    for p in profiles(home) {
        if in_use(&p) {
            done = false;
            continue;
        }
        let Some(prefs) = text_of(&p.join("prefs.js")) else { continue };
        let mut out = prefs.clone();
        for old in ACCENTS.iter().chain(PALETTE_ACCENTS.iter().map(|p| &p.1)) {
            if *old != to {
                out = out.replace(&line(old), &new);
            }
        }
        if out != prefs {
            let _ = util::write_atomic(&p.join("prefs.js"), out.as_bytes(), 0o644);
        }
    }
    done
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_accent_follows_the_look_unless_the_person_chose_one() {
        let home = std::env::temp_dir().join(format!("discovery-zen-accent-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let ours = home.join(".zen/a.default");
        let theirs = home.join(".zen/b.default");
        for (d, c) in [(&ours, "#8de3d4"), (&theirs, "#ff8800")] {
            fs::create_dir_all(d).unwrap();
            fs::write(d.join("prefs.js"), format!("user_pref(\"x\", 1);\nuser_pref(\"zen.theme.accent-color\", \"{c}\");\n")).unwrap();
        }
        assert!(follow_look_accent(&home));
        assert!(fs::read_to_string(ours.join("prefs.js")).unwrap().contains("\"#b4c0ff\""));
        assert!(fs::read_to_string(theirs.join("prefs.js")).unwrap().contains("\"#ff8800\""));
        // A palette picked later: ours follows, theirs stays.
        assert!(follow_palette(&home, "holo"));
        assert!(fs::read_to_string(ours.join("prefs.js")).unwrap().contains("\"#c3b5ff\""));
        assert!(fs::read_to_string(theirs.join("prefs.js")).unwrap().contains("\"#ff8800\""));
        // A profile open in Zen is left for later.
        std::os::unix::fs::symlink("x", theirs.join("lock")).unwrap();
        assert!(!follow_look_accent(&home));
        let js = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs").join(DEFAULTS_JS.trim_start_matches('/')));
        if let Ok(js) = js {
            assert!(js.contains(&format!("pref(\"zen.theme.accent-color\", \"{}\");", ACCENTS[ACCENTS.len() - 1])), "discovery.js has the current accent");
        }
        let _ = fs::remove_dir_all(&home);
    }
    use super::*;

    #[test]
    fn defaults_go_in_once_and_never_over_the_persons_own() {
        let d = parse_defaults("// c\npref(\"a.b\", true); // x\npref(\"c\", \"none\");\npref(\"n\", 30);\n");
        assert_eq!(d, vec![("a.b".into(), "true".into()), ("c".into(), "\"none\"".into()), ("n".into(), "30".into())]);
        let mine = "user_pref(\"c\", \"shift\");\n";
        let (prefs, applied) = with_defaults(mine, "", &d).unwrap();
        assert!(prefs.contains("user_pref(\"a.b\", true);") && prefs.contains("user_pref(\"n\", 30);"));
        assert!(prefs.contains("user_pref(\"c\", \"shift\");") && !prefs.contains("\"none\""), "the person's own value stays");
        assert_eq!(applied, "a.b\nc\nn\n");
        assert!(with_defaults(&prefs, &applied, &d).is_none(), "a second run changes nothing");
        // The person reset a.b in Zen, so it left prefs.js: it is not put back.
        assert!(with_defaults(mine, &applied, &d).is_none());
    }

    #[test]
    fn existing_preferences_with_whitespace_are_not_overridden() {
        let defaults = vec![("a".into(), "true".into()), ("b".into(), "true".into())];
        let original = "user_pref ( \"a\" , false);\n// user_pref(\"b\", false);\n";
        let (prefs, applied) = with_defaults(original, "", &defaults).unwrap();
        assert!(prefs.starts_with(original));
        assert!(!prefs.contains("user_pref(\"a\", true);"));
        assert!(prefs.contains("user_pref(\"b\", true);"));
        assert!(with_defaults("", &applied, &defaults).is_none());
    }

    #[test]
    fn a_profile_zen_has_open_is_left_alone() {
        let home = std::env::temp_dir().join(format!("zen-defaults-{}", std::process::id()));
        let p = home.join(".var/app/app.zen_browser.zen/config/zen/x.default-release");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("prefs.js"), "").unwrap();
        let js = home.join("d.js");
        fs::write(&js, "pref(\"a\", true);\n").unwrap();
        std::os::unix::fs::symlink("127.0.0.1:+1", p.join("lock")).unwrap();
        assert_eq!(apply_defaults(&home, &js), 0);
        fs::remove_file(p.join("lock")).unwrap();
        assert_eq!(apply_defaults(&home, &js), 1);
        assert!(fs::read_to_string(p.join("prefs.js")).unwrap().contains("user_pref(\"a\", true);"));
        assert_eq!(apply_defaults(&home, &js), 0);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        let home = std::env::temp_dir().join(format!("zen-unreadable-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let p = home.join(".zen/x.default");
        fs::create_dir_all(p.join("chrome")).unwrap();
        // The person's own files, saved in an older text encoding (not UTF-8).
        let css = b"/* caf\xe9 */\n#tabs { color: red }\n".to_vec();
        let prefs = b"user_pref(\"my.own\", \"caf\xe9\");\n".to_vec();
        fs::write(p.join("chrome/userChrome.css"), &css).unwrap();
        fs::write(p.join("prefs.js"), &prefs).unwrap();
        let js = home.join("d.js");
        fs::write(&js, "pref(\"a\", true);\n").unwrap();
        assert_eq!(set_short_menu(&home, true, BLOCK).unwrap(), 0);
        assert_eq!(fs::read(p.join("chrome/userChrome.css")).unwrap(), css);
        assert_eq!(apply_defaults(&home, &js), 0);
        assert_eq!(fs::read(p.join("prefs.js")).unwrap(), prefs);
        assert!(!p.join(APPLIED).exists());
        // A profile with no style sheet yet still gets one.
        fs::remove_file(p.join("chrome/userChrome.css")).unwrap();
        assert_eq!(set_short_menu(&home, true, BLOCK).unwrap(), 1);
        let _ = fs::remove_dir_all(&home);
    }

    const BLOCK: &str = "/* Discovery OS: shorter right-click menu (begin) */\n#x { display: none }\n/* Discovery OS: shorter right-click menu (end) */\n";

    #[test]
    fn the_block_goes_in_once_and_comes_out_clean() {
        let mine = "#tabs { color: red }\n";
        let on = with_block(mine, BLOCK);
        assert!(on.starts_with(mine) && on.ends_with(BLOCK));
        assert_eq!(with_block(&on, BLOCK), on, "adding twice changes nothing");
        assert_eq!(without_block(&on), mine);
        assert_eq!(without_block(&with_block("", BLOCK)), "");
        assert_eq!(without_block(mine), mine);
    }

    #[test]
    fn profiles_are_found_and_switched() {
        let home = std::env::temp_dir().join(format!("discovery-zen-{}", std::process::id()));
        let p = home.join(".var/app/app.zen_browser.zen/config/zen/abc.default");
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join("prefs.js"), "").unwrap();
        assert_eq!(profiles(&home), vec![p.clone()]);
        assert_eq!(set_short_menu(&home, true, BLOCK).unwrap(), 1);
        assert!(is_short(&p));
        assert_eq!(set_short_menu(&home, true, BLOCK).unwrap(), 0);
        assert_eq!(set_short_menu(&home, false, BLOCK).unwrap(), 1);
        assert!(!p.join("chrome/userChrome.css").exists());
        let _ = fs::remove_dir_all(&home);
    }
}
