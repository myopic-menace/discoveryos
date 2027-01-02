//! The person's own apps, saved on this computer: their code from GitHub, and
//! the keys that let an app built here install over the one on the phone.
//!
//! Code is fetched as it is on the main branch, over https, and only ever
//! read from GitHub: nothing here sends anything there. A folder the person
//! (or Forge) has changed is never written over; what's newer goes beside it.
//!
//! A key is taken from the file the person has. It is checked against what
//! the app was signed with, then kept in a folder only they can read, outside
//! every app's folder. No model is told of it, nothing a model wrote runs
//! where it can be seen, and the password isn't kept at all.

use crate::localai;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

const API: &str = "https://api.github.com";
/// Largest app taken, packed.
const LARGEST: &str = "2000000000";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Their name on GitHub.
    #[serde(default)]
    pub github: String,
    /// Where the code goes; empty: "App code" in the home folder.
    #[serde(default)]
    pub folder: String,
    /// Apps not to save.
    #[serde(default)]
    pub skip: Vec<String>,
}

pub fn settings(home: &Path) -> Settings {
    util::read_opt(&localai::data_dir(home).join("code.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn keep_settings(home: &Path, s: &Settings) -> Result<(), String> {
    let t = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    fs::create_dir_all(localai::data_dir(home)).map_err(|e| e.to_string())?;
    util::write_atomic(&localai::data_dir(home).join("code.json"), t.as_bytes(), 0o600).map_err(|e| e.0)
}

pub fn dir(home: &Path) -> PathBuf {
    let f = settings(home).folder;
    if f.is_empty() { home.join("App code") } else { PathBuf::from(f) }
}

/// The folder for the code in one that was picked. That can be the one it is
/// in already (the question opens there): no second one goes inside it.
pub fn in_folder(picked: &Path) -> PathBuf {
    if picked.join(".forge").is_dir() || picked.file_name().is_some_and(|n| n == "App code") { picked.into() } else { picked.join("App code") }
}

/// "myopic-menace" out of a name, or an address of theirs.
pub fn github_name(t: &str) -> Option<String> {
    let t = t.trim().trim_start_matches("https://").trim_start_matches("www.").trim_start_matches("github.com/").trim_start_matches('@');
    let n = t.split(['/', '?', ' ']).next().unwrap_or("");
    (!n.is_empty() && n.len() <= 39 && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !n.starts_with('-')).then(|| n.to_string())
}

/// One of their apps on GitHub.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listed {
    pub name: String,
    pub owner: String,
    pub branch: String,
    pub private: bool,
    /// When anything in it last changed there.
    pub pushed: String,
    /// All of it with its history, in bytes: what is fetched is less.
    pub size: u64,
}

/// What was saved of an app, to tell later what was changed here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub owner: String,
    pub pushed: String,
    pub at: i64,
    /// Each file as it came: its length and a sum of it.
    pub files: BTreeMap<String, (u64, u64)>,
}

/// How saving one app went.
#[derive(Debug, Clone, PartialEq)]
pub enum Went {
    New,
    Updated,
    Same,
    /// It was changed here, so the newer one from GitHub is beside it, under this name.
    Beside(String),
    Failed(String),
}

fn good_repo(n: &str) -> bool {
    !n.is_empty() && n.len() <= 100 && !n.starts_with('.') && n.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The GitHub sign-in on this computer, if they have one (GitHub's own program).
pub fn token() -> Option<String> {
    if !util::have("gh") {
        return None;
    }
    let o = Command::new("gh").args(["auth", "token", "--hostname", "github.com"]).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let t = String::from_utf8(o.stdout).ok()?.trim().to_string();
    (o.status.success() && t.len() > 10 && t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')).then_some(t)
}

/// Fetch into `to`. The sign-in goes in through a pipe, where no list of
/// programs shows it.
fn get(url: &str, token: Option<&str>, to: &Path, stop: &AtomicBool) -> Result<u32, String> {
    let mut c = Command::new("curl")
        .args(["-sS", "-L", "--proto", "=https", "--proto-redir", "=https", "--max-redirs", "4", "--connect-timeout", "20", "--speed-limit", "200", "--speed-time", "60", "--retry", "3", "--max-filesize", LARGEST, "-A", "discoveryos", "-w", "%{http_code}", "-K", "-", "-o"])
        .arg(to)
        .arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl couldn't start: {e}"))?;
    if let Some(mut i) = c.stdin.take() {
        if let Some(t) = token {
            // Not sent on to another address: curl drops it when a redirect leaves the host.
            let _ = i.write_all(format!("header = \"Authorization: Bearer {t}\"\n").as_bytes());
        }
    }
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = c.kill();
            let _ = c.wait();
            return Err("stopped".into());
        }
        if let Ok(Some(_)) = c.try_wait() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(80));
    }
    let o = c.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.code() == Some(23) {
        return Err("The drive is full. Make room, then try again.".into());
    }
    if !o.status.success() {
        return Err(format!("GitHub couldn't be reached: {}", String::from_utf8_lossy(&o.stderr).trim().trim_start_matches("curl: ")));
    }
    Ok(String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0))
}

