//! Which build of DiscoveryOS this is, and what changed in it and in every
//! build before it (the change log Ground Control and 'discovery about' show).

use serde::Deserialize;
use std::path::{Path, PathBuf};

const BUILT_IN: &str = include_str!("../../../data/release.json");
const FILE: &str = "/usr/share/discovery/release.json";

/// One build in the change log.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct Build {
    /// The full build number: "3", "3.1", "3.2", "4".
    pub version: String,
    /// The day it was made ("2026-12-03"), when known.
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub changes: Vec<String>,
    /// Notes from Arch's news (their links) that this build takes care of
    /// itself, so an update is not held for them (news.rs).
    #[serde(default)]
    pub news: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Release {
    /// The full build number of this system.
    pub version: String,
    /// The day the ISO or upgrade was built, added by the build ("2026.12.03").
    #[serde(default)]
    pub built: String,
    /// Build 3 and its point releases kept only this list (what is new in this build).
    #[serde(default)]
    changes: Vec<String>,
    /// Every build, newest first.
    #[serde(default)]
    pub history: Vec<Build>,
}

impl Release {
    pub fn load() -> Release {
        std::fs::read_to_string(FILE).ok().and_then(|t| Self::parse(&t)).unwrap_or_else(|| Self::parse(BUILT_IN).unwrap_or_default())
    }

    pub fn parse(text: &str) -> Option<Release> {
        let mut r: Release = serde_json::from_str(text).ok()?;
        if r.history.is_empty() && !r.changes.is_empty() {
            r.history.push(Build { version: r.version.clone(), date: String::new(), changes: std::mem::take(&mut r.changes), news: Vec::new() });
        }
        Some(r)
    }

    /// "4 (built 2026.12.04)"
    pub fn title(&self) -> String {
        if self.built.is_empty() { self.version.clone() } else { format!("{} (built {})", self.version, self.built) }
    }

    /// What is new in this build.
    pub fn changes(&self) -> &[String] {
        self.history.iter().find(|b| b.version == self.version).or(self.history.first()).map(|b| b.changes.as_slice()).unwrap_or(&[])
    }

    /// Builds before this one, newest first.
    pub fn earlier(&self) -> impl Iterator<Item = &Build> {
        let me = self.version.clone();
        self.history.iter().filter(move |b| b.version != me)
    }
}

/// The configured Downloads folder, even when it has not been created yet.
pub(crate) fn configured_downloads(home: &Path) -> Option<PathBuf> {
    let conf = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home.join(".config"));
    let text = std::fs::read_to_string(conf.join("user-dirs.dirs")).ok()?;
    named_downloads(&text, home)
}

/// Where a downloaded upgrade is looked for: the Downloads folder as the
/// desktop names it (it can be renamed or translated), ~/Downloads and home.
pub fn download_dirs(home: &Path) -> Vec<PathBuf> {
    let xdg = configured_downloads(home).filter(|p| p.is_dir() && p != home);
    let mut dirs: Vec<PathBuf> = xdg.into_iter().collect();
    for d in [home.join("Downloads"), home.to_path_buf()] {
        if !dirs.contains(&d) {
            dirs.push(d);
        }
    }
    dirs
}

/// The Downloads folder named in the desktop's `user-dirs.dirs`: the line
/// `XDG_DOWNLOAD_DIR="$HOME/Téléchargements"`. Read here, the way the
/// `xdg-user-dir` script reads it, so no program is started for it.
pub fn named_downloads(user_dirs: &str, home: &Path) -> Option<PathBuf> {
    let value = user_dirs.lines().rev().find_map(|l| l.trim().strip_prefix("XDG_DOWNLOAD_DIR=")).map(|v| v.trim().trim_matches('"').replace("\\\"", "\""))?;
    let path = match value.as_str() {
        "$HOME" => home.to_owned(),
        v if v.starts_with("$HOME/") => home.join(v[6..].trim_start_matches('/')),
        v => PathBuf::from(v),
    };
    path.is_absolute().then_some(path)
}

/// The build number in an upgrade's file name: "discovery-upgrade-build5.14.tar.gz" gives "5.14".
/// A browser's half-finished download (".part", ".crdownload") gives nothing.
pub fn upgrade_file_version(name: &str) -> Option<String> {
    let rest = name.strip_prefix("discovery-upgrade-")?;
    let rest = rest.strip_suffix(".tar.gz").or_else(|| rest.strip_suffix(".tar"))?;
    let v = rest.strip_prefix("build").unwrap_or(rest);
    let v = v.split(|c: char| !(c.is_ascii_digit() || c == '.')).next().unwrap_or("").trim_matches('.');
    (!v.is_empty()).then(|| v.to_string())
}

