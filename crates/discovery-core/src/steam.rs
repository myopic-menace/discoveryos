//! Steam's own tools (build 5.58): Proton and the Steam Linux Runtime.
//!
//! Every game needs one of them, native ones included. A Steam library
//! carried over from another system (a second drive kept by the installer)
//! can hold copies that this Steam no longer reads: its log then says
//! `Tool 1493710 "Proton Experimental" unsupported version 0.` and every
//! game ends with "Compatibility tool failed". Steam doesn't fetch them
//! again by itself and checking the files doesn't help either.
//!
//! The cure is to take those copies away while Steam is closed, so it
//! downloads fresh ones at the next game. Discovery does that by itself
//! (discovery-steam-tools.service, at sign-in and when Steam's log is
//! closed), only for the tools Steam's own log names, and moves them to
//! `old-steam-tools` in the same library instead of deleting them. Once
//! Steam has a working copy again, the old one is removed.

use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Where the copies that were set aside go, in each library.
pub const ASIDE: &str = "old-steam-tools";

/// Steam's folder in a home.
pub fn steam_dir(home: &Path) -> PathBuf {
    home.join(".local/share/Steam")
}

/// Up to which line of Steam's log its complaints were seen to.
fn seen_file(home: &Path) -> PathBuf {
    crate::crash::state_dir(home).join("steam-tools-seen")
}

/// When a line was written ("[2026-12-10 08:16:06] ..."), as it stands there.
fn written(line: &str) -> Option<&str> {
    line.strip_prefix('[')?.split_once(']').map(|x| x.0).filter(|t| t.len() == 19 && t.starts_with(|c: char| c.is_ascii_digit()))
}

/// The tools Steam cannot use now. A complaint that was seen to before is
/// about the copy that went aside then, not about the fresh one that Steam
/// fetched since: its line can stay in the log for a long time, and each time
/// the fresh copy would go aside too, for Steam to fetch it once more.
pub fn broken_now(home: &Path) -> Vec<u32> {
    let log = log_of(home);
    let seen = util::read_opt(&seen_file(home)).unwrap_or_default();
    // Written with a clock that was ahead: it says nothing.
    let now = util::fmt_time(util::now_unix(), "%Y-%m-%d %H:%M:%S", true);
    let seen = Some(seen.trim()).filter(|s| *s <= now.as_str()).unwrap_or_default();
    let fresh: Vec<&str> = log.lines().filter(|l| written(l).is_none_or(|t| t > seen)).collect();
    broken_tools(&fresh.join("\n"))
}

