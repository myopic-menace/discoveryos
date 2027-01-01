//! Models Ollama can run but can't fetch itself (build 5.106). Some makers on
//! Hugging Face split a model into several GGUF files, kept in a folder of
//! the repository; Ollama's hf.co downloads refuse those. For a model in the
//! shipped list with an "import" entry, Local AI fetches each file from
//! Hugging Face itself (at a fixed revision, so the checksums written in the
//! list always match), checks it, hands it to Ollama with /api/blobs and
//! drops its own copy, one file at a time so the drive never holds a whole
//! second copy. Then /api/create puts the files together as one model, with
//! the chat format Ollama uses for the model's family.
//!
//! A download that was cut short carries on from where it stopped: the part
//! waits in ~/.cache/discovery/model-import until Get is pressed again.

use crate::util;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const HF: &str = "https://huggingface.co";

/// Ollama 0.35 was the first to put a model together from split GGUF files.
const SPLIT_SINCE: (u32, u32) = (0, 35);

/// How to bring in a model Ollama can't fetch by name.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Import {
    /// "maker/repository" on Hugging Face.
    pub repo: String,
    /// A commit of that repository, so the files never change under the checksums.
    pub revision: String,
    pub files: Vec<File>,
    /// The first Ollama that knows this kind of model ("0.40.25").
    #[serde(default)]
    pub needs: String,
    /// Ollama's chat format for the family (its renderer and parser), e.g. "qwen4".
    #[serde(default)]
    pub renderer: String,
    #[serde(default)]
    pub parser: String,
    /// Settings the maker recommends (temperature and the like).
    #[serde(default)]
    pub parameters: Map<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct File {
    /// Path in the repository, e.g. "Q4_K_M/Model-Q4_K_M-00001-of-00002.gguf".
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

impl File {
    /// The name Ollama gets: split files keep their "-00001-of-00002.gguf" ending,
    /// which is how Ollama knows they belong together.
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

impl Import {
    pub fn url(&self, f: &File) -> String {
        format!("{HF}/{}/resolve/{}/{}", self.repo, self.revision, f.path)
    }

    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    fn split(&self) -> bool {
        self.files.iter().any(|f| f.name().contains("-of-"))
    }

    /// The /api/create request.
    pub fn create_body(&self, id: &str) -> Value {
        let files: Map<String, Value> = self.files.iter().map(|f| (f.name().to_string(), Value::String(format!("sha256:{}", f.sha256)))).collect();
        let mut b = json!({ "model": id, "files": files, "stream": true });
        if !self.renderer.is_empty() {
            b["renderer"] = json!(self.renderer);
        }
        if !self.parser.is_empty() {
            b["parser"] = json!(self.parser);
        }
        if !self.parameters.is_empty() {
            b["parameters"] = Value::Object(self.parameters.clone());
        }
        b
    }
}

/// Is this Ollama older than `needs`? Asked before the download, not after
/// 30 GB of it. A version that can't be read counts as new enough.
fn too_old(version: &str, needs: &str) -> bool {
    let n = |v: &str| -> Option<Vec<u32>> { v.trim().trim_start_matches('v').split('-').next()?.split('.').map(|x| x.parse().ok()).collect() };
    matches!((n(version), n(needs)), (Some(v), Some(w)) if v < w)
}

/// "0.40.22" or "0.40.23-rc0" -> (0, 40).
pub fn version_of(v: &str) -> Option<(u32, u32)> {
    let mut it = v.trim().trim_start_matches('v').split(['.', '-']);
    Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
}

fn ollama_version() -> Option<String> {
    let o = crate::localai::ollama_curl().args(["-sS", "--max-time", "4", &format!("{}/api/version", crate::localai::OLLAMA)]).stderr(Stdio::null()).output().ok()?;
    let v: Value = serde_json::from_slice(&o.stdout).ok()?;
    v["version"].as_str().map(str::to_string)
}

/// Does Ollama hold this file already (from an earlier Get that stopped later on)?
fn ollama_has(sha256: &str) -> bool {
    crate::localai::ollama_curl()
        .args(["-sS", "-o", "/dev/null", "-w", "%{http_code}", "--max-time", "10", "-I", &format!("{}/api/blobs/sha256:{sha256}", crate::localai::OLLAMA)])
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim() == "200")
        .unwrap_or(false)
}

/// Throw away what came of a paused one. What the engine has already stays: it
/// clears that away itself when no model uses it.
pub fn forget(imp: &Import) {
    for f in &imp.files {
        let _ = fs::remove_file(staging().join(&f.sha256));
    }
    let _ = fs::remove_dir(staging());
}

fn staging() -> PathBuf {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/tmp"));
    home.join(".cache/discovery/model-import")
}

/// Hand a checked file to Ollama. Ollama checks it again against the name.
fn upload(file: &Path, sha256: &str, stop: &AtomicBool) -> std::result::Result<(), String> {
    let mut child = crate::localai::ollama_curl()
        .args(["-sS", "-f", "-X", "POST", "-H", "Expect:", "--connect-timeout", "5", "-T"])
        .arg(file)
        .arg(format!("{}/api/blobs/sha256:{sha256}", crate::localai::OLLAMA))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl couldn't start: {e}"))?;
    loop {
        if stop.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(crate::localai::STOPPED.into());
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(300)),
            Err(e) => return Err(e.to_string()),
        }
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if o.status.success() {
        Ok(())
    } else {
        let e = String::from_utf8_lossy(&o.stderr).trim().trim_start_matches("curl: ").to_string();
        Err(if e.to_lowercase().contains("no space") || e.contains("507") { "Ollama's drive is full. Remove a model you don't use, or make room, then try again.".into() } else { format!("Ollama didn't take the model's file ({e}). Try again.") })
    }
}

