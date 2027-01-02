//! Finding things in the person's own files by what they mean (5.122):
//! "what did the landlord say about the deposit?" finds the lease's page 4
//! even when the words differ.
//!
//! The shared folders (Ground Control › AI helpers, the same ones Local AI
//! may read) are read once, cut into passages of a few paragraphs, and each
//! passage is turned into a list of numbers (an "embedding") by a small
//! model, EmbeddingGemma, through Ollama. A question is turned into numbers
//! the same way, and the passages whose numbers point the same way are the
//! ones that mean the same thing. A few words in common count a little too,
//! so names and numbers still find their file.
//!
//! - The small model runs on the processor, never the graphics card, so it
//!   never pushes the chat model out of the card's memory.
//! - Scanned PDFs and photos of pages are read by their letters (tesseract),
//!   when it is on the computer.
//! - The index is kept in ~/.cache/discovery/local-ai-index, readable only
//!   by the person, outside what backups copy: it can always be made again.
//!   Files no longer shared drop out of answers at once, and out of the
//!   index at its next update.
//! - Only changed files are read again: on opening Local AI (at most every
//!   few hours) and at night (discovery-ai-index.timer).

use crate::localai::{self, ExtractError};
use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

/// The model that turns text into numbers (about 0.6 GB).
pub const MODEL: &str = "embeddinggemma";
pub const MODEL_GB: f64 = 0.6;
/// How many numbers are kept for each passage. EmbeddingGemma is trained so
/// that its first 256 numbers still carry the meaning, at a third of the room.
pub const DIMS: usize = 256;
const FORMAT: u32 = 1;
/// About how long a passage is, in characters, and how much of the one
/// before it it repeats, so a sentence cut in two is still found.
const CHUNK: usize = 1100;
const OVERLAP: usize = 160;
/// A very long file gives no more passages than this (the start of a book is
/// still found; the rest is a job for reading the file itself).
const MAX_CHUNKS_PER_FILE: usize = 600;
const MAX_FILES: usize = 30_000;
const MAX_CHUNKS: usize = 200_000;
const MAX_FILE_BYTES: u64 = 50 << 20;
/// Passages sent to the model at once.
const BATCH: usize = 24;
/// Opening Local AI updates the index when it is older than this.
const STALE_SECS: i64 = 6 * 3600;

/// Files read as text by their name.
const TEXT_EXT: [&str; 22] = ["txt", "md", "markdown", "csv", "tsv", "json", "html", "htm", "xml", "rtf", "log", "org", "tex", "ini", "yaml", "yml", "toml", "eml", "srt", "vtt", "py", "sh"];
const DOC_EXT: [&str; 10] = ["pdf", "docx", "odt", "doc", "xlsx", "xls", "ods", "pptx", "ppt", "odp"];

pub fn dir(home: &Path) -> PathBuf {
    home.join(".cache/discovery/local-ai-index")
}

// ---------------------------------------------------------------- the store

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FileEntry {
    pub path: String,
    pub len: u64,
    pub mtime: i64,
    /// To the nanosecond, for a file put in another's place with the same
    /// length and time. Not the drive's or the file's number: those are others
    /// each time a USB drive is plugged in. Older indexes lack this, so they
    /// need one verified reread before their passages can be reused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    identity: Option<FileIdentity>,
    /// Its passages: chunks[first .. first + count].
    pub first: u32,
    pub count: u32,
    /// Why it has none, in plain words ("" when it has some).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub skipped: String,
    /// For a file with no passages: when it was tried, and what there was to
    /// read it with then (see `reader`), so it is tried again when that helps.
    #[serde(default, skip_serializing_if = "is_none64")]
    pub tried: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub with: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FileIdentity {
    mtime_ns: i64,
    ctime: i64,
    ctime_ns: i64,
}

impl FileIdentity {
    fn from_metadata(m: &fs::Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self { mtime_ns: m.mtime_nsec(),
            ctime: m.ctime(), ctime_ns: m.ctime_nsec() }
    }
}

fn is_none64(n: &i64) -> bool {
    *n == 0
}

const FULL: &str = "The search is full: share fewer folders to include it.";
const NOT_TAKEN: &str = "The search model couldn't take it in.";

/// What there is on this computer to read documents with.
fn reader() -> String {
    [(crate::office::available(), "office"), (localai::ocr_ready(), "scans"), (util::have("pdftotext"), "pdf")].iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(" ")
}

/// Is a file that couldn't be read worth another try though it hasn't
/// changed? Yes when there is something new to read it with (an office app
/// or the scan reader was added), when the search was only full, and once a
/// week when the reason may have passed by itself.
fn try_again(f: &FileEntry, reader: &str, now: i64) -> bool {
    if f.skipped.is_empty() {
        return false;
    }
    let passing = [NOT_TAKEN, ExtractError::Timeout.words(), ExtractError::Changed.words(), ExtractError::Unreadable.words(), ExtractError::CacheFull.words()];
    f.skipped == FULL || reader.split(' ').any(|r| !r.is_empty() && !f.with.split(' ').any(|w| w == r)) || passing.contains(&f.skipped.as_str()) && now - f.tried > 7 * 86400
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    /// The page (PDFs and scans), 0 when the file has none.
    #[serde(default)]
    pub page: u32,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub format: u32,
    pub model: String,
    pub dims: usize,
    pub updated: i64,
    pub files: Vec<FileEntry>,
    pub chunks: Vec<Chunk>,
    /// The file with the numbers that belong to this list.
    #[serde(default, skip_serializing)]
    pub numbers: String,
}

#[derive(Debug, Clone, Default)]
pub struct Store {
    pub meta: Meta,
    /// DIMS numbers for each chunk, one after another, each list of length 1.
    pub vectors: Vec<f32>,
}

impl Store {
    pub fn load(home: &Path) -> Option<Store> {
        let d = dir(home);
        let meta: Meta = serde_json::from_slice(&fs::read(d.join("meta.json")).ok()?).ok()?;
        if meta.format != FORMAT || meta.model != MODEL || meta.dims != DIMS {
            return None;
        }
        let numbers = if meta.numbers.is_empty() { "vectors.bin" } else { &meta.numbers };
        if numbers.contains('/') {
            return None;
        }
        let bytes = fs::read(d.join(numbers)).ok()?;
        if bytes.len() != meta.chunks.len() * DIMS * 4 {
            return None;
        }
        let vectors = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        Some(Store { meta, vectors })
    }

    pub fn save(&self, home: &Path) -> Result<()> {
        let d = dir(home);
        make_private_dir(&d)?;
        let mut bytes = Vec::with_capacity(self.vectors.len() * 4);
        for v in &self.vectors {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        // The numbers under a new name first, then the list that names them:
        // a stop between the two leaves the index from before. (With one name
        // for all, new numbers could stand beside the old list, and be taken
        // for its own when there were as many.)
        let numbers = format!("vectors-{}.bin", crate::localai::new_id(""));
        util::write_atomic(&d.join(&numbers), &bytes, 0o600)?;
        #[derive(Serialize)]
        struct Named<'a> {
            #[serde(flatten)]
            meta: &'a Meta,
            numbers: &'a str,
        }
        util::write_atomic(&d.join("meta.json"), serde_json::to_string(&Named { meta: &self.meta, numbers: &numbers })?.as_bytes(), 0o600)?;
        for e in fs::read_dir(&d).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with("vectors") && n != numbers || n.starts_with(".vectors") {
                let _ = fs::remove_file(e.path());
            }
        }
        Ok(())
    }

    /// Save what an update made of `old`. A look that found every file as it
    /// was (most nights) leaves the index alone and only notes the time:
    /// with many files it is hundreds of MB, written again for nothing.
    fn save_after(&self, old: Option<&Store>, home: &Path) -> Result<()> {
        if old.is_some_and(|o| o.meta.updated > 0 && o.meta.files == self.meta.files) {
            return util::write_atomic(&looked_path(home), self.meta.updated.to_string().as_bytes(), 0o600);
        }
        self.save(home)
    }

    fn vector(&self, i: usize) -> &[f32] {
        &self.vectors[i * DIMS..(i + 1) * DIMS]
    }

    /// The file a passage belongs to.
    fn file_of(&self, chunk: usize) -> Option<&FileEntry> {
        let c = chunk as u32;
        let i = self.meta.files.partition_point(|f| f.first + f.count <= c);
        self.meta.files.get(i).filter(|f| f.count > 0 && f.first <= c)
    }
}

