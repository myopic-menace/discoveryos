//! The offline library: Kiwix's ZIM files (Wikipedia, Gutenberg, iFixit...),
//! wherever the person keeps them (5.63).
//!
//! Two jobs, both quiet:
//!
//! * Newer editions come in by themselves (`discovery library update`, daily
//!   timer, as root). Each file is looked up in Kiwix's download folders; a
//!   newer month is downloaded beside the old one (carrying on where it
//!   stopped, never over a phone hotspot unless that was allowed, never when
//!   the drive would be left without room), checked against the checksum
//!   every ZIM file carries, and only then swapped in. The person hears
//!   about it only when they have to act (a drive too full for the new one).
//!
//! * Local AI can look things up in them: `discovery ai-library` (a user
//!   service) runs kiwix-serve on this computer only and offers Open WebUI
//!   a small "Offline library" tool (search, then read a page), switched on
//!   only when Local AI and at least one ZIM file are both there.

use crate::util::{self, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

pub const KIWIX_SITE: &str = "https://download.kiwix.org/zim";
/// The local AI's tool service and the kiwix-serve behind it.
pub const TOOL_PORT: u16 = 8088;
pub const KIWIX_PORT: u16 = 8089;
/// The id Open WebUI knows the tool by ("server:library").
pub const TOOL_ID: &str = "library";
pub const STATE: &str = "/var/lib/discovery/library.json";
/// Room left free on a drive after a new edition has been downloaded.
const KEEP_FREE: u64 = 20 << 30;
/// A new edition that failed its check this many times waits for the next one.
const MAX_TRIES: u32 = 3;

// ------------------------------------------------------------------ names

/// "wikipedia_en_all_maxi_2024-01.zim" -> ("wikipedia_en_all_maxi", "2024-01").
/// Kiwix names its files only this way; anything else is left alone.
pub fn parse_name(file: &str) -> Option<(String, String)> {
    let stem = file.strip_suffix(".zim")?;
    let (prefix, date) = stem.rsplit_once('_')?;
    let b = date.as_bytes();
    let dated = b.len() == 7 && b[4] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || c.is_ascii_digit());
    (dated && !prefix.is_empty()).then(|| (prefix.to_string(), date.to_string()))
}

/// Kiwix's download folders that may hold files named `prefix`, most likely first.
pub fn folders_for(prefix: &str) -> Vec<&'static str> {
    const NAMED: [&str; 17] = [
        "wikipedia", "wiktionary", "wikivoyage", "wikibooks", "wikiquote", "wikisource", "wikiversity", "wikinews", "wikihow", "gutenberg", "ifixit", "ted",
        "vikidia", "phet", "libretexts", "devdocs", "freecodecamp",
    ];
    let first = prefix.split('_').next().unwrap_or("");
    let mut out: Vec<&'static str> = NAMED.iter().copied().filter(|d| *d == first).collect();
    // Stack Exchange sites are named by their address: askubuntu.com_en_all.
    if first.contains('.') && (first.ends_with(".com") || first.contains("stackexchange") || first.contains("stackoverflow")) {
        out.push("stack_exchange");
    }
    for d in ["other", "zimit", "mooc", "stack_exchange", "libretexts", "devdocs"] {
        if !out.contains(&d) {
            out.push(d);
        }
    }
    out
}