/// Fetch, check and hand over each file, then have Ollama make the model.
/// `progress(done, total)` in bytes.
pub fn import(id: &str, imp: &Import, stop: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> std::result::Result<(), String> {
    if imp.split() || !imp.needs.is_empty() {
        match ollama_version() {
            None => return Err("Local AI's engine (Ollama) isn't answering. Restart the computer, then try again.".into()),
            Some(v) if too_old(&v, &imp.needs) || imp.split() && version_of(&v).is_some_and(|n| n < SPLIT_SINCE) => {
                return Err(format!("This model needs a newer Ollama than this computer has ({v}). Install the updates, then try again."));
            }
            _ => {}
        }
    }
    let dir = staging();
    fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make a folder for the download: {e}"))?;
    let total = imp.bytes();
    // Room in the home folder for the biggest file still to come (one at a time).
    let biggest = imp.files.iter().filter(|f| !ollama_has(&f.sha256)).map(|f| f.bytes - fs::metadata(dir.join(&f.sha256)).map(|m| m.len().min(f.bytes)).unwrap_or(0)).max().unwrap_or(0);
    if let Ok(free) = util::free_bytes(&dir) {
        if biggest > 0 && free < biggest + (2 << 30) {
            return Err(format!("There isn't room to download it: it needs about {} free in your home folder.", util::human_size(biggest + (2 << 30))));
        }
    }
    let mut before = 0u64;
    // The drive with the models can be pulled out on the way. What came waits
    // in the home folder, and goes over once the drive is back: asked while it
    // is away, the engine would seem to have none of it.
    let drive_back = || if crate::localai_place::missing_now().is_none() || crate::localai_place::wait_back(stop) { Ok(()) } else { Err(crate::localai::STOPPED.to_string()) };
    for f in &imp.files {
        drive_back()?;
        if !ollama_has(&f.sha256) {
            let part = dir.join(&f.sha256);
            let whole = fs::metadata(&part).map(|m| m.len() == f.bytes).unwrap_or(false) && crate::localai_addons::sha256(&part).as_deref() == Some(f.sha256.as_str());
            if !whole {
                let url = imp.url(f);
                let code = util::download_carrying_on(&part, 5, true, || crate::localai_addons::fetch(&url, &part, stop, &mut |n| progress(before + n.min(f.bytes), total)).map_err(util::Error)).map_err(|e| e.0)?;
                if stop.load(Ordering::Relaxed) {
                    return Err(crate::localai::STOPPED.into());
                }
                if code == 23 {
                    return Err(crate::localai_addons::DRIVE_FULL.into());
                }
                if code != 0 {
                    return Err("The download couldn't reach Hugging Face. When the computer is online again, try once more: it carries on where it stopped.".into());
                }
                if crate::localai_addons::sha256(&part).as_deref() != Some(f.sha256.as_str()) {
                    let _ = fs::remove_file(&part);
                    return Err(format!("{} didn't arrive whole, so it was thrown away. Try again.", f.name()));
                }
            }
            drive_back()?;
            if let Err(e) = upload(&part, &f.sha256, stop) {
                if stop.load(Ordering::Relaxed) || crate::localai_place::missing_now().is_none() {
                    return Err(e);
                }
                drive_back()?;
                upload(&part, &f.sha256, stop)?;
            }
            // Ollama's own copy has to be on the drive before this one goes.
            util::settle_all();
            let _ = fs::remove_file(&part);
        }
        before += f.bytes;
        progress(before, total);
    }
    let _ = fs::remove_dir(&dir);
    drive_back()?;
    let (mut err, mut made) = (None, false);
    let r = crate::localai::stream_lines(&format!("{}/api/create", crate::localai::OLLAMA), &[], &imp.create_body(id), stop, &mut |line| {
        let v: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        if let Some(e) = v["error"].as_str() {
            err = Some(e.to_string());
        }
        made |= v["status"] == "success";
    });
    if err.is_none() && !made && stop.load(Ordering::Relaxed) {
        return Err(crate::localai::STOPPED.into());
    }
    if err.is_some() || r.is_err() {
        if let Some(w) = crate::localai_place::missing_now() {
            return Err(format!("{w} Then try again: nothing has to be downloaded twice."));
        }
    }
    if let Some(e) = err {
        return Err(format!("Ollama couldn't put the model together: {e}"));
    }
    r.map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Import {
        serde_json::from_value(json!({
            "repo": "maker/Model-GGUF",
            "revision": "abc123",
            "files": [
                {"path": "Q4_K_M/Model-Q4_K_M-00001-of-00002.gguf", "sha256": "aa", "bytes": 10},
                {"path": "Q4_K_M/Model-Q4_K_M-00002-of-00002.gguf", "sha256": "bb", "bytes": 5},
                {"path": "mmproj-Q8_0.gguf", "sha256": "cc", "bytes": 1}
            ],
            "renderer": "qwen4",
            "parser": "qwen4",
            "parameters": {"temperature": 0.8}
        }))
        .unwrap()
    }

    #[test]
    fn files_keep_their_split_names_and_a_fixed_revision() {
        let i = sample();
        assert_eq!(i.url(&i.files[0]), "https://huggingface.co/maker/Model-GGUF/resolve/abc123/Q4_K_M/Model-Q4_K_M-00001-of-00002.gguf");
        assert_eq!(i.bytes(), 16);
        assert!(i.split());
        let b = i.create_body("model-unbound:35b");
        assert_eq!(b["files"]["Model-Q4_K_M-00002-of-00002.gguf"], "sha256:bb");
        assert_eq!(b["files"]["mmproj-Q8_0.gguf"], "sha256:cc");
        assert_eq!(b["renderer"], "qwen4");
        assert_eq!(b["parameters"]["temperature"], 0.8);
    }

    #[test]
    fn ollama_versions_compare() {
        assert_eq!(version_of("0.40.22"), Some((0, 40)));
        assert_eq!(version_of("v0.40.23-rc0"), Some((0, 40)));
        assert!(version_of("0.34.9").unwrap() < SPLIT_SINCE);
        assert!(version_of("0.35.0").unwrap() >= SPLIT_SINCE);
        assert_eq!(version_of("dev"), None);
        assert!(too_old("0.40.9", "0.40.25") && too_old("0.39.30", "0.40.25"));
        assert!(!too_old("0.40.25-rc1", "0.40.25") && !too_old("0.41.0", "0.40.25") && !too_old("dev", "0.40.25") && !too_old("0.40.9", ""));
    }
}