fn log_of(home: &Path) -> String {
    fs::read(steam_dir(home).join("logs/console_log.txt")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default()
}

/// The ids of the tools Steam's log says it could not use.
pub fn broken_tools(log: &str) -> Vec<u32> {
    let mut ids: Vec<u32> = log
        .lines()
        .filter(|l| l.contains("unsupported version"))
        .filter_map(|l| {
            let rest = &l[l.find("Tool ")? + 5..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse().ok()
        })
        .collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// The value of `"key" "value"` in one of Steam's text files (the first one).
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let want = format!("\"{key}\"");
    text.lines().find_map(|l| {
        let l = l.trim();
        let rest = l.strip_prefix(&want)?.trim();
        rest.strip_prefix('"')?.strip_suffix('"')
    })
}

/// Every library Steam knows (libraryfolders.vdf), its own folder first.
pub fn libraries(steam: &Path) -> Vec<PathBuf> {
    let mut out = vec![steam.to_path_buf()];
    if let Ok(t) = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
        for l in t.lines() {
            let l = l.trim();
            if let Some(p) = l.strip_prefix("\"path\"").map(str::trim).and_then(|r| r.strip_prefix('"')?.strip_suffix('"')) {
                let p = PathBuf::from(p.replace("\\\\", "\\"));
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
    }
    out
}

fn manifest(lib: &Path, id: u32) -> PathBuf {
    lib.join("steamapps").join(format!("appmanifest_{id}.acf"))
}

/// Only Steam's tools are ever touched, never a game.
fn is_tool_dir(dir: &str) -> bool {
    !dir.is_empty() && !dir.contains('/') && (dir.starts_with("Proton") || dir.starts_with("SteamLinuxRuntime"))
}

/// Move the named tools' copies aside, in every library. Returns their names.
pub fn set_aside(libs: &[PathBuf], ids: &[u32]) -> Result<Vec<String>> {
    let mut moved = Vec::new();
    for lib in libs {
        for &id in ids {
            let m = manifest(lib, id);
            let Ok(text) = fs::read_to_string(&m) else { continue };
            let Some(dir) = value(&text, "installdir").filter(|d| is_tool_dir(d)) else { continue };
            let aside = lib.join(ASIDE);
            fs::create_dir_all(&aside)?;
            let folder = lib.join("steamapps/common").join(dir);
            if folder.exists() {
                let to = aside.join(dir);
                if to.exists() {
                    fs::remove_dir_all(&to)?;
                }
                fs::rename(&folder, &to)?;
            }
            fs::rename(&m, aside.join(m.file_name().unwrap()))?;
            moved.push(value(&text, "name").unwrap_or(dir).to_string());
        }
    }
    Ok(moved)
}

/// Fully installed, by Steam's own record ("StateFlags" "4").
fn installed(lib: &Path, id: u32) -> bool {
    let Ok(t) = fs::read_to_string(manifest(lib, id)) else { return false };
    value(&t, "StateFlags") == Some("4")
        && value(&t, "installdir").filter(|d| is_tool_dir(d))
            .is_some_and(|d| lib.join("steamapps/common").join(d).is_dir())
}

/// Remove copies set aside earlier once Steam has a working one again
/// (installed, and not named in its log). Returns how many went.
pub fn drop_replaced(libs: &[PathBuf], still_broken: &[u32]) -> usize {
    let mut gone = 0;
    for lib in libs {
        let aside = lib.join(ASIDE);
        let Ok(rd) = fs::read_dir(&aside) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(id) = name.strip_prefix("appmanifest_").and_then(|n| n.strip_suffix(".acf")).and_then(|n| n.parse::<u32>().ok()) else { continue };
            if still_broken.contains(&id) || !libs.iter().any(|l| installed(l, id)) {
                continue;
            }
            if let Some(dir) = fs::read_to_string(e.path()).ok().as_deref().and_then(|t| value(t, "installdir")).filter(|d| is_tool_dir(d)) {
                match fs::remove_dir_all(aside.join(dir)) {
                    Ok(()) => {},
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
                    Err(e) => {
                        crate::util::log(&format!("Steam: could not remove old tool {dir}: {e}"));
                        continue;
                    }
                }
            }
            if fs::remove_file(e.path()).is_ok() {
                gone += 1;
            }
        }
        // Empty now: take the folder away too.
        let _ = fs::remove_dir(&aside);
    }
    gone
}

/// Steam is open for this account (its client is a process named "steam").
pub fn running(uid: u32) -> bool {
    let Ok(rd) = fs::read_dir("/proc") else { return false };
    rd.flatten().any(|e| {
        let p = e.path();
        fs::read_to_string(p.join("comm")).map(|c| c.trim() == "steam").unwrap_or(false)
            && fs::read_to_string(p.join("status"))
                .ok()
                .and_then(|s| s.lines().find(|l| l.starts_with("Uid:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|u| u.parse::<u32>().ok()))
                == Some(uid)
    })
}

/// What happened in one tidy: the tools set aside, and old copies removed.
#[derive(Debug, Default, PartialEq)]
pub struct Tidy {
    pub set_aside: Vec<String>,
    pub removed: usize,
}

/// The whole job for one home, with Steam closed.
pub fn tidy(home: &Path) -> Result<Tidy> {
    let steam = steam_dir(home);
    let broken = broken_now(home);
    let libs = libraries(&steam);
    let set_aside = if broken.is_empty() { Vec::new() } else { set_aside(&libs, &broken)? };
    if let Some(last) = log_of(home).lines().filter(|l| !broken_tools(l).is_empty()).filter_map(written).max().filter(|_| !broken.is_empty()) {
        let f = seen_file(home);
        if let Some(d) = f.parent() {
            fs::create_dir_all(d)?;
        }
        util::write_atomic(&f, last.as_bytes(), 0o644)?;
    }
    let removed = drop_replaced(&libs, &broken);
    Ok(Tidy { set_aside, removed })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "[2026-12-10 08:16:06] ../clientdll/compatmanager.cpp (1514) : Assertion Failed: Tool 1628350 \"Steam Linux Runtime 3.0\" unsupported version 0.\n\
[2026-12-10 08:16:32] ../clientdll/compatmanager.cpp (1514) : Assertion Failed: Tool 1493710 \"Proton Experimental\" unsupported version 0.\n\
[2026-12-10 08:16:34] ../clientdll/compatmanager.cpp (1514) : Assertion Failed: Tool 1493710 \"Proton Experimental\" unsupported version 0.\n\
[2026-12-10 08:15:26] GameAction [AppID 1942280, ActionID 1] : LaunchApp failed with AppError_28\n";

    #[test]
    fn the_log_names_the_broken_tools() {
        assert_eq!(broken_tools(LOG), vec![1493710, 1628350]);
        assert!(broken_tools("Loaded manifest for tool 2180100.\n").is_empty());
    }

    fn acf(id: u32, name: &str, dir: &str) -> String {
        format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"{id}\"\n\t\"name\"\t\t\"{name}\"\n\t\"StateFlags\"\t\t\"4\"\n\t\"installdir\"\t\t\"{dir}\"\n}}\n")
    }

    #[test]
    fn broken_tools_go_aside_and_games_stay() {
        let t = std::env::temp_dir().join(format!("disc-steam-tools-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let home = t.join("home");
        let steam = steam_dir(&home);
        let lib = t.join("drive/Games/Steam Library");
        fs::create_dir_all(steam.join("steamapps")).unwrap();
        fs::create_dir_all(steam.join("logs")).unwrap();
        fs::create_dir_all(lib.join("steamapps/common/Proton - Experimental/files")).unwrap();
        fs::create_dir_all(lib.join("steamapps/common/SteamLinuxRuntime_sniper")).unwrap();
        fs::create_dir_all(lib.join("steamapps/common/Brotato")).unwrap();
        fs::write(steam.join("steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", steam.display(), lib.display())).unwrap();
        fs::write(manifest(&lib, 1493710), acf(1493710, "Proton Experimental", "Proton - Experimental")).unwrap();
        fs::write(manifest(&lib, 1628350), acf(1628350, "Steam Linux Runtime 3.0 (sniper)", "SteamLinuxRuntime_sniper")).unwrap();
        // A game named in the log by mistake is never touched.
        fs::write(manifest(&lib, 1942280), acf(1942280, "Brotato", "Brotato")).unwrap();
        fs::write(steam.join("logs/console_log.txt"), format!("{LOG}Assertion Failed: Tool 1942280 \"x\" unsupported version 0.\n")).unwrap();

        assert_eq!(libraries(&steam), vec![steam.clone(), lib.clone()]);
        let r = tidy(&home).unwrap();
        assert_eq!(r.set_aside, vec!["Proton Experimental".to_string(), "Steam Linux Runtime 3.0 (sniper)".to_string()]);
        assert!(lib.join("old-steam-tools/Proton - Experimental/files").is_dir());
        assert!(lib.join("old-steam-tools/appmanifest_1493710.acf").is_file());
        assert!(!manifest(&lib, 1493710).exists());
        assert!(lib.join("steamapps/common/Brotato").is_dir() && manifest(&lib, 1942280).exists());

        // Again with the same log: nothing left to move, nothing removed yet.
        assert_eq!(tidy(&home).unwrap(), Tidy::default());

        // Steam started over (a new log) and fetched Proton into its own folder.
        fs::write(steam.join("logs/console_log.txt"), "all fine\n").unwrap();
        fs::write(manifest(&steam, 1493710), acf(1493710, "Proton Experimental", "Proton - Experimental")).unwrap();
        // A manifest can survive moving or disconnecting the library, but
        // that alone does not establish a working replacement.
        assert_eq!(tidy(&home).unwrap().removed, 0);
        assert!(lib.join("old-steam-tools/Proton - Experimental").is_dir());
        fs::create_dir_all(steam.join("steamapps/common/Proton - Experimental")).unwrap();
        let r = tidy(&home).unwrap();
        assert_eq!(r.removed, 1);
        assert!(!lib.join("old-steam-tools/Proton - Experimental").exists());
        assert!(lib.join("old-steam-tools/appmanifest_1628350.acf").exists());
        // Steam goes on in the same log, with the old lines still in it: the
        // fresh copy stays. Only a new complaint counts.
        let log = steam.join("logs/console_log.txt");
        fs::write(&log, LOG).unwrap();
        assert!(broken_now(&home).is_empty());
        assert!(tidy(&home).unwrap().set_aside.is_empty());
        assert!(steam.join("steamapps/common/Proton - Experimental").is_dir());
        fs::write(&log, format!("{LOG}[2026-12-11 09:00:00] x : Tool 1493710 \"Proton Experimental\" unsupported version 0.\n")).unwrap();
        assert_eq!(tidy(&home).unwrap().set_aside, vec!["Proton Experimental".to_string()]);
        let _ = fs::remove_dir_all(&t);
    }
}