/// A friendly name for a file, for the rare message: "Wikipedia", "iFixit".
pub fn friendly(prefix: &str) -> String {
    let first = prefix.split('_').next().unwrap_or(prefix);
    match first {
        "wikipedia" => "Wikipedia".into(),
        "gutenberg" => "Project Gutenberg".into(),
        "ifixit" => "iFixit".into(),
        "archlinux" => "Arch Wiki".into(),
        "wiktionary" => "Wiktionary".into(),
        "wikivoyage" => "Wikivoyage".into(),
        x if x.contains('.') => x.to_string(),
        x => {
            let mut c = x.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

// ------------------------------------------------------------------ finding them

#[derive(Debug, Clone, PartialEq)]
pub struct Zim {
    pub path: PathBuf,
    pub prefix: String,
    pub date: String,
}

/// The places ZIM files are looked for: each person's Kiwix folder,
/// Downloads and the Kiwix app's own folder, and every drive opened under
/// /mnt, /media or /run/media: a second drive often holds hundreds of GB of them.
pub fn places(homes: &[PathBuf]) -> Vec<(PathBuf, usize)> {
    let mut out = Vec::new();
    for h in homes {
        out.push((h.join("Kiwix"), 3));
        out.push((crate::bug::downloads(h), 1));
        out.push((h.join(".var/app/org.kiwix.desktop/data"), 4));
        out.push((h.join(".local/share/kiwix-desktop"), 2));
    }
    for top in ["/mnt", "/media"] {
        out.push((PathBuf::from(top), 4));
    }
    if let Ok(rd) = fs::read_dir("/run/media") {
        for e in rd.flatten() {
            out.push((e.path(), 4));
        }
    }
    out
}

/// Every Kiwix-named ZIM file in those places, without duplicates. Revisit a
/// directory only when another search path can reach deeper into it.
/// Hidden folders are skipped, apart from the Kiwix app's own.
pub fn find_in(places: &[(PathBuf, usize)]) -> Vec<Zim> {
    let mut visited = BTreeMap::new();
    let mut seen_files = HashSet::new();
    let mut out = Vec::new();
    let mut budget = 40_000usize;
    for (root, depth) in places {
        walk(root, *depth, &mut budget, &mut visited, &mut seen_files, &mut out);
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn walk(
    dir: &Path,
    depth: usize,
    budget: &mut usize,
    visited: &mut BTreeMap<PathBuf, usize>,
    seen_files: &mut HashSet<PathBuf>,
    out: &mut Vec<Zim>,
) {
    let Ok(real) = fs::canonicalize(dir) else { return };
    if visited.get(&real).is_some_and(|&previous_depth| previous_depth >= depth) {
        return;
    }
    let Ok(rd) = fs::read_dir(&real) else { return };
    visited.insert(real, depth);
    for e in rd.flatten() {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let name = e.file_name().to_string_lossy().to_string();
        let p = e.path();
        let Ok(meta) = fs::metadata(&p) else { continue };
        if meta.is_dir() {
            if depth > 1 && !(name.starts_with('.') || name == "lost+found" || name == "node_modules") {
                walk(&p, depth - 1, budget, visited, seen_files, out);
            }
        } else if meta.is_file() {
            let Some((prefix, date)) = parse_name(&name) else { continue };
            let Ok(rp) = fs::canonicalize(&p) else { continue };
            if seen_files.insert(rp.clone()) {
                out.push(Zim { path: rp, prefix, date });
            }
        }
    }
}

/// The home folders of the people on this computer.
pub fn homes() -> Vec<PathBuf> {
    let Ok(passwd) = fs::read_to_string("/etc/passwd") else { return Vec::new() };
    passwd
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split(':').collect();
            let uid: u32 = f.get(2)?.parse().ok()?;
            let home = PathBuf::from(f.get(5)?);
            ((1000..60000).contains(&uid) && home.is_dir()).then_some(home)
        })
        .collect()
}

pub fn find_all() -> Vec<Zim> {
    find_in(&places(&homes()))
}

/// Several editions of one file side by side in a folder: only the newest
/// counts (the older ones are an update that has not been finished yet).
pub fn newest_only(zims: &[Zim]) -> Vec<Zim> {
    let mut best: BTreeMap<(PathBuf, String), Zim> = BTreeMap::new();
    for z in zims {
        let key = (z.path.parent().unwrap_or(Path::new("/")).to_path_buf(), z.prefix.clone());
        match best.get(&key) {
            Some(b) if b.date >= z.date => {}
            _ => {
                best.insert(key, z.clone());
            }
        }
    }
    best.into_values().collect()
}

// ------------------------------------------------------------------ checking a file

/// The ZIM header: magic number, version, UUID, and where the checksum is.
#[derive(Debug, PartialEq)]
pub struct Header {
    pub uuid: String,
    pub checksum_pos: u64,
}

pub fn header(path: &Path) -> Result<Header> {
    let mut f = fs::File::open(path)?;
    let mut h = [0u8; 80];
    f.read_exact(&mut h).ctx("too short to be an offline copy")?;
    let magic = u32::from_le_bytes([h[0], h[1], h[2], h[3]]);
    if magic != 0x044D_495A {
        crate::bail!("not an offline copy (ZIM) file");
    }
    let major = u16::from_le_bytes([h[4], h[5]]);
    if !(5..=6).contains(&major) {
        crate::bail!("a ZIM file of a version this does not know ({major})");
    }
    let u = &h[8..24];
    let uuid = format!(
        "{}-{}-{}-{}-{}",
        hex(&u[0..4]),
        hex(&u[4..6]),
        hex(&u[6..8]),
        hex(&u[8..10]),
        hex(&u[10..16])
    );
    let checksum_pos = u64::from_le_bytes(h[72..80].try_into().unwrap());
    Ok(Header { uuid, checksum_pos })
}

/// Can Kiwix open it? One that it can't (still being copied, or cut short)
/// ends it, and with it every other book.
fn opens(path: &Path) -> bool {
    use std::os::unix::fs::FileExt;
    // The Kiwix app's own download, not done yet.
    if PathBuf::from(format!("{}.aria2", path.display())).exists() {
        return false;
    }
    let Ok(h) = header(path) else { return false };
    let mut at = [0u8; 8];
    let Ok(len) = fs::File::open(path).and_then(|f| f.read_exact_at(&mut at, 56).and_then(|()| f.metadata())).map(|m| m.len()) else { return false };
    // Very old ones carry no checksum: the list of kinds begins where it would be told.
    u64::from_le_bytes(at) < 80 || h.checksum_pos.checked_add(16) == Some(len)
}

/// The books to serve: an update that isn't whole yet leaves the edition
/// before it in use.
fn to_serve(places: &[(PathBuf, usize)]) -> Vec<PathBuf> {
    let found: Vec<Zim> = find_in(places).into_iter().filter(|z| opens(&z.path)).collect();
    newest_only(&found).into_iter().map(|z| z.path).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Does the file open, and is every byte as it was made? A ZIM file ends
/// with the MD5 of everything before it, so no other download is needed.
pub fn check(path: &Path) -> Result<()> {
    let h = header(path)?;
    let len = fs::metadata(path)?.len();
    if h.checksum_pos == 0 || h.checksum_pos + 16 != len {
        crate::bail!("the file is not complete");
    }
    let mut f = fs::File::open(path)?;
    use std::io::{Seek, SeekFrom};
    f.seek(SeekFrom::Start(h.checksum_pos))?;
    let mut want = [0u8; 16];
    f.read_exact(&mut want)?;
    let pos = h.checksum_pos.to_string();
    let o = util::run(&["sh", "-c", "head -c \"$1\" -- \"$2\" | md5sum", "sh", &pos, util::path_str(path)])?;
    let got = o.out.split_whitespace().next().unwrap_or("").to_string();
    if o.code != 0 || got != hex(&want) {
        crate::bail!("the downloaded file is damaged (its checksum does not match)");
    }
    Ok(())
}

// ------------------------------------------------------------------ what has been done

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct State {
    /// New editions the person was told need more room (file name -> when).
    #[serde(default)]
    pub told: BTreeMap<String, i64>,
    /// Failed checks per new edition.
    #[serde(default)]
    pub tries: BTreeMap<String, u32>,
    /// Old editions whose newer one is ready, waiting for Kiwix to be closed.
    #[serde(default)]
    pub replace: BTreeMap<String, String>,
    #[serde(default)]
    pub last_check: i64,
}

impl State {
    pub fn load(p: &Path) -> State {
        util::read_opt(p).and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn to_swap(&mut self, old: &Path, new: &Path) {
        self.replace.insert(old.to_string_lossy().to_string(), new.to_string_lossy().to_string());
    }
    /// `old` is gone. One before it, still waiting to give way to it, gives
    /// way to the new one instead: two months of a 100 GB book were left.
    fn swapped(&mut self, old: &Path, new: &Path) {
        let (old, new) = (old.to_string_lossy(), new.to_string_lossy());
        self.replace.remove(old.as_ref());
        self.replace.values_mut().filter(|v| **v == old).for_each(|v| *v = new.to_string());
    }
    pub fn save(&self, p: &Path) {
        if let Some(d) = p.parent() {
            let _ = fs::create_dir_all(d);
        }
        let _ = util::write_atomic(p, serde_json::to_string_pretty(self).unwrap_or_default().as_bytes(), 0o644);
    }
}

// ------------------------------------------------------------------ updating

/// What one run did, for the log and `discovery library update`.
#[derive(Debug, Default)]
pub struct Report {
    pub checked: usize,
    pub newer: Vec<String>,
    pub replaced: Vec<String>,
    pub waiting: Vec<String>,
    pub problems: Vec<String>,
}

/// Is the Kiwix app open? Its library is rewritten when it closes, so the
/// old file is only swapped out while it is closed.
pub fn kiwix_app_running() -> bool {
    util::run(&["pgrep", "-a", "-f", "kiwix-desktop|org\\.kiwix\\.desktop"]).map(|o| o.code == 0 && names_kiwix_app(&o.out)).unwrap_or(false)
}

/// Is one of these ("NUMBER PROGRAM ARGUMENTS") the Kiwix app? Not Local
/// AI's own kiwix-serve: it is started with the files' names, and the app
/// keeps its files in a folder of its own name. It runs all day, so newer
/// editions kept there were never swapped in, and both stayed on the drive.
fn names_kiwix_app(running: &str) -> bool {
    running.lines().filter_map(|l| l.split_whitespace().nth(1)).any(|program| !program.ends_with("kiwix-serve"))
}

/// The Kiwix app remembers files by where they are. Point it at the new
/// edition in place of the old one (5.63); only while the app is closed.
pub fn repoint_kiwix_app(homes: &[PathBuf], old: &Path, new: &Path) {
    let (o, n) = (old.to_string_lossy().to_string(), new.to_string_lossy().to_string());
    for h in homes {
        // Each home's files are read and written as its owner (5.84), so a
        // link left there cannot lead root into system files.
        let Some((uid, gid)) = util::folder_owner(h) else { continue };
        let Ok(_as) = util::AsUser::enter(uid, gid) else { continue };
        let mut changed = Vec::new();
        for dir in [h.join(".var/app/org.kiwix.desktop/data"), h.join(".local/share/kiwix-desktop")] {
            let mut stack = vec![(dir, 3usize)];
            while let Some((d, depth)) = stack.pop() {
                let Ok(rd) = fs::read_dir(&d) else { continue };
                for e in rd.flatten() {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().to_string();
                    let Ok(ft) = e.file_type() else { continue };
                    if ft.is_dir() && depth > 1 {
                        stack.push((p, depth - 1));
                    } else if ft.is_file() && name.starts_with("library") && (name.ends_with(".xml") || name.ends_with(".opds")) {
                        let Some(text) = util::read_opt(&p) else { continue };
                        if text.contains(&o) && util::write_atomic(&p, text.replace(&o, &n).as_bytes(), 0o644).is_ok() {
                            changed.push(p);
                        }
                    }
                }
            }
        }
        drop(_as);
        if !changed.is_empty() {
            util::log(&format!("library: the Kiwix app now opens {n}"));
        }
    }
}

/// The list of files in one of Kiwix's download folders, fetched once per run.
fn listing(cache: &mut BTreeMap<String, Option<String>>, site: &str, dir: &str) -> Option<String> {
    cache
        .entry(dir.to_string())
        .or_insert_with(|| util::run_ok(&["curl", "-fsSL", "--retry", "2", "--max-time", "60", &format!("{site}/{dir}/")]).ok())
        .clone()
}

/// Where the newest edition of `prefix` is offered, if newer than `date`.
pub fn newer_edition(prefix: &str, date: &str, list: &mut dyn FnMut(&str) -> Option<String>) -> Option<(String, String)> {
    for dir in folders_for(prefix) {
        let Some(l) = list(dir) else { continue };
        if let Some(file) = crate::setup::latest_zim(&l, prefix) {
            let newer = parse_name(&file).map(|(_, d)| d.as_str() > date).unwrap_or(false);
            return newer.then(|| (dir.to_string(), file));
        }
    }
    None
}

/// Swap in a checked new edition: the Kiwix app is pointed at it and the old
/// file goes. Waits (returns false) while the Kiwix app is open.
fn finish(old: &Path, new: &Path, homes: &[PathBuf]) -> bool {
    if !new.is_file() {
        return false;
    }
    if kiwix_app_running() {
        return false;
    }
    repoint_kiwix_app(homes, old, new);
    let removed = old_owner_do(old, || match fs::symlink_metadata(old) {
        Ok(_) => fs::remove_file(old).map_err(|e| e.to_string()),
        Err(_) => Ok(()),
    });
    if let Err(e) = removed {
        util::log(&format!("library: {} could not be removed: {e}", old.display()));
        return false;
    }
    util::log(&format!("library: {} replaced by {}", old.display(), new.display()));
    true
}

/// Run `f` with the rights of the owner of the folder holding `file` (5.84):
/// root never changes files in someone's folder as root. Refused when the
/// folder is root's but others may write to it, or the rights cannot be taken on.
fn old_owner_do<T>(file: &Path, f: impl FnOnce() -> std::result::Result<T, String>) -> std::result::Result<T, String> {
    let folder = file.parent().unwrap_or(Path::new("/"));
    let (uid, gid) = util::folder_owner(folder).ok_or_else(|| format!("{} may be changed by anyone, so it is left alone", folder.display()))?;
    let _as = util::AsUser::enter(uid, gid).map_err(|e| e.0)?;
    f()
}

/// Look for newer editions of every offline copy and bring them in.
/// How fast a new edition may come in: about a third of an ordinary home
/// connection, and much less over a phone hotspot (when that was allowed).
pub fn download_cap(metered: bool) -> &'static str {
    if metered { "1M" } else { "6M" }
}

pub fn update(state_path: &Path, quiet_for_hotspot: bool) -> Result<Report> {
    let mut st = State::load(state_path);
    let homes = homes();
    let mut r = Report::default();

    // Swaps left from an earlier run (the Kiwix app was open then).
    let pending: Vec<(String, String)> = st.replace.iter().map(|(a, b)| (a.clone(), b.clone())).collect();
    for (old, new) in pending {
        if !Path::new(&new).is_file() {
            if Path::new(&old).is_file() {
                // The replacement disappeared, but the old edition is still
                // here. Normal discovery can download it again.
                st.replace.remove(&old);
            }
            // If both paths are missing, the drive may simply be unplugged.
            continue;
        }
        if finish(Path::new(&old), Path::new(&new), &homes) {
            st.swapped(Path::new(&old), Path::new(&new));
            r.replaced.push(new);
        } else {
            r.waiting.push(new);
        }
    }
    st.save(state_path);

    if !crate::setup::online() {
        util::log("library: offline, looked again tomorrow");
        r.problems.push("this computer is offline".into());
        return Ok(r);
    }
    let zims = newest_only(&find_all());
    r.checked = zims.len();
    // Local AI and offline copies are both here: bring the small server
    // that lets Local AI search them (kiwix-tools, a few MB), once.
    if !zims.is_empty() && crate::ai::installed(Path::new("/")) && !Path::new(KIWIX_SERVE).exists() {
        match crate::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "kiwix-tools"]) {
            Ok(o) if o.code == 0 => util::log("library: kiwix-tools added, so Local AI can look things up"),
            Ok(o) => util::log(&format!("library: kiwix-tools could not be added yet: {}", o.err.lines().last().unwrap_or("").trim())),
            Err(e) => util::log(&format!("library: kiwix-tools could not be added yet: {e}")),
        }
    }
    if quiet_for_hotspot && crate::policy::on_metered_connection() && !crate::policy::hotspot_updates(Path::new("/")) {
        util::log("library: on a phone hotspot or metered connection, left for ordinary Wi-Fi");
        return Ok(r);
    }
    update_files(&mut st, state_path, &zims, &homes, KIWIX_SITE, &mut r);
    Ok(r)
}

/// The part of `update` after the checks on the connection: each file's
/// newest edition from `site` (a stand-in site in tests).
pub fn update_files(st: &mut State, state_path: &Path, zims: &[Zim], homes: &[PathBuf], site: &str, r: &mut Report) {
    let mut cache = BTreeMap::new();
    for z in zims {
        let Some((dir, file)) = newer_edition(&z.prefix, &z.date, &mut |d| listing(&mut cache, site, d)) else { continue };
        let folder = z.path.parent().unwrap_or(Path::new("/")).to_path_buf();
        let new = folder.join(&file);
        r.newer.push(file.clone());
        if st.tries.get(&file).copied().unwrap_or(0) >= MAX_TRIES {
            continue;
        }
        match bring_in(z, site, &dir, &file, &folder, st, state_path) {
            Ok(true) => {
                st.tries.remove(&file);
                if finish(&z.path, &new, homes) {
                    st.swapped(&z.path, &new);
                    r.replaced.push(file);
                } else {
                    st.to_swap(&z.path, &new);
                    r.waiting.push(file);
                }
            }
            Ok(false) => {}
            Err(e) => {
                util::log(&format!("library: {file}: {e}"));
                r.problems.push(format!("{file}: {e}"));
            }
        }
        st.save(state_path);
    }
    // A list that couldn't be read is not "nothing newer" (5.148).
    for (dir, _) in cache.iter().filter(|(_, l)| l.is_none()) {
        util::log(&format!("library: Kiwix's list of {dir} couldn't be read"));
        r.problems.push(format!("Kiwix's list of {dir} couldn't be read; it is looked at again tomorrow"));
    }
    if cache.is_empty() || cache.values().any(|l| l.is_some()) {
        st.last_check = util::now_unix();
    }
    st.save(state_path);
}

/// Download, check and name one new edition beside the old one. Ok(false):
/// not now (no room, a hotspot came along), tried again another day.
///
/// The folder belongs to someone (a home, a drive): everything done in it,
/// the download included, is done as its owner (5.84), so a link left in it
/// cannot lead root into overwriting or handing over system files.
fn bring_in(z: &Zim, site: &str, dir: &str, file: &str, folder: &Path, st: &mut State, state_path: &Path) -> Result<bool> {
    let url = format!("{site}/{dir}/{file}");
    let part = folder.join(format!("{file}.part"));
    let done = folder.join(file);
    let (uid, gid) = util::folder_owner(folder).ok_or_else(|| format!("{} may be changed by anyone, so nothing is downloaded there", folder.display()))?;
    let as_owner = || util::AsUser::enter(uid, gid);
    // Unfinished downloads of an edition that is no longer the newest go.
    {
        let _as = as_owner()?;
        if let Ok(rd) = fs::read_dir(folder) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with(&format!("{}_", z.prefix)) && n.ends_with(".zim.part") && e.path() != part {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }
    let exists = {
        let _as = as_owner()?;
        fs::symlink_metadata(&done).is_ok()
    };
    if !exists {
        let total = crate::setup::remote_size(&url);
        let part_size = || -> u64 {
            let Ok(_as) = as_owner() else { return 0 };
            fs::symlink_metadata(&part).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0)
        };
        if let Some(size) = total {
            let have = part_size();
            let free = util::free_bytes(folder).unwrap_or(u64::MAX);
            let need = size.saturating_sub(have) + KEEP_FREE;
            if free < need {
                say_no_room(z, file, folder, need - free, st);
                st.save(state_path);
                return Ok(false);
            }
        }
        util::log(&format!("library: downloading {url}"));
        let whole = total.is_some_and(|t| t > 0 && part_size() == t);
        if !whole {
            let mut said = String::new();
            let code = util::download_carrying_on(&part, 30, false, || {
                // Each go is at most half an hour, so a phone hotspot that
                // takes over from Wi-Fi is noticed and the download waits.
                let metered = crate::policy::on_metered_connection();
                if metered && !crate::policy::hotspot_updates(Path::new("/")) {
                    return Ok(98);
                }
                let argv = util::as_user_argv(
                    uid,
                    gid,
                    &[
                        "curl", "-fsSL", "--connect-timeout", "30", "--speed-limit", "1024", "--speed-time", "300", "--max-time", "1800",
                        // Never the whole connection (5.94): a new edition is tens of
                        // GB, and web pages, calls and Local AI's look-ups come first.
                        "--limit-rate", download_cap(metered), "-C", "-", "-o", util::path_str(&part), &url,
                    ],
                );
                let o = util::run(&argv.iter().map(|s| s.as_str()).collect::<Vec<_>>())?;
                said = o.err.trim().lines().last().unwrap_or("").to_string();
                Ok(util::curl_code(o.code, &said))
            })?;
            let complete = total.is_some_and(|t| part_size() == t);
            if code != 0 && !complete {
                if code == 98 {
                    return Ok(false);
                }
                crate::bail!("not downloaded yet (curl {code}: {said}); it carries on next time");
            }
        }
        let _as = as_owner()?;
        if let Err(e) = check(&part) {
            let _ = fs::remove_file(&part);
            drop(_as);
            *st.tries.entry(file.to_string()).or_insert(0) += 1;
            return Err(e);
        }
        if !fs::symlink_metadata(&part).map(|m| m.is_file()).unwrap_or(false) {
            crate::bail!("{} is not a plain file; left as it is", part.display());
        }
        // Written down first: switched off right after the new one has its
        // name, nothing would know that the old one is to go.
        st.to_swap(&z.path, &done);
        drop(_as);
        st.save(state_path);
        let _as = as_owner()?;
        // On the drive before the old edition goes: after a power cut only
        // the new one would be left, short, and nothing would fetch it again.
        crate::setup::finish_download(&part, &done)?;
        // The new file belongs to whoever owned the old one.
        use std::os::unix::fs::MetadataExt;
        if let Ok(m) = fs::symlink_metadata(&z.path) {
            let _ = std::os::unix::fs::lchown(&done, Some(m.uid()), Some(m.gid()));
            let _ = fs::set_permissions(&done, fs::Permissions::from_mode(m.mode() & 0o777));
        }
        drop(_as);
        st.told.remove(file);
    } else {
        let _as = as_owner()?;
        if !fs::symlink_metadata(&done).map(|m| m.is_file()).unwrap_or(false) || check(&done).is_err() {
            // Left by someone else, or damaged: not used to replace anything.
            crate::bail!("{} is already there but does not check out; left as it is", done.display());
        }
    }
    Ok(true)
}

use std::os::unix::fs::PermissionsExt;

/// The one time the person hears about updates: a new edition needs room.
/// Said once per edition.
fn say_no_room(z: &Zim, file: &str, folder: &Path, short: u64, st: &mut State) {
    if st.told.contains_key(file) {
        return;
    }
    let drive = drive_name(folder);
    let body = format!(
        "A newer {} for your offline library needs {} more free space on {drive}. Make room and it downloads by itself; the copy you have keeps working.",
        friendly(&z.prefix),
        util::human_size(short)
    );
    crate::setup::in_each_session("discovery-library-room", &["notify-send", "-a", "DiscoveryOS", "-i", "org.kiwix.desktop", "Offline library", &body]);
    st.told.insert(file.to_string(), util::now_unix());
}

fn drive_name(folder: &Path) -> String {
    let mut p = folder.to_path_buf();
    loop {
        if util::is_mountpoint(&p) || p.parent().is_none() {
            break;
        }
        p = p.parent().unwrap().to_path_buf();
    }
    match p.to_string_lossy().as_ref() {
        "/" | "/home" => "this computer's drive".into(),
        _ => format!("the drive {}", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
    }
}

// ------------------------------------------------------------------ the AI's look-up tool

/// One book kiwix-serve offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub id: String,
    pub name: String,
    pub title: String,
    pub language: String,
    /// "/content/wikipedia_en_all_maxi_2024-01"
    pub content: String,
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let start = xml.find(&format!("<{name}"))?;
    let rest = &xml[start..];
    let open_end = rest.find('>')?;
    if rest[..open_end].ends_with('/') {
        return Some("");
    }
    let body = &rest[open_end + 1..];
    let end = body.find(&format!("</{name}>"))?;
    Some(&body[..end])
}

fn attr<'a>(el: &'a str, name: &str) -> Option<&'a str> {
    let i = el.find(&format!(" {name}=\""))? + name.len() + 3;
    let rest = &el[i..];
    Some(&rest[..rest.find('"')?])
}