/// True when build `a` is newer than build `b` ("5.14" after "5.9", "6" after "5.13").
pub fn newer(a: &str, b: &str) -> bool {
    let nums = |s: &str| s.split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    nums(a) > nums(b)
}

/// A downloaded upgrade newer than build `current`, the newest one if there
/// are several: its place and its build number. Checked by Ground Control's
/// Check for updates, so a build downloaded from the project is offered there.
pub fn upgrade_waiting(home: &Path, current: &str) -> Option<(PathBuf, String)> {
    let mut best: Option<(PathBuf, String)> = None;
    for d in download_dirs(home) {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(v) = upgrade_file_version(&name) else { continue };
            if !e.metadata().map(|m| m.is_file()).unwrap_or(false) || !newer(&v, current) {
                continue;
            }
            if best.as_ref().map(|(_, b)| newer(&v, b)).unwrap_or(true) {
                best = Some((e.path(), v));
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_downloads_folder_is_read_from_the_desktops_own_file() {
        let home = Path::new("/home/sam");
        let file = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Desktop\"\nXDG_DOWNLOAD_DIR=\"$HOME/T\u{e9}l\u{e9}chargements\"\n";
        assert_eq!(named_downloads(file, home), Some(PathBuf::from("/home/sam/T\u{e9}l\u{e9}chargements")));
        assert_eq!(named_downloads("XDG_DOWNLOAD_DIR=\"/data/dl\"\n", home), Some(PathBuf::from("/data/dl")));
        assert_eq!(named_downloads("XDG_DOWNLOAD_DIR=\"$HOME/\"\n", home), Some(home.to_path_buf()), "home itself, which the caller leaves out");
        assert_eq!(named_downloads("XDG_DOWNLOAD_DIR=\"relative\"\n", home), None);
        assert_eq!(named_downloads("XDG_MUSIC_DIR=\"$HOME/Music\"\n", home), None);
    }

    #[test]
    fn built_in_release_reads() {
        let r = Release::parse(BUILT_IN).unwrap();
        assert!(!r.version.is_empty() && !r.changes().is_empty());
        assert_eq!(r.history.first().map(|b| b.version.as_str()), Some(r.version.as_str()), "the newest build comes first");
        // Point releases are told apart.
        for v in ["3", "3.1", "3.2"] {
            assert!(r.history.iter().any(|b| b.version == v), "build {v} is in the change log");
        }
        assert!(r.earlier().all(|b| b.version != r.version));
    }

    #[test]
    fn title_has_the_day() {
        let r = Release { version: "3.2".into(), built: "2026.12.03".into(), ..Default::default() };
        assert_eq!(r.title(), "3.2 (built 2026.12.03)");
    }

    #[test]
    fn build_three_file_still_reads() {
        let old = r#"{"version": "3", "built": "2026.12.02", "changes": ["a", "b"]}"#;
        let r = Release::parse(old).unwrap();
        assert_eq!(r.changes(), ["a", "b"]);
        assert_eq!(r.earlier().count(), 0);
    }

    #[test]
    fn upgrade_names_and_order() {
        assert_eq!(upgrade_file_version("discovery-upgrade-build5.14.tar.gz").as_deref(), Some("5.14"));
        assert_eq!(upgrade_file_version("discovery-upgrade-build5.14 (1).tar.gz").as_deref(), Some("5.14"));
        assert_eq!(upgrade_file_version("discovery-upgrade-build6.tar").as_deref(), Some("6"));
        assert_eq!(upgrade_file_version("discovery-upgrade-build5.14.tar.gz.part"), None);
        assert_eq!(upgrade_file_version("other.tar.gz"), None);
        assert!(newer("5.14", "5.9") && newer("6", "5.13") && newer("5.13.1", "5.13"));
        assert!(!newer("5.13", "5.13") && !newer("5.12", "5.13"));
    }

    #[test]
    fn finds_the_newest_newer_upgrade() {
        let home = std::env::temp_dir().join(format!("disc-upg-{}", std::process::id()));
        let dl = home.join("Downloads");
        std::fs::create_dir_all(&dl).unwrap();
        for n in ["discovery-upgrade-build5.12.tar.gz", "discovery-upgrade-build5.14.tar.gz", "discovery-upgrade-build5.15.tar.gz.part"] {
            std::fs::write(dl.join(n), b"x").unwrap();
        }
        let (p, v) = upgrade_waiting(&home, "5.13").unwrap();
        assert_eq!(v, "5.14");
        assert!(p.ends_with("discovery-upgrade-build5.14.tar.gz"));
        assert!(upgrade_waiting(&home, "5.14").is_none());
        let _ = std::fs::remove_dir_all(&home);
    }
}