fn looked_path(home: &Path) -> PathBuf {
    dir(home).join("looked")
}

/// When the files were last looked through, changed or not.
fn last_looked(home: &Path, meta_updated: i64) -> i64 {
    let looked = fs::read_to_string(looked_path(home)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    // Without an index, an earlier look says nothing.
    if meta_updated > 0 { meta_updated.max(looked) } else { 0 }
}

/// Files read since the last save after which a long first read is saved
/// again: a fifth of what is there, so all these saves together stay a few
/// times the index's size however many files there are.
fn save_every(files: usize) -> usize {
    (files / 5).max(200)
}

fn make_private_dir(d: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::create_dir_all(d)?;
    fs::set_permissions(d, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

// ---------------------------------------------------------------- passages

/// Cut a file's text into passages, keeping each page's number. Pages are
/// split by form feeds (what the PDF reader puts between pages).
pub fn passages(text: &str) -> Vec<Chunk> {
    let pages: Vec<&str> = text.split('\u{c}').collect();
    let numbered = pages.iter().filter(|p| !p.trim().is_empty()).count() > 1;
    let mut out = Vec::new();
    for (i, page) in pages.iter().enumerate() {
        let n = if numbered { i as u32 + 1 } else { 0 };
        // The PDF reader keeps columns apart with runs of spaces.
        let clean: Vec<String> = page.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
        let mut buf = String::new();
        let mut paras: Vec<String> = Vec::new();
        for l in clean {
            if l.is_empty() {
                if !buf.is_empty() {
                    paras.push(std::mem::take(&mut buf));
                }
            } else {
                if !buf.is_empty() {
                    buf.push(' ');
                }
                buf.push_str(&l);
            }
        }
        if !buf.is_empty() {
            paras.push(buf);
        }
        let mut cur = String::new();
        let flush = |cur: &mut String, out: &mut Vec<Chunk>| {
            if cur.trim().chars().filter(|c| c.is_alphanumeric()).count() >= 20 {
                out.push(Chunk { page: n, text: cur.trim().to_string() });
            }
            let tail = tail_of(cur, OVERLAP);
            *cur = tail;
        };
        for p in paras {
            // A paragraph longer than a passage is cut at sentence ends.
            for piece in pieces(&p, CHUNK) {
                if !cur.is_empty() && cur.len() + piece.len() + 1 > CHUNK {
                    flush(&mut cur, &mut out);
                }
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(&piece);
            }
        }
        if cur.len() > OVERLAP || out.last().map(|c| c.page != n).unwrap_or(true) {
            flush(&mut cur, &mut out);
        }
        if out.len() >= MAX_CHUNKS_PER_FILE {
            out.truncate(MAX_CHUNKS_PER_FILE);
            break;
        }
    }
    out
}

/// The end of a passage, from a word start, to begin the next one with.
fn tail_of(s: &str, n: usize) -> String {
    if s.len() <= n {
        return String::new();
    }
    let mut start = s.len() - n;
    while !s.is_char_boundary(start) {
        start += 1;
    }
    match s[start..].find(' ') {
        Some(i) => s[start + i + 1..].to_string(),
        None => String::new(),
    }
}

/// A long paragraph in pieces no longer than `max`, cut after a sentence
/// where there is one, else after a word, else anywhere (on a char boundary).
fn pieces(p: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = p.trim();
    while rest.len() > max {
        let mut end = max;
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let head = &rest[..end];
        let cut = head.rfind(". ").map(|i| i + 1).filter(|&i| i > max / 3).or_else(|| head.rfind(' ').filter(|&i| i > max / 3)).unwrap_or(end);
        out.push(rest[..cut].trim().to_string());
        rest = rest[cut..].trim_start();
    }
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

// ---------------------------------------------------------------- the model

/// Is the small model downloaded?
pub fn model_ready() -> bool {
    let Ok(o) = crate::localai::ollama_curl().args(["-sS", "--max-time", "4", &format!("{}/api/tags", localai::OLLAMA)]).stderr(Stdio::null()).output() else { return false };
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    v["models"].as_array().map(|a| a.iter().any(|m| !localai::remote_ollama_entry(m) && m["name"].as_str().is_some_and(|n| n == MODEL || n.starts_with(&format!("{MODEL}:"))))).unwrap_or(false)
}

/// Fetch the small model.
pub fn get_model(stop: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> std::result::Result<(), String> {
    localai::pull(MODEL, stop, progress)
}

/// The words around a passage or question that the model was trained with.
fn doc_prompt(title: &str, text: &str) -> String {
    format!("title: {} | text: {}", if title.is_empty() { "none" } else { title }, text)
}
fn query_prompt(q: &str) -> String {
    format!("task: search result | query: {q}")
}

/// A passage of a document, and a question, for `localai_meaning`.
pub fn doc_words(text: &str) -> String {
    doc_prompt("", text)
}
pub fn query_numbers(ask: &str, stop: &AtomicBool) -> std::result::Result<Vec<f32>, String> {
    embed(&[query_prompt(ask)], stop)?.pop().ok_or_else(|| "No answer from the search model.".into())
}

/// Keep the first DIMS numbers, made length 1 again.
pub fn shorten(v: &[f32]) -> Vec<f32> {
    let mut out: Vec<f32> = v.iter().take(DIMS).copied().collect();
    out.resize(DIMS, 0.0);
    // Accumulating in f64 avoids overflowing/underflowing while normalizing
    // finite f32 values.
    let n = out.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>().sqrt();
    if n > 0.0 && n.is_finite() {
        for x in &mut out {
            *x = (f64::from(*x) / n) as f32;
        }
    }
    out
}

/// Turn texts into numbers, on the processor (num_gpu 0), so the chat
/// model keeps the graphics card.
pub fn embed(texts: &[String], stop: &AtomicBool) -> std::result::Result<Vec<Vec<f32>>, String> {
    if stop.load(Ordering::Relaxed) {
        return Err("Stopped.".into());
    }
    if localai::known_remote_ollama(MODEL) {
        return Err("The search model uses a remote service. Choose a downloaded local search model.".into());
    }
    embed_at(texts, stop, localai::OLLAMA)
}

fn embed_at(texts: &[String], stop: &AtomicBool, endpoint: &str) -> std::result::Result<Vec<Vec<f32>>, String> {
    if stop.load(Ordering::Relaxed) {
        return Err("Stopped.".into());
    }
    let body = json!({ "model": MODEL, "input": texts, "truncate": true, "keep_alive": "5m", "options": { "num_gpu": 0 } }).to_string();
    // The passages go in on standard input: a command line has a length limit.
    let mut child = crate::localai::ollama_curl()
        .args(["-sS", "--max-time", "600", "-H", "content-type: application/json", "--data-binary", "@-", &format!("{endpoint}/api/embed")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Local AI's engine couldn't be reached.".to_string())?;
    // A large request can fill the input pipe as well as waiting for the
    // model to reply. Let the wait check Stop while curl reads the body.
    if let Some(mut i) = child.stdin.take() {
        std::thread::spawn(move || { let _ = i.write_all(body.as_bytes()); });
    }
    let o = crate::localai_tools::output_or_stop(child, stop, std::time::Duration::from_secs(605))
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::Interrupted => "Stopped.".to_string(),
            std::io::ErrorKind::TimedOut => "The search model took too long, so it was stopped.".to_string(),
            _ => "Local AI's engine couldn't be reached.".to_string(),
        })?;
    if stop.load(Ordering::Relaxed) {
        return Err("Stopped.".into());
    }
    let v: Value = serde_json::from_slice(&o.stdout).map_err(|_| "Local AI's engine didn't answer. Is it running?".to_string())?;
    if let Some(e) = v["error"].as_str() {
        return Err(if e.contains("not found") { format!("The search model ({MODEL}) isn't downloaded yet.") } else { e.to_string() });
    }
    let list = v["embeddings"].as_array().ok_or("Local AI's engine gave no answer.")?;
    if list.len() != texts.len() {
        return Err("Local AI's engine gave a short answer.".into());
    }
    decode_embeddings(list)
}

fn decode_embeddings(list: &[Value]) -> std::result::Result<Vec<Vec<f32>>, String> {
    list.iter().map(|e| {
        let bad = || "Local AI's search model gave an unusable embedding.".to_string();
        let a = e.as_array().filter(|a| !a.is_empty()).ok_or_else(bad)?;
        let values = a.iter().map(|v| {
            v.as_f64().map(|x| x as f32).filter(|x| x.is_finite()).ok_or_else(bad)
        }).collect::<std::result::Result<Vec<_>, _>>()?;
        // A zero direction says nothing about meaning. Do not keep it in
        // the index or use it as a query: the ordinary error path can retry
        // failed files or fall back to a live word search.
        let normalized = shorten(&values);
        if !normalized.iter().any(|&x| x != 0.0) {
            return Err(bad());
        }
        Ok(normalized)
    }).collect()
}

// ---------------------------------------------------------------- which files

fn wanted(p: &Path, ocr: bool) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    TEXT_EXT.contains(&ext.as_str()) || DOC_EXT.contains(&ext.as_str()) || (ocr && localai::OCR_IMAGE_EXT.contains(&ext.as_str()))
}

fn skip_dir(name: &str) -> bool {
    name.starts_with('.') || ["node_modules", "target", "__pycache__", "venv", ".venv", "site-packages"].contains(&name)
}

/// Every file to read in the shared folders: real files only (links are
/// not followed), no hidden ones, none in a "never" folder.
pub fn shared_files(home: &Path) -> Vec<PathBuf> {
    let settings = crate::ai::Settings::for_user(home);
    if !settings.files {
        return Vec::new();
    }
    let g = crate::ai::Guard::new(&settings, home);
    let ocr = localai::ocr_ready();
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for root in g.roots() {
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = fs::read_dir(&d) else { continue };
            let mut items: Vec<_> = rd.flatten().collect();
            items.sort_by_key(|e| e.file_name());
            for e in items {
                let name = e.file_name().to_string_lossy().into_owned();
                let Ok(ft) = e.file_type() else { continue };
                let p = e.path();
                if ft.is_dir() {
                    if !skip_dir(&name) {
                        stack.push(p);
                    }
                } else if ft.is_file() && !name.starts_with('.') && wanted(&p, ocr) && g.existing(&p.to_string_lossy(), home).is_ok() && seen.insert(p.clone()) {
                    out.push(p);
                    if out.len() >= MAX_FILES {
                        return out;
                    }
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- updating

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    /// "getting" (the model), "reading", "done" or "failed".
    pub state: String,
    pub done: usize,
    pub total: usize,
    #[serde(default)]
    pub words: String,
    pub when: i64,
}

/// In memory, not on the drive: it is written every few files, and is only
/// of use while the reading goes on.
fn progress_path(home: &Path) -> PathBuf {
    if cfg!(test) { dir(home).join("progress.json") } else { util::runtime_dir().join("discovery-local-ai-index.json") }
}

fn set_progress(home: &Path, p: &Progress) {
    if make_private_dir(&dir(home)).is_ok() {
        let _ = util::write_atomic(&progress_path(home), serde_json::to_string(p).unwrap_or_default().as_bytes(), 0o600);
    }
}

pub fn progress(home: &Path) -> Option<Progress> {
    serde_json::from_slice(&fs::read(progress_path(home)).ok()?).ok()
}

/// One update at a time (an exclusive lock on a file in the index folder).
struct Lock(#[allow(dead_code)] fs::File);

fn lock(home: &Path) -> Option<Lock> {
    use std::os::unix::io::AsRawFd;
    make_private_dir(&dir(home)).ok()?;
    let f = { use std::os::unix::fs::OpenOptionsExt; fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(dir(home).join("lock")).ok()? };
    // SAFETY: flock on a descriptor this function owns.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    (r == 0).then_some(Lock(f))
}

/// Is an update running now (in this or another process)?
pub fn running(home: &Path) -> bool {
    dir(home).join("lock").exists() && lock(home).is_none()
}

impl FileEntry {
    fn from_metadata(m: &fs::Metadata) -> Self {
        Self { len: m.len(), mtime: mtime_of(m), identity: Some(FileIdentity::from_metadata(m)), ..Default::default() }
    }

    fn matches_metadata(&self, m: &fs::Metadata) -> bool {
        m.is_file() && self.len == m.len() && self.mtime == mtime_of(m)
            && self.identity.as_ref().is_some_and(|i| *i == FileIdentity::from_metadata(m))
    }
}

fn mtime_of(m: &fs::Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    m.mtime()
}

/// Bring the index up to date with the shared folders: new and changed
/// files are read, removed ones dropped. `get`: fetch the small model first
/// if it is missing. Returns how many files were read anew.
pub fn update(home: &Path, get: bool, stop: &AtomicBool, say: &mut dyn FnMut(&Progress)) -> std::result::Result<usize, String> {
    let Some(_lock) = lock(home) else { return Err("The files are already being read.".into()) };
    let mut prog = Progress { state: "reading".into(), when: util::now_unix(), ..Default::default() };
    let report = |p: &Progress, say: &mut dyn FnMut(&Progress)| {
        set_progress(home, p);
        say(p);
    };
    if !localai::ollama_up() {
        prog.state = "failed".into();
        prog.words = "Local AI's engine isn't running.".into();
        report(&prog, say);
        return Err(prog.words);
    }
    if !model_ready() {
        if !get {
            prog.state = "failed".into();
            prog.words = format!("The search model ({MODEL}) isn't downloaded yet.");
            report(&prog, say);
            return Err(prog.words);
        }
        prog.state = "getting".into();
        report(&prog, say);
        let mut last = 0;
        if let Err(e) = get_model(stop, &mut |c, t| {
            let pct = if t > 0 { (c * 100 / t) as usize } else { 0 };
            if pct != last {
                last = pct;
                let p = Progress { state: "getting".into(), done: pct, total: 100, when: util::now_unix(), ..Default::default() };
                set_progress(home, &p);
            }
        }) {
            prog.state = "failed".into();
            prog.words = e.clone();
            report(&prog, say);
            return Err(e);
        }
        prog.state = "reading".into();
    }
    // Older builds kept the progress here.
    let _ = fs::remove_file(dir(home).join("progress.json"));
    let loaded = Store::load(home);
    let had = loaded.is_some();
    let old = loaded.unwrap_or_default();
    let by_path: std::collections::HashMap<&str, &FileEntry> = old.meta.files.iter().map(|f| (f.path.as_str(), f)).collect();
    let files = shared_files(home);
    prog.total = files.len();
    report(&prog, say);
    let mut new = Store { meta: Meta { format: FORMAT, model: MODEL.into(), dims: DIMS, updated: 0, files: Vec::new(), chunks: Vec::new(), numbers: String::new() }, vectors: Vec::new() };
    let (reader, now) = (reader(), util::now_unix());
    let mut read = 0usize;
    let mut since_save = 0usize;
    // Files in a row the model gave up on while its engine was still there.
    let mut refused = 0usize;
    // The first file not dealt with yet (all of them unless stopped).
    let mut next = files.len();
    for (i, p) in files.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            next = i;
            break;
        }
        prog.done = i;
        let Ok(m) = fs::metadata(p) else { continue };
        let key = p.to_string_lossy().into_owned();
        let first = new.meta.chunks.len() as u32;
        if let Some(f) = by_path.get(key.as_str()).filter(|f| f.matches_metadata(&m) && !try_again(f, &reader, now)) {
            // Unchanged: keep what was read before.
            let (a, b) = (f.first as usize, (f.first + f.count) as usize);
            new.meta.chunks.extend_from_slice(&old.meta.chunks[a..b]);
            new.vectors.extend_from_slice(&old.vectors[a * DIMS..b * DIMS]);
            new.meta.files.push(FileEntry { first, ..(*f).clone() });
            continue;
        }
        if new.meta.chunks.len() >= MAX_CHUNKS {
            new.meta.files.push(FileEntry { path: key, first, count: 0, skipped: FULL.into(), ..FileEntry::from_metadata(&m) });
            continue;
        }
        read += 1;
        since_save += 1;
        let (mut chunks, mut skipped) = if m.len() > MAX_FILE_BYTES {
            (Vec::new(), "Too big to read for the search.".to_string())
        } else {
            match read_apart(|| localai::index_text(p, stop).map(|t| passages(&t))) {
                Ok(found) => (found, String::new()),
                Err(ExtractError::Cancelled) => {
                    next = i;
                    break;
                }
                Err(e) => (Vec::new(), e.words().to_string()),
            }
        };
        let title = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut vectors = Vec::with_capacity(chunks.len() * DIMS);
        let mut failed = None;
        for batch in chunks.chunks(BATCH) {
            let texts: Vec<String> = batch.iter().map(|c| doc_prompt(&title, &c.text)).collect();
            match embed(&texts, stop) {
                Ok(vs) => vs.iter().for_each(|v| vectors.extend_from_slice(v)),
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = failed {
            if stop.load(Ordering::Relaxed) {
                next = i;
                break;
            }
            // One file it can't take must not keep every later file out of
            // the search, night after night. Several in a row is the engine.
            refused += 1;
            if refused < 4 && localai::ollama_up() && model_ready() {
                chunks.clear();
                vectors.clear();
                skipped = NOT_TAKEN.into();
            } else {
            // The engine went away: keep what is done, and try again later.
            prog.state = "failed".into();
            prog.words = e.clone();
            new.meta.updated = last_looked(home, old.meta.updated);
            keep_rest(&old, &files[i..], &by_path, &mut new);
            let _ = new.save_after(had.then_some(&old), home);
            report(&prog, say);
            return Err(e);
            }
        } else if !chunks.is_empty() {
            refused = 0;
        }
        let count = chunks.len() as u32;
        new.meta.chunks.extend(chunks);
        new.vectors.extend(vectors);
        let skipped = if count == 0 && skipped.is_empty() { "No words found in it.".into() } else { skipped };
        let (tried, with) = if skipped.is_empty() { (0, String::new()) } else { (now, reader.clone()) };
        new.meta.files.push(FileEntry { path: key, first, count, skipped, tried, with, ..FileEntry::from_metadata(&m) });
        if i % 10 == 0 {
            report(&prog, say);
        }
        // Long first reads are kept as they go, so a stop loses little.
        if since_save >= save_every(new.meta.files.len()) {
            since_save = 0;
            let mut partial = new.clone();
            keep_rest(&old, &files[i + 1..], &by_path, &mut partial);
            let _ = partial.save(home);
        }
    }
    let stopped = stop.load(Ordering::Relaxed);
    if stopped {
        // Keep the files not reached yet as they were.
        keep_rest(&old, &files[next.min(files.len())..], &by_path, &mut new);
        new.meta.updated = last_looked(home, old.meta.updated);
    } else {
        new.meta.updated = util::now_unix();
    }
    new.save_after(had.then_some(&old), home).map_err(|e| format!("The search couldn't be saved: {e}"))?;
    prog.done = files.len();
    prog.state = if stopped { "stopped".into() } else { "done".into() };
    prog.when = util::now_unix();
    report(&prog, say);
    Ok(read)
}

/// One file the reader trips over is passed by, like any other that can't be
/// read: it must not end the reading of all the others, every night again.
fn read_apart(read: impl FnOnce() -> std::result::Result<Vec<Chunk>, ExtractError> + Send) -> std::result::Result<Vec<Chunk>, ExtractError> {
    util::caught_apart(read).unwrap_or(Err(ExtractError::Unreadable))
}

/// Carry over the old passages of files not read in this run.
fn keep_rest(old: &Store, rest: &[PathBuf], by_path: &std::collections::HashMap<&str, &FileEntry>, new: &mut Store) {
    for p in rest {
        if let Some(f) = by_path.get(p.to_string_lossy().as_ref()) {
            let (a, b) = (f.first as usize, (f.first + f.count) as usize);
            let first = new.meta.chunks.len() as u32;
            new.meta.chunks.extend_from_slice(&old.meta.chunks[a..b]);
            new.vectors.extend_from_slice(&old.vectors[a * DIMS..b * DIMS]);
            new.meta.files.push(FileEntry { first, ..(*f).clone() });
        }
    }
}

/// Throw the index away (it is made again on the next update).
pub fn forget(home: &Path) {
    let _ = fs::remove_dir_all(dir(home));
}

// ---------------------------------------------------------------- what it knows

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    pub model: bool,
    pub files: usize,
    pub with_text: usize,
    pub passages: usize,
    pub updated: i64,
    pub running: bool,
    pub progress: Option<Progress>,
    pub scans: bool,
}

pub fn status(home: &Path) -> Status {
    let meta: Option<Meta> = fs::read(dir(home).join("meta.json")).ok().and_then(|b| serde_json::from_slice(&b).ok());
    let running = running(home);
    Status {
        model: model_ready(),
        files: meta.as_ref().map(|m| m.files.len()).unwrap_or(0),
        with_text: meta.as_ref().map(|m| m.files.iter().filter(|f| f.count > 0).count()).unwrap_or(0),
        passages: meta.as_ref().map(|m| m.chunks.len()).unwrap_or(0),
        updated: last_looked(home, meta.as_ref().map(|m| m.updated).unwrap_or(0)),
        progress: if running { progress(home) } else { None },
        running,
        scans: localai::ocr_ready(),
    }
}

/// Is the connection one that counts every megabyte (a phone's hotspot)?
/// NetworkManager's own judgement: 1 yes, 3 guessed yes.
pub fn metered() -> bool {
    util::run(&["busctl", "get-property", "org.freedesktop.NetworkManager", "/org/freedesktop/NetworkManager", "org.freedesktop.NetworkManager", "Metered"])
        .map(|o| matches!(o.out.split_whitespace().nth(1), Some("1") | Some("3")))
        .unwrap_or(false)
}

/// On opening Local AI: start an update in the background when files are
/// shared and the index is missing or a few hours old. The small model is
/// fetched by itself only on a connection that isn't metered; on a hotspot
/// it waits for Get in Settings. Returns whether one was started.
pub fn maybe_start(home: &Path) -> bool {
    let settings = crate::ai::Settings::for_user(home);
    if !settings.files || settings.folders.is_empty() || running(home) || !localai::ollama_up() || localai::load_prefs(home).offline {
        return false;
    }
    let meta_updated = fs::read(dir(home).join("meta.json")).ok().and_then(|b| serde_json::from_slice::<Meta>(&b).ok()).map(|m| m.updated).unwrap_or(0);
    if util::now_unix() - last_looked(home, meta_updated) < STALE_SECS {
        return false;
    }
    let have = model_ready();
    if !have && metered() {
        return false;
    }
    start(home, !have)
}

/// Start an update as its own quiet process (low priority for the
/// processor and the drive). It runs under the person's own service manager,
/// so it carries on when Local AI is closed.
pub fn start(_home: &Path, get: bool) -> bool {
    use std::os::unix::process::CommandExt;
    let mut args = vec!["discovery", "ai", "index", "--quiet"];
    if get {
        args.push("--get");
    }
    let quiet = |c: &mut Command| {
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    };
    let mut c = Command::new("systemd-run");
    c.args(["--user", "--collect", "--quiet", "--nice=15", "-p", "IOSchedulingClass=idle", "--"]).args(&args);
    quiet(&mut c);
    let mut ok = c.status().map(|s| s.success()).unwrap_or(false);
    if !ok {
        let mut c = Command::new("nice");
        c.args(["-n", "15"]).args(&args).process_group(0);
        quiet(&mut c);
        ok = util::let_go(&mut c).is_some();
    }
    if ok {
        // The night update, from now on (the timer is shipped switched off).
        let _ = Command::new("systemctl").args(["--user", "enable", "--now", "discovery-ai-index.timer"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
    ok
}

// ---------------------------------------------------------------- searching

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub path: String,
    pub page: u32,
    pub text: String,
    pub score: f32,
}

fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(|w| w.to_lowercase()).collect()
}

/// The best passages for a question, at most `per_file` from one file and
/// `k` in all. `query` is the question's numbers; `allowed` says whether a
/// file may still be used (still shared, still there, still current).
pub fn rank(store: &Store, question: &str, query: &[f32], k: usize, per_file: usize, allowed: &dyn Fn(&FileEntry) -> bool) -> Vec<Hit> {
    let qw = words(question);
    let mut scored: Vec<(f32, usize)> = (0..store.meta.chunks.len())
        .map(|i| {
            let v = store.vector(i);
            let mut s: f32 = v.iter().zip(query).map(|(a, b)| a * b).sum();
            if !qw.is_empty() {
                // A few words in common count a little: names, numbers.
                let t = store.meta.chunks[i].text.to_lowercase();
                let name = store.file_of(i).map(|f| f.path.to_lowercase()).unwrap_or_default();
                let hits = qw.iter().filter(|w| t.contains(w.as_str()) || name.contains(w.as_str())).count();
                s += 0.12 * hits as f32 / qw.len() as f32;
            }
            (s, i)
        })
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<Hit> = Vec::new();
    let mut per: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (s, i) in scored {
        if out.len() >= k {
            break;
        }
        let Some(f) = store.file_of(i) else { continue };
        let n = per.entry(f.path.clone()).or_insert(0);
        if *n >= per_file || !allowed(f) {
            continue;
        }
        *n += 1;
        let c = &store.meta.chunks[i];
        out.push(Hit { path: f.path.clone(), page: c.page, text: c.text.clone(), score: s });
    }
    out
}

/// Search the person's files by meaning. Err in plain words when the search
/// isn't ready (the caller falls back to matching words).
pub fn search(home: &Path, question: &str, k: usize, stop: &AtomicBool) -> std::result::Result<Vec<Hit>, String> {
    let store = cached(home).ok_or("Your files haven't been read for the search yet.")?;
    let q = embed(&[query_prompt(question)], stop)?.pop().ok_or("No answer from the search model.")?;
    rank_current(home, &store, question, &q, k, stop)
}

fn rank_current(home: &Path, store: &Store, question: &str, q: &[f32], k: usize, stop: &AtomicBool) -> std::result::Result<Vec<Hit>, String> {
    let settings = crate::ai::Settings::for_user(home);
    let g = crate::ai::Guard::new(&settings, home);
    let hits = close_to_best(rank(store, question, q, k, 2, &|f| g.existing(&f.path, home).is_ok()));
    // The index is read anew only every few hours. Of a file that was changed
    // since then, its passages are old: what it says now goes in their place.
    let mut anew: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for h in hits {
        let Ok(path) = g.existing(&h.path, home) else { continue };
        let Ok(m) = fs::metadata(&path) else { continue };
        if store.meta.files.iter().find(|f| f.path == h.path).is_some_and(|f| f.matches_metadata(&m)) {
            out.push(h);
        } else if !anew.contains(&h.path) && m.is_file() && m.len() < 20_000_000 {
            anew.push(h.path.clone());
            let Ok(t) = localai::index_text(&path, stop) else { continue };
            const MOST: usize = 1_200;
            let text = if t.len() <= MOST { t.to_string() } else { crate::localai_read::about(&t, question, MOST) };
            let text = if text.trim().is_empty() { crate::library::clip(&t, MOST).0 } else { text };
            out.push(Hit { page: 0, text, ..h });
        }
    }
    Ok(out)
}

/// Leave out what is only there to fill the list: with few files shared,
/// every file came back for every question and showed as a source.
fn close_to_best(mut hits: Vec<Hit>) -> Vec<Hit> {
    let best = hits.first().map_or(0.0, |h| h.score);
    hits.retain(|h| h.score >= best * 0.6);
    hits
}

/// The index, kept in memory between questions while it hasn't changed.
fn cached(home: &Path) -> Option<std::sync::Arc<Store>> {
    use std::os::unix::fs::MetadataExt;
    // Publishing an index replaces meta.json atomically. Equal size and
    // second-resolution mtime can still describe two different indexes.
    type Stamp = (u64, u64, u64, i64, i64, i64, i64);
    static CACHE: std::sync::Mutex<Option<(PathBuf, Stamp, std::sync::Arc<Store>)>> = std::sync::Mutex::new(None);
    let meta = dir(home).join("meta.json");
    let m = fs::metadata(&meta).ok()?;
    let stamp = (m.dev(), m.ino(), m.len(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec());
    let mut c = util::held(&CACHE);
    if let Some((h, was, s)) = c.as_ref() {
        if h == home && *was == stamp {
            return Some(s.clone());
        }
    }
    let s = std::sync::Arc::new(Store::load(home)?);
    if s.meta.chunks.is_empty() {
        return None;
    }
    *c = Some((home.to_path_buf(), stamp, s.clone()));
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_interrupts_an_embedding_request_in_flight() {
        use std::io::{BufRead, BufReader, Read};
        use std::net::TcpListener;
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        for cancel in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let endpoint = format!("http://{}", listener.local_addr().unwrap());
            let stop = Arc::new(AtomicBool::new(false));
            let signal = stop.clone();
            let server = std::thread::spawn(move || {
                let (mut conn, _) = listener.accept().unwrap();
                conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut r = BufReader::new(&mut conn);
                let mut len = 0;
                loop {
                    let mut line = String::new();
                    assert!(r.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" { break }
                    if let Some(s) = line.to_lowercase().strip_prefix("content-length:") { len = s.trim().parse().unwrap(); }
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                assert!(String::from_utf8_lossy(&body).contains("synthetic passage"));
                drop(r);
                if cancel {
                    signal.store(true, Ordering::Relaxed);
                    // A real slow model can take minutes; the fixture finishes in
                    // two seconds so the regression cannot hang for that long.
                    std::thread::sleep(Duration::from_secs(2));
                }
                let body = r#"{"embeddings":[[1.0,0.0]]}"#;
                let _ = write!(conn, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
            let start = Instant::now();
            let result = embed_at(&["synthetic passage".into()], &stop, &endpoint);
            let elapsed = start.elapsed();
            server.join().unwrap();
            if cancel {
                assert_eq!(result.unwrap_err(), "Stopped.");
                assert!(elapsed < Duration::from_millis(1500), "waited for the engine: {elapsed:?}");
            } else {
                let vectors = result.unwrap();
                assert_eq!(vectors.len(), 1);
                assert_eq!(vectors[0].len(), DIMS);
                assert_eq!(vectors[0][0], 1.0);
            }
        }
    }

    #[test]
    fn malformed_embeddings_must_not_be_saved_as_valid_passages() {
        for bad in [json!([null]), json!([[]]), json!([[1, "oops"]]), json!([[0, 0]]),
            json!([[1e100, 2]]), json!([[1e-100]])] {
            assert!(decode_embeddings(bad.as_array().unwrap()).is_err(), "{bad}");
        }
        let valid = decode_embeddings(&[json!([3, 4, 0]), json!([0, 1, 0])]).unwrap();
        assert_eq!(valid.len(), 2);
        assert_eq!(valid[0].len(), DIMS);
        assert!((valid[0][0] - 0.6).abs() < 1e-6);
        assert!((valid[0][1] - 0.8).abs() < 1e-6);
        assert_eq!(valid[1][1], 1.0);
        let scale = decode_embeddings(&[json!([3e30, 4e30]), json!([3e-30, 4e-30])]).unwrap();
        assert!(scale.iter().all(|v| (v[0] - 0.6).abs() < 1e-6 && (v[1] - 0.8).abs() < 1e-6));
    }

    #[test]
    #[ignore = "requires a local stand-in Ollama returning malformed embeddings"]
    fn embedding_http_rejects_unusable_search_vectors() {
        assert!(embed(&["synthetic search".into()], &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn index_refresh_notices_same_size_replacement_with_preserved_mtime() {
        let home = std::env::temp_dir().join(localai::new_id("index-file-identity"));
        fs::create_dir_all(&home).unwrap();
        let p = home.join("lease.txt");
        fs::write(&p, "Rent is $1000.").unwrap();
        let old = fs::metadata(&p).unwrap();
        let fixed = fs::FileTimes::new().set_modified(old.modified().unwrap());
        let entry = FileEntry::from_metadata(&old);
        // The saved index is what the next update actually reads.
        let entry: FileEntry = serde_json::from_str(&serde_json::to_string(&entry).unwrap()).unwrap();
        assert!(entry.matches_metadata(&fs::metadata(&p).unwrap()));
        // The clock of a file ticks every few milliseconds.
        std::thread::sleep(std::time::Duration::from_millis(20));
        let replacement = home.join("new.txt");
        fs::write(&replacement, "Rent is $2000.").unwrap();
        fs::File::options().write(true).open(&replacement).unwrap().set_times(fixed).unwrap();
        fs::rename(&replacement, &p).unwrap();
        let changed = fs::metadata(&p).unwrap();
        assert_eq!(old.len(), changed.len());
        assert_eq!(old.modified().unwrap(), changed.modified().unwrap());
        assert!(!entry.matches_metadata(&changed), "the next index update would keep old rent");
        let current = FileEntry::from_metadata(&changed);
        std::thread::sleep(std::time::Duration::from_millis(20));
        fs::write(&p, "Rent is $3000.").unwrap();
        fs::File::options().write(true).open(&p).unwrap().set_times(fixed).unwrap();
        assert!(!current.matches_metadata(&fs::metadata(&p).unwrap()), "an in-place change is stale too");
        // An older index loads, but must be refreshed before reusing its words.
        let mut legacy = serde_json::to_value(&current).unwrap();
        legacy.as_object_mut().unwrap().remove("identity");
        let legacy: FileEntry = serde_json::from_value(legacy).unwrap();
        assert!(!legacy.matches_metadata(&changed));
        fs::write(&p, "Rent is $3000 now.").unwrap();
        assert!(!legacy.matches_metadata(&fs::metadata(&p).unwrap()));
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    #[ignore = "requires a local Ollama embedding engine or test stand-in"]
    fn actual_index_update_rereads_replaced_file() {
        let home = std::env::temp_dir().join(localai::new_id("index-refresh"));
        let docs = home.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        crate::ai::Settings { folders: vec!["Documents".into()], ..Default::default() }
            .save(&home.join(".config/discovery/ai.json")).unwrap();
        let p = docs.join("lease.txt");
        fs::write(&p, "The monthly rent is one thousand dollars.").unwrap();
        let original = fs::metadata(&p).unwrap();
        let stop = AtomicBool::new(false);
        assert_eq!(update(&home, false, &stop, &mut |_| {}).unwrap(), 1);
        assert_eq!(update(&home, false, &stop, &mut |_| {}).unwrap(), 0);
        let replacement = docs.join("replacement.tmp");
        fs::write(&replacement, "The monthly rent is two thousand dollars.").unwrap();
        fs::File::options().write(true).open(&replacement).unwrap().set_times(
            fs::FileTimes::new().set_modified(original.modified().unwrap())).unwrap();
        fs::rename(&replacement, &p).unwrap();
        assert_eq!(update(&home, false, &stop, &mut |_| {}).unwrap(), 1);
        let refreshed = Store::load(&home).unwrap();
        assert!(refreshed.meta.chunks.iter().any(|c| c.text.contains("two thousand")));
        assert!(!refreshed.meta.chunks.iter().any(|c| c.text.contains("one thousand")));
        assert_eq!(update(&home, false, &stop, &mut |_| {}).unwrap(), 0);
        let _ = fs::remove_dir_all(home);
    }

    #[test]
    fn files_that_could_not_be_read_get_another_try() {
        let f = |why: &str, tried: i64, with: &str| FileEntry { skipped: why.into(), tried, with: with.into(), ..Default::default() };
        let day = 86400;
        assert!(!try_again(&f("", 0, ""), "office scans", 100 * day), "one that was read");
        // LibreOffice or the scan reader was added since.
        let doc = f(ExtractError::MissingConverter.words(), 99 * day, "pdf");
        assert!(!try_again(&doc, "pdf", 100 * day) && try_again(&doc, "office pdf", 100 * day));
        assert!(!try_again(&f("No words found in it.", 0, "office pdf"), "pdf", 100 * day));
        assert!(try_again(&f(FULL, 99 * day, "pdf"), "pdf", 100 * day));
        // Too slow once: not every night, but not never either.
        let slow = f(ExtractError::Timeout.words(), 99 * day, "pdf");
        assert!(!try_again(&slow, "pdf", 100 * day) && try_again(&slow, "pdf", 107 * day));
        assert!(!try_again(&f(ExtractError::Encrypted.words(), 1, "pdf"), "pdf", 100 * day));
        // Lists kept by earlier builds still open.
        let old: FileEntry = serde_json::from_str(r#"{"path":"/a","len":1,"mtime":1,"first":0,"count":0,"skipped":"x"}"#).unwrap();
        assert!(try_again(&old, "pdf", 0));
    }

    #[test]
    fn a_file_the_reader_trips_over_is_passed_by() {
        assert!(read_apart(|| panic!("a test")).is_err());
        assert_eq!(read_apart(|| Ok(Vec::new())).map(|c| c.len()).ok(), Some(0));
    }

    #[test]
    fn far_off_files_are_left_out() {
        let h = |score: f32| Hit { path: String::new(), page: 0, text: String::new(), score };
        // Scores as they came for "when does the dishwasher warranty run out".
        assert_eq!(close_to_best(vec![h(0.59), h(0.31), h(0.28)]).len(), 1);
        assert_eq!(close_to_best(vec![h(0.5), h(0.45), h(0.31)]).len(), 3);
        assert!(close_to_best(Vec::new()).is_empty());
    }

    fn unit(v: &[f32]) -> Vec<f32> {
        let mut x = v.to_vec();
        x.resize(DIMS, 0.0);
        shorten(&x)
    }

    #[test]
    fn pages_are_kept_and_passages_overlap() {
        let page = |n: usize| (0..60).map(|i| format!("Sentence {i} on page {n} says something useful about the deposit.")).collect::<Vec<_>>().join(" ");
        let text = format!("{}\u{c}{}\u{c}", page(1), page(2));
        let cs = passages(&text);
        assert!(cs.len() >= 4, "{}", cs.len());
        assert!(cs.iter().all(|c| c.page == 1 || c.page == 2));
        assert!(cs.iter().all(|c| c.text.len() <= CHUNK + OVERLAP + 10), "passages stay short");
        assert_eq!(cs.first().unwrap().page, 1);
        assert_eq!(cs.last().unwrap().page, 2);
        // The second passage starts with the end of the first.
        let end: String = cs[0].text.chars().rev().take(40).collect::<String>().chars().rev().collect();
        assert!(cs[1].text.contains(end.trim()), "overlap");
    }

    #[test]
    fn plain_text_has_no_page_and_short_noise_is_dropped() {
        assert_eq!(passages("ok\n\n- 3 -").len(), 0);
        let cs = passages("The landlord returns the deposit within thirty days.\n\nPets are allowed with a fee.");
        assert_eq!(cs.len(), 1);
        assert_eq!(cs[0].page, 0);
        assert!(cs[0].text.contains("thirty days") && cs[0].text.contains("Pets"));
    }

    #[test]
    fn long_words_and_wide_letters_never_split_a_char() {
        let s = "é".repeat(3000);
        let cs = passages(&s);
        assert!(!cs.is_empty());
        let tail = tail_of(&"ü".repeat(500), 101);
        assert!(tail.is_empty() || tail.chars().all(|c| c == 'ü'));
    }

    #[test]
    fn shorten_keeps_the_first_numbers_at_length_one() {
        let v: Vec<f32> = (0..768).map(|i| if i < 2 { 3.0 } else { 100.0 }).collect();
        let s = shorten(&v);
        assert_eq!(s.len(), DIMS);
        let n: f32 = s.iter().map(|x| x * x).sum();
        assert!((n - 1.0).abs() < 1e-4);
    }

    fn store() -> Store {
        let files = vec![
            FileEntry { path: "/h/Documents/lease.pdf".into(), len: 1, mtime: 1, first: 0, count: 2, skipped: String::new(), ..Default::default() },
            FileEntry { path: "/h/Documents/empty.png".into(), len: 1, mtime: 1, first: 2, count: 0, skipped: "No words".into(), ..Default::default() },
            FileEntry { path: "/h/Documents/recipe.txt".into(), len: 1, mtime: 1, first: 2, count: 2, skipped: String::new(), ..Default::default() },
        ];
        let chunks = vec![
            Chunk { page: 3, text: "Rent is due on the first.".into() },
            Chunk { page: 4, text: "The security deposit is returned within 30 days.".into() },
            Chunk { page: 0, text: "Chili for four people.".into() },
            Chunk { page: 0, text: "Add beans after an hour.".into() },
        ];
        let mut vectors = Vec::new();
        for v in [unit(&[1.0, 0.2]), unit(&[0.2, 1.0]), unit(&[0.0, 0.0, 1.0]), unit(&[0.0, 0.1, 1.0])] {
            vectors.extend(v);
        }
        Store { meta: Meta { format: FORMAT, model: MODEL.into(), dims: DIMS, updated: 1, files, chunks, numbers: String::new() }, vectors }
    }

    #[test]
    fn ranking_finds_meaning_and_names_the_page() {
        let s = store();
        let hits = rank(&s, "what about the money back when I leave", &unit(&[0.1, 1.0]), 3, 2, &|_| true);
        assert_eq!(hits[0].path, "/h/Documents/lease.pdf");
        assert_eq!(hits[0].page, 4);
        // At most `per_file` from one file.
        let hits = rank(&s, "x", &unit(&[0.1, 1.0]), 4, 1, &|_| true);
        assert_eq!(hits.iter().filter(|h| h.path.ends_with("lease.pdf")).count(), 1);
    }

    #[test]
    fn unshared_files_never_come_back_and_words_help() {
        let s = store();
        let hits = rank(&s, "deposit", &unit(&[0.1, 1.0]), 4, 2, &|f| !f.path.contains("lease"));
        assert!(hits.iter().all(|h| !h.path.contains("lease")));
        // Same numbers for both passages of the recipe; the word decides.
        let hits = rank(&s, "beans", &unit(&[0.0, 0.05, 1.0]), 1, 2, &|_| true);
        assert!(hits[0].text.contains("beans"));
    }

    #[test]
    fn a_replaced_index_with_the_same_length_and_time_is_reloaded() {
        use std::os::unix::fs::MetadataExt;
        let home = std::env::temp_dir().join(format!("localai-index-replaced-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let mut s = store();
        s.save(&home).unwrap();
        let path = dir(&home).join("meta.json");
        let padded = || {
            let mut text = fs::read(&path).unwrap();
            text.resize(16384, b' ');
            fs::write(&path, text).unwrap();
        };
        padded();
        let before = fs::metadata(&path).unwrap();
        let old = cached(&home).unwrap();
        assert!(std::sync::Arc::ptr_eq(&old, &cached(&home).unwrap()), "unchanged index stays cached");
        assert_eq!(old.meta.chunks[0].text, "Rent is due on the first.");
        s.meta.chunks[0].text = "Rent is due on the fifth.".into();
        s.save(&home).unwrap();
        padded();
        fs::File::options().write(true).open(&path).unwrap().set_times(fs::FileTimes::new().set_modified(before.modified().unwrap())).unwrap();
        let after = fs::metadata(&path).unwrap();
        assert_ne!(before.ino(), after.ino());
        assert_eq!(before.len(), after.len());
        assert_eq!(before.mtime(), after.mtime());
        let fresh = cached(&home).unwrap();
        assert_eq!(fresh.meta.chunks[0].text, "Rent is due on the fifth.");
        assert!(std::sync::Arc::ptr_eq(&fresh, &cached(&home).unwrap()));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn legacy_index_cannot_certify_replaced_file_from_size_and_time() {
        let home = std::env::temp_dir().join(localai::new_id("legacy-index"));
        let docs = home.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        crate::ai::Settings { folders: vec!["Documents".into()], ..Default::default() }.save(&home.join(".config/discovery/ai.json")).unwrap();
        let file = docs.join("lease.txt");
        fs::write(&file, "Rent is due on the first.").unwrap();
        let old = fs::metadata(&file).unwrap();
        let mut s = store();
        s.meta.files.truncate(1);
        s.meta.chunks.truncate(1);
        s.vectors.truncate(DIMS);
        s.meta.files[0] = FileEntry { path: file.to_string_lossy().into_owned(), len: old.len(), mtime: mtime_of(&old), count: 1, ..Default::default() };
        let replacement = docs.join("replacement.tmp");
        fs::write(&replacement, "Rent is due on the fifth.").unwrap();
        fs::File::options().write(true).open(&replacement).unwrap().set_times(fs::FileTimes::new().set_modified(old.modified().unwrap())).unwrap();
        fs::rename(&replacement, &file).unwrap();
        let changed = fs::metadata(&file).unwrap();
        assert_eq!((changed.len(), mtime_of(&changed)), (old.len(), mtime_of(&old)));
        // No identity was saved by older builds. A query must not display
        // that old text, and an updater must not bless it without reading.
        let hits = rank_current(&home, &s, "when is rent due?", &unit(&[1.0, 0.2]), 6, &AtomicBool::new(false)).unwrap();
        assert_eq!(hits[0].text.trim(), "Rent is due on the fifth.");
        assert!(!s.meta.files[0].matches_metadata(&changed));
        s.meta.files[0].identity = Some(FileIdentity::from_metadata(&changed));
        s.meta.chunks[0].text = "Rent is due on the fifth.".into();
        assert!(s.meta.files[0].matches_metadata(&changed));
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    #[ignore = "requires a local Ollama embedding engine or synthetic stand-in"]
    fn legacy_index_actual_update_reads_before_assigning_identity() {
        let home = std::env::temp_dir().join(localai::new_id("legacy-update"));
        let docs = home.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        crate::ai::Settings { folders: vec!["Documents".into()], ..Default::default() }.save(&home.join(".config/discovery/ai.json")).unwrap();
        let file = docs.join("lease.txt");
        fs::write(&file, "The monthly rent is due on the fifth day.").unwrap();
        let m = fs::metadata(&file).unwrap();
        let mut s = store();
        s.meta.files.truncate(1);
        s.meta.chunks.truncate(1);
        s.vectors.truncate(DIMS);
        s.meta.files[0] = FileEntry { path: file.to_string_lossy().into_owned(), len: m.len(), mtime: mtime_of(&m), count: 1, ..Default::default() };
        s.meta.chunks[0].text = "The monthly rent is due on the first day.".into();
        s.save(&home).unwrap();
        let stop = AtomicBool::new(false);
        assert_eq!(update(&home, false, &stop, &mut |_| {}).unwrap(), 1);
        let refreshed = Store::load(&home).unwrap();
        assert!(refreshed.meta.files[0].matches_metadata(&m));
        assert!(refreshed.meta.chunks.iter().any(|c| c.text.contains("fifth")));
        assert!(!refreshed.meta.chunks.iter().any(|c| c.text.contains("first")));
        assert_eq!(update(&home, false, &stop, &mut |_| {}).unwrap(), 0);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn changed_shared_file_is_not_quoted_from_the_old_index() {
        let home = std::env::temp_dir().join(format!("localai-index-current-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let docs = home.join("Documents");
        fs::create_dir_all(&docs).unwrap();
        let file = docs.join("lease.txt");
        fs::write(&file, "Rent is due on the first.").unwrap();
        crate::ai::Settings { folders: vec!["Documents".into()], ..Default::default() }.save(&home.join(".config/discovery/ai.json")).unwrap();
        let m = fs::metadata(&file).unwrap();
        let mut s = store();
        s.meta.files.truncate(1);
        s.meta.chunks.truncate(1);
        s.vectors.truncate(DIMS);
        s.meta.files[0] = FileEntry { path: file.to_string_lossy().into_owned(), count: 1, ..FileEntry::from_metadata(&m) };
        let q = unit(&[1.0, 0.2]);
        let asked = "When is rent due?";
        let hits = rank_current(&home, &s, asked, &q, 6, &AtomicBool::new(false)).unwrap();
        assert_eq!(hits[0].text, "Rent is due on the first.");
        // Changed since the index was made: what it says now, not what it said.
        fs::write(&file, "Rent is now due on the fifteenth of each month.").unwrap();
        let now = rank_current(&home, &s, asked, &q, 6, &AtomicBool::new(false)).unwrap();
        assert!(now.len() == 1 && now[0].text.contains("fifteenth") && !now[0].text.contains("first"), "{}", now[0].text);
        // A new index for that same file can be used normally again.
        let m = fs::metadata(&file).unwrap();
        s.meta.files[0].len = m.len();
        s.meta.files[0].mtime = mtime_of(&m);
        s.meta.files[0].identity = Some(FileIdentity::from_metadata(&m));
        s.meta.chunks[0].text = fs::read_to_string(&file).unwrap();
        assert!(rank_current(&home, &s, asked, &q, 6, &AtomicBool::new(false)).unwrap()[0].text.contains("fifteenth"));
        // Unsharing the folder still keeps even its former passages out.
        crate::ai::Settings::default().save(&home.join(".config/discovery/ai.json")).unwrap();
        assert!(rank_current(&home, &s, asked, &q, 6, &AtomicBool::new(false)).unwrap().is_empty());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn store_round_trip_and_mismatch_counts_as_none() {
        let home = std::env::temp_dir().join(format!("localai-index-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let s = store();
        s.save(&home).unwrap();
        let back = Store::load(&home).unwrap();
        assert_eq!(Meta { numbers: String::new(), ..back.meta.clone() }, s.meta);
        assert_eq!(back.vectors.len(), s.vectors.len());
        // Saved again: one file of numbers stays.
        back.save(&home).unwrap();
        let numbers = || fs::read_dir(dir(&home)).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("vectors")).map(|e| e.path()).collect::<Vec<_>>();
        assert_eq!(numbers().len(), 1);
        // A stop between the two: the index from before is still whole.
        fs::write(dir(&home).join("vectors-9.bin"), [0u8; 8]).unwrap();
        assert!(Store::load(&home).is_some());
        fs::remove_file(dir(&home).join("vectors-9.bin")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(dir(&home)).unwrap().permissions().mode() & 0o777, 0o700);
        // Numbers cut short: no index rather than a wrong one.
        fs::write(&numbers()[0], [0u8; 8]).unwrap();
        assert!(Store::load(&home).is_none());
        forget(&home);
        assert!(!dir(&home).exists());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn a_look_that_finds_nothing_new_leaves_the_index_alone() {
        use std::os::unix::fs::MetadataExt;
        let home = std::env::temp_dir().join(format!("localai-index-same-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let old = store();
        old.save(&home).unwrap();
        let ids = || {
            let numbers = fs::read_dir(dir(&home)).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("vectors-")).unwrap();
            [numbers.path(), dir(&home).join("meta.json")].map(|f| fs::metadata(f).unwrap().ino())
        };
        let loaded = || Meta { numbers: String::new(), ..Store::load(&home).unwrap().meta };
        let before = ids();
        let mut new = old.clone();
        new.meta.updated = 500;
        new.save_after(Some(&old), &home).unwrap();
        assert_eq!(ids(), before, "neither file was written again");
        assert_eq!(last_looked(&home, 1), 500, "but the look counts");
        assert_eq!(loaded(), old.meta);
        // A changed file, or no index to go by: written whole.
        new.meta.files[0].mtime += 1;
        new.save_after(Some(&old), &home).unwrap();
        assert_ne!(ids(), before);
        assert_eq!(loaded(), new.meta);
        let now = ids();
        new.save_after(None, &home).unwrap();
        assert_ne!(ids(), now);
        // The index gone: an earlier look doesn't hold back a new one.
        assert_eq!(last_looked(&home, 0), 0);
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn long_reads_are_saved_a_few_times_not_hundreds() {
        // 30,000 files: how many files' worth is written along the way.
        let (mut since, mut written) = (0, 0);
        for n in 1..=30_000 {
            since += 1;
            if since >= save_every(n) {
                since = 0;
                written += n;
            }
        }
        assert!(written < 6 * 30_000, "{written}");
        assert_eq!(save_every(10), 200);
    }

    #[test]
    fn file_of_skips_files_without_passages() {
        let s = store();
        assert_eq!(s.file_of(1).unwrap().path, "/h/Documents/lease.pdf");
        assert_eq!(s.file_of(2).unwrap().path, "/h/Documents/recipe.txt");
        assert_eq!(s.file_of(3).unwrap().path, "/h/Documents/recipe.txt");
        assert!(s.file_of(9).is_none());
    }
}