/// The books in kiwix-serve's OPDS catalog (/catalog/v2/entries).
pub fn parse_catalog(xml: &str) -> Vec<Book> {
    let mut out = Vec::new();
    for entry in xml.split("<entry>").skip(1) {
        let entry = entry.split("</entry>").next().unwrap_or("");
        let id = tag(entry, "id").unwrap_or("").trim().trim_start_matches("urn:uuid:").to_string();
        let content = entry
            .split("<link")
            .skip(1)
            .filter_map(|l| l.split('>').next())
            .find(|l| attr(l, "type") == Some("text/html"))
            .and_then(|l| attr(l, "href"))
            .unwrap_or("")
            .to_string();
        if id.is_empty() || content.is_empty() {
            continue;
        }
        out.push(Book {
            id,
            name: decode(tag(entry, "name").unwrap_or("")),
            title: decode(tag(entry, "title").unwrap_or("")),
            language: tag(entry, "language").unwrap_or("").to_string(),
            content: content.trim_end_matches('/').to_string(),
        });
    }
    out
}

/// One search result.
#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub title: String,
    pub link: String,
    pub snippet: String,
}

/// kiwix-serve's search results (format=xml, an RSS list).
pub fn parse_results(xml: &str) -> Vec<Hit> {
    xml.split("<item>")
        .skip(1)
        .filter_map(|it| {
            let it = it.split("</item>").next()?;
            let title = decode(tag(it, "title")?).trim().to_string();
            let link = decode(tag(it, "link")?).trim().to_string();
            let snippet = text_of(&decode(tag(it, "description").unwrap_or(""))).split_whitespace().collect::<Vec<_>>().join(" ");
            (!link.is_empty()).then_some(Hit { title, link, snippet })
        })
        .collect()
}

/// Character references and the usual named ones.
pub fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.as_bytes().iter().take(12).position(|&b| b == b';') else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let ent = &rest[1..end];
        let ch = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            "ndash" => Some('–'),
            "mdash" => Some('—'),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Plain text from an article page: headings marked with #, list items with
/// -, scripts, styles and navigation left out, and nothing after the
/// reference sections (they cost the model's memory and say little).
pub fn text_of(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<body").map(|i| i + lower[i..].find('>').map(|j| j + 1).unwrap_or(0)).unwrap_or(0);
    let (src, low) = (&html[start..], &lower[start..]);
    let mut out = String::new();
    let mut i = 0;
    let skip_tags = ["script", "style", "nav", "footer", "sup", "noscript", "svg", "math", "figure"];
    while i < src.len() {
        let Some(lt) = src[i..].find('<') else {
            out.push_str(&src[i..]);
            break;
        };
        out.push_str(&src[i..i + lt]);
        i += lt;
        let Some(gt) = src[i..].find('>') else { break };
        let tagtext = &low[i + 1..i + gt];
        let name: String = tagtext.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let closing = tagtext.starts_with('/');
        // 10<sup>23</sup> is 10^23; a small [1] is only a reference.
        if name == "sup" && !closing && !tagtext.contains("ref") {
            if let Some(c) = low[i..].find("</sup>") {
                let inside = &src[i + gt + 1..(i + c).max(i + gt + 1)];
                let small = decode(&inside.split('<').enumerate().map(|(n, p)| if n == 0 { p } else { p.split_once('>').map_or("", |x| x.1) }).collect::<String>());
                let small = small.trim();
                if !small.is_empty() && !small.starts_with('[') && small.chars().count() <= 12 {
                    out.push_str(&format!("^{small}"));
                }
                i += c + 6;
                continue;
            }
        }
        // A formula is a picture, or marks for drawing it, with its words beside them.
        if !closing && (name == "img" && tagtext.contains("mwe-math") || name == "math") {
            let whole = &src[i + 1..i + gt];
            if let Some(f) = attr(whole, if name == "img" { "alt" } else { "alttext" }) {
                let f = decode(f);
                let f = f.trim();
                let f = f.strip_prefix("{\\displaystyle").and_then(|x| x.strip_suffix('}')).unwrap_or(f).trim();
                out.push_str(&format!(" {f} "));
            }
        }
        if !closing && skip_tags.contains(&name.as_str()) && !tagtext.ends_with('/') {
            let close = format!("</{name}");
            match low[i..].find(&close) {
                Some(c) => {
                    i += c;
                    i += src[i..].find('>').map(|g| g + 1).unwrap_or(src.len() - i);
                }
                None => i = src.len(),
            }
            continue;
        }
        if !closing && name == "span" && (tagtext.contains("mw-editsection") || tagtext.contains("reference")) {
            if let Some(c) = low[i..].find("</span>") {
                i += c + 7;
                continue;
            }
        }
        match (name.as_str(), closing) {
            ("h1" | "h2" | "h3" | "h4", false) => out.push_str(&format!("\n\n{} ", "#".repeat(name[1..].parse::<usize>().unwrap_or(2)))),
            ("h1" | "h2" | "h3" | "h4", true) | ("p" | "div" | "tr" | "table" | "ul" | "ol" | "dl" | "section", _) => out.push_str("\n"),
            ("li", false) => out.push_str("\n- "),
            ("br", _) => out.push('\n'),
            ("td" | "th", false) => out.push_str(" | "),
            _ => {}
        }
        i += gt + 1;
    }
    let text = decode(&out);
    // Tidy the white space, and stop at the first reference-type heading.
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines() {
        let t = l.split_whitespace().collect::<Vec<_>>().join(" ");
        let head = t.trim_start_matches('#').trim().to_ascii_lowercase();
        if t.starts_with('#') && ["references", "external links", "notes", "further reading", "sources", "bibliography", "citations"].contains(&head.as_str()) {
            break;
        }
        if t.is_empty() || t == "|" || t == "-" {
            if lines.last().map(|x| !x.is_empty()).unwrap_or(false) {
                lines.push(String::new());
            }
            continue;
        }
        lines.push(t);
    }
    lines.join("\n").trim().to_string()
}