/// The apps in a list GitHub sent: theirs, without copies of other people's.
fn read_list(t: &str, all: &mut Vec<Listed>) -> Option<usize> {
    let v: Value = serde_json::from_str(t).ok()?;
    let l = v.as_array()?;
    for r in l {
        let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
        let x = Listed { name: s("name"), owner: r["owner"]["login"].as_str().unwrap_or("").into(), branch: s("default_branch"), private: r["private"].as_bool().unwrap_or(false), pushed: s("pushed_at"), size: r["size"].as_u64().unwrap_or(0) * 1024 };
        let branch_ok = !x.branch.is_empty() && !x.branch.contains("..") && x.branch.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'/'));
        if good_repo(&x.name) && github_name(&x.owner).as_deref() == Some(&x.owner) && branch_ok && x.size > 0 && !r["fork"].as_bool().unwrap_or(false) && !r["archived"].as_bool().unwrap_or(false) {
            all.push(x);
        }
    }
    Some(l.len())
}

/// Every app they have on GitHub: the public ones by their name, the private
/// ones too when they're signed in here.
pub fn list(home: &Path, stop: &AtomicBool) -> Result<Vec<Listed>, String> {
    let who = settings(home).github;
    let token = token();
    if who.is_empty() && token.is_none() {
        return Err("Type your GitHub name first.".into());
    }
    let tmp = scratch(home)?;
    let mut all = Vec::new();
    for page in 1..=10 {
        let url = if token.is_some() { format!("{API}/user/repos?affiliation=owner&per_page=100&page={page}") } else { format!("{API}/users/{who}/repos?type=owner&per_page=100&page={page}") };
        let f = tmp.join("list.json");
        let code = get(&url, token.as_deref(), &f, stop)?;
        match code {
            200 => {}
            404 => return Err(format!("There is nobody called {who} on GitHub. Check the name.")),
            401 => return Err("GitHub doesn't know this sign-in any more. Sign in again.".into()),
            403 | 429 => return Err("GitHub wants a break after so many questions. Try again in an hour, or sign in to GitHub.".into()),
            c => return Err(format!("GitHub answered with an error ({c}). Try again later.")),
        }
        let n = read_list(&util::read_opt(&f).unwrap_or_default(), &mut all).ok_or("GitHub's list couldn't be read.")?;
        if n < 100 {
            break;
        }
    }
    let _ = fs::remove_dir_all(&tmp);
    all.sort_by_key(|x| x.name.to_lowercase());
    Ok(all)
}

