//! Setting up Dictation (Handy, github.com/cjpais/Handy) so it works from
//! the first Super + H (5.135): the app itself, checked against its maker's
//! signature; a speech model for the computer's language; and settings that
//! skip Handy's own first-run questions.
//!
//! The app and the model live in /var/lib/discovery-handy, outside the
//! system versions and shared by everyone on the computer. Each person's
//! Handy finds the model through a link in its own models folder.
//! `sudo discovery dictate setup` runs the same steps again, and the daily
//! app updates bring a newer Handy.

use crate::util::{self, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Outside the system versions, like Local AI.
pub const DIR: &str = "/var/lib/discovery-handy";

/// The list Handy's own updater reads: the newest version, where its files
/// are, and their signatures.
const LATEST: &str = "https://github.com/cjpais/Handy/releases/latest/download/latest.json";
const DOWNLOADS: &str = "https://github.com/cjpais/Handy/releases/download/";
/// The key Handy's releases are signed with (its tauri.conf.json, updater).
const KEY: &str = "RWT5AWYglSC3utQf/3c8jWaZ5ECl7vFNU3R/Yj0UwfDSJCPk1qyDQl//";

/// Handy's data in a home folder.
const DATA: &str = ".local/share/com.pais.handy";
const STORE: &str = "settings_store.json";

/// A speech model from Handy's own list, with the checksum that list gives.
#[derive(Debug, PartialEq)]
pub struct Model {
    repo: &'static str,
    revision: &'static str,
    pub file: &'static str,
    bytes: u64,
    sha256: &'static str,
    languages: &'static [&'static str],
    /// It hears by itself which of its languages is spoken.
    detects: bool,
}

/// English: the most accurate one Handy recommends that is also quick
/// without a graphics card.
const ENGLISH: Model = Model {
    repo: "handy-computer/parakeet-unified-en-0.6b-gguf",
    revision: "7e948f21b7bdbac698d3318db9d350f1096f3b6c",
    file: "parakeet-unified-en-0.6b-Q8_0.gguf",
    bytes: 731_357_568,
    sha256: "4b50b6dd862bf6e346929aaf4f5eaacec003bfa3f56462d6c874b41ef2f38795",
    languages: &["en"],
    detects: false,
};
/// 25 European languages, told apart by itself.
const EUROPEAN: Model = Model {
    repo: "handy-computer/parakeet-tdt-0.6b-v3-gguf",
    revision: "85ac09ea12fc4b1112fa76810059364bc6adc9de",
    file: "parakeet-tdt-0.6b-v3-Q8_0.gguf",
    bytes: 739_508_576,
    sha256: "5859f77944efcd8eafa23a6350731960b2b55b2203df51f319665c807d802cc7",
    languages: &["bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt", "pl", "pt", "ro", "ru", "sk", "sl", "es", "sv", "uk"],
    detects: true,
};
/// Small, for computers with little memory.
const SMALL: Model = Model {
    repo: "handy-computer/canary-180m-flash-gguf",
    revision: "46b86384d1db59108d6e060a0fc00924cb58499f",
    file: "canary-180m-flash-Q8_0.gguf",
    bytes: 218_447_648,
    sha256: "f942ab746040b531a29ab78ca3afc8dc9564efd8e4c942b5541e53644be9c408",
    languages: &["en", "de", "es", "fr"],
    detects: false,
};
/// Everything else.
const MANY: Model = Model {
    repo: "handy-computer/whisper-medium-gguf",
    revision: "ec78f06fded51aa82cde751678b78f76f78c8b7f",
    file: "whisper-medium-Q8_0.gguf",
    bytes: 831_538_144,
    sha256: "09e6a65e7de377aa5b10bae24608bc6f8ca2ed04b3993ef10d4a02bcd9a82adf",
    languages: &[],
    detects: true,
};

impl Model {
    /// What Handy calls it in its settings.
    fn id(&self) -> String {
        format!("{}/{}", self.repo, self.file)
    }