/// At most `max` characters, ending at a paragraph or sentence where it can.
pub fn clip(text: &str, max: usize) -> (String, bool) {
    if text.chars().count() <= max {
        return (text.to_string(), false);
    }
    let cut: String = text.chars().take(max).collect();
    // Places in `cut` count bytes, so half-way is half its bytes.
    let end = cut.rfind("\n\n").filter(|&i| i > cut.len() / 2).or_else(|| cut.rfind(". ").map(|i| i + 1)).unwrap_or(cut.len());
    (cut[..end].trim().to_string(), true)
}

/// One part of a long page: `per_page` characters from `from`, ending at a
/// paragraph or sentence where it can, and where the next part starts (None
/// at the end of the page). The next part starts where this one stopped, so
/// nothing between two parts is skipped.
pub fn page_part(text: &str, from: usize, per_page: usize) -> (String, Option<usize>) {
    let rest: String = text.chars().skip(from).collect();
    let body = rest.trim_start();
    let lead = rest.chars().count() - body.chars().count();
    let (mut part, more) = clip(body, per_page.max(1));
    if !more {
        return (part, None);
    }
    if part.is_empty() {
        part = body.chars().take(per_page.max(1)).collect();
    }
    (part.clone(), Some(from.saturating_add(lead).saturating_add(part.chars().count())))
}

/// How much page text fits the model's memory (the context Discovery gave
/// Ollama, 5.62): pages per look-up and characters per page.
pub fn budget(context: u32) -> (usize, usize) {
    match context {
        0..=8_192 => (1, 3_500),
        8_193..=16_384 => (2, 4_500),
        _ => (2, 7_000),
    }
}

/// The context length Ollama runs with (5.62 writes it), else Ollama's default.
pub fn ollama_context() -> u32 {
    util::read_opt(Path::new("/etc/systemd/system/ollama.service.d/discovery-context.conf"))
        .and_then(|s| s.split("OLLAMA_CONTEXT_LENGTH=").nth(1).map(|r| r.chars().take_while(|c| c.is_ascii_digit()).collect::<String>()))
        .and_then(|n| n.parse().ok())
        .unwrap_or(4_096)
}

/// The words of a question, for ranking titles.
fn words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(|w| w.to_lowercase()).collect()
}

/// Order hits from several books: a title that matches the question wins,
/// then each book's own first results.
pub fn rank(query: &str, per_book: Vec<(Book, Vec<Hit>)>) -> Vec<(Book, Hit)> {
    let q = words(query);
    let mut all: Vec<(f64, Book, Hit)> = Vec::new();
    for (book, hits) in per_book {
        for (i, h) in hits.into_iter().enumerate() {
            let t = words(&h.title);
            let overlap = if q.is_empty() { 0.0 } else { q.iter().filter(|w| t.contains(w)).count() as f64 / q.len() as f64 };
            let exact = h.title.eq_ignore_ascii_case(query.trim()) as u8 as f64;
            let score = 2.0 * exact + overlap - 0.15 * i as f64;
            all.push((score, book.clone(), h));
        }
    }
    all.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    all.into_iter().map(|(_, b, h)| (b, h)).collect()
}

/// Ask the local kiwix-serve something; its answer as text.
fn ask_kiwix(path_and_query: &str) -> std::result::Result<String, String> {
    ask_kiwix_from(path_and_query, 0)
}

fn ask_kiwix_from(path_and_query: &str, hops: u8) -> std::result::Result<String, String> {
    use std::io::Write;
    use std::net::TcpStream;
    let mut s = TcpStream::connect(("127.0.0.1", KIWIX_PORT)).map_err(|_| "The offline library is not running right now.".to_string())?;
    let _ = s.set_read_timeout(Some(std::time::Duration::from_secs(60)));
    write!(s, "GET {path_and_query} HTTP/1.0\r\nHost: 127.0.0.1:{KIWIX_PORT}\r\nAccept-Encoding: identity\r\n\r\n").map_err(|e| e.to_string())?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| e.to_string())?;
    let (status, location, body) = split_answer(&raw)?;
    match status {
        200 => Ok(body),
        301 | 302 | 303 | 307 | 308 => {
            let loc = location.strip_prefix(&format!("http://127.0.0.1:{KIWIX_PORT}")).unwrap_or(&location).to_string();
            // A few hops at most: two pages pointing at each other never end.
            if loc.starts_with('/') && loc != path_and_query && hops < 5 {
                ask_kiwix_from(&loc, hops + 1)
            } else {
                Err("That page was not found.".into())
            }
        }
        404 => Err("That page was not found.".into()),
        _ => Err(format!("The offline library answered {status}.")),
    }
}

/// An HTTP answer as (status, where it points, body). The body is put
/// together as bytes first: a letter of several bytes can sit across two
/// chunks, and the status counts whether the answer came in chunks or not.
fn split_answer(raw: &[u8]) -> std::result::Result<(u16, String, String), &'static str> {
    const INCOMPLETE: &str = "The offline library returned an incomplete response.";
    let at = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or(INCOMPLETE)?;
    let (head, body) = (&raw[..at], &raw[at + 4..]);
    let head = String::from_utf8_lossy(head).to_string();
    let status: u16 = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    let field = |name: &str| {
        head.lines().skip(1).find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
        })
    };
    let chunked = field("transfer-encoding").map_or(false, |v| v.to_ascii_lowercase().contains("chunked"));
    let body = if chunked { unchunk(body).ok_or(INCOMPLETE)? } else { body.to_vec() };
    Ok((status, field("location").unwrap_or_default(), String::from_utf8_lossy(&body).to_string()))
}

/// Decode only complete chunked bodies. Chunk lengths count bytes, not chars.
fn unchunk(mut rest: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let i = rest.windows(2).position(|w| w == b"\r\n")?;
        // "1a;name=value": only the number counts.
        let size = std::str::from_utf8(rest[..i].split(|&b| b == b';').next()?).ok()?;
        let size = size.trim_end_matches(|c| c == ' ' || c == '\t');
        if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = usize::from_str_radix(size, 16).ok()?;
        rest = &rest[i + 2..];
        if n == 0 {
            // The last chunk is followed by optional trailer fields and a
            // mandatory empty line. Do not accept EOF as that empty line.
            loop {
                let i = rest.windows(2).position(|w| w == b"\r\n")?;
                let line = &rest[..i];
                rest = &rest[i + 2..];
                if line.is_empty() {
                    return rest.is_empty().then_some(out);
                }
                let colon = line.iter().position(|&b| b == b':')?;
                let (name, value) = (&line[..colon], &line[colon + 1..]);
                if name.is_empty()
                    || !name.iter().all(|&b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_|~\x60".contains(&b))
                    || value.iter().any(|&b| (b < 32 && b != b'\t') || b == 127)
                {
                    return None;
                }
            }
        }
        let chunk = rest.get(..n)?;
        rest = rest.get(n..)?.strip_prefix(b"\r\n")?;
        out.extend_from_slice(chunk);
    }
}

fn query_escape(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub fn books() -> Vec<Book> {
    ask_kiwix("/catalog/v2/entries?count=-1").map(|x| parse_catalog(&x)).unwrap_or_default()
}

/// Which books a question goes to: those whose name or title holds `from`
/// ("wikipedia", "ifixit"), else all of them.
pub fn pick_books(all: &[Book], from: &str) -> Vec<Book> {
    let f = from.trim().to_lowercase();
    if f.is_empty() {
        return all.to_vec();
    }
    let chosen: Vec<Book> = all.iter().filter(|b| b.name.to_lowercase().contains(&f) || b.title.to_lowercase().contains(&f) || b.content.to_lowercase().contains(&f)).cloned().collect();
    if chosen.is_empty() {
        all.to_vec()
    } else {
        chosen
    }
}

pub fn page_url(link: &str) -> String {
    format!("http://127.0.0.1:{KIWIX_PORT}{link}")
}

/// Where a book keeps the page of this name.
pub fn link_of(book: &Book, title: &str) -> String {
    let name = title.trim().replace(' ', "_");
    let mut c = name.chars();
    let name = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    // "+" is a space only after a question mark.
    format!("{}/{}", book.content, query_escape(&name))
}

/// A whole page as text.
pub fn page_text(link: &str) -> std::result::Result<String, String> {
    read_page(link, usize::MAX).map(|p| p.0)
}

/// The names of the pages a page points to, the first ones first: in an
/// encyclopedia's opening those are what the subject is made of.
pub fn pages_linked(link: &str, most: usize) -> Vec<String> {
    link.starts_with("/content/").then(|| ask_kiwix(link).ok()).flatten().map(|h| links_in(&h, most)).unwrap_or_default()
}

fn links_in(html: &str, most: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for a in html.split("<a ").skip(1) {
        let Some(h) = a.split('>').next().and_then(|t| attr(&format!(" {t}"), "href").map(decode)) else { continue };
        let h = h.trim_start_matches("./").trim_start_matches("../").trim_start_matches("A/");
        if h.is_empty() || h.contains([':', '#', '?', '/']) || h.contains("Main_Page") {
            continue;
        }
        let name = crate::localai_tools::unpct(h).replace('_', " ");
        if !out.iter().any(|o| o.eq_ignore_ascii_case(&name)) {
            out.push(name);
        }
        if out.len() == most {
            break;
        }
    }
    out
}

/// The best pages for some words, from up to twelve books.
pub fn search(books: &[Book], words: &str, each: usize) -> Vec<(Book, Hit)> {
    let mut per_book = Vec::new();
    for b in books.iter().take(12) {
        if let Ok(x) = ask_kiwix(&format!("/search?books.id={}&pattern={}&format=xml&pageLength={each}", b.id, query_escape(words))) {
            per_book.push((b.clone(), parse_results(&x)));
        }
    }
    rank(words, per_book)
}

/// Read one page as text, from a link the search gave.
fn read_page(link: &str, max: usize) -> std::result::Result<(String, bool), String> {
    let link = link.strip_prefix(&format!("http://127.0.0.1:{KIWIX_PORT}")).unwrap_or(link);
    let link = link.strip_prefix(&format!("http://localhost:{KIWIX_PORT}")).unwrap_or(link);
    if !link.starts_with("/content/") || link.contains("..") {
        return Err("Give a link exactly as the search returned it (it starts with /content/).".into());
    }
    let html = ask_kiwix(link)?;
    Ok(clip(&text_of(&html), max))
}

/// The tool's answers. `look_up`: search, then the best pages' text in the
/// same answer (small models manage one step better than two). `read_page`:
/// one more page, or further on in one.
pub fn handle(path: &str, body: &Value) -> (u16, Value) {
    let s = |k: &str| body.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let (pages, per_page) = budget(ollama_context());
    match path {
        "/look_up" => {
            let q = s("query");
            if q.trim().is_empty() {
                return (400, json!({ "error": "Say what to look up." }));
            }
            let all = books();
            if all.is_empty() {
                return (200, json!({ "error": "The offline library is not available right now (is its drive plugged in?)." }));
            }
            // Books the person left out (Local AI's Settings).
            let skip: Vec<&str> = body.get("skip_books").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let all: Vec<Book> = all.into_iter().filter(|b| !skip.contains(&b.name.as_str())).collect();
            if all.is_empty() {
                return (200, json!({ "error": "Every book of the offline library is switched off in Settings." }));
            }
            let chosen = pick_books(&all, &s("source"));
            let ranked = search(&chosen, &q, 5);
            if ranked.is_empty() {
                return (200, json!({ "found": 0, "note": "Nothing in the offline library matched. Try other words, or fewer of them." }));
            }
            let mut read = Vec::new();
            for (b, h) in ranked.iter().take(pages) {
                if let Ok((text, more)) = read_page(&h.link, per_page) {
                    read.push(json!({ "title": h.title, "source": b.title, "link": page_url(&h.link), "text": text, "more_on_this_page": more }));
                }
            }
            let others: Vec<Value> = ranked
                .iter()
                .skip(pages)
                .take(6)
                .map(|(b, h)| json!({ "title": h.title, "source": b.title, "link": page_url(&h.link), "snippet": clip(&h.snippet, 200).0 }))
                .collect();
            (200, json!({ "pages": read, "other_matches": others, "how_to_cite": "Name the page title and source; the link opens the page on this computer." }))
        }
        "/read_page" => {
            let link = s("link");
            let from = body.get("from_character").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            match read_page(&link, usize::MAX) {
                Ok((text, _)) => {
                    let (part, next) = page_part(&text, from, per_page);
                    (200, json!({ "link": page_url(link.trim_start_matches(&format!("http://127.0.0.1:{KIWIX_PORT}"))), "text": part, "more_on_this_page": next.is_some(), "next_from_character": next }))
                }
                Err(e) => (200, json!({ "error": e })),
            }
        }
        _ => (404, json!({ "error": "No such action." })),
    }
}

/// The description Open WebUI reads. It names the books there are, so the
/// model knows when looking up is worth it.
pub fn openapi(book_titles: &[String]) -> Value {
    let have = if book_titles.is_empty() { "offline reference books".to_string() } else { book_titles.join(", ") };
    let op = |id: &str, summary: &str, props: Value, required: Vec<&str>| {
        json!({ "post": {
            "operationId": id, "summary": summary,
            "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object", "properties": props, "required": required } } } },
            "responses": { "200": { "description": "Result", "content": { "application/json": { "schema": { "type": "object" } } } } }
        }})
    };
    let mut paths = serde_json::Map::new();
    paths.insert(
        "/look_up".into(),
        op(
            "look_up_offline",
            &format!("Look up facts in the offline library on this computer ({have}) and get the best pages' text. Use it for questions about facts, people, places, history, science, health, repairs or books; answer from the pages and name them."),
            json!({
                "query": { "type": "string", "description": "A few key words, like an encyclopedia search (not a whole question)" },
                "source": { "type": "string", "description": "Optional: only one book, e.g. wikipedia, ifixit, gutenberg" }
            }),
            vec!["query"],
        ),
    );
    paths.insert(
        "/read_page".into(),
        op(
            "read_offline_page",
            "Read another page from the offline library (a link from look_up_offline), or more of a page from a character position.",
            json!({ "link": { "type": "string", "description": "The link, as look_up_offline gave it" }, "from_character": { "type": "integer", "description": "Optional: where to carry on reading" } }),
            vec!["link"],
        ),
    );
    json!({
        "openapi": "3.1.0",
        "info": { "title": "Offline library", "version": "1", "description": format!("Look things up in {have}, kept on this computer. Works without internet.") },
        "servers": [{ "url": format!("http://127.0.0.1:{TOOL_PORT}") }],
        "paths": paths,
        "components": { "securitySchemes": { "token": { "type": "http", "scheme": "bearer" } } },
        "security": [{ "token": [] }]
    })
}

