//! New DiscoveryOS builds from GitHub Releases ('discovery upgrade' and
//! Ground Control's Updates page).
//!
//! A release is trusted only when its SHA256SUMS carries a signature made
//! with the owner's key, which never leaves the owner's computer. The public
//! half ships at PUBKEY_FILE. The upgrade file is then checked against
//! SHA256SUMS before anything is unpacked. Drafts (built by GitHub but not yet
//! signed) are never offered: GitHub's "latest release" skips them.

use crate::release::newer;
use crate::util::{self, Result};
use std::path::Path;

/// The public repository releases come from.
pub const REPO: &str = "myopic-menace/discoveryos";
/// The public half of the signing key.
pub const PUBKEY_FILE: &str = "/usr/share/discovery/discovery-os.pub";

/// The newest published release.
#[derive(Debug, Clone, PartialEq)]
pub struct Latest {
    /// "5.37"
    pub version: String,
    /// Its release page, for people.
    pub page: String,
    /// "discovery-upgrade-build5.37.tar.gz"
    pub upgrade_name: String,
    pub upgrade_url: String,
    /// Bytes, for "about 40 MB".
    pub upgrade_size: u64,
    pub sums_url: String,
    /// Empty when the release has no signature (then it is refused).
    pub sig_url: String,
}

impl Latest {
    pub fn size_mb(&self) -> u64 {
        (self.upgrade_size + 999_999) / 1_000_000
    }
}

fn api_url() -> String {
    std::env::var("DISCOVERY_RELEASES_URL").unwrap_or_else(|_| format!("https://api.github.com/repos/{REPO}/releases/latest"))
}

/// Read GitHub's answer for the latest release.
pub fn parse_latest(json: &str) -> Result<Latest> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "GitHub's answer could not be read")?;
    let tag = v["tag_name"].as_str().ok_or("GitHub has no DiscoveryOS release yet")?;
    let version = tag.trim_start_matches('v').to_string();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
        crate::bail!("the newest release on GitHub ({tag}) is not a DiscoveryOS build number");
    }
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let find = |name: &str| assets.iter().find(|a| a["name"].as_str() == Some(name)).cloned();
    let upgrade_name = format!("discovery-upgrade-build{version}.tar.gz");
    let up = find(&upgrade_name).ok_or_else(|| format!("DiscoveryOS {version} on GitHub has no upgrade file"))?;
    let sums = find("SHA256SUMS").ok_or_else(|| format!("DiscoveryOS {version} on GitHub has no SHA256SUMS"))?;
    let url = |a: &serde_json::Value| a["browser_download_url"].as_str().unwrap_or("").to_string();
    Ok(Latest {
        page: v["html_url"].as_str().unwrap_or("").to_string(),
        upgrade_url: url(&up),
        upgrade_size: up["size"].as_u64().unwrap_or(0),
        sums_url: url(&sums),
        sig_url: find("SHA256SUMS.minisig").map(|a| url(&a)).unwrap_or_default(),
        upgrade_name,
        version,
    })
}

/// Ask GitHub for the newest published release.
pub fn latest() -> Result<Latest> {
    let o = util::run(&["curl", "-fsSL", "--max-time", "20", "--retry", "2", "-H", "Accept: application/vnd.github+json", &api_url()])
        .map_err(|_| "curl is missing, so GitHub could not be asked")?;
    if o.code != 0 {
        if o.err.contains("404") {
            crate::bail!("GitHub has no DiscoveryOS release yet");
        }
        crate::bail!("GitHub could not be reached (no internet connection?)");
    }
    parse_latest(&o.out)
}

/// The newest release when it is newer than build `current`. Errors are
/// dropped: for Ground Control, which then simply offers nothing.
pub fn newer_than(current: &str) -> Option<Latest> {
    latest().ok().filter(|l| newer(&l.version, current))
}

/// Check that `sums` was signed with the DiscoveryOS key for build `version`.
pub fn verify(sums: &[u8], sig: &str, pubkey: &str, version: &str) -> Result<()> {
    use minisign_verify::{PublicKey, Signature};
    let pk = PublicKey::decode(pubkey.trim()).map_err(|_| "this computer's DiscoveryOS key is damaged; an upgrade from a downloaded file brings it back")?;
    let s = Signature::decode(sig.trim()).map_err(|_| "its signature is damaged or missing")?;
    pk.verify(sums, &s, true).map_err(|_| "it is not signed with the DiscoveryOS key")?;
    // The signature names its build, so an older signed list cannot stand in for a newer one.
    if s.trusted_comment().trim() != format!("DiscoveryOS {version}") {
        crate::bail!("its signature is for another build ({})", s.trusted_comment().trim());
    }
    Ok(())
}

