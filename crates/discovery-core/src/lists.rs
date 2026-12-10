//! Arch's package lists from GitHub (build 5.71).
//!
//! Every update starts by fetching the package lists of its day: three files,
//! about 9 MB together. They come from Arch's dated archive, one far-away
//! server that has slow days (six minutes for those 9 MB on one laptop, every
//! try) and days it does not answer. A daily job in the DiscoveryOS
//! repository copies each day's lists to the `package-lists` branch
//! (tools/package-lists.sh), and updates take them from there: GitHub answers
//! quickly everywhere.
//!
//! Nothing else changes. The lists are the archive's own files, byte for
//! byte, so every package is the same version as before, and every package
//! file is still checked against Arch's signatures by the package manager.
//! A day that is not on GitHub (older than the job keeps, or the job has not
//! run yet), a file that does not match its checksum, GitHub not answering:
//! in each case the package manager fetches the lists from the archive as it
//! always did.

use crate::util::{self, Day};
use std::fs;
use std::path::Path;

/// Where the daily job publishes: `BASE/2026/12/07/core.db` and so on.
pub const BASE: &str = "https://raw.githubusercontent.com/myopic-menace/discoveryos/package-lists";
/// One line: `off`, to always use the archive.
pub const SWITCH_FILE: &str = "etc/discovery/package-lists";
/// The lists the job copies. A computer with any other package source
/// switched on takes its lists the old way.
pub const REPOS: &[&str] = &["core", "extra", "multilib"];

/// The address to ask, or None when switched off.
pub fn base(root: &Path) -> Option<String> {
    match std::env::var("DISCOVERY_LISTS") {
        Ok(v) if v.trim().is_empty() || v.trim() == "off" => return None,
        Ok(v) => return Some(v.trim().trim_end_matches('/').to_string()),
        Err(_) => {}
    }
    // Another package archive (a test, a private copy) has its own lists.
    if std::env::var_os("DISCOVERY_ARCHIVE").is_some() {
        return None;
    }
    let off = util::read_opt(&root.join(SWITCH_FILE)).map(|t| t.lines().any(|l| matches!(l.trim(), "off" | "no"))).unwrap_or(false);
    (!off).then(|| BASE.to_string())
}

fn curl(args: &[&str]) -> bool {
    let mut argv = vec!["curl", "-fsSL", "--connect-timeout", "10"];
    argv.extend_from_slice(args);
    util::run(&argv).map(|o| o.code == 0).unwrap_or(false)
}

/// Whether that day's lists are published. A quick question: a few seconds
/// at most, also when GitHub cannot be reached.
pub fn has(root: &Path, day: Day) -> bool {
    let Some(base) = base(root) else { return false };
    curl(&["--max-time", "10", "-o", "/dev/null", &format!("{base}/{}/SHA256SUMS", day.slash())])
}

/// The package sources switched on in a pacman.conf, in order.
pub fn repos_in(conf: &str) -> Vec<String> {
    conf.lines()
        .map(str::trim)
        .filter_map(|l| l.strip_prefix('[').and_then(|l| l.strip_suffix(']')))
        .filter(|name| *name != "options")
        .map(str::to_string)
        .collect()
}

/// The checksum listed for `name` in a SHA256SUMS text.
pub fn sum_for<'a>(sums: &'a str, name: &str) -> Option<&'a str> {
    sums.lines().find_map(|l| {
        let (sum, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then_some(sum)
    })
}

/// Put that day's lists into the system at `root`, where the package manager
/// keeps them. True only when every list this system uses is in place and
/// matches its checksum; then the package manager need not fetch any. On
/// false nothing was changed.
pub fn place(root: &Path, day: Day) -> bool {
    match try_place(root, day) {
        Ok(()) => {
            util::log(&format!("package lists for {} came from GitHub", day.dash()));
            true
        }
        Err(why) => {
            util::log(&format!("package lists: from the archive this time ({why})"));
            false
        }
    }
}