/// A folder for what's on its way, on the same drive as the code.
fn scratch(home: &Path) -> Result<PathBuf, String> {
    let all = dir(home).join(".forge");
    // Left by one that was cut off: what came of it is no use to anybody.
    for e in fs::read_dir(&all).into_iter().flatten().flatten() {
        if e.file_name().to_str().and_then(|n| n.strip_prefix("coming-")?.parse::<u32>().ok()).is_some_and(|p| !Path::new("/proc").join(p.to_string()).exists()) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let d = all.join(format!("coming-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).map_err(|e| format!("The folder for the code couldn't be made: {e}"))?;
    Ok(d)
}

fn note(home: &Path, name: &str) -> PathBuf {
    dir(home).join(".forge").join(format!("{name}.json"))
}

pub fn saved(home: &Path, name: &str) -> Option<Saved> {
    serde_json::from_str(&util::read_opt(&note(home, name))?).ok()
}

/// Every app whose code is here, by its folder's name.
pub fn here(home: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir(home).join(".forge")).into_iter().flatten().flatten().filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".json")?.to_string())).filter(|n| dir(home).join(n).is_dir()).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// Every file under a folder with its length and sum. Links count by where they lead.
pub(crate) fn sums(d: &Path) -> BTreeMap<String, (u64, u64)> {
    fn fnv(mut h: u64, b: &[u8]) -> u64 {
        for x in b {
            h = (h ^ *x as u64).wrapping_mul(0x100_0000_01b3);
        }
        h
    }
    fn walk(d: &Path, before: &str, out: &mut BTreeMap<String, (u64, u64)>) {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let n = format!("{before}{}", e.file_name().to_string_lossy());
            let Ok(t) = e.file_type() else { continue };
            let start = 0xcbf2_9ce4_8422_2325u64;
            if t.is_symlink() {
                let to = fs::read_link(e.path()).unwrap_or_default();
                out.insert(n, (0, fnv(start, to.as_os_str().as_encoded_bytes())));
            } else if t.is_dir() {
                walk(&e.path(), &format!("{n}/"), out);
            } else if let Ok(mut f) = fs::File::open(e.path()) {
                let (mut h, mut len, mut b) = (start, 0u64, vec![0u8; 1 << 16]);
                while let Ok(k) = f.read(&mut b) {
                    if k == 0 {
                        break;
                    }
                    h = fnv(h, &b[..k]);
                    len += k as u64;
                }
                out.insert(n, (len, h));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(d, "", &mut out);
    out
}

/// Files of an app that are not as they came, by name.
pub fn changed(home: &Path, name: &str) -> Vec<String> {
    let Some(s) = saved(home, name) else { return Vec::new() };
    let now = sums(&dir(home).join(name));
    let mut v: Vec<String> = now.iter().filter(|(n, x)| s.files.get(*n) != Some(x)).map(|x| x.0.clone()).collect();
    v.extend(s.files.keys().filter(|n| !now.contains_key(*n)).cloned());
    v.sort();
    v
}

/// Links that lead out of the folder go: following one would write elsewhere.
fn no_way_out(root: &Path, d: &Path) {
    for e in fs::read_dir(d).into_iter().flatten().flatten() {
        let Ok(t) = e.file_type() else { continue };
        if t.is_symlink() {
            let to = fs::read_link(e.path()).unwrap_or_default();
            if to.is_absolute() || !fs::canonicalize(e.path()).is_ok_and(|p| fs::canonicalize(root).is_ok_and(|r| p.starts_with(r))) {
                let _ = fs::remove_file(e.path());
            }
        } else if t.is_dir() {
            no_way_out(root, &e.path());
        }
    }
}

/// Unpack what GitHub sent (one folder with everything in it) into `to`.
fn unpack(pack: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    let ok = Command::new("tar").arg("-xzf").arg(pack).arg("-C").arg(to).args(["--strip-components=1", "--no-same-owner", "--no-same-permissions"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    if !ok || fs::read_dir(to).map_or(true, |mut d| d.next().is_none()) {
        return Err("What GitHub sent couldn't be unpacked. Is the drive full?".into());
    }
    no_way_out(to, to);
    Ok(())
}

/// Put a fresh copy where it belongs. A folder that was changed here stays as
/// it is, and the fresh one goes beside it.
fn put(home: &Path, app: &Listed, fresh: &Path) -> Result<Went, String> {
    let (at, bad) = (dir(home).join(&app.name), |e: std::io::Error| format!("It couldn't be put in its folder: {e}"));
    let new = Saved { owner: app.owner.clone(), pushed: app.pushed.clone(), at: util::now_unix(), files: sums(fresh) };
    // On the drive before the one it replaces goes.
    util::settle_on(fresh);
    let was = at.exists();
    let ours = saved(home, &app.name);
    if was && (ours.is_none() || !changed(home, &app.name).is_empty()) {
        // The main branch is as it was: only another branch was pushed to.
        if let Some(mut s) = ours.clone().filter(|s| s.files == new.files) {
            s.pushed = app.pushed.clone();
            keep_note(home, &app.name, &s)?;
            return Ok(Went::Same);
        }
        if sums(&at) != new.files {
            let beside = format!("{} (from GitHub)", app.name);
            let b = dir(home).join(&beside);
            // The one put there last time, unless they worked in that one too.
            let mut k = 2;
            let mut to = b.clone();
            let mut called = beside.clone();
            while to.exists() && saved(home, &called).is_none_or(|s| s.files != sums(&to)) {
                called = format!("{beside} {k}");
                to = dir(home).join(&called);
                k += 1;
            }
            if to.exists() && saved(home, &called).is_some_and(|s| s.files == new.files) {
                keep_note(home, &called, &new)?;
                return Ok(Went::Same);
            }
            let _ = fs::remove_dir_all(&to);
            fs::rename(fresh, &to).map_err(bad)?;
            keep_note(home, &called, &new)?;
            // Not fetched again until GitHub has something newer still.
            if let Some(mut s) = ours {
                s.pushed = app.pushed.clone();
                keep_note(home, &app.name, &s)?;
            }
            return Ok(Went::Beside(called));
        }
        keep_note(home, &app.name, &new)?;
        return Ok(Went::Same);
    }
    if was {
        let old = dir(home).join(".forge").join(format!("{}.old", app.name));
        let _ = fs::remove_dir_all(&old);
        fs::rename(&at, &old).map_err(bad)?;
        if let Err(e) = fs::rename(fresh, &at) {
            let _ = fs::rename(&old, &at);
            return Err(bad(e));
        }
        let _ = fs::remove_dir_all(&old);
    } else {
        fs::rename(fresh, &at).map_err(bad)?;
    }
    keep_note(home, &app.name, &new)?;
    Ok(if was { Went::Updated } else { Went::New })
}

fn keep_note(home: &Path, name: &str, s: &Saved) -> Result<(), String> {
    util::write_atomic(&note(home, name), serde_json::to_string(s).map_err(|e| e.to_string())?.as_bytes(), 0o600).map_err(|e| e.0)
}

/// Save the code of every app in the list, one after another.
pub fn save_all(home: &Path, apps: &[Listed], stop: &AtomicBool, say: &mut dyn FnMut(usize, &str)) -> Vec<(String, Went)> {
    let token = token();
    let mut out = Vec::new();
    for (i, a) in apps.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        say(i, &a.name);
        let one = || -> Result<Went, String> {
            if saved(home, &a.name).is_some_and(|s| s.pushed == a.pushed && s.owner == a.owner) && dir(home).join(&a.name).is_dir() {
                return Ok(Went::Same);
            }
            let tmp = scratch(home)?;
            let pack = tmp.join("app.tar.gz");
            let code = get(&format!("{API}/repos/{}/{}/tarball/{}", a.owner, a.name, a.branch), token.as_deref(), &pack, stop)?;
            if code != 200 {
                return Err(if a.private { "GitHub didn't hand it over. Sign in to GitHub again.".into() } else { format!("GitHub answered with an error ({code}). Try again later.") });
            }
            unpack(&pack, &tmp.join("app"))?;
            put(home, a, &tmp.join("app"))
        };
        let r = one();
        let _ = fs::remove_dir_all(dir(home).join(".forge").join(format!("coming-{}", std::process::id())));
        match r {
            Err(e) if e == "stopped" => break,
            r => out.push((a.name.clone(), r.unwrap_or_else(Went::Failed))),
        }
    }
    out
}

// ---------------------------------------------------------------- phone apps and their keys

/// An Android app whose code is here.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PhoneApp {
    pub name: String,
    /// Its ID on the phone, like com.example.app.
    pub package: String,
    /// What it's signed with, as 64 small hex digits, when its folder says so.
    pub cert: Option<String>,
    pub has_key: bool,
}

pub fn phone_apps(home: &Path) -> Vec<PhoneApp> {
    here(home).into_iter().filter(|n| !n.contains(" (from GitHub)")).filter_map(|n| phone_app(home, &n)).collect()
}

fn phone_app(home: &Path, name: &str) -> Option<PhoneApp> {
    let d = dir(home).join(name);
    let m = ["AndroidManifest.xml", "app/AndroidManifest.xml", "app/src/main/AndroidManifest.xml"].iter().find_map(|p| util::read_opt(&d.join(p)))?;
    let package = m.split_once("package=\"")?.1.split('"').next()?.to_string();
    if package.is_empty() || !package.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_')) || package.starts_with('.') || package.contains("..") {
        return None;
    }
    let cert = ["signing-cert.sha256", "app/signing-cert.sha256"].iter().find_map(|p| util::read_opt(&d.join(p))).and_then(|t| hex(&t)).or_else(|| last_release(&d).and_then(|f| fs::read(f).ok()).and_then(|b| signed_with(&b)));
    let has_key = key(home, &package).is_some();
    Some(PhoneApp { name: name.into(), package, cert, has_key })
}

/// The newest .apk that came with the code.
fn last_release(d: &Path) -> Option<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(d.join("releases")).ok()?.flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "apk")).collect();
    v.sort();
    v.pop()
}