/// The checksum SHA256SUMS lists for `name`.
pub fn sum_for(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (sum, file) = l.split_once(char::is_whitespace)?;
        (file.trim().trim_start_matches('*') == name && sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit())).then(|| sum.to_ascii_lowercase())
    })
}

fn fetch(url: &str, dest: &Path, progress: bool) -> Result<()> {
    let d = util::path_str(dest);
    let ok = if progress {
        fetch_carrying_on(url, dest)?
    } else {
        util::run(&["curl", "-fsSL", "--retry", "3", "--max-time", "60", "-o", d, url])?.code == 0
    };
    if !ok {
        crate::bail!("the download from GitHub stopped (internet connection?). Nothing was changed; try again");
    }
    Ok(())
}

/// The big download (5.50). A connection that drops half-way (a phone
/// hotspot, a train) carries on from where it stopped instead of failing the
/// upgrade; one that stalls for a minute is dropped and taken up again the
/// same way.
fn fetch_carrying_on(url: &str, dest: &Path) -> Result<bool> {
    let d = util::path_str(dest);
    let code = util::download_carrying_on(dest, 2, true, || {
        util::run_tty(&["curl", "-fL", "-C", "-", "--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "60", "--progress-bar", "-o", d, url], &[])
    })?;
    Ok(code == 0)
}

/// The big download behind the progress screen: curl says nothing, and the
/// bar follows the file as it grows, with how fast it is coming. Carries on
/// after a dropped connection exactly as `fetch_carrying_on` does.
fn fetch_watched(url: &str, dest: &Path, total: u64) -> Result<()> {
    use std::process::{Command, Stdio};
    let d = util::path_str(dest);
    let code = util::download_carrying_on(dest, 2, true, || {
        let mut child = Command::new("curl")
            .args(["-fsSL", "-C", "-", "--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "60", "-o", d, url])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let size = || std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
        let (mut mark, mut at_mark, mut speed) = (std::time::Instant::now(), size(), String::new());
        loop {
            if let Some(st) = child.try_wait()? {
                return Ok(st.code().unwrap_or(-1));
            }
            let have = size();
            if mark.elapsed().as_millis() >= 900 {
                let per_sec = (have.saturating_sub(at_mark)) as f64 / mark.elapsed().as_secs_f64();
                speed = format!(", {:.1} MB a second", per_sec / 1_000_000.0);
                (mark, at_mark) = (std::time::Instant::now(), have);
            }
            let frac = if total > 0 { have as f64 / total as f64 } else { 0.0 };
            crate::progress::within(frac, &format!("{} of {}{speed}", crate::progress::mb(have.min(total.max(have))), crate::progress::mb(total.max(have))));
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    })?;
    if code != 0 {
        crate::bail!("the download from GitHub stopped (internet connection?). Nothing was changed; try again");
    }
    crate::progress::within(1.0, "");
    Ok(())
}

/// Download release `l` into folder `work`, check its signature and
/// checksum, and give the place of the checked upgrade file.
pub fn download_checked(l: &Latest, work: &Path) -> Result<std::path::PathBuf> {
    // Test builds only: a stand-in key for the rehearsal in tests/online-upgrade.sh.
    #[cfg(debug_assertions)]
    let key_file = std::env::var("DISCOVERY_TEST_PUBKEY").unwrap_or_else(|_| PUBKEY_FILE.to_string());
    #[cfg(not(debug_assertions))]
    let key_file = PUBKEY_FILE.to_string();
    let pubkey = std::fs::read_to_string(&key_file).map_err(|_| {
        "this computer has no DiscoveryOS signing key yet, so it cannot check builds from GitHub. Download the upgrade file instead and run discovery upgrade again"
    })?;
    if l.sig_url.is_empty() {
        crate::bail!("DiscoveryOS {} on GitHub is not signed, so it was not installed. Nothing was changed", l.version);
    }
    // With the progress screen on (a terminal), each part is a step on it;
    // otherwise the same is said in plain lines, as before.
    let screen = crate::progress::active();
    if screen {
        crate::progress::step("Getting the signed list");
    }
    let sums_f = work.join("SHA256SUMS");
    let sig_f = work.join("SHA256SUMS.minisig");
    fetch(&l.sums_url, &sums_f, false)?;
    fetch(&l.sig_url, &sig_f, false)?;
    let sums = std::fs::read(&sums_f)?;
    let sig = std::fs::read_to_string(&sig_f).unwrap_or_default();
    if let Err(e) = verify(&sums, &sig, &pubkey, &l.version) {
        crate::bail!("DiscoveryOS {} on GitHub failed its safety check: {}. It was not installed and nothing was changed", l.version, e.0);
    }
    let want = sum_for(&String::from_utf8_lossy(&sums), &l.upgrade_name).ok_or_else(|| format!("the signed list does not name {}, so it was not installed", l.upgrade_name))?;
    let file = work.join(&l.upgrade_name);
    if screen {
        crate::progress::step(&format!("Downloading DiscoveryOS {}", l.version));
        fetch_watched(&l.upgrade_url, &file, l.upgrade_size)?;
        crate::progress::step("Checking the signature and checksum");
    } else {
        println!("Downloading DiscoveryOS {} from GitHub (about {} MB)\u{2026}", l.version, l.size_mb());
        fetch(&l.upgrade_url, &file, true)?;
    }
    let got = util::run_ok(&["sha256sum", util::path_str(&file)])?;
    if got.split_whitespace().next().map(|s| s.to_ascii_lowercase()) != Some(want) {
        crate::bail!("the downloaded file does not match the signed list (damaged download?). It was not installed and nothing was changed; try again");
    }
    if !screen {
        println!("Signature and checksum are good.\n");
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    // A throwaway test key (seed 0..31), not the real one.
    const PUB: &str = "untrusted comment: test key\nRWQBAgMEBQYHCAOhB7/zzhC+HXDdGOdLwJln5NYwm6UNXx3chmQSVTG4\n";
    const SUMS: &str = "abc123  discovery-upgrade-build5.37.tar.gz\n";
    const SIG: &str = "untrusted comment: signature\nRUQBAgMEBQYHCHCeLiuBbACdwu1wK3xVYIxruK4IFh4jiT2Af22owKTpSsgyMvJZE0iBppeG9UXiO1gqlKu88DSrDQ2OUqXWmQo=\ntrusted comment: DiscoveryOS 5.37\nwE03ieFpC1XnwHXLQT/Gw6ws2ZDFMbsiGMyjmnd5NHS+eobbrJvO8JoFiMcpPo69OpJT4gmZY/MLYe61ujncAw==\n";

    #[test]
    fn good_signature_passes() {
        verify(SUMS.as_bytes(), SIG, PUB, "5.37").unwrap();
    }

    #[test]
    fn changed_list_or_other_build_fails() {
        let e = verify(b"abc124  discovery-upgrade-build5.37.tar.gz\n", SIG, PUB, "5.37").unwrap_err();
        assert!(e.0.contains("not signed with the DiscoveryOS key"));
        let e = verify(SUMS.as_bytes(), SIG, PUB, "5.38").unwrap_err();
        assert!(e.0.contains("another build"));
        assert!(verify(SUMS.as_bytes(), "", PUB, "5.37").is_err());
        let other = "untrusted comment: k\nRWQBAgMEBQYHCAOhB7/zzhC+HXDdGOdLwJln5NYwm6UNXx3chmQSVTG5\n";
        assert!(verify(SUMS.as_bytes(), SIG, other, "5.37").is_err());
    }

    #[test]
    fn reads_github_answer() {
        let j = r#"{"tag_name":"v5.37","html_url":"https://github.com/x/y/releases/tag/v5.37","assets":[
            {"name":"SHA256SUMS","browser_download_url":"https://e/SHA256SUMS","size":200},
            {"name":"SHA256SUMS.minisig","browser_download_url":"https://e/SHA256SUMS.minisig","size":300},
            {"name":"discovery-upgrade-build5.37.tar.gz","browser_download_url":"https://e/up","size":41735404}]}"#;
        let l = parse_latest(j).unwrap();
        assert_eq!(l.version, "5.37");
        assert_eq!(l.upgrade_url, "https://e/up");
        assert_eq!(l.sig_url, "https://e/SHA256SUMS.minisig");
        assert_eq!(l.size_mb(), 42);
        assert!(parse_latest(r#"{"tag_name":"borealis-6.1","assets":[]}"#).is_err());
        assert!(parse_latest(r#"{"tag_name":"v5.38","assets":[]}"#).unwrap_err().0.contains("no upgrade file"));
    }

    #[test]
    fn the_shipped_key_is_a_classic_minisign_key() {
        let k = include_str!("../../../keys/discovery-os.pub");
        minisign_verify::PublicKey::decode(k.trim()).expect("keys/discovery-os.pub must be a classic Ed25519 minisign key (starts with RW)");
    }

    #[test]
    fn finds_the_sum() {
        let s = format!("{}  discovery-os-5.37-x86_64.iso\n{}  discovery-upgrade-build5.37.tar.gz\n", "a".repeat(64), "B".repeat(64));
        assert_eq!(sum_for(&s, "discovery-upgrade-build5.37.tar.gz"), Some("b".repeat(64)));
        assert_eq!(sum_for(&s, "discovery-upgrade-build5.3.tar.gz"), None);
    }
}
