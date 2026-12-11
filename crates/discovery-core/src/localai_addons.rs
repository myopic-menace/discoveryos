//! Local AI's add-ons (build 5.86): the voice (hearing and speaking) and
//! Make pictures. Each is a few big files from their makers' own releases,
//! fetched only when the person asks for it in Settings, checked against
//! the checksum written here, and kept in the person's own home folder
//! (~/.local/share/discovery/local-ai-addons, outside what backups copy):
//! nothing is installed on the system, and Remove takes it all away.
//!
//!   voice/     sherpa-onnx (runs the voice models), Parakeet (hearing,
//!              English) and Kokoro (speaking, eleven English voices)
//!   pictures/  stable-diffusion.cpp built for Vulkan, FLUX.2 klein 4B
//!              (draws and edits pictures; Apache 2.0) and the Qwen3 4B
//!              text reader and picture decoder it needs

use crate::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What to do with a downloaded file.
#[derive(Debug, Clone, PartialEq)]
pub enum Unpack {
    /// Keep it as it is, under this name.
    Keep(&'static str),
    /// An archive (tar.bz2 or zip): unpack it into this folder ("" = the add-on's own).
    Into(&'static str),
}

#[derive(Debug, Clone)]
pub struct Part {
    pub url: String,
    pub sha256: &'static str,
    pub bytes: u64,
    pub unpack: Unpack,
}

#[derive(Debug, Clone)]
pub struct Addon {
    /// Its folder name, and its name in prefs: "voice" or "pictures".
    pub key: &'static str,
    pub name: &'static str,
    pub parts: Vec<Part>,
}

impl Addon {
    pub fn bytes(&self) -> u64 {
        self.parts.iter().map(|p| p.bytes).sum()
    }
}

/// sherpa-onnx 1.13.8, the last before 2.0: 2.0 dropped espeak-ng for
/// Kokoro (its --kokoro-data-dir is ignored and English needs a lexicon or
/// an outside phonemizer), so every sentence failed with "No lexicon
/// available" (5.90, found on Ev's computers).
const SHERPA_VERSION: &str = "v1.13.8";
const SHERPA: &str = "sherpa-onnx-v1.13.8-linux-x64-shared";
const SD: &str = "https://github.com/leejet/stable-diffusion.cpp/releases/download/master-920-2f88688/sd-master-2f88688-bin-Linux-Ubuntu-24.04-x86_64-vulkan.zip";
const HF: &str = "https://huggingface.co";

/// Hearing and speaking, about 0.6 GB.
pub fn voice() -> Addon {
    let gh = "https://github.com/k2-fsa/sherpa-onnx/releases/download";
    Addon {
        key: "voice",
        name: "Voice",
        parts: vec![
            Part { url: format!("{gh}/{SHERPA_VERSION}/{SHERPA}.tar.bz2"), sha256: "c0bdb7907d3a74bba1d55d22bf4d9fa75586cf1530614ebe88a27b9118e015c4", bytes: 28_156_791, unpack: Unpack::Into("") },
            Part { url: format!("{gh}/asr-models/sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8.tar.bz2"), sha256: "6fc4426b54aa549a0019b8a75b8dea59164e71790a37ac56a045ad57f915f714", bytes: 482_440_461, unpack: Unpack::Into("") },
            Part { url: format!("{gh}/tts-models/kokoro-int8-en-v0_19.tar.bz2"), sha256: "c9f0dd393615805b0bab050c340834d5e684e732aec91c0e860cd30e982c08bd", bytes: 103_248_205, unpack: Unpack::Into("") },
        ],
    }
}

/// Making and changing pictures, about 5.3 GB.
pub fn pictures() -> Addon {
    Addon {
        key: "pictures",
        name: "Make pictures",
        parts: vec![
            Part { url: SD.to_string(), sha256: "81187de7eef5828816858de076c6d7efe4ee29e1536d22f86338960d5119c574", bytes: 38_653_170, unpack: Unpack::Into("sd") },
            Part { url: format!("{HF}/leejet/FLUX.2-klein-4B-GGUF/resolve/main/flux-2-klein-4b-Q4_0.gguf"), sha256: "d1023499ef3f2f82ff7c50e6778495195c1b6cc34835741778868428111f9ff4", bytes: 2_460_378_560, unpack: Unpack::Keep("flux-2-klein-4b-Q4_0.gguf") },
            Part { url: format!("{HF}/unsloth/Qwen3-4B-GGUF/resolve/main/Qwen3-4B-Q4_K_M.gguf"), sha256: "f6f851777709861056efcdad3af01da38b31223a3ba26e61a4f8bf3a2195813a", bytes: 2_497_281_312, unpack: Unpack::Keep("Qwen3-4B-Q4_K_M.gguf") },
            Part { url: format!("{HF}/Comfy-Org/flux2-klein-4B/resolve/main/split_files/vae/flux2-vae.safetensors"), sha256: "868fe7b343cc8f3a19dbcfcafbc3d5f888802be3f89bd81b65b3621a066ce8f3", bytes: 336_211_292, unpack: Unpack::Keep("flux2-vae.safetensors") },
        ],
    }
}

pub fn root(home: &Path) -> PathBuf {
    home.join(".local/share/discovery/local-ai-addons")
}

pub fn dir(home: &Path, key: &str) -> PathBuf {
    root(home).join(key)
}

fn marker(home: &Path, key: &str) -> PathBuf {
    dir(home, key).join(".ready")
}

/// Downloaded, checked and unpacked, with the programs this build uses.
pub fn ready(home: &Path, key: &str) -> bool {
    marker(home, key).exists() && (key != "voice" || voice_files(home).tts.exists())
}

/// Got before, but a newer build needs a different piece of it (the voice
/// engine in 5.90): Get again fetches only what changed.
pub fn needs_update(home: &Path, key: &str) -> bool {
    marker(home, key).exists() && !ready(home, key)
}

/// The folder an archive unpacks to: its name without .tar.bz2.
fn archive_stem(p: &Part) -> String {
    let n = part_name(p);
    n.strip_suffix(".tar.bz2").unwrap_or(&n).to_string()
}

/// Paths inside the voice add-on.
pub struct VoiceFiles {
    pub tts: PathBuf,
    pub stt: PathBuf,
    pub kokoro: PathBuf,
    pub parakeet: PathBuf,
}

pub fn voice_files(home: &Path) -> VoiceFiles {
    let d = dir(home, "voice");
    VoiceFiles {
        tts: d.join(SHERPA).join("bin/sherpa-onnx-offline-tts"),
        stt: d.join(SHERPA).join("bin/sherpa-onnx-offline"),
        kokoro: d.join("kokoro-int8-en-v0_19"),
        parakeet: d.join("sherpa-onnx-nemo-parakeet-tdt-0.6b-v2-int8"),
    }
}

/// Paths inside the pictures add-on.
pub struct PictureFiles {
    pub cli: PathBuf,
    pub model: PathBuf,
    pub llm: PathBuf,
    pub vae: PathBuf,
}

pub fn picture_files(home: &Path) -> PictureFiles {
    let d = dir(home, "pictures");
    PictureFiles { cli: d.join("sd/sd-cli"), model: d.join("flux-2-klein-4b-Q4_0.gguf"), llm: d.join("Qwen3-4B-Q4_K_M.gguf"), vae: d.join("flux2-vae.safetensors") }
}

/// Can this computer make pictures well enough to offer it? A graphics
/// chip Vulkan can use (any card under /sys/class/drm with a driver) and
/// 16 GB of memory, since the drawing model and the chat model take turns.
pub fn pictures_fit() -> bool {
    let ram = fs::read_to_string("/proc/meminfo").ok().and_then(|m| m.lines().find(|l| l.starts_with("MemTotal:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|k| k.parse::<u64>().ok())).unwrap_or(0) * 1024;
    let gpu = fs::read_dir("/sys/class/drm").map(|d| d.flatten().any(|e| e.file_name().to_string_lossy().starts_with("card") && e.path().join("device/driver").exists())).unwrap_or(false);
    gpu && ram >= 15 << 30
}

fn sha256(p: &Path) -> Option<String> {
    let o = Command::new("sha256sum").arg("--").arg(p).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).split_whitespace().next().unwrap_or("").to_ascii_lowercase())
}

fn part_name(p: &Part) -> String {
    p.url.rsplit('/').next().unwrap_or("part").to_string()
}

/// Fetch, check and unpack an add-on. `progress(done, total)` in bytes.
/// A download that was cut short carries on from where it stopped next time.
pub fn install(home: &Path, a: &Addon, stop: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> std::result::Result<(), String> {
    let d = dir(home, a.key);
    let parts_dir = root(home).join(".parts");
    fs::create_dir_all(&d).and_then(|_| fs::create_dir_all(&parts_dir)).map_err(|e| format!("Couldn't make the add-on's folder: {e}"))?;
    let total = a.bytes();
    let have: u64 = a.parts.iter().map(|p| fs::metadata(parts_dir.join(part_name(p))).map(|m| m.len().min(p.bytes)).unwrap_or(0)).sum();
    // Room for what is left to fetch, the unpacked copies and some to spare.
    let need = (total - have.min(total)) + a.parts.iter().filter(|p| matches!(p.unpack, Unpack::Into(_))).map(|p| p.bytes * 2).sum::<u64>() + (2 << 30);
    if let Ok(free) = util::free_bytes(home) {
        if free < need {
            return Err(format!("There isn't room for it: it needs about {} free in your home folder.", util::human_size(need)));
        }
    }
    // Got before: archives already unpacked stay as they are.
    let had = marker(home, a.key).exists();
    let mut before = 0u64;
    for p in &a.parts {
        let file = parts_dir.join(part_name(p));
        let done_already = match &p.unpack {
            Unpack::Keep(n) => {
                let kept = d.join(n);
                fs::metadata(&kept).map(|m| m.len() == p.bytes).unwrap_or(false)
                    && sha256(&kept).as_deref() == Some(p.sha256)
            },
            Unpack::Into(sub) => had && sub.is_empty() && d.join(archive_stem(p)).is_dir(),
        };
        if !done_already {
            let code = util::download_carrying_on(&file, 5, true, || fetch(&p.url, &file, stop, &mut |n| progress(before + n.min(p.bytes), total)).map_err(util::Error)).map_err(|e| e.0)?;
            if stop.load(Ordering::Relaxed) {
                return Err("Stopped.".into());
            }
            if code != 0 {
                return Err("The download didn't finish. Check the internet connection and press Get again; it carries on from where it stopped.".into());
            }
            if sha256(&file).as_deref() != Some(p.sha256) {
                let _ = fs::remove_file(&file);
                return Err(format!("{} didn't arrive whole, so it was thrown away. Press Get to try again.", part_name(p)));
            }
            match &p.unpack {
                Unpack::Keep(n) => fs::rename(&file, d.join(n)).map_err(|e| format!("Couldn't keep {n}: {e}"))?,
                Unpack::Into(sub) => {
                    let into = if sub.is_empty() { d.clone() } else { d.join(sub) };
                    let _ = fs::create_dir_all(&into);
                    let ok = unpack(&file, &into);
                    if !ok {
                        return Err(format!("{} couldn't be unpacked.", part_name(p)));
                    }
                    let _ = fs::remove_file(&file);
                }
            }
        }
        before += p.bytes;
        progress(before, total);
    }
    // Programs in archives keep their marks, but be sure.
    for exe in [voice_files(home).tts, voice_files(home).stt, picture_files(home).cli] {
        if exe.exists() {
            let _ = Command::new("chmod").arg("+x").arg(&exe).status();
        }
    }
    let _ = fs::remove_dir(&parts_dir);
    // An older engine left from before goes.
    if a.key == "voice" {
        if let Ok(rd) = fs::read_dir(&d) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if n.starts_with("sherpa-onnx-v") && n != SHERPA {
                    let _ = fs::remove_dir_all(e.path());
                }
            }
        }
    }
    fs::write(marker(home, a.key), b"").map_err(|e| e.to_string())
}

/// Unpack a tar or zip archive: bsdtar (with pacman, so always on Arch)
/// reads both; GNU tar and unzip otherwise.
fn unpack(file: &Path, into: &Path) -> bool {
    let run = |c: &mut Command| c.stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    if util::have("bsdtar") {
        return run(Command::new("bsdtar").arg("-xf").arg(file).arg("-C").arg(into));
    }
    if file.to_string_lossy().ends_with(".zip") {
        return run(Command::new("unzip").arg("-oq").arg(file).arg("-d").arg(into));
    }
    run(Command::new("tar").arg("-xf").arg(file).arg("-C").arg(into))
}

/// One curl run, carrying on from what `to` already holds.
fn fetch(url: &str, to: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(u64)) -> std::result::Result<i32, String> {
    let mut child = Command::new("curl")
        .args(["-fsSL", "-C", "-", "--connect-timeout", "20", "--speed-limit", "1024", "--speed-time", "60", "-o"])
        .arg(to)
        .arg(url)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("curl couldn't start: {e}"))?;
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(0);
        }
        progress(fs::metadata(to).map(|m| m.len()).unwrap_or(0));
        match child.try_wait() {
            Ok(Some(s)) => return Ok(s.code().unwrap_or(1)),
            Ok(None) => std::thread::sleep(Duration::from_millis(300)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Take an add-on away again.
pub fn remove(home: &Path, key: &str) {
    let _ = fs::remove_dir_all(dir(home, key));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-addon-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn an_addon_arrives_checked_and_unpacked() {
        let src = tmp("src");
        fs::write(src.join("model.bin"), b"weights").unwrap();
        fs::create_dir_all(src.join("pack/bin")).unwrap();
        fs::write(src.join("pack/bin/tool"), b"#!/bin/sh\n").unwrap();
        assert!(Command::new("tar").arg("-cjf").arg(src.join("pack.tar.bz2")).arg("-C").arg(&src).arg("pack").status().unwrap().success());
        let part = |f: &str, unpack| Part { url: format!("file://{}", src.join(f).display()), sha256: Box::leak(sha256(&src.join(f)).unwrap().into_boxed_str()), bytes: fs::metadata(src.join(f)).unwrap().len(), unpack };
        let a = Addon { key: "pictures", name: "Pictures", parts: vec![part("model.bin", Unpack::Keep("model.bin")), part("pack.tar.bz2", Unpack::Into(""))] };
        let home = tmp("home");
        let mut last = (0, 0);
        install(&home, &a, &AtomicBool::new(false), &mut |d, t| last = (d, t)).unwrap();
        assert!(ready(&home, "pictures"));
        assert_eq!(fs::read(dir(&home, "pictures").join("model.bin")).unwrap(), b"weights");
        assert!(dir(&home, "pictures").join("pack/bin/tool").exists());
        assert_eq!(last.0, last.1);
        remove(&home, "pictures");
        assert!(!ready(&home, "pictures"));
    }

    #[test]
    fn a_new_voice_engine_comes_without_fetching_the_voices_again() {
        // A voice got with 5.86: the old engine, the models, the marker.
        let home = tmp("upgrade");
        let d = dir(&home, "voice");
        fs::create_dir_all(d.join("sherpa-onnx-v2.0.3-linux-x64-shared/bin")).unwrap();
        fs::create_dir_all(d.join("kokoro-int8-en-v0_19")).unwrap();
        fs::write(marker(&home, "voice"), b"").unwrap();
        assert!(!ready(&home, "voice") && needs_update(&home, "voice"));
        // The new engine as an archive; the models' address leads nowhere, so fetching them would fail.
        let src = tmp("upsrc");
        fs::create_dir_all(src.join(format!("{SHERPA}/bin"))).unwrap();
        fs::write(src.join(format!("{SHERPA}/bin/sherpa-onnx-offline-tts")), b"#!/bin/sh\n").unwrap();
        fs::write(src.join(format!("{SHERPA}/bin/sherpa-onnx-offline")), b"#!/bin/sh\n").unwrap();
        let tarball = src.join(format!("{SHERPA}.tar.bz2"));
        assert!(Command::new("tar").arg("-cjf").arg(&tarball).arg("-C").arg(&src).arg(SHERPA).status().unwrap().success());
        let a = Addon {
            key: "voice",
            name: "Voice",
            parts: vec![
                Part { url: format!("file://{}", tarball.display()), sha256: Box::leak(sha256(&tarball).unwrap().into_boxed_str()), bytes: fs::metadata(&tarball).unwrap().len(), unpack: Unpack::Into("") },
                Part { url: format!("file://{}/kokoro-int8-en-v0_19.tar.bz2", src.join("missing").display()), sha256: "00", bytes: 10, unpack: Unpack::Into("") },
            ],
        };
        install(&home, &a, &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        assert!(ready(&home, "voice"));
        assert!(!d.join("sherpa-onnx-v2.0.3-linux-x64-shared").exists(), "the old engine is gone");
        assert!(d.join("kokoro-int8-en-v0_19").exists());
        let _ = fs::remove_dir_all(&home);
        let _ = fs::remove_dir_all(&src);
    }

    #[test]
    fn a_damaged_download_is_thrown_away() {
        let src = tmp("bad");
        fs::write(src.join("model.bin"), b"weights").unwrap();
        let a = Addon { key: "pictures", name: "Pictures", parts: vec![Part { url: format!("file://{}", src.join("model.bin").display()), sha256: "00", bytes: 7, unpack: Unpack::Keep("model.bin") }] };
        let home = tmp("badhome");
        let e = install(&home, &a, &AtomicBool::new(false), &mut |_, _| {}).unwrap_err();
        assert!(e.contains("didn't arrive whole"), "{e}");
        assert!(!ready(&home, "pictures"));
    }

    #[test]
    fn the_real_addons_are_sized_and_pinned() {
        for a in [voice(), pictures()] {
            assert!(a.parts.iter().all(|p| p.sha256.len() == 64 && p.url.starts_with("https://")));
        }
        assert!(voice().bytes() < 700_000_000);
        assert!(pictures().bytes() > 5_000_000_000 && pictures().bytes() < 6_000_000_000);
    }
}