/// The connection Open WebUI is given for the tool.
pub fn connection(token: &str) -> Value {
    json!({
        "url": format!("http://127.0.0.1:{TOOL_PORT}"), "path": "openapi.json", "auth_type": "bearer", "key": token,
        "config": { "enable": true, "access_control": null },
        "info": { "id": TOOL_ID, "name": "Offline library", "description": "Wikipedia and the other offline books on this computer" }
    })
}

// ------------------------------------------------------------------ running it for Local AI

/// Open WebUI's own Python (always there when Local AI is), else the system's.
fn webui_python() -> String {
    let own = "/var/lib/discovery-ai/tools/open-webui/bin/python";
    if Path::new(own).exists() { own.into() } else { "python3".into() }
}

/// Puts the tool into Open WebUI's settings store (it reads its starting
/// options only once, so a chat page made before 5.63 has to be told there),
/// and picks it for every chat when `auto`. Exit 3: no store yet.
const WEBUI_SYNC_PY: &str = r#"
import json, sqlite3, sys, time
db = sqlite3.connect(sys.argv[1], timeout=10)
cols = [r[1] for r in db.execute("pragma table_info(config)")]
if "key" not in cols or "value" not in cols:
    sys.exit(3)
def get(k, d):
    r = db.execute("select value from config where key = ?", (k,)).fetchone()
    if not r or r[0] is None:
        return d
    try:
        return json.loads(r[0]) if isinstance(r[0], (str, bytes)) else r[0]
    except Exception:
        return None
def put(k, v):
    db.execute("insert into config (key, value, updated_at) values (?, ?, ?) "
               "on conflict(key) do update set value = excluded.value, updated_at = excluded.updated_at",
               (k, json.dumps(v), int(time.time())))
conn = json.loads(sys.argv[2])
auto = sys.argv[3] == "1"
added = False
cs = get("tool_server.connections", [])
if isinstance(cs, list):
    ours = lambda c: isinstance(c, dict) and ((c.get("info") or {}).get("id") == conn["info"]["id"] or c.get("url") == conn["url"])
    found = [c for c in cs if ours(c)]
    if not found:
        put("tool_server.connections", cs + [conn])
        added = True
    elif found[0].get("key") != conn["key"] or found[0].get("url") != conn["url"]:
        put("tool_server.connections", [dict(c, key=conn["key"], url=conn["url"]) if ours(c) else c for c in cs])
        added = True
meta = get("models.default_metadata", {})
if isinstance(meta, dict):
    tid = "server:" + conn["info"]["id"]
    ids = [i for i in (meta.get("toolIds") or []) if i != tid] + ([tid] if auto else [])
    if ids != (meta.get("toolIds") or []):
        if ids:
            meta["toolIds"] = ids
        else:
            meta.pop("toolIds", None)
        put("models.default_metadata", meta)
db.commit()
# 10: the connection is new or changed; a running chat page has to start
# again to see it (Open WebUI keeps its list of tool servers in memory).
sys.exit(10 if added else 0)
"#;

/// Can every chat model that is downloaded use tools? Ollama says so per
/// model ("tools" among its capabilities). The tool is picked by itself for
/// every chat only then: a model that cannot use tools would answer with an
/// error instead (the person can still pick the library in the chat's menu).
pub fn models_use_tools() -> bool {
    let Ok(tags) = util::run_ok(&["curl", "-fsS", "--max-time", "10", "http://127.0.0.1:11434/api/tags"]) else { return false };
    let names: Vec<String> = serde_json::from_str::<Value>(&tags)
        .ok()
        .and_then(|v| v["models"].as_array().map(|a| a.iter().filter_map(|m| m["name"].as_str().map(String::from)).collect()))
        .unwrap_or_default();
    all_use_tools(names.iter().map(|n| {
        let body = json!({ "model": n }).to_string();
        let caps = util::run_ok(&["curl", "-fsS", "--max-time", "20", "-d", &body, "http://127.0.0.1:11434/api/show"])
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .and_then(|v| v["capabilities"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect::<Vec<_>>()));
        caps
    }))
}

/// Embedding-only models don't chat, so they don't count.
pub fn all_use_tools(models: impl Iterator<Item = Option<Vec<String>>>) -> bool {
    let mut any = false;
    for caps in models {
        let Some(caps) = caps else { return false };
        if caps.iter().any(|c| c == "embedding") && !caps.iter().any(|c| c == "completion") {
            continue;
        }
        any = true;
        if !caps.iter().any(|c| c == "tools") {
            return false;
        }
    }
    any
}

/// Tells Open WebUI's settings store about the tool. True when the tool's
/// connection was new or changed there: a chat page that is already running
/// only sees it after it starts again (it reads its tool servers once).
pub fn sync_webui(home: &Path, token: &str, auto: bool) -> bool {
    let db = home.join(".local/share/open-webui/webui.db");
    if !db.exists() {
        return false;
    }
    let conn = connection(token).to_string();
    match util::run(&[&webui_python(), "-I", "-c", WEBUI_SYNC_PY, util::path_str(&db), &conn, if auto { "1" } else { "0" }]) {
        Ok(o) if o.code == 10 => true,
        Ok(o) if o.code == 0 || o.code == 3 => false,
        Ok(o) => {
            util::log(&format!("library: chat page settings: {}", o.err.lines().last().unwrap_or("").trim()));
            false
        }
        Err(e) => {
            util::log(&format!("library: chat page settings: {e}"));
            false
        }
    }
}

/// Before the chat page starts (`discovery ai-prepare`): when the library is
/// ready, the tool goes into its settings now, so the page has it from its
/// first look and never needs starting again for it (5.80).
pub fn prepare_webui(home: &Path, token: &str) {
    let zims = newest_only(&find_in(&ai_places(home))).len();
    if ai_ready(zims) && home.join(".local/share/open-webui/webui.db").is_file() {
        sync_webui(home, token, models_use_tools());
    }
}

pub const KIWIX_SERVE: &str = "/usr/bin/kiwix-serve";

/// Where Local AI's library looks: the person's own folders and drives inside
/// the computer (/mnt). Not USB drives: a file kept open there would stop
/// the drive from being ejected.
pub fn ai_places(home: &Path) -> Vec<(PathBuf, usize)> {
    places(&[home.to_path_buf()]).into_iter().filter(|(p, _)| !p.starts_with("/media") && !p.starts_with("/run/media")).collect()
}

/// Can Local AI look things up here? Local AI, kiwix-serve and a ZIM file.
pub fn ai_ready(zims: usize) -> bool {
    zims > 0 && Path::new(KIWIX_SERVE).exists() && crate::ai::installed(Path::new("/"))
}

/// `discovery ai-library`, the person's own service: kiwix-serve on this
/// computer only, and the tool in front of it. Looks again every five
/// minutes for files that came, went or were updated (a drive plugged in).
pub fn serve(home: &Path, token: &str) -> Result<()> {
    use std::net::TcpListener;
    use std::process::{Child, Command, Stdio};
    let listener = TcpListener::bind(("127.0.0.1", TOOL_PORT))?;
    let tok = token.to_string();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            // Too many callers at once: wait a moment rather than spin.
            let Ok(stream) = stream else {
                std::thread::sleep(std::time::Duration::from_millis(200));
                continue;
            };
            let tok = tok.clone();
            crate::ai::spawn_limited(stream, move |stream| {
                crate::ai::serve_request(stream, &tok, &|| openapi(&books().iter().map(|b| b.title.clone()).collect::<Vec<_>>()), &handle)
            });
        }
    });
    let mut child: Option<Child> = None;
    let mut serving: Vec<PathBuf> = Vec::new();
    let mut last_auto: Option<bool> = None;
    let (mut zims, mut mounts, mut scanned): (Vec<PathBuf>, String, i64) = (Vec::new(), String::new(), 0);
    loop {
        // A full look round every hour, or when a drive came or went; in
        // between only the files already known are looked at, so drives
        // that have gone to sleep are left asleep.
        let now_mounts = fs::read_to_string("/proc/self/mounts").unwrap_or_default();
        let gone = zims.iter().any(|p| !p.exists());
        if now_mounts != mounts || gone || util::now_unix() - scanned >= 3600 {
            zims = to_serve(&ai_places(home));
            mounts = now_mounts;
            scanned = util::now_unix();
        }
        let alive = child.as_mut().map(|c| matches!(c.try_wait(), Ok(None))).unwrap_or(false);
        if zims != serving || !alive {
            if let Some(mut c) = child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
            if !zims.is_empty() && Path::new(KIWIX_SERVE).exists() {
                let mut cmd = Command::new(KIWIX_SERVE);
                cmd.arg("--address=127.0.0.1").arg(format!("--port={KIWIX_PORT}")).arg("--threads=2");
                cmd.args(&zims).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                match cmd.spawn() {
                    Ok(c) => {
                        util::log(&format!("library: serving {} offline copies to Local AI", zims.len()));
                        child = Some(c);
                    }
                    Err(e) => util::log(&format!("library: kiwix-serve did not start: {e}")),
                }
            }
            serving = zims.clone();
        }
        let ready = child.is_some();
        if ready && home.join(".local/share/open-webui/webui.db").is_file() {
            let auto = models_use_tools();
            if sync_webui(home, token, auto) {
                // The tool was only just added (the Kiwix server came after the
                // page started): start the page again, once, so it shows.
                util::log("library: the Offline library tool was added; the chat page starts again to show it");
                let _ = util::run(&["systemctl", "--user", "try-restart", "discovery-ai-webui.service"]);
            }
            if last_auto != Some(auto) {
                util::log(&format!("library: picked for every chat: {}", if auto { "yes" } else { "no (a model that can't use tools is downloaded)" }));
                last_auto = Some(auto);
            }
        } else if last_auto == Some(true) {
            // The offline copies went (a drive taken out): stop handing the
            // tool to every chat, where it could only answer with an error.
            sync_webui(home, token, false);
            util::log("library: no offline copies to serve; no longer picked for every chat");
            last_auto = Some(false);
        }
        std::thread::sleep(std::time::Duration::from_secs(if ready { 300 } else { 120 }));
    }
}