fn try_place(root: &Path, day: Day) -> Result<(), String> {
    let base = base(root).ok_or("switched off")?;
    let conf = fs::read_to_string(root.join("etc/pacman.conf")).map_err(|_| "pacman.conf could not be read")?;
    let repos = repos_in(&conf);
    if repos.is_empty() || repos.iter().any(|r| !REPOS.contains(&r.as_str())) {
        return Err("this computer has other package sources too".into());
    }
    let sync = root.join("usr/lib/discovery/pacman/sync");
    if !sync.is_dir() {
        return Err("no package list folder".into());
    }
    let tmp = sync.join(".discovery-lists");
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let result = (|| {
        let from = format!("{base}/{}", day.slash());
        let sums_file = tmp.join("SHA256SUMS");
        if !curl(&["--max-time", "20", "-o", util::path_str(&sums_file), &format!("{from}/SHA256SUMS")]) {
            return Err("that day is not on GitHub".to_string());
        }
        let sums = fs::read_to_string(&sums_file).map_err(|e| e.to_string())?;
        for r in &repos {
            let name = format!("{r}.db");
            let want = sum_for(&sums, &name).ok_or(format!("{name} is not listed"))?.to_string();
            let file = tmp.join(&name);
            // Slower than 50 kB/s for 20 seconds is no better than the archive.
            if !curl(&["--max-time", "120", "--speed-limit", "50000", "--speed-time", "20", "-o", util::path_str(&file), &format!("{from}/{name}")]) {
                return Err(format!("{name} did not arrive"));
            }
            let got = util::run(&["sha256sum", util::path_str(&file)]).map(|o| o.out).unwrap_or_default();
            if got.split_whitespace().next() != Some(want.as_str()) {
                return Err(format!("{name} does not match its checksum"));
            }
        }
        // All there and checked: only now do they take the old lists' place.
        for r in &repos {
            let name = format!("{r}.db");
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(tmp.join(&name), fs::Permissions::from_mode(0o644));
            fs::rename(tmp.join(&name), sync.join(&name)).map_err(|e| e.to_string())?;
        }
        Ok(())
    })();
    let _ = fs::remove_dir_all(&tmp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_sources_are_read_from_the_settings() {
        let conf = "[options]\nHoldPkg = pacman\n#[testing]\n[core]\nInclude = /etc/pacman.d/mirrorlist\n [extra] \nInclude = x\n[multilib]\n";
        assert_eq!(repos_in(conf), vec!["core", "extra", "multilib"]);
        assert!(repos_in("[options]\n").is_empty());
    }

    #[test]
    fn checksums_are_found_by_file_name() {
        let a = "a".repeat(64);
        let sums = format!("{a}  core.db\n{}  extra.db\nshort  multilib.db\n", "b".repeat(64));
        assert_eq!(sum_for(&sums, "core.db"), Some(a.as_str()));
        assert_eq!(sum_for(&sums, "multilib.db"), None);
        assert_eq!(sum_for(&sums, "other.db"), None);
    }

    #[test]
    fn lists_come_only_when_whole_and_checked() {
        let t = std::env::temp_dir().join(format!("discovery-lists-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        let (root, web) = (t.join("root"), t.join("web"));
        let sync = root.join("usr/lib/discovery/pacman/sync");
        fs::create_dir_all(&sync).unwrap();
        fs::create_dir_all(root.join("etc")).unwrap();
        fs::write(root.join("etc/pacman.conf"), "[options]\n[core]\n[extra]\n[multilib]\n").unwrap();
        for r in REPOS {
            fs::write(sync.join(format!("{r}.db")), "old").unwrap();
        }
        let day = Day { y: 2026, m: 12, d: 7 };
        let dir = web.join("2026/12/07");
        fs::create_dir_all(&dir).unwrap();
        let mut sums = String::new();
        for r in REPOS {
            let f = dir.join(format!("{r}.db"));
            fs::write(&f, format!("new {r}")).unwrap();
            let out = util::run(&["sha256sum", util::path_str(&f)]).unwrap().out;
            sums.push_str(&format!("{}  {r}.db\n", out.split_whitespace().next().unwrap()));
        }
        fs::write(dir.join("SHA256SUMS"), &sums).unwrap();
        std::env::set_var("DISCOVERY_LISTS", format!("file://{}", web.display()));
        let read = |r: &str| fs::read_to_string(sync.join(format!("{r}.db"))).unwrap();

        assert!(has(&root, day) && !has(&root, Day { y: 2026, m: 12, d: 8 }));
        // A day that is not published: nothing changes.
        assert!(!place(&root, Day { y: 2026, m: 12, d: 8 }));
        assert_eq!(read("core"), "old");
        // One file damaged on the way: none of the three is swapped in.
        fs::write(dir.join("multilib.db"), "damaged").unwrap();
        assert!(!place(&root, day));
        assert_eq!((read("core"), read("multilib")), ("old".to_string(), "old".to_string()));
        fs::write(dir.join("multilib.db"), "new multilib").unwrap();
        // Another package source switched on: the old way.
        fs::write(root.join("etc/pacman.conf"), "[options]\n[core]\n[extra]\n[multilib]\n[chaotic-aur]\n").unwrap();
        assert!(!place(&root, day));
        fs::write(root.join("etc/pacman.conf"), "[options]\n[core]\n[extra]\n").unwrap();
        assert!(place(&root, day));
        assert_eq!((read("core"), read("extra"), read("multilib")), ("new core".to_string(), "new extra".to_string(), "old".to_string()));
        assert!(!sync.join(".discovery-lists").exists());
        std::env::set_var("DISCOVERY_LISTS", "off");
        assert!(!has(&root, day) && !place(&root, day));
        std::env::remove_var("DISCOVERY_LISTS");
        let _ = fs::remove_dir_all(&t);
    }
}