/// 64 hex digits, however they're parted.
fn hex(t: &str) -> Option<String> {
    let h: String = t.split_whitespace().next()?.chars().filter(|c| *c != ':').collect::<String>().to_lowercase();
    (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

/// The sum of the certificate an app was signed with (its v2 or v3 signature).
pub fn signed_with(apk: &[u8]) -> Option<String> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(apk.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize);
    let u64_at = |i: usize| Some(u64::from_le_bytes(apk.get(i..i.checked_add(8)?)?.try_into().ok()?) as usize);
    let end = (0..=apk.len().checked_sub(22)?).rev().take(66_000).find(|i| apk[*i..].starts_with(&[0x50, 0x4b, 5, 6]))?;
    let list = u32_at(end + 16)?;
    if apk.get(list.checked_sub(16)?..list)? != b"APK Sig Block 42" {
        return None;
    }
    let size = u64_at(list - 24)?;
    let (mut at, stop) = (list.checked_sub(size)?, list - 24);
    while at + 12 <= stop {
        let len = u64_at(at)?;
        let id = u32_at(at + 8)?;
        if id == 0x7109_871a || id == 0xf053_68c0 {
            // signers > signer > signed data > digests, then the certificates.
            let data = at + 12 + 4 + 4 + 4;
            let certs = data + 4 + u32_at(data)?;
            let n = u32_at(certs + 4)?;
            let cert = apk.get(certs + 8..(certs + 8).checked_add(n)?)?;
            return Some(crate::localai_apk::sum_of(cert));
        }
        at = at.checked_add(8)?.checked_add(len)?;
    }
    None
}

fn keys(home: &Path) -> PathBuf {
    localai::data_dir(home).join("app-keys")
}

/// The key an app is signed with, if it's here: (key, certificate).
pub fn key(home: &Path, package: &str) -> Option<(PathBuf, PathBuf)> {
    let d = keys(home).join(package);
    let (k, c) = (d.join("key.pem"), d.join("cert.der"));
    (k.is_file() && c.is_file()).then_some((k, c))
}

pub fn forget_key(home: &Path, package: &str) {
    if key(home, package).is_some() {
        let _ = fs::remove_dir_all(keys(home).join(package));
    }
}

/// openssl on a key file, with its password through a pipe.
fn open_key(file: &Path, password: &str, args: &[&str]) -> Option<Vec<u8>> {
    // Older key files use ciphers that are only opened on request.
    [&[][..], &["-legacy"][..]].iter().find_map(|more| {
        let mut c = Command::new("openssl").arg("pkcs12").args(*more).arg("-in").arg(file).args(["-passin", "stdin"]).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(format!("{password}\n").as_bytes());
        }
        let o = c.wait_with_output().ok()?;
        (o.status.success() && !o.stdout.is_empty()).then_some(o.stdout)
    })
}