/// The books for other devices, at one address of this computer (the TV
/// hotspot, tv.rs), for as long as the program that asked for it runs.
pub fn share(home: &Path, address: &str, port: u16) {
    use std::process::{Command, Stdio};
    loop {
        let zims = to_serve(&ai_places(home));
        let mut child = None;
        if !zims.is_empty() && Path::new(KIWIX_SERVE).exists() {
            let mut cmd = Command::new(KIWIX_SERVE);
            cmd.arg(format!("--address={address}")).arg(format!("--port={port}")).arg("--threads=4");
            cmd.args(&zims).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            match cmd.spawn() {
                Ok(c) => {
                    util::log(&format!("library: serving {} offline copies at {address}", zims.len()));
                    child = Some(c);
                }
                Err(e) => util::log(&format!("library: kiwix-serve did not start: {e}")),
            }
        }
        // Until a book is replaced by its newer edition or goes with its
        // drive; without any, one may be added.
        let since = std::time::Instant::now();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(if child.is_some() { 20 } else { 120 }));
            let alive = child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)));
            if !alive || zims.iter().any(|p| !p.exists()) || since.elapsed().as_secs() > 6 * 3600 {
                break;
            }
        }
        if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-library-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_book_still_being_copied_does_not_take_the_others_along() {
        let d = scratch("whole");
        let zim = |kinds: u64, len: usize| {
            let mut b = vec![0u8; len];
            b[..4].copy_from_slice(&0x044D_495Au32.to_le_bytes());
            b[4] = 6;
            b[56..64].copy_from_slice(&kinds.to_le_bytes());
            b[72..80].copy_from_slice(&1000u64.to_le_bytes());
            b
        };
        let docs = d.join("Kiwix");
        fs::create_dir_all(&docs).unwrap();
        fs::write(docs.join("wikipedia_en_all_2024-01.zim"), zim(80, 1016)).unwrap();
        fs::write(docs.join("wikipedia_en_all_2026-01.zim"), zim(80, 700)).unwrap();
        fs::write(docs.join("ifixit_en_all_2025-01.zim"), "nothing of the kind").unwrap();
        fs::write(docs.join("old_en_all_2012-01.zim"), zim(72, 90)).unwrap();
        let names = || to_serve(&[(docs.clone(), 3)]).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(names(), ["old_en_all_2012-01.zim", "wikipedia_en_all_2024-01.zim"]);
        fs::write(docs.join("wikipedia_en_all_2026-01.zim"), zim(80, 1016)).unwrap();
        assert_eq!(names(), ["old_en_all_2012-01.zim", "wikipedia_en_all_2026-01.zim"]);
        fs::write(docs.join("wikipedia_en_all_2026-01.zim.aria2"), "").unwrap();
        assert_eq!(names(), ["old_en_all_2012-01.zim", "wikipedia_en_all_2024-01.zim"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn powers_formulas_and_links_are_read() {
        let t = text_of("<body><p>6.022×10<sup>23</sup> atoms<sup class=\"reference\"><a href=\"#c\">[1]</a></sup>, H<sub>2</sub>O, Na<sup><i>+</i></sup><sup id=\"cite_ref-2\">[2]</sup> <img class=\"mwe-math-fallback-image-inline\" alt=\"{\\displaystyle E=mc^{2}}\"/> end.</p></body>");
        assert_eq!(t, "6.022×10^23 atoms, H2O, Na^+ E=mc^{2} end.");
        let l = links_in("<a href=\"./Chemical_element\" title=\"x\">e</a><a class=\"b\" href=\"Caf%C3%A9\">c</a><a href=\"#top\">t</a><a href=\"https://x.org/a\">x</a><a href=\"Chemical_element\">e</a>", 9);
        assert_eq!(l, ["Chemical element", "Café"]);
    }

    #[test]
    fn audit_decode_near_multibyte_text() {
        assert_eq!(decode("&amp; café世界"), "& café世界");
        assert_eq!(decode("&東京東京駅"), "&東京東京駅");
    }

    #[test]
    fn names() {
        assert_eq!(parse_name("wikipedia_en_all_maxi_2024-01.zim"), Some(("wikipedia_en_all_maxi".into(), "2024-01".into())));
        assert_eq!(parse_name("nhs.uk_en_medicines_2025-12.zim"), Some(("nhs.uk_en_medicines".into(), "2025-12".into())));
        assert_eq!(parse_name("wikipedia.zim"), None);
        assert_eq!(parse_name("wikipedia_en_all_maxi_2024-01.zim.part"), None);
        assert_eq!(parse_name("_2024-01.zim"), None);
        assert_eq!(folders_for("wikipedia_eo_all_maxi")[0], "wikipedia");
        assert_eq!(folders_for("gutenberg_en_all")[0], "gutenberg");
        assert_eq!(folders_for("askubuntu.com_en_all")[0], "stack_exchange");
        assert_eq!(folders_for("archlinux_en_all_maxi")[0], "other");
        assert_eq!(friendly("wikipedia_en_all_maxi"), "Wikipedia");
        assert_eq!(friendly("ifixit_en_all"), "iFixit");
    }

    #[test]
    fn local_ais_own_server_is_not_the_kiwix_app() {
        let serve = "812 /usr/bin/kiwix-serve --address=127.0.0.1 --port=8089 --threads=2 /home/a/.var/app/org.kiwix.desktop/data/wikipedia_en_all_maxi_2024-01.zim\n";
        assert!(!names_kiwix_app(serve));
        assert!(!names_kiwix_app(""));
        assert!(names_kiwix_app(&format!("{serve}901 kiwix-desktop\n")));
        assert!(names_kiwix_app("77 bwrap --args 42 -- kiwix-desktop\n"));
        assert!(names_kiwix_app("78 /app/bin/kiwix-desktop /home/a/Downloads/x_2024-01.zim\n"));
    }

    #[test]
    fn missing_replacement_is_not_a_completed_swap() {
        let d = scratch("missing-replacement");
        let old = d.join("old.zim");
        let new = d.join("new.zim");
        fs::write(&old, "old edition").unwrap();
        assert!(!finish(&old, &new, &[]));
        assert!(old.exists());
        let _ = fs::remove_dir_all(d);
    }

    #[test]
    fn newer_editions_are_found_in_the_right_folder() {
        let mut asked = Vec::new();
        let mut list = |d: &str| -> Option<String> {
            asked.push(d.to_string());
            match d {
                "wikipedia" => Some(r#"<a href="wikipedia_en_all_maxi_2024-01.zim">a</a><a href="wikipedia_en_all_maxi_2026-09.zim">b</a><a href="wikipedia_en_all_maxi_2026-09.zim.torrent">t</a>"#.into()),
                "other" => Some(r#"<a href="nhs.uk_en_medicines_2025-12.zim">a</a>"#.into()),
                _ => Some(String::new()),
            }
        };
        assert_eq!(newer_edition("wikipedia_en_all_maxi", "2024-01", &mut list), Some(("wikipedia".into(), "wikipedia_en_all_maxi_2026-09.zim".into())));
        assert_eq!(newer_edition("wikipedia_en_all_maxi", "2026-09", &mut list), None, "the same month is not newer");
        assert_eq!(newer_edition("nhs.uk_en_medicines", "2025-01", &mut list), Some(("other".into(), "nhs.uk_en_medicines_2025-12.zim".into())));
        assert_eq!(newer_edition("not_offered_anywhere", "2020-01", &mut list), None);
        assert_eq!(asked.first().map(String::as_str), Some("wikipedia"));
    }

    #[test]
    fn files_are_found_on_other_drives_once() {
        let d = scratch("find");
        let drive = d.join("mnt/BigDrive/Kiwix");
        fs::create_dir_all(&drive).unwrap();
        fs::create_dir_all(d.join("home/sam/.hidden")).unwrap();
        for f in ["wikipedia_en_all_maxi_2024-01.zim", "gutenberg_en_all_2023-08.zim", "notes.txt", "wikipedia_en_all_maxi_2026-09.zim.part"] {
            fs::write(drive.join(f), b"x").unwrap();
        }
        fs::write(d.join("home/sam/.hidden/archlinux_en_all_maxi_2025-01.zim"), b"x").unwrap();
        std::os::unix::fs::symlink(d.join("mnt/BigDrive"), d.join("home/sam/BigDrive")).unwrap();
        let found = find_in(&[(d.join("home/sam"), 4), (d.join("mnt"), 4)]);
        let names: Vec<String> = found.iter().map(|z| z.path.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, vec!["gutenberg_en_all_2023-08.zim", "wikipedia_en_all_maxi_2024-01.zim"]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_shallow_search_does_not_hide_books_from_a_deeper_search() {
        let d = scratch("overlap");
        let drive = d.join("drive");
        let link = d.join("download-link");
        let top = drive.join("gutenberg_en_all_2023-08.zim");
        let nested = drive.join("Books/wikipedia_en_all_maxi_2024-01.zim");
        fs::create_dir_all(nested.parent().unwrap()).unwrap();
        fs::write(&top, b"first book").unwrap();
        fs::write(&nested, b"second book").unwrap();
        std::os::unix::fs::symlink(&drive, &link).unwrap();

        for roots in [[(link.clone(), 1), (drive.clone(), 3)], [(drive, 3), (link, 1)]] {
            let found: Vec<PathBuf> = find_in(&roots).into_iter().map(|z| z.path).collect();
            assert_eq!(found, [nested.clone(), top.clone()]);
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn only_the_newest_edition_in_a_folder_counts() {
        let z = |p: &str, d: &str| Zim { path: PathBuf::from(format!("/k/{p}_{d}.zim")), prefix: p.into(), date: d.into() };
        let n = newest_only(&[z("wikipedia_en_all_maxi", "2024-01"), z("wikipedia_en_all_maxi", "2026-09"), z("ifixit_en_all", "2025-03")]);
        assert_eq!(n.len(), 2);
        assert!(n.iter().any(|x| x.date == "2026-09"));
    }

    /// A tiny file shaped like a ZIM: header, some bytes, MD5 at the end.
    fn fake_zim(path: &Path, damage: bool) {
        let mut body = vec![0u8; 80];
        body[0..4].copy_from_slice(&0x044D_495Au32.to_le_bytes());
        body[4..6].copy_from_slice(&6u16.to_le_bytes());
        for (i, b) in body[8..24].iter_mut().enumerate() {
            *b = i as u8 + 1;
        }
        body.extend_from_slice(b"some articles go here");
        let pos = body.len() as u64;
        body[72..80].copy_from_slice(&pos.to_le_bytes());
        fs::write(path, &body).unwrap();
        let sum = util::run(&["md5sum", util::path_str(path)]).unwrap().out;
        let mut md5: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&sum[i * 2..i * 2 + 2], 16).unwrap()).collect();
        if damage {
            md5[0] ^= 1;
        }
        body.extend_from_slice(&md5);
        fs::write(path, &body).unwrap();
    }

    #[test]
    fn a_download_is_used_only_when_its_checksum_matches() {
        let d = scratch("check");
        let good = d.join("good.zim");
        fake_zim(&good, false);
        assert_eq!(header(&good).unwrap().uuid, "01020304-0506-0708-090a-0b0c0d0e0f10");
        assert!(check(&good).is_ok());
        let bad = d.join("bad.zim");
        fake_zim(&bad, true);
        assert!(check(&bad).is_err());
        let short = d.join("short.zim");
        let mut bytes = fs::read(&good).unwrap();
        bytes.truncate(bytes.len() - 5);
        fs::write(&short, bytes).unwrap();
        assert!(check(&short).unwrap_err().to_string().contains("not complete"));
        fs::write(d.join("html.zim"), "<html>404</html>".repeat(10)).unwrap();
        assert!(check(&d.join("html.zim")).is_err());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_kiwix_app_is_pointed_at_the_new_file() {
        let d = scratch("repoint");
        let lib = d.join(".var/app/org.kiwix.desktop/data/kiwix-desktop");
        fs::create_dir_all(&lib).unwrap();
        fs::write(lib.join("library.xml"), r#"<library><book id="a" path="/mnt/BigDrive/Kiwix/wikipedia_en_all_maxi_2024-01.zim"/><book id="b" path="/mnt/x/ifixit_en_all_2025-01.zim"/></library>"#).unwrap();
        repoint_kiwix_app(&[d.clone()], Path::new("/mnt/BigDrive/Kiwix/wikipedia_en_all_maxi_2024-01.zim"), Path::new("/mnt/BigDrive/Kiwix/wikipedia_en_all_maxi_2026-09.zim"));
        let after = fs::read_to_string(lib.join("library.xml")).unwrap();
        assert!(after.contains("wikipedia_en_all_maxi_2026-09.zim") && !after.contains("2024-01") && after.contains("ifixit_en_all_2025-01"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn catalog_and_results_are_read() {
        let cat = r#"<feed><entry>
    <id>urn:uuid:9d3c4b2e-0000-1111-2222-333344445555</id>
    <title>Wikipedia</title><name>wikipedia_en_all</name><language>eng</language>
    <link rel="http://opds-spec.org/image/thumbnail" href="/catalog/v2/illustration/x/?size=48" type="image/png;width=48;height=48;scale=1"/>
    <link type="text/html" href="/content/wikipedia_en_all_maxi_2024-01" />
  </entry><entry><id>urn:uuid:aaaa</id><title>iFixit &amp; more</title><name>ifixit_en_all</name><language>eng</language><link type="text/html" href="/content/ifixit_en_all_2025-01"/></entry></feed>"#;
        let b = parse_catalog(cat);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].id, "9d3c4b2e-0000-1111-2222-333344445555");
        assert_eq!(b[0].content, "/content/wikipedia_en_all_maxi_2024-01");
        assert_eq!(b[1].title, "iFixit & more");
        assert_eq!(pick_books(&b, "ifixit").len(), 1);
        assert_eq!(pick_books(&b, "nothing like it").len(), 2);
        let rss = r#"<rss><channel><title>Search: moon</title><item><title>Moon</title><link>/content/wikipedia_en_all_maxi_2024-01/A/Moon</link><description>The &lt;b&gt;Moon&lt;/b&gt; is Earth's only natural satellite</description></item><item><title>Moon landing</title><link>/content/wikipedia_en_all_maxi_2024-01/A/Moon_landing</link></item></channel></rss>"#;
        let h = parse_results(rss);
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].snippet, "The Moon is Earth's only natural satellite");
        let ranked = rank("moon landing", vec![(b[0].clone(), h)]);
        assert_eq!(ranked[0].1.title, "Moon landing");
    }

    #[test]
    fn pages_become_short_plain_text() {
        let html = r#"<html><head><title>x</title><style>.a{}</style></head><body><h1>Moon</h1><p>The <b>Moon</b> is Earth&#39;s satellite.<sup>[1]</sup></p>
<script>alert(1)</script><h2>Orbit<span class="mw-editsection">[edit]</span></h2><ul><li>27.3 days</li><li>Tidally locked</li></ul>
<table><tr><th>Mass</th><td>7.3&times;10^22 kg</td></tr></table><h2>References</h2><p>Lots of citations</p></body></html>"#;
        let t = text_of(html);
        assert!(t.starts_with("# Moon"), "{t}");
        assert!(t.contains("The Moon is Earth's satellite."), "{t}");
        assert!(t.contains("## Orbit") && !t.contains("[edit]") && !t.contains("[1]"), "{t}");
        assert!(t.contains("- 27.3 days") && t.contains("Mass"), "{t}");
        assert!(!t.contains("alert") && !t.contains("citations") && !t.contains(".a{}"), "{t}");
        let (c, more) = clip(&"A sentence here. ".repeat(100), 100);
        assert!(more && c.len() <= 100 && c.ends_with('.'));
        assert_eq!(budget(32_768), (2, 7_000));
        assert_eq!(budget(8_192).0, 1);
    }

    #[test]
    fn picked_for_every_chat_only_when_every_model_can_use_tools() {
        let caps = |v: &[&str]| Some(v.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(all_use_tools(vec![caps(&["completion", "tools"]), caps(&["embedding"])].into_iter()));
        assert!(!all_use_tools(vec![caps(&["completion", "tools"]), caps(&["completion", "vision"])].into_iter()));
        assert!(!all_use_tools(vec![caps(&["completion", "tools"]), None].into_iter()), "unknown counts as no");
        assert!(!all_use_tools(std::iter::empty()), "no models yet");
    }

    #[test]
    fn the_tool_description_names_the_books() {
        let o = openapi(&["Wikipedia".into(), "iFixit".into()]);
        assert!(o["paths"]["/look_up"]["post"]["summary"].as_str().unwrap().contains("Wikipedia, iFixit"));
        assert_eq!(connection("t")["info"]["id"], TOOL_ID);
        assert_eq!(query_escape("moon landing & co"), "moon+landing+%26+co");
        assert_eq!(unchunk(b"5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n").unwrap(), b"hello world");
    }

    /// 5.78: a letter cut in two by a chunk, a chunked "not found", and
    /// header names in any case.
    #[test]
    fn answers_are_read_as_bytes_and_by_status() {
        let e = "\u{e9}".as_bytes();
        let mut raw = b"HTTP/1.1 200 OK\r\nTRANSFER-ENCODING: Chunked\r\n\r\n4\r\ncaf".to_vec();
        raw.extend_from_slice(&e[..1]);
        raw.extend_from_slice(b"\r\n1\r\n");
        raw.extend_from_slice(&e[1..]);
        raw.extend_from_slice(b"\r\n0\r\n\r\n");
        assert_eq!(split_answer(&raw).unwrap(), (200, String::new(), "caf\u{e9}".to_string()));
        let (status, _, _) = split_answer(b"HTTP/1.1 404 Not Found\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nnope!\r\n0\r\n\r\n").unwrap();
        assert_eq!(status, 404);
        let (status, loc, _) = split_answer(b"HTTP/1.1 302 Found\r\nLOCATION: /content/a/B\r\n\r\n").unwrap();
        assert_eq!((status, loc.as_str()), (302, "/content/a/B"));
    }

    #[test]
    fn chunked_answers_reject_incomplete_or_invalid_framing() {
        let bad: &[&[u8]] = &[
            b"",
            b"5\r\nhi",
            b"2\r\nhi0\r\n\r\n",
            b"2\r\nhi\r\n",
            b"2\r\nhi\r\n0\r\n",
            b"2\r\nhi\r\n0\r\nX-Test: yes\r\n",
            b"2\r\nhi\r\n0\r\nnot a trailer\r\n\r\n",
            b"2\r\nhi\r\n0\r\nBad Name: yes\r\n\r\n",
            b"2\r\nhi\r\n0\r\nX-Test: bad\nvalue\r\n\r\n",
            b"2\r\nhi\r\n0\r\n\r\nextra",
            b"2\r\nhi\r\nz\r\n\r\n",
            b"+2\r\nhi\r\n0\r\n\r\n",
            b"\r\n",
            b"FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF\r\n",
        ];
        for &body in bad {
            assert!(unchunk(body).is_none(), "accepted {:?}", body);
            let mut raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            raw.extend_from_slice(body);
            assert!(split_answer(&raw).is_err(), "accepted {:?}", body);
        }
        assert!(split_answer(b"HTTP/1.1 200 OK\r\n").is_err());
    }

    #[test]
    fn chunked_answers_accept_extensions_trailers_and_split_unicode() {
        assert_eq!(unchunk(b"0\r\n\r\n").unwrap(), b"");
        assert_eq!(
            unchunk(b"2;part=first\r\nhi\r\n0;done=yes\r\nX-Test: yes\r\nX-Other: ok\r\n\r\n").unwrap(),
            b"hi"
        );
        // Split each UTF-8 character at every possible interior byte boundary.
        for ch in ['\u{e9}', '\u{20ac}', '\u{1f642}'] {
            let mut buf = [0; 4];
            let bytes = ch.encode_utf8(&mut buf).as_bytes();
            for cut in 1..bytes.len() {
                let mut raw = format!("HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", cut).into_bytes();
                raw.extend_from_slice(&bytes[..cut]);
                raw.extend_from_slice(format!("\r\n{:x};part=last\r\n", bytes.len() - cut).as_bytes());
                raw.extend_from_slice(&bytes[cut..]);
                raw.extend_from_slice(b"\r\n0\r\n\r\n");
                assert_eq!(split_answer(&raw).unwrap(), (200, String::new(), ch.to_string()));
            }
        }
        assert_eq!(split_answer(b"HTTP/1.0 200 OK\r\n\r\nplain").unwrap(), (200, String::new(), "plain".into()));
    }

    /// 5.78: the next part of a page starts where the last one stopped.
    #[test]
    fn page_parts_join_up_with_nothing_skipped() {
        let text = "One sentence here. ".repeat(40) + "\n\n" + &"Another one follows. ".repeat(40);
        let (mut from, mut all, mut turns) = (0usize, String::new(), 0);
        loop {
            let (part, next) = page_part(&text, from, 130);
            assert!(!part.is_empty());
            all.push_str(&part);
            turns += 1;
            match next {
                Some(n) => {
                    assert!(n > from);
                    from = n;
                }
                None => break,
            }
            assert!(turns < 100);
        }
        let squash = |s: &str| s.split_whitespace().collect::<String>();
        assert_eq!(squash(&all), squash(&text));
        assert_eq!(page_part("short", 0, usize::MAX), ("short".to_string(), None));
        assert_eq!(page_part("short", usize::MAX, 10), (String::new(), None));
    }

    /// With a real kiwix-serve and real ZIM files (made with python-libzim):
    /// DISCOVERY_TEST_ZIM_DIR=... cargo test -- --ignored real_kiwix
    #[test]
    #[ignore]
    fn real_kiwix() {
        let dir = PathBuf::from(std::env::var("DISCOVERY_TEST_ZIM_DIR").unwrap());
        let zims = find_in(&[(dir.clone(), 3)]);
        assert_eq!(zims.len(), 2);
        for z in &zims {
            check(&z.path).unwrap();
        }
        let mut child = std::process::Command::new("kiwix-serve")
            .arg("--address=127.0.0.1").arg(format!("--port={KIWIX_PORT}"))
            .args(zims.iter().map(|z| &z.path)).spawn().unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        let b = books();
        eprintln!("{b:?}");
        assert_eq!(b.len(), 2);
        let (_, v) = handle("/look_up", &json!({ "query": "moon landing" }));
        eprintln!("{}", serde_json::to_string_pretty(&v).unwrap());
        let (_, w) = handle("/look_up", &json!({ "query": "battery", "source": "ifixit" }));
        eprintln!("{}", serde_json::to_string_pretty(&w).unwrap());
        let link = v["pages"][0]["link"].as_str().unwrap_or("").to_string();
        let (_, r) = handle("/read_page", &json!({ "link": link }));
        eprintln!("{}", serde_json::to_string_pretty(&r).unwrap());
        let (_, bad) = handle("/read_page", &json!({ "link": "/content/../etc/passwd" }));
        let _ = child.kill();
        assert!(v["pages"][0]["text"].as_str().unwrap().contains("Moon"));
        assert!(w["pages"][0]["source"].as_str().unwrap().contains("iFixit"));
        assert!(r["text"].as_str().unwrap().len() > 20);
        assert!(bad["error"].is_string());
    }

    /// Root updating a person's library is never led by links they left in
    /// their folders into changing root's files (5.84). Needs root and a
    /// spare user: sudo DISCOVERY_TEST_AS_UID=1001 cargo test -- --ignored links_in_a_users_folder
    #[test]
    #[ignore]
    fn links_in_a_users_folder_lead_nowhere() {
        use std::os::unix::fs::{symlink, MetadataExt};
        let uid: u32 = std::env::var("DISCOVERY_TEST_AS_UID").unwrap().parse().unwrap();
        assert!(util::is_root(), "run as root");
        let d = scratch("links");
        fs::set_permissions(&d, fs::Permissions::from_mode(0o755)).unwrap();
        let site = d.join("site/wikipedia");
        let home = d.join("home/sam");
        let drive = home.join("Kiwix");
        fs::create_dir_all(&site).unwrap();
        fs::create_dir_all(&drive).unwrap();
        let rootish = d.join("rootish");
        fs::create_dir_all(rootish.join("data")).unwrap();
        let victim = d.join("victim");
        fs::write(&victim, b"root's file").unwrap();
        let old = drive.join("wikipedia_en_all_maxi_2024-01.zim");
        fake_zim(&old, false);
        fake_zim(&site.join("wikipedia_en_all_maxi_2026-09.zim"), false);
        fs::write(site.join("index.html"), r#"<a href="wikipedia_en_all_maxi_2026-09.zim">new</a>"#).unwrap();
        fs::write(rootish.join("data/library.xml"), format!("<book path=\"{}\"/>", old.display())).unwrap();
        // The person's links: the half-finished download, and Kiwix's own folder.
        symlink(&victim, drive.join("wikipedia_en_all_maxi_2026-09.zim.part")).unwrap();
        fs::create_dir_all(home.join(".var/app")).unwrap();
        symlink(&rootish, home.join(".var/app/org.kiwix.desktop")).unwrap();
        util::run_ok(&["chown", "-hR", &format!("{uid}:{uid}"), util::path_str(&d.join("home"))]).unwrap();
        let port = 19000 + (std::process::id() % 1000) as u16;
        let mut server = std::process::Command::new("python3")
            .args(["-I", "-m", "http.server", &port.to_string(), "--bind", "127.0.0.1", "--directory"])
            .arg(d.join("site")).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let mut st = State::default();
        let zims = newest_only(&find_in(&[(drive.clone(), 1)]));
        let mut r = Report::default();
        update_files(&mut st, &d.join("library.json"), &zims, &[home.clone()], &format!("http://127.0.0.1:{port}"), &mut r);
        eprintln!("{r:?}");
        let m = fs::metadata(&victim).unwrap();
        assert_eq!(fs::read(&victim).unwrap(), b"root's file", "root's file was written through the link");
        assert_eq!(m.uid(), 0, "root's file was handed over");
        // Once the link is gone, the update goes in, as the person.
        fs::remove_file(drive.join("wikipedia_en_all_maxi_2026-09.zim.part")).unwrap();
        let mut r = Report::default();
        st.tries.clear();
        update_files(&mut st, &d.join("library.json"), &zims, &[home.clone()], &format!("http://127.0.0.1:{port}"), &mut r);
        let _ = server.kill();
        eprintln!("{r:?}");
        let new = drive.join("wikipedia_en_all_maxi_2026-09.zim");
        assert!(new.is_file() && !old.exists(), "swapped");
        assert_eq!(fs::metadata(&new).unwrap().uid(), uid, "the new file is the person's");
        assert!(fs::read_to_string(rootish.join("data/library.xml")).unwrap().contains("2024-01"), "root's folder behind the link was changed");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_list_that_cannot_be_read_is_not_nothing_newer() {
        let d = scratch("nolist");
        let z = Zim { path: d.join("wikipedia_en_all_maxi_2024-01.zim"), prefix: "wikipedia_en_all_maxi".into(), date: "2024-01".into() };
        let (mut st, mut r) = (State::default(), Report::default());
        // Nothing answers there.
        update_files(&mut st, &d.join("library.json"), &[z], &[], "http://127.0.0.1:1", &mut r);
        assert!(r.newer.is_empty() && !r.problems.is_empty(), "{r:?}");
        assert_eq!(st.last_check, 0, "it didn't get to look");
        let _ = fs::remove_dir_all(&d);
    }

    /// A site with one edition: its list, and the file itself.
    fn small_site(file: String, zim: Vec<u8>) -> String {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = format!("http://{}", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { continue };
                let mut b = [0u8; 4096];
                let n = c.read(&mut b).unwrap_or(0);
                let ask = String::from_utf8_lossy(&b[..n]).into_owned();
                let body = if ask.contains(&file) { zim.clone() } else { format!("<a href=\"{file}\">x</a>").into_bytes() };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                if !ask.starts_with("HEAD") {
                    let _ = c.write_all(&body);
                }
            }
        });
        site
    }

    /// An edition is tens of GB: an older one nothing knows of any more
    /// stays on the drive for good, and Kiwix goes on opening it.
    #[test]
    fn an_older_edition_is_never_forgotten() {
        let d = scratch("forgotten");
        let name = |m: u32| d.join(format!("wikipedia_en_all_maxi_2026-{m:02}.zim"));
        let (a, b, c) = (name(7), name(8), name(9));
        for f in [&a, &b, &c] {
            fake_zim(f, false);
        }
        let site = small_site("wikipedia_en_all_maxi_2026-09.zim".into(), fs::read(&c).unwrap());
        fs::remove_file(&c).unwrap();
        let state = d.join("library.json");
        let text = |p: &Path| p.to_string_lossy().to_string();
        // July waits for Kiwix to be closed, to give way to August. Then
        // September comes, Kiwix is closed, and August goes.
        let mut st = State::default();
        st.replace.insert(text(&a), text(&b));
        let zims = newest_only(&find_in(&[(d.clone(), 1)]));
        let mut r = Report::default();
        update_files(&mut st, &state, &zims, &[], &site, &mut r);
        assert!(c.is_file() && !b.exists(), "{r:?}");
        assert_eq!(State::load(&state).replace, BTreeMap::from([(text(&a), text(&c))]));
        // Switched off right after September got its name: known already.
        let _ = fs::remove_file(&c);
        let mut st = State::default();
        let z = Zim { path: a.clone(), prefix: "wikipedia_en_all_maxi".into(), date: "2026-07".into() };
        assert!(bring_in(&z, &site, "wikipedia", "wikipedia_en_all_maxi_2026-09.zim", &d, &mut st, &state).unwrap());
        assert!(c.is_file() && a.is_file());
        assert_eq!(State::load(&state).replace, BTreeMap::from([(text(&a), text(&c))]));
        let _ = fs::remove_dir_all(&d);
    }

    /// The whole update against a stand-in download site (python3's http.server):
    /// DISCOVERY_TEST_ZIM_DIR=... cargo test -- --ignored update_end_to_end
    #[test]
    #[ignore]
    fn update_end_to_end() {
        let src = PathBuf::from(std::env::var("DISCOVERY_TEST_ZIM_DIR").unwrap());
        let d = scratch("e2e");
        let site = d.join("site/wikipedia");
        let drive = d.join("mnt/BigDrive/Kiwix");
        let home = d.join("home/sam");
        let lib = home.join(".var/app/org.kiwix.desktop/data/kiwix-desktop");
        for x in [&site, &drive, &lib] {
            fs::create_dir_all(x).unwrap();
        }
        let old = drive.join("wikipedia_en_all_maxi_2024-01.zim");
        fs::copy(src.join("Kiwix/wikipedia_en_all_maxi_2024-01.zim"), &old).unwrap();
        // The "new" edition, and a damaged one first.
        fs::copy(src.join("Kiwix/ifixit_en_all_2025-01.zim"), site.join("wikipedia_en_all_maxi_2026-09.zim")).unwrap();
        fs::write(drive.join("wikipedia_en_all_maxi_2025-02.zim.part"), b"left over").unwrap();
        fs::write(lib.join("library.xml"), format!("<library><book path=\"{}\"/></library>", old.display())).unwrap();
        let listing = r#"<a href="wikipedia_en_all_maxi_2026-09.zim">new</a>"#;
        fs::write(site.join("index.html"), listing).unwrap();
        let port = 18000 + (std::process::id() % 1000) as u16;
        let mut server = std::process::Command::new("python3")
            .args(["-I", "-m", "http.server", &port.to_string(), "--bind", "127.0.0.1", "--directory"])
            .arg(d.join("site")).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        for _ in 0..50 {
            if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let state = d.join("library.json");
        let mut st = State::default();
        let zims = newest_only(&find_in(&[(d.join("mnt"), 4)]));
        let mut r = Report::default();
        update_files(&mut st, &state, &zims, &[home.clone()], &format!("http://127.0.0.1:{port}"), &mut r);
        let _ = server.kill();
        eprintln!("{r:?}");
        let new = drive.join("wikipedia_en_all_maxi_2026-09.zim");
        assert!(new.exists() && !old.exists(), "swapped");
        assert!(!drive.join("wikipedia_en_all_maxi_2025-02.zim.part").exists(), "old part cleared");
        check(&new).unwrap();
        assert!(fs::read_to_string(lib.join("library.xml")).unwrap().contains("2026-09"));
        assert_eq!(r.replaced, vec!["wikipedia_en_all_maxi_2026-09.zim".to_string()]);
        // Nothing newer the second time.
        let mut r2 = Report::default();
        let zims = newest_only(&find_in(&[(d.join("mnt"), 4)]));
        update_files(&mut st, &state, &zims, &[home], "http://127.0.0.1:1", &mut r2);
        assert!(r2.newer.is_empty());
        let _ = fs::remove_dir_all(&d);
    }
}