    /// Where it can be had: where Handy gets it, then Handy's own mirror.
    fn urls(&self) -> [String; 2] {
        [
            format!("https://huggingface.co/{}/resolve/{}/{}", self.repo, self.revision, self.file),
            format!("https://blob.handy.computer/{}/{}/{}", self.repo, self.revision, self.file),
        ]
    }
}

/// The model for a language ("en", "pt") on a computer with this much memory.
pub fn model_for(language: &str, ram: u64) -> &'static Model {
    if ram > 0 && ram < (6 << 30) && SMALL.languages.contains(&language) {
        &SMALL
    } else if language == "en" {
        &ENGLISH
    } else if EUROPEAN.languages.contains(&language) {
        &EUROPEAN
    } else {
        &MANY
    }
}

/// The language in /etc/locale.conf ("LANG=pt_BR.UTF-8" is "pt").
pub fn language(locale_conf: &str) -> String {
    let lang = locale_conf.lines().find_map(|l| l.trim().strip_prefix("LANG=")).unwrap_or("").trim_matches('"');
    let code = lang.split(['_', '.', '@']).next().unwrap_or("").to_lowercase();
    if (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase()) {
        code
    } else {
        "en".into()
    }
}

// ---------------------------------------------------------------- the app

#[derive(Debug, PartialEq)]
struct Release {
    version: String,
    url: String,
    /// The signature, as minisign writes it.
    sig: String,
}

/// The AppImage for this kind of processor in Handy's list.
fn parse_latest(text: &str) -> Result<Release> {
    let bad = || util::Error("GitHub's answer about Handy could not be read".into());
    let v: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let version = v["version"].as_str().unwrap_or("").trim_start_matches('v').to_string();
    if version.is_empty() || !version.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return Err(bad());
    }
    let p = ["linux-x86_64-appimage", "linux-x86_64"]
        .iter()
        .map(|k| &v["platforms"][*k])
        .find(|p| p["url"].as_str().is_some_and(|u| u.starts_with(DOWNLOADS) && u.ends_with(".AppImage")))
        .ok_or_else(|| util::Error("Handy's newest release has no AppImage for this computer".into()))?;
    let sig = p["signature"].as_str().and_then(unbase64).and_then(|b| String::from_utf8(b).ok()).ok_or_else(bad)?;
    Ok(Release { version, url: p["url"].as_str().unwrap_or("").to_string(), sig })
}