fn pipe(args: &[&str], input: &[u8]) -> Option<Vec<u8>> {
    let mut c = Command::new("openssl").args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all(input);
    }
    let o = c.wait_with_output().ok()?;
    (o.status.success() && !o.stdout.is_empty()).then_some(o.stdout)
}

/// Take a key the person has. It must open with the password and be the one
/// the app was signed with; the file they picked stays where it is.
pub fn give_key(home: &Path, app: &PhoneApp, file: &Path, password: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    if !util::have("openssl") {
        return Err("Reading a key needs openssl, which isn't on this computer.".into());
    }
    if fs::metadata(file).map_or(true, |m| !m.is_file() || m.len() > 1 << 20) {
        return Err("That isn't a key file. It usually ends in .p12.".into());
    }
    let mut bytes = fs::read(file).map_err(|e| format!("The file couldn't be read: {e}"))?;
    // The same thing as text, the way GitHub's secrets take it.
    if bytes.first() != Some(&0x30) {
        let text = String::from_utf8_lossy(&bytes).split_whitespace().collect::<String>();
        let b = crate::localai_today::base64_decode(text.as_bytes());
        if b.first() == Some(&0x30) {
            bytes = b;
        } else if bytes.starts_with(&[0xfe, 0xed, 0xfe, 0xed]) {
            return Err("This is an older kind of key file (.jks), which can't be opened here. Is there one ending in .p12 beside it?".into());
        } else {
            return Err("That isn't a key file. It usually ends in .p12.".into());
        }
    }
    let d = keys(home);
    let private = |d: &Path| fs::create_dir_all(d).and_then(|_| fs::set_permissions(d, fs::Permissions::from_mode(0o700))).map_err(|e| e.to_string());
    private(&d)?;
    let tmp = d.join(".coming");
    let _ = fs::remove_dir_all(&tmp);
    private(&tmp)?;
    let done = (|| {
        let p12 = tmp.join("key.p12");
        util::write_atomic(&p12, &bytes, 0o600).map_err(|e| e.0)?;
        let password = password.trim_end_matches(['\r', '\n']);
        let cert = open_key(&p12, password, &["-nokeys", "-clcerts"]).and_then(|c| pipe(&["x509", "-outform", "DER"], &c)).ok_or("The key file didn't open. Is the password right?")?;
        let sum = crate::localai_apk::sum_of(&cert);
        if app.cert.as_ref().is_some_and(|c| *c != sum) {
            return Err(format!("This key opens, but it isn't the one {} is signed with, so the phone would refuse an update made with it. Look for another file.", app.name));
        }
        let key = open_key(&p12, password, &["-nocerts", "-nodes"]).and_then(|k| pipe(&["pkey"], &k)).ok_or("The key file opened, but there's no key in it.")?;
        let to = d.join(&app.package);
        private(&to)?;
        util::write_atomic(&to.join("cert.der"), &cert, 0o600).map_err(|e| e.0)?;
        util::write_atomic(&to.join("key.pem"), &key, 0o600).map_err(|e| e.0)
    })();
    let _ = fs::remove_dir_all(&tmp);
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(n: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("discovery-code-{n}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(&h).unwrap();
        h
    }

    #[test]
    fn the_folder_it_is_in_already_gets_none_inside_it() {
        let d = std::env::temp_dir().join(format!("discovery-code-in-{}", std::process::id()));
        fs::create_dir_all(d.join("mine/.forge")).unwrap();
        assert_eq!(in_folder(&d), d.join("App code"));
        assert_eq!(in_folder(&d.join("App code")), d.join("App code"));
        assert_eq!(in_folder(&d.join("mine")), d.join("mine"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn what_was_changed_here_is_never_written_over() {
        let h = place("save");
        let left = dir(&h).join(".forge/coming-4999999");
        fs::create_dir_all(&left).unwrap();
        let app = |pushed: &str| Listed { name: "lumen".into(), owner: "someone".into(), branch: "main".into(), pushed: pushed.into(), ..Default::default() };
        let send = |text: &str| {
            let d = scratch(&h).unwrap().join("app");
            fs::create_dir_all(d.join("src")).unwrap();
            fs::write(d.join("src/a.js"), text).unwrap();
            let _ = std::os::unix::fs::symlink("/etc/passwd", d.join("out"));
            no_way_out(&d, &d);
            d
        };
        let read = |n: &str| fs::read_to_string(dir(&h).join(n).join("src/a.js")).unwrap();
        assert_eq!(put(&h, &app("1"), &send("one")).unwrap(), Went::New);
        assert!(!dir(&h).join("lumen/out").exists() && fs::symlink_metadata(dir(&h).join("lumen/out")).is_err());
        assert_eq!(put(&h, &app("2"), &send("two")).unwrap(), Went::Updated);
        assert!(read("lumen") == "two" && changed(&h, "lumen").is_empty());
        fs::write(dir(&h).join("lumen/src/a.js"), "mine").unwrap();
        fs::write(dir(&h).join("lumen/new.js"), "mine too").unwrap();
        assert_eq!(changed(&h, "lumen"), ["new.js", "src/a.js"]);
        for (n, text) in [("3", "three"), ("4", "four")] {
            assert_eq!(put(&h, &app(n), &send(text)).unwrap(), Went::Beside("lumen (from GitHub)".into()));
            assert!(read("lumen") == "mine" && read("lumen (from GitHub)") == text);
        }
        // Worked in that one too: it stays as well.
        fs::write(dir(&h).join("lumen (from GitHub)/src/a.js"), "also mine").unwrap();
        assert_eq!(put(&h, &app("5"), &send("five")).unwrap(), Went::Beside("lumen (from GitHub) 2".into()));
        assert!(read("lumen (from GitHub)") == "also mine" && read("lumen") == "mine");
        assert!(!left.exists(), "what a cut off save left behind");
        // A folder of that name that was there before any of this.
        fs::create_dir_all(dir(&h).join("folio/src")).unwrap();
        fs::write(dir(&h).join("folio/src/a.js"), "old").unwrap();
        assert!(matches!(put(&h, &Listed { name: "folio".into(), ..app("1") }, &send("x")).unwrap(), Went::Beside(_)) && read("folio") == "old");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn the_list_leaves_out_what_is_not_theirs() {
        let mut l = Vec::new();
        let t = r#"[{"name":"a","owner":{"login":"me"},"default_branch":"main","private":true,"pushed_at":"x","size":3},{"name":"b","fork":true,"owner":{"login":"me"},"default_branch":"main","size":3},{"name":"../c","owner":{"login":"me"},"default_branch":"main","size":3},{"name":"d","owner":{"login":"me"},"default_branch":"a/../../b","size":3}]"#;
        assert_eq!(read_list(t, &mut l), Some(4));
        assert!(l.len() == 1 && l[0].private && l[0].size == 3072);
        assert_eq!(github_name(" https://github.com/some-one/app ").as_deref(), Some("some-one"));
        assert_eq!(github_name("a b;c"), Some("a".into()));
        assert!(github_name("../x").is_none() && github_name("").is_none());
    }

    #[test]
    fn only_the_right_key_is_taken() {
        if !util::have("openssl") {
            return;
        }
        let h = place("key");
        let run = |a: &str| assert!(Command::new("openssl").args(a.split(' ')).current_dir(&h).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().unwrap().success(), "{a}");
        for n in ["right", "wrong"] {
            run(&format!("req -x509 -newkey rsa:2048 -sha256 -nodes -days 30 -subj /CN={n} -keyout {n}.pem -out {n}.crt"));
            run(&format!("pkcs12 -export -inkey {n}.pem -in {n}.crt -passout pass:secret -name app -out {n}.p12"));
        }
        run("x509 -in right.crt -outform DER -out right.der");
        let cert = crate::localai_apk::sum_of(&fs::read(h.join("right.der")).unwrap());
        // An app in its folder, with what it's signed with written beside it.
        let d = dir(&h).join("lumen");
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("AndroidManifest.xml"), "<manifest package=\"com.ev.test\"/>").unwrap();
        let parted: Vec<String> = cert.as_bytes().chunks(2).map(|c| String::from_utf8_lossy(c).to_uppercase()).collect();
        fs::write(d.join("signing-cert.sha256"), parted.join(":") + "\n").unwrap();
        fs::create_dir_all(dir(&h).join(".forge")).unwrap();
        keep_note(&h, "lumen", &Saved::default()).unwrap();
        let app = phone_apps(&h).pop().unwrap();
        assert!(app.package == "com.ev.test" && app.cert.as_deref() == Some(&cert) && !app.has_key);
        assert!(give_key(&h, &app, &h.join("right.p12"), "nope").unwrap_err().contains("password"));
        assert!(give_key(&h, &app, &h.join("wrong.p12"), "secret").unwrap_err().contains("isn't the one"));
        assert!(give_key(&h, &app, &d.join("AndroidManifest.xml"), "secret").is_err() && key(&h, "com.ev.test").is_none());
        // As the text GitHub's secrets take, too.
        run("base64 -in right.p12 -out right.txt");
        for f in ["right.txt", "right.p12"] {
            give_key(&h, &app, &h.join(f), "secret\n").unwrap();
            assert!(phone_apps(&h)[0].has_key);
        }
        // What it signs says so.
        let page = "<!doctype html><title>Test</title><p>hi";
        let apk = crate::localai_apk::make(&h, &h.join("t.apk"), page).unwrap();
        let again = crate::localai_apk::sign_again(&apk, &key(&h, "com.ev.test").unwrap()).unwrap();
        assert_eq!(signed_with(&again).as_deref(), Some(cert.as_str()));
        assert!(signed_with(&apk).is_some_and(|c| c != cert) && signed_with(b"PK").is_none());
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(keys(&h).join("com.ev.test/key.pem")).unwrap().permissions().mode() & 0o777, 0o600);
        assert!(!keys(&h).join(".coming").exists());
        forget_key(&h, "com.ev.test");
        assert!(key(&h, "com.ev.test").is_none());
        let _ = fs::remove_dir_all(&h);
    }

    /// DISCOVERY_TRY_APK=an app, with signing-cert.sha256 of its code beside the folder it is in.
    #[test]
    #[ignore = "needs a real app"]
    fn a_real_app_is_signed_with_what_its_code_says() {
        let f = PathBuf::from(std::env::var_os("DISCOVERY_TRY_APK").unwrap());
        let says = f.parent().unwrap().parent().unwrap().join("signing-cert.sha256");
        assert_eq!(signed_with(&fs::read(&f).unwrap()), hex(&fs::read_to_string(says).unwrap()));
    }

    /// The code of a real public app fetched, twice, with a change in between.
    #[test]
    #[ignore = "needs the internet"]
    fn a_real_app_is_saved() {
        let h = std::env::temp_dir().join(format!("forge-code-real-{}", std::process::id()));
        let l = [Listed { name: "lumen".into(), owner: "myopic-menace".into(), branch: "main".into(), ..Default::default() }];
        let stop = AtomicBool::new(false);
        let r = save_all(&h, &l, &stop, &mut |_, n| eprintln!("{n}"));
        eprintln!("{r:?} {:?}", phone_apps(&h));
        fs::write(dir(&h).join("lumen/README.md"), "mine").unwrap();
        eprintln!("{:?} {:?}", changed(&h, "lumen"), save_all(&h, &l, &stop, &mut |_, _| {}));
        assert_eq!(fs::read_to_string(dir(&h).join("lumen/README.md")).unwrap(), "mine");
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn nothing_new_on_the_main_branch_makes_no_copy() {
        let h = place("same");
        let app = |pushed: &str| Listed { name: "lumen".into(), owner: "someone".into(), branch: "main".into(), pushed: pushed.into(), ..Default::default() };
        let send = |text: &str| {
            let d = scratch(&h).unwrap().join("app");
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("a.js"), text).unwrap();
            d
        };
        // A folder that was there before: one copy beside it, however often it's saved.
        fs::create_dir_all(dir(&h).join("lumen")).unwrap();
        fs::write(dir(&h).join("lumen/a.js"), "there before").unwrap();
        assert_eq!(put(&h, &app("1"), &send("one")).unwrap(), Went::Beside("lumen (from GitHub)".into()));
        assert_eq!(put(&h, &app("1"), &send("one")).unwrap(), Went::Same);
        assert_eq!(put(&h, &app("2"), &send("two")).unwrap(), Went::Beside("lumen (from GitHub)".into()));
        let _ = fs::remove_dir_all(dir(&h));
        // Changed here, and only another branch was pushed to.
        assert_eq!(put(&h, &app("1"), &send("one")).unwrap(), Went::New);
        fs::write(dir(&h).join("lumen/a.js"), "mine").unwrap();
        assert_eq!(put(&h, &app("2"), &send("one")).unwrap(), Went::Same);
        assert!(!dir(&h).join("lumen (from GitHub)").exists() && saved(&h, "lumen").unwrap().pushed == "2" && changed(&h, "lumen") == ["a.js"]);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn an_updated_app_is_whole_after_a_power_cut() {
        let app = |pushed: &str| Listed { name: "lumen".into(), owner: "someone".into(), branch: "main".into(), pushed: pushed.into(), ..Default::default() };
        let send = |h: &Path, text: &str| {
            let d = scratch(h).unwrap().join("app");
            fs::create_dir_all(&d).unwrap();
            fs::write(d.join("a.js"), text.repeat(3000)).unwrap();
            put(h, &app(text), &d).unwrap();
        };
        util::power::cut(
            "code",
            |m| send(m, "one"),
            |m| send(m, "two"),
            |m| {
                let now = fs::read_to_string(dir(m).join("lumen/a.js")).unwrap_or_default();
                assert!(now == "one".repeat(3000) || now == "two".repeat(3000), "{} letters", now.len());
            },
        );
    }
}