/// Standard base64, as Handy's list wraps its signatures.
fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for c in s.trim().trim_end_matches('=').bytes() {
        let n = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        acc = (acc << 6) | n as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// Was this file signed by Handy's maker, as this version? The signature
/// names its file, so an older signed release can't stand in for a newer one.
fn verify(file: &[u8], r: &Release) -> Result<()> {
    use minisign_verify::{PublicKey, Signature};
    let pk = PublicKey::from_base64(KEY).map_err(|_| "Handy's key could not be read")?;
    let s = Signature::decode(r.sig.trim()).map_err(|_| "Handy's signature is damaged or missing")?;
    pk.verify(file, &s, false).map_err(|_| "Handy's download does not carry its maker's signature, so it was not used")?;
    let name = r.url.rsplit('/').next().unwrap_or("");
    if s.trusted_comment().split('\t').find_map(|f| f.strip_prefix("file:")) != Some(name) {
        return Err("Handy's download is signed as a different version, so it was not used".into());
    }
    Ok(())
}

/// The version in place, from the app's own entry.
pub fn installed(dir: &Path) -> Option<String> {
    let t = util::read_opt(&dir.join("app/Handy.desktop"))?;
    t.lines().find_map(|l| l.strip_prefix("X-AppImage-Version=").map(|v| v.trim().to_string())).filter(|v| !v.is_empty())
}

fn latest() -> Result<Release> {
    let o = util::run(&["curl", "-fsSL", "--proto", "=https", "--connect-timeout", "30", "--max-time", "60", LATEST])?;
    if o.code != 0 {
        return Err("could not reach GitHub to download Handy; it is tried again later".into());
    }
    parse_latest(&o.out)
}

/// Put the newest Handy in place, unless it is there already. True when
/// something new was put in.
pub fn install_app(newest: bool) -> Result<bool> {
    let dir = Path::new(DIR);
    let app = dir.join("app");
    let have = app.join("AppRun").exists();
    if have && !newest {
        return Ok(false);
    }
    let r = latest()?;
    if have && installed(dir).is_some_and(|v| !crate::release::newer(&r.version, &v)) {
        return Ok(false);
    }
    let work = dir.join("download");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let image = work.join("Handy.AppImage");
    crate::setup::fetch_file(&r.url, &image).ctx("Handy could not be downloaded")?;
    verify(&std::fs::read(&image)?, &r)?;
    util::run_ok(&["chmod", "755", util::path_str(&image)])?;
    // Unpack it, so it runs without FUSE. Unpacking means running the
    // downloaded file once, so that is done as the account with no rights
    // at all ("nobody"), never as the administrator.
    util::run_ok(&["chmod", "755", DIR])?;
    util::run_ok(&["chown", "-R", "nobody:nobody", util::path_str(&work)])?;
    let st = std::process::Command::new("runuser")
        .args(["-u", "nobody", "--"])
        .arg(&image)
        .arg("--appimage-extract")
        .current_dir(&work)
        .env("HOME", &work)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    // A real folder, not a link to somewhere else.
    let unpacked = std::fs::symlink_metadata(work.join("squashfs-root")).map(|m| m.is_dir()).unwrap_or(false);
    if !st.success() || !unpacked || !work.join("squashfs-root/AppRun").exists() {
        return Err("Handy could not be unpacked".into());
    }
    // The unpacked app belongs to the system from here on.
    util::run_ok(&["chown", "-R", "-h", "root:root", util::path_str(&work)])?;
    util::run_ok(&["chmod", "-R", "go-w,a+rX", util::path_str(&work.join("squashfs-root"))])?;
    // On the drive before it takes its place: a power cut must not leave it
    // half-written.
    let _ = util::run(&["sync", "-f", util::path_str(&work)]);
    // A Handy that is running keeps the files it started from until next time.
    let before = dir.join("app.before");
    let _ = std::fs::remove_dir_all(&before);
    if app.exists() {
        std::fs::rename(&app, &before)?;
    }
    if let Err(e) = std::fs::rename(work.join("squashfs-root"), &app) {
        let _ = std::fs::rename(&before, &app);
        return Err(e.into());
    }
    let _ = std::fs::remove_dir_all(&work);
    // For everyone signed in whose Handy is still the one before:
    // discovery-dictation.path has it started over.
    let _ = util::write_atomic(&dir.join("updated"), format!("{}\n", r.version).as_bytes(), 0o644);
    Ok(true)
}

// ---------------------------------------------------------------- the model

/// Get the model into `dir`/models, checked. A download that stops carries
/// on from where it was the next time.
pub fn fetch_model(dir: &Path, m: &Model) -> Result<PathBuf> {
    let models = dir.join("models");
    let done = models.join(m.file);
    if std::fs::metadata(&done).is_ok_and(|f| f.len() == m.bytes) {
        return Ok(done);
    }
    std::fs::create_dir_all(&models)?;
    let part = models.join(format!("{}.part", m.file));
    let so_far = std::fs::metadata(&part).map(|f| f.len()).unwrap_or(0);
    let need = m.bytes.saturating_sub(so_far) + (2 << 30);
    let free = util::free_bytes(&models)?;
    if free < need {
        return Err(format!("the speech model needs {} free and the drive has {}", util::human_size(need), util::human_size(free)).into());
    }
    let mut last = util::Error("the speech model could not be downloaded".into());
    for url in m.urls() {
        if std::fs::metadata(&part).map(|f| f.len()).unwrap_or(0) < m.bytes {
            if let Err(e) = crate::setup::fetch_file(&url, &part) {
                last = util::Error(format!("the speech model could not be downloaded: {e}"));
                continue;
            }
        }
        if crate::localai_addons::sha256(&part).as_deref() == Some(m.sha256) {
            util::run_ok(&["chmod", "-R", "a+rX,go-w", util::path_str(&models)])?;
            let _ = util::run(&["sync", "-f", util::path_str(&part)]);
            std::fs::rename(&part, &done)?;
            return Ok(done);
        }
        // Damaged or not what it should be: never used, and fetched afresh.
        let _ = std::fs::remove_file(&part);
        last = util::Error("the speech model could not be downloaded whole (its checksum didn't match)".into());
    }
    Err(last)
}

// ---------------------------------------------------------------- the person's settings

/// Settings for someone who has never opened Handy: past its first-run
/// questions, with the model picked, pasting the way that works on COSMIC,
/// a soft sound when it starts and stops listening (there is no other sign),
/// and no update offers, since updates come with the computer's own.
fn first_settings(m: &Model, language: &str, version: &str) -> Value {
    json!({
        "settings_schema_version": 3,
        "onboarding_completed": true,
        "selected_model": m.id(),
        "selected_language": if m.detects { "auto" } else { language },
        "spoken_languages": [language],
        "whats_new_last_seen_version": version,
        "show_whats_new_on_update": false,
        "update_checks_enabled": false,
        "autostart_enabled": false,
        "show_tray_icon": false,
        "start_hidden": true,
        "overlay_style": "none",
        "paste_method": "shift_insert",
        "typing_tool": "ydotool",
        "audio_feedback": true,
        "audio_feedback_volume": 0.4,
        // So the next thing said doesn't run into this one.
        "append_trailing_space": true,
    })
}

/// Whether this Handy still waits for its first-run questions: no settings,
/// or none finished and no model picked. Settings that can't be read are
/// someone's all the same, and are left alone.
fn untouched(store: Option<&str>) -> bool {
    let Some(t) = store else { return true };
    let Ok(v) = serde_json::from_str::<Value>(t) else { return false };
    let s = &v["settings"];
    s["onboarding_completed"].as_bool() != Some(true) && s["selected_model"].as_str().unwrap_or("").is_empty()
}

/// As the person: Handy finds the shared model, and starts ready to use.
/// Settings someone already made are never changed. True when they were written.
pub fn prepare_person(home: &Path, model: &Path, m: &Model, language: &str, version: &str) -> Result<bool> {
    let data = home.join(DATA);
    let models = data.join("models");
    std::fs::create_dir_all(&models)?;
    let link = models.join(m.file);
    if !link.exists() {
        // A link that leads nowhere counts as not there.
        let _ = std::fs::remove_file(&link);
        std::os::unix::fs::symlink(model, &link)?;
    }
    let store = data.join(STORE);
    let old = match std::fs::read(&store) {
        Ok(b) => Some(String::from_utf8_lossy(&b).to_string()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    if !untouched(old.as_deref()) {
        return Ok(false);
    }
    // What is there already (a shortcut, say) stays; only our own answers go in.
    let mut v = old.and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_object).unwrap_or_else(|| json!({}));
    if !v["settings"].is_object() {
        v["settings"] = json!({});
    }
    if let (Some(s), Value::Object(ours)) = (v["settings"].as_object_mut(), first_settings(m, language, version)) {
        s.extend(ours);
    }
    let text = serde_json::to_string_pretty(&v).map_err(|e| util::Error(e.to_string()))?;
    util::write_atomic(&store, text.as_bytes(), 0o600)?;
    Ok(true)
}

/// Someone who wasn't the one to set Dictation up (a second account): their
/// Handy waits for its first-run questions, while the speech model is on the
/// computer already, in the shared folder `dir`.
pub fn waits_for_model(dir: &Path, home: &Path) -> bool {
    shared_model(dir).is_some() && untouched(util::read_opt(&home.join(DATA).join(STORE)).as_deref())
}

/// The speech model of this computer, if it is there whole.
fn shared_model(dir: &Path) -> Option<(PathBuf, &'static Model, String)> {
    let (m, lang) = this_computers_model();
    let file = dir.join("models").join(m.file);
    std::fs::metadata(&file).is_ok_and(|f| f.len() == m.bytes).then_some((file, m, lang))
}

/// Give a second person the model, the settings and Super + H (5.149). Until
/// then only whoever installed could dictate. Handy must not be running: it
/// writes its settings back. True when something was set up.
pub fn welcome_person(dir: &Path, home: &Path) -> Result<bool> {
    let Some((file, m, lang)) = shared_model(dir).filter(|_| waits_for_model(dir, home)) else { return Ok(false) };
    if !prepare_person(home, &file, m, &lang, &installed(dir).unwrap_or_default())? {
        return Ok(false);
    }
    crate::setup::dictation_shortcut(home)?;
    let _ = crate::mouse::offer_hold_to_talk(home);
    Ok(true)
}

/// Left once `tune` has seen to the paste time.
const PASTE_MARK: &str = ".local/state/discovery/handy-paste-delay";

/// Whether `tune` still has the paste time to change.
pub fn pastes_too_fast(home: &Path) -> bool {
    !home.join(PASTE_MARK).exists()
        && util::read_opt(&home.join(DATA).join(STORE)).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["settings"]["paste_delay_after_ms"].as_u64()).is_some_and(|ms| ms < 200)
}

/// Before Handy starts (it reads its settings then, and writes them back
/// while it runs): the one setting that has to change in settings made with
/// an older Handy. It put the clipboard back 60 ms after pressing the paste
/// keys, and an app that took longer than that got the old clipboard, or
/// nothing, in place of the words. Newer ones wait half a second, but leave
/// existing settings as they are. Done once, so a time someone picks later
/// stays. `processor`: also keep it off a graphics card that fails.
pub fn tune(home: &Path, processor: bool) -> Result<bool> {
    let store = home.join(DATA).join(STORE);
    let Some(mut v) = util::read_opt(&store).and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { return Ok(false) };
    let mark = home.join(PASTE_MARK);
    let Some(s) = v["settings"].as_object_mut() else { return Ok(false) };
    let mut changed = false;
    if !mark.exists() {
        if s.get("paste_delay_after_ms").and_then(Value::as_u64).is_some_and(|ms| ms < 200) {
            s.insert("paste_delay_after_ms".into(), json!(500));
            changed = true;
        }
        if let Some(d) = mark.parent() {
            std::fs::create_dir_all(d)?;
        }
    }
    if processor && s.get("transcribe_accelerator").and_then(Value::as_str) != Some("cpu") {
        s.insert("transcribe_accelerator".into(), json!("cpu"));
        changed = true;
    }
    if changed {
        let text = serde_json::to_string_pretty(&v).map_err(|e| util::Error(e.to_string()))?;
        util::write_atomic(&store, text.as_bytes(), 0o600)?;
    }
    if !mark.exists() {
        util::write_atomic(&mark, b"", 0o644)?;
    }
    Ok(changed)
}

/// The model this computer should have.
pub fn this_computers_model() -> (&'static Model, String) {
    let lang = language(&util::read_opt(Path::new("/etc/locale.conf")).unwrap_or_default());
    (model_for(&lang, util::ram_bytes()), lang)
}

/// For `discovery dictate status`: what a person's Handy is missing.
pub fn missing(home: &Path) -> Option<&'static str> {
    let store = util::read_opt(&home.join(DATA).join(STORE));
    let picked = store.as_deref().and_then(|t| serde_json::from_str::<Value>(t).ok()).is_some_and(|v| !v["settings"]["selected_model"].as_str().unwrap_or("").is_empty());
    if picked {
        return None;
    }
    // No administrator is needed for a model that is here already.
    Some(if waits_for_model(Path::new(DIR), home) { "It isn't set up for you yet. That happens when you sign in, or now with: discovery dictate refresh" } else { "It has no speech model yet, so it can't turn speech into words. Get one with: sudo discovery dictate setup" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("handy-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        t
    }

    const SIG: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUNUFXWWdsU0MzdW44NjErR0x0cEhzRVBhaWlnS041djRNclJJUk00clFSYVVKYTlhNTVUYm5xYjNCcW5WWWhlUDlrc2wzUER2SDFIUkpFekI0ZTJkenFOVGZ3RmpFZWdNPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk2NjU4NDM4CWZpbGU6SGFuZHlfMC4xMC4zX2FtZDY0LkFwcEltYWdlCktBa2dma3MzQktOSTB6UE5QNVdkbzRFcGhPcWZOdnBnQ0Q5MEUrSnRrdkZYK0xXNDRscmp3eU9OTFF3WVlsN3RtWDE3TUVOR3B3NHYwditNK0FLWUJRPT0K";

    fn list(url: &str, sig: &str) -> String {
        json!({"version": "0.10.3", "platforms": {"linux-x86_64": {"url": url, "signature": sig}, "linux-aarch64": {"url": "x"}}}).to_string()
    }

    #[test]
    fn handys_own_list_is_read_and_only_its_own_downloads_are_taken() {
        let r = parse_latest(&list("https://github.com/cjpais/Handy/releases/download/v0.10.3/Handy_0.10.3_amd64.AppImage", SIG)).unwrap();
        assert_eq!(r.version, "0.10.3");
        assert!(r.sig.contains("file:Handy_0.10.3_amd64.AppImage"), "{}", r.sig);
        assert!(parse_latest(&list("https://example.com/Handy_0.10.3_amd64.AppImage", SIG)).is_err());
        assert!(parse_latest(&list("https://github.com/cjpais/Handy/releases/download/v0.10.3/Handy.deb", SIG)).unwrap_err().0.contains("has no AppImage"));
        assert!(parse_latest("<html>").is_err());
    }

    #[test]
    fn a_download_that_isnt_the_makers_is_refused() {
        let r = parse_latest(&list("https://github.com/cjpais/Handy/releases/download/v0.10.3/Handy_0.10.3_amd64.AppImage", SIG)).unwrap();
        assert!(verify(b"something else", &r).unwrap_err().0.contains("signature"));
        // The real file, when there is one to test with.
        if let Some(f) = std::env::var_os("DISCOVERY_TEST_HANDY") {
            let b = std::fs::read(f).unwrap();
            verify(&b, &r).unwrap();
            let older = Release { url: "https://x/Handy_0.11.0_amd64.AppImage".into(), ..r };
            assert!(verify(&b, &older).unwrap_err().0.contains("different version"));
        }
    }

    #[test]
    fn the_model_fits_the_language_and_the_memory() {
        let gb = 1u64 << 30;
        assert_eq!(language("LANG=en_US.UTF-8\n"), "en");
        assert_eq!(language("LANG=\"pt_BR.UTF-8\"\nLC_TIME=x\n"), "pt");
        assert_eq!(language("LANG=C.UTF-8\n"), "en");
        assert_eq!(language(""), "en");
        assert_eq!(model_for("en", 16 * gb), &ENGLISH);
        assert_eq!(model_for("en", 4 * gb), &SMALL);
        assert_eq!(model_for("en", 0), &ENGLISH, "memory that can't be read is not little memory");
        assert_eq!(model_for("de", 16 * gb), &EUROPEAN);
        assert_eq!(model_for("ja", 4 * gb), &MANY);
        for m in [&ENGLISH, &EUROPEAN, &SMALL, &MANY] {
            assert!(m.sha256.len() == 64 && m.revision.len() == 40 && m.urls().iter().all(|u| u.starts_with("https://")));
        }
    }

    #[test]
    fn a_new_person_starts_ready_and_a_settled_one_is_left_alone() {
        let home = tmp("person");
        let model = home.join("shared.gguf");
        std::fs::write(&model, "m").unwrap();
        assert!(missing(&home).is_some());
        assert!(prepare_person(&home, &model, &ENGLISH, "en", "0.10.3").unwrap());
        assert!(missing(&home).is_none());
        let store = home.join(DATA).join(STORE);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&store).unwrap()).unwrap();
        assert_eq!(v["settings"]["selected_model"], "handy-computer/parakeet-unified-en-0.6b-gguf/parakeet-unified-en-0.6b-Q8_0.gguf");
        assert_eq!(std::fs::read_to_string(home.join(DATA).join("models").join(ENGLISH.file)).unwrap(), "m");
        // Theirs from here on: a second run changes nothing.
        std::fs::write(&store, r#"{"settings":{"onboarding_completed":true,"selected_model":"theirs"}}"#).unwrap();
        assert!(!prepare_person(&home, &model, &ENGLISH, "en", "0.10.3").unwrap());
        assert!(std::fs::read_to_string(&store).unwrap().contains("theirs"));
        // Damaged settings are not thrown away.
        std::fs::write(&store, "{\"settings\": {").unwrap();
        assert!(!prepare_person(&home, &model, &ENGLISH, "en", "0.10.3").unwrap());
        // Opened once, questions never finished: finished now, the rest kept.
        std::fs::write(&store, r#"{"settings":{"onboarding_completed":false,"selected_model":"","custom_words":["Lumen"]}}"#).unwrap();
        assert!(prepare_person(&home, &model, &ENGLISH, "en", "0.10.3").unwrap());
        let t = std::fs::read_to_string(&store).unwrap();
        assert!(t.contains("Lumen") && t.contains("parakeet"), "{t}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn older_settings_give_apps_time_to_take_the_words() {
        let home = tmp("tune");
        let store = home.join(DATA).join(STORE);
        assert!(!tune(&home, false).unwrap(), "nothing to change yet");
        std::fs::create_dir_all(store.parent().unwrap()).unwrap();
        let read = || serde_json::from_str::<Value>(&std::fs::read_to_string(&store).unwrap()).unwrap();
        std::fs::write(&store, r#"{"settings":{"paste_delay_after_ms":60,"custom_words":["Lumen"]},"other":1}"#).unwrap();
        assert!(pastes_too_fast(&home));
        assert!(tune(&home, false).unwrap());
        assert!(!pastes_too_fast(&home));
        assert_eq!((read()["settings"]["paste_delay_after_ms"].clone(), read()["other"].clone()), (json!(500), json!(1)));
        assert!(read().to_string().contains("Lumen"));
        // Picked by the person afterwards: theirs.
        std::fs::write(&store, r#"{"settings":{"paste_delay_after_ms":80}}"#).unwrap();
        assert!(!tune(&home, false).unwrap());
        assert!(tune(&home, true).unwrap());
        assert_eq!(read()["settings"], json!({"paste_delay_after_ms": 80, "transcribe_accelerator": "cpu"}));
        // Damaged settings are left alone.
        std::fs::write(&store, "{").unwrap();
        assert!(!tune(&home, true).unwrap());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn base64_as_handy_writes_it() {
        assert_eq!(unbase64("aGVsbG8="), Some(b"hello".to_vec()));
        assert_eq!(unbase64("aGVsbG8hIQ=="), Some(b"hello!!".to_vec()));
        assert_eq!(unbase64("a b"), None);
    }

    #[test]
    fn a_second_person_can_dictate_too() {
        let t = tmp("second");
        let (dir, home) = (t.join("shared"), t.join("home"));
        std::fs::create_dir_all(dir.join("models")).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        // No model on the computer: nothing to give.
        assert!(!waits_for_model(&dir, &home) && !welcome_person(&dir, &home).unwrap());
        let (m, _) = this_computers_model();
        std::fs::File::create(dir.join("models").join(m.file)).unwrap().set_len(m.bytes).unwrap();
        // Their Handy came up first and wrote its own empty settings.
        let store = home.join(DATA).join(STORE);
        std::fs::create_dir_all(store.parent().unwrap()).unwrap();
        std::fs::write(&store, r#"{"settings":{"selected_model":"","onboarding_completed":false}}"#).unwrap();
        assert!(waits_for_model(&dir, &home) && welcome_person(&dir, &home).unwrap());
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&store).unwrap()).unwrap();
        assert!(!v["settings"]["selected_model"].as_str().unwrap().is_empty());
        assert!(home.join(DATA).join("models").join(m.file).exists());
        let keys = home.join(".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom");
        assert!(std::fs::read_to_string(&keys).unwrap().contains("discovery dictate"));
        // Once only: a shortcut they take off stays off.
        std::fs::write(&keys, "{}").unwrap();
        assert!(!waits_for_model(&dir, &home) && !welcome_person(&dir, &home).unwrap());
        assert_eq!(std::fs::read_to_string(&keys).unwrap(), "{}");
        let _ = std::fs::remove_dir_all(&t);
    }
}
