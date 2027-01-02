//! Downloads the apps and extras that were picked, once the computer is online.

use crate::catalog::{Job, Queue};
use crate::deploy::{self, State};
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const MAX_ATTEMPTS: u32 = 3;
const FLATHUB: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

pub fn queue_file(l: &Layout) -> PathBuf {
    l.state.join("setup-queue.json")
}
pub fn status_file(l: &Layout) -> PathBuf {
    l.run.join("setup-status.json")
}
/// Held only for the moment the list is read, changed and written, so the
/// background worker and 'discovery apps --add' never undo each other.
fn queue_lock(l: &Layout) -> PathBuf {
    l.run.join("setup-queue.lock")
}

/// Change the list of apps to set up safely. A missing list starts empty; a
/// damaged one is left alone and reported.
pub fn edit_queue<T>(l: &Layout, f: impl FnOnce(&mut Queue) -> Result<T>) -> Result<T> {
    let _lock = util::Lock::take_wait(&queue_lock(l), 30)?;
    let path = queue_file(l);
    let mut q = Queue::read(&path)?.unwrap_or_default();
    let out = f(&mut q)?;
    q.save(&path)?;
    Ok(out)
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    /// "waiting" (offline), "working", "done" or "attention" (something failed).
    pub state: String,
    pub current: String,
    pub done: usize,
    pub total: usize,
    pub failed: Vec<String>,
    /// Big downloads left for a Wi-Fi network that isn't a phone hotspot.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deferred: Vec<String>,
    /// How far the current download is, in words ("1.2 GB of 4.1 GB").
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

/// The name Status.current carries while the small apps download together.
pub const SMALL_BATCH: &str = "@small";

/// Where the worker's status goes while one long download reports progress.
static LIVE: std::sync::Mutex<Option<(PathBuf, Status)>> = std::sync::Mutex::new(None);

fn live_status(l: &Layout, s: &Status) {
    if let Ok(mut g) = LIVE.lock() {
        *g = Some((status_file(l), s.clone()));
    }
}

/// Say how far the current download is (written at most every few seconds).
fn report_detail(text: &str) {
    if let Ok(g) = LIVE.lock() {
        if let Some((path, s)) = g.as_ref() {
            let s = Status { detail: text.to_string(), ..s.clone() };
            if let Ok(t) = serde_json::to_string(&s) {
                let _ = util::write_atomic(path, t.as_bytes(), 0o644);
            }
        }
    }
}

impl Status {
    pub fn of(q: &Queue, state: &str, current: &str) -> Status {
        Status {
            state: state.into(),
            current: current.into(),
            done: q.jobs.iter().filter(|j| j.done).count(),
            total: q.jobs.len(),
            failed: q.jobs.iter().filter(|j| !j.done && j.attempts >= MAX_ATTEMPTS).map(|j| j.name.clone()).collect(),
            deferred: Vec::new(),
            detail: String::new(),
        }
    }
    pub fn load(l: &Layout) -> Option<Status> {
        serde_json::from_str(&std::fs::read_to_string(status_file(l)).ok()?).ok()
    }
    fn save(&self, l: &Layout) {
        if Status::load(l).as_ref() == Some(self) {
            return; // nothing new to say
        }
        if let Ok(text) = serde_json::to_string(self) {
            let _ = util::write_atomic(&status_file(l), text.as_bytes(), 0o644);
        }
    }
}

/// Sites the downloads come from. Being online means reaching any one of
/// them (until 5.62 only the first counted, so a day when Flathub was down
/// or blocked left every download waiting, the system's own included).
const ONLINE_PROBES: [&str; 3] = [FLATHUB, "https://geo.mirror.pkgbuild.com/lastsync", "https://github.com/robots.txt"];

/// NetworkManager's own verdict, when it says the network wants a sign-in
/// page first (a hotel or guest Wi-Fi) or reaches nothing.
pub fn behind_sign_in_page(nmcli_connectivity: &str) -> bool {
    matches!(nmcli_connectivity.trim(), "portal" | "none")
}

pub fn online() -> bool {
    // A Wi-Fi that shows a sign-in page answers every address with that
    // page: downloads would start and fail in odd ways, using up tries.
    if util::have("nmcli") && util::run(&["nmcli", "-t", "networking", "connectivity"]).map(|o| o.code == 0 && behind_sign_in_page(&o.out)).unwrap_or(false) {
        return false;
    }
    ONLINE_PROBES.iter().any(|u| util::run(&["curl", "-fsS", "--max-time", "12", "-o", "/dev/null", u]).map(|o| o.code == 0).unwrap_or(false))
}

/// True when the system-wide Flathub source is set up and switched on, so
/// the COSMIC Store lists its apps.
pub fn has_flathub() -> bool {
    util::run(&["flatpak", "remotes", "--system", "--columns=name,options"])
        .map(|o| o.out.lines().any(|l| l.split_whitespace().next() == Some("flathub") && !l.contains("disabled")))
        .unwrap_or(false)
}

/// Flathub's address and key as the flatpak package brings them.
const FLATHUB_HERE: &str = "/usr/share/flatpak/remotes.d/flathub.flatpakrepo";

/// Make Flathub ready in the COSMIC Store: add it when missing, switch it
/// back on when it was switched off. Ok(false) when that needs the internet
/// and there is none; it is tried again later.
pub fn ensure_flathub() -> Result<bool> {
    if has_flathub() {
        return Ok(true);
    }
    let listed = util::run(&["flatpak", "remotes", "--system", "--columns=name"]).map(|o| o.out.lines().any(|l| l.trim() == "flathub")).unwrap_or(false);
    if listed {
        step(&["flatpak", "remote-modify", "--system", "--enable", "flathub"])?;
        return Ok(true);
    }
    if Path::new(FLATHUB_HERE).is_file() && step(&["flatpak", "remote-add", "--system", "--if-not-exists", "flathub", FLATHUB_HERE]).is_ok() && has_flathub() {
        return Ok(true);
    }
    if !online() {
        return Ok(false);
    }
    step(&["flatpak", "remote-add", "--system", "--if-not-exists", "flathub", FLATHUB])?;
    Ok(has_flathub())
}

/// Run a step that must succeed. Package changes take turns and wait for
/// any other pacman (see pkg.rs).
fn step(argv: &[&str]) -> Result<()> {
    if argv.first() == Some(&"pacman") {
        return crate::pkg::run_ok(argv).map(|_| ());
    }
    util::run_ok(argv).map(|_| ())
}

/// Errors a second go a moment later usually gets past: the server's name
/// could not be looked up for a moment (a phone hotspot), or a package file
/// arrived damaged (pacman has thrown it away and fetches it again).
fn worth_another_go(raw: &str) -> bool {
    let l = raw.to_lowercase();
    is_offline_error(raw) || l.contains("invalid or corrupted package") || l.contains("failed to commit transaction (invalid or corrupted")
}

/// Install system packages, going again twice after a short pause when the
/// connection hiccuped (5.62). What one go downloaded is kept, so each go
/// has less left to fetch. On a 5.55 desktop behind a phone hotspot one
/// failed name look-up ended the install of Steam until the next try, ten
/// minutes later.
fn pacman_patiently(argv: &[&str]) -> Result<()> {
    let mut last = step(argv);
    for pause in [20, 40] {
        match &last {
            Err(e) if worth_another_go(&e.0) && !crate::pkg::is_lock_error(&e.0) => {
                util::log(&format!("  the connection hiccuped; going again in {pause} s"));
                std::thread::sleep(std::time::Duration::from_secs(if std::env::var_os("DISCOVERY_TEST_NO_PAUSE").is_some() { 0 } else { pause }));
                last = step(argv);
            }
            _ => break,
        }
    }
    last
}

fn ensure_group(group: &str, user: &str) -> Result<()> {
    if util::run(&["getent", "group", group])?.code != 0 {
        step(&["groupadd", "-r", group])?;
    }
    step(&["usermod", "-aG", group, user])
}

/// Game Mode asks the processor for full speed and puts the game first. Arch's
/// lets only members of its group do that, and before 5.187 nobody was put
/// into it: Game Mode said it was on and changed next to nothing. For
/// computers that were set up before; new ones have it from the catalog.
fn game_mode_rights(l: &Layout) -> Result<()> {
    let user = Queue::read(&queue_file(l))?.map(|q| q.user).unwrap_or_default();
    let members = util::run(&["getent", "group", "gamemode"])?;
    if user.is_empty() || !util::have("gamemoded") || members.code != 0 || in_group(&members.out, &user) {
        return Ok(());
    }
    step(&["usermod", "-aG", "gamemode", &user])
}

/// "gamemode:x:969:al,sam": is the person one of them?
fn in_group(line: &str, user: &str) -> bool {
    line.trim().rsplit(':').next().is_some_and(|m| m.split(',').any(|u| u == user))
}

/// The home folder of an account, from the account list.
fn home_of(user: &str) -> Result<PathBuf> {
    let o = util::run(&["getent", "passwd", user])?;
    match o.out.trim().split(':').nth(5) {
        Some(h) if o.code == 0 && h.starts_with('/') => Ok(PathBuf::from(h)),
        _ => Err(format!("the account '{user}' was not found").into()),
    }
}

/// Where Kiwix's offline copies are kept, in the person's home folder.
const KIWIX_DIR: &str = "Kiwix";
const KIWIX_SITE: &str = "https://download.kiwix.org/zim";

/// The newest file in a Kiwix download listing for `prefix`, such as
/// wikipedia_en_top_maxi_2026-10.zim. Names are only ever prefix_YYYY-MM.zim.
pub fn latest_zim(listing: &str, prefix: &str) -> Option<String> {
    listing.split("href=\"").skip(1).filter_map(|r| r.split('"').next()).filter(|n| zim_of(n, prefix)).max().map(str::to_string)
}

/// True for PREFIX_YYYY-MM.zim: one month's file of the offline copy `prefix`,
/// and never of another copy whose name only starts the same way.
fn zim_of(name: &str, prefix: &str) -> bool {
    let Some(rest) = name.strip_prefix(prefix).and_then(|r| r.strip_prefix('_')).and_then(|r| r.strip_suffix(".zim")) else { return false };
    let b = rest.as_bytes();
    b.len() == 7 && b[4] == b'-' && b.iter().enumerate().all(|(i, c)| i == 4 || c.is_ascii_digit())
}

/// An unfinished download (….zim.part) of the offline copy `prefix`.
fn zim_part_of(name: &str, prefix: &str) -> bool {
    name.strip_suffix(".part").is_some_and(|zim| zim_of(zim, prefix))
}

/// The file to fetch for the offline copy `prefix`: a month that is already
/// part-way here (`here` holds the folder's file names and sizes) and still
/// offered, so its progress is kept when a newer month comes out meanwhile;
/// otherwise the newest.
fn zim_to_fetch(listing: &str, prefix: &str, here: &[(String, u64)]) -> Option<String> {
    let offered = |zim: &str| listing.contains(&format!("href=\"{zim}\""));
    here.iter()
        .filter(|(name, size)| *size >= DOWNLOAD_PROGRESS && zim_part_of(name, prefix))
        .filter_map(|(name, _)| name.strip_suffix(".part"))
        .filter(|zim| offered(zim))
        .max()
        .map(str::to_string)
        .or_else(|| latest_zim(listing, prefix))
}

/// Give a finished download its real name, once it is safely on the drive: a
/// power cut straight afterwards must not leave a short or empty file under
/// the finished name, which would count as done from then on.
pub(crate) fn finish_download(part: &Path, done: &Path) -> Result<()> {
    std::fs::File::open(part)?.sync_all()?;
    std::fs::rename(part, done)?;
    if let Some(dir) = done.parent() {
        util::sync_dir(dir);
    }
    Ok(())
}

/// How an error ends when a big download stopped part-way but got further:
/// it carries on from there next time, and that is not one of the job's tries.
pub const CARRIES_ON: &str = "the rest downloads by itself";

/// A stopped download counts as having got further when it grew by this much.
const DOWNLOAD_PROGRESS: u64 = 1 << 20;

/// What to say when an offline copy's download stopped: how much is here when
/// it got further, so that it is carried on with and not counted as a failed
/// try, else why it failed.
fn download_stopped(file: &str, before: u64, now: u64, code: i32, said: &str) -> String {
    if now >= before.saturating_add(DOWNLOAD_PROGRESS) {
        return format!("{file}: {} so far; {CARRIES_ON}", util::human_size(now));
    }
    format!("{file} could not be downloaded: 'curl' failed (exit {code}): {said}")
}

/// The person's user and group numbers.
fn ids_of(user: &str) -> Result<(u32, u32)> {
    let o = util::run(&["getent", "passwd", user])?;
    let f: Vec<&str> = o.out.trim().split(':').collect();
    match (f.get(2).and_then(|x| x.parse().ok()), f.get(3).and_then(|x| x.parse().ok())) {
        (Some(u), Some(g)) if o.code == 0 => Ok((u, g)),
        _ => Err(format!("the account '{user}' was not found").into()),
    }
}

/// Work in the person's home folder with their rights (5.84; until then it
/// was done as root and handed over afterwards with chown, which a link the
/// person left on the way could turn on a system file). What is made
/// belongs to them by itself.
fn as_person<T>(user: &str, f: impl FnOnce() -> Result<T>) -> Result<T> {
    let (uid, gid) = ids_of(user)?;
    let _as = util::AsUser::enter(uid, gid)?;
    f()
}

fn kiwix_folder(q: &Queue) -> Result<PathBuf> {
    let dir = home_of(&q.user)?.join(KIWIX_DIR);
    as_person(&q.user, || Ok(std::fs::create_dir_all(&dir)?))?;
    // The Kiwix app may open the files kept there.
    let _ = util::run(&["flatpak", "override", "--system", "--filesystem=~/Kiwix", "org.kiwix.desktop"]);
    Ok(dir)
}

/// Download the newest offline copy named by "DIRECTORY/PREFIX".
fn zim(what: &str, q: &Queue) -> Result<()> {
    let Some((dir, prefix)) = what.split_once('/') else { return Err(format!("odd offline copy name '{what}'").into()) };
    let folder = kiwix_folder(q)?;
    let (uid, gid) = ids_of(&q.user)?;
    let as_owner = || util::AsUser::enter(uid, gid);
    let _as = as_owner()?;
    let have = std::fs::read_dir(&folder)
        .map(|rd| rd.filter_map(|e| e.ok()).any(|e| latest_zim(&format!("href=\"{}\"", e.file_name().to_string_lossy()), prefix).is_some()))
        .unwrap_or(false);
    if have {
        return Ok(());
    }
    drop(_as);
    let listing = util::run_ok(&["curl", "-fsSL", "--max-time", "60", &format!("{KIWIX_SITE}/{dir}/")]).ctx("the list of offline copies could not be read")?;
    let _as = as_owner()?;
    let here: Vec<(String, u64)> = std::fs::read_dir(&folder)
        .map(|rd| rd.flatten().map(|e| (e.file_name().to_string_lossy().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0))).collect())
        .unwrap_or_default();
    let Some(file) = zim_to_fetch(&listing, prefix, &here) else { return Err(format!("no offline copy called {prefix} is offered right now").into()) };
    let part = folder.join(format!("{file}.part"));
    let url = format!("{KIWIX_SITE}/{dir}/{file}");
    // Unfinished downloads of any other month's copy are no longer needed.
    if let Ok(rd) = std::fs::read_dir(&folder) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if zim_part_of(&name, prefix) && e.path() != part {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let part_size = || -> u64 {
        let Ok(_as) = as_owner() else { return 0 };
        std::fs::symlink_metadata(&part).map(|m| if m.is_file() { m.len() } else { 0 }).unwrap_or(0)
    };
    drop(_as);
    // Some copies are over 100 GB: never fill the drive (updates need room too).
    if let Some(size) = remote_size(&url) {
        let have_part = part_size();
        let free = util::free_bytes(&folder).unwrap_or(u64::MAX);
        let need = size.saturating_sub(have_part) + ZIM_KEEP_FREE;
        if free < need {
            return Err(format!(
                "{file} needs {} free and the drive has {}; free some room and it is tried again",
                util::human_size(need),
                util::human_size(free)
            )
            .into());
        }
    }
    // -C - carries on where an earlier try stopped, so big copies are never started over.
    // A download that stalls for five minutes stops and is taken up again from
    // where it was. (Until 5.50 curl's own --retry did that, which throws away
    // everything the run had fetched: hours of a big copy on a slow line.)
    let total = remote_size(&url);
    let done = folder.join(&file);
    // All of it is here already (stopped just before it was given its name).
    let whole = total.is_some_and(|t| t > 0 && part_size() == t);
    if !whole {
        let before = part_size();
        let (mut said, mut hotspot) = (String::new(), false);
        // curl writes as the person too, so a link can't lead it anywhere of root's.
        let argv = util::as_user_argv(uid, gid, &["curl", "-fsSL", "--connect-timeout", "30", "--speed-limit", "1024", "--speed-time", "300", "--max-time", "1800", "-C", "-", "-o", util::path_str(&part), &url]);
        let argv: Vec<&str> = argv.iter().map(|s| s.as_str()).collect();
        let code = util::download_carrying_on(&part, 20, false, || {
            // Each go is at most half an hour, so a phone hotspot that takes
            // over from Wi-Fi part-way is noticed, as in library.rs.
            if crate::policy::on_metered_connection() && !crate::policy::hotspot_updates(Path::new("/")) {
                hotspot = true;
                return Ok(22); // stop here, and keep what there is
            }
            let (code, err) = download_watched(&argv, &part, total)?;
            said = err;
            Ok(util::curl_code(code, &said))
        })?;
        if hotspot {
            return Err(format!("{file} waits for ordinary Wi-Fi; {CARRIES_ON}").into());
        }
        if code != 0 {
            return Err(download_stopped(&file, before, part_size(), code, &said).into());
        }
    }
    let _as = as_owner()?;
    if !std::fs::symlink_metadata(&part).map(|m| m.is_file()).unwrap_or(false) {
        return Err(format!("{} is not a plain file; left as it is", part.display()).into());
    }
    finish_download(&part, &done)?;
    Ok(())
}

/// Run a download, telling Ground Control how far along the file is every
/// few seconds (5.44), so a big download never looks stuck.
pub(crate) fn download_watched(argv: &[&str], file: &Path, total: Option<u64>) -> Result<(i32, String)> {
    use std::process::{Command, Stdio};
    util::log(&format!("run (watched): {}", argv.join(" ")));
    let mut c = Command::new(argv[0]);
    util::plain_words(&mut c);
    let mut child = c.args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().ctx(format!("could not start '{}'", argv[0]))?;
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        let have = std::fs::metadata(file).map(|m| m.len()).unwrap_or(0);
        report_detail(&match total {
            Some(t) if t > 0 => format!("{} of {}", util::human_size(have.min(t)), util::human_size(t)),
            _ => format!("{} so far", util::human_size(have)),
        });
        std::thread::sleep(std::time::Duration::from_secs(3));
    };
    report_detail("");
    if status.success() {
        return Ok((0, String::new()));
    }
    let err = child.stderr.take().map(util::all_of).unwrap_or_default();
    Ok((status.code().unwrap_or(-1), err.trim().lines().last().unwrap_or("").to_string()))
}

/// One file from the web. A connection that drops carries on from where it
/// stopped instead of failing the whole app (5.50); a stalled one is dropped
/// after two minutes and taken up again the same way.
pub(crate) fn fetch_file(url: &str, dest: &Path) -> Result<()> {
    let mut said = String::new();
    let code = util::download_carrying_on(dest, 5, true, || {
        let o = util::run(&["curl", "-fsSL", "-C", "-", "--connect-timeout", "30", "--speed-limit", "1024", "--speed-time", "120", "-o", util::path_str(dest), url])?;
        said = o.err.trim().lines().last().unwrap_or("").to_string();
        Ok(util::curl_code(o.code, &said))
    })?;
    if code != 0 {
        return Err(format!("'curl' failed (exit {code}): {said}").into());
    }
    Ok(())
}

/// Room left free after an offline copy is downloaded.
const ZIM_KEEP_FREE: u64 = 20 << 30;

/// The size of a file on a web server, if it says.
pub(crate) fn remote_size(url: &str) -> Option<u64> {
    let head = util::run(&["curl", "-fsSIL", "--max-time", "60", url]).ok()?;
    head.out
        .lines()
        .filter_map(|l| l.split_once(':'))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
        .filter_map(|(_, v)| v.trim().parse().ok())
        .next_back()
}

/// Claude Code, installed for the person the way Anthropic recommends: in
/// their own account, where it keeps itself up to date.
fn claude_code(q: &Queue) -> Result<()> {
    let home = home_of(&q.user)?;
    if !home.join(".local/bin/claude").exists() {
        // pipefail: offline, curl fails and the empty script must not count as done.
        step(&[
            "runuser",
            "-l",
            &q.user,
            "-c",
            // The lock is shared with AI helpers' Open (open-assistant), which
            // installs it too when it is missing: one install at a time.
            "set -o pipefail; s=\"${XDG_STATE_HOME:-$HOME/.local/state}/discovery\"; mkdir -p \"$s\"; exec 9>\"$s/claude-code.lock\"; flock 9; [ -x \"$HOME/.local/bin/claude\" ] || curl -fsSL --connect-timeout 30 --speed-limit 1024 --speed-time 120 https://claude.ai/install.sh | bash",
        ])
        .ctx("Claude Code could not be installed")?;
        if !home.join(".local/bin/claude").exists() {
            return Err("Claude Code's installer finished but claude was not found; it is tried again later".into());
        }
    }
    // Make sure terminals find it (Discovery's own terminal settings do this
    // too since build 5.5). Only ever added to, never rewritten.
    let rc = home.join(".bashrc");
    let user = q.user.clone();
    as_person(&user, || claude_path_line(&rc))
}

/// Make sure terminals find Claude Code: one line added to .bashrc, as the person.
fn claude_path_line(rc: &Path) -> Result<()> {
    let text = match std::fs::read(rc) {
        Ok(b) => String::from_utf8_lossy(&b).to_string(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(_) => return Ok(()),
    };
    if !text.contains(".local/bin") {
        use std::io::Write;
        let line = "\n# Added by DiscoveryOS for Claude Code\ncase \":$PATH:\" in *\":$HOME/.local/bin:\"*) ;; *) export PATH=\"$HOME/.local/bin:$PATH\" ;; esac\n";
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(rc)?;
        f.write_all(line.as_bytes())?;
    }
    Ok(())
}

/// Where the Dictation extra keeps Handy (outside the system versions, like Local AI).
pub const HANDY_DIR: &str = crate::handy::DIR;

/// Handy shows its coloured tray pictures on Linux, while every other panel icon
/// is white. It ships white ones too (tray_*.png beside them in its resources
/// folder), so those are copied over the coloured ones. The folder is found by
/// looking, since its place inside the AppImage can change between releases.
fn white_tray_icons(dir: &Path, depth: u32) {
    const SWAP: [(&str, &str); 4] = [
        ("tray_idle.png", "handy.png"),
        ("tray_recording.png", "recording.png"),
        ("tray_transcribing.png", "transcribing.png"),
        ("tray_idle_warning.png", "handy_warning.png"),
    ];
    // Real files only, never links: this runs as the administrator on a
    // download, and copying onto a link would write wherever it points.
    let plain = |name: &str| std::fs::symlink_metadata(dir.join(name)).map(|m| m.is_file()).unwrap_or(false);
    if plain("tray_idle.png") && plain("handy.png") {
        for (white, coloured) in SWAP {
            if plain(white) && plain(coloured) {
                let _ = std::fs::copy(dir.join(white), dir.join(coloured));
            }
        }
    }
    if depth >= 6 {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                white_tray_icons(&e.path(), depth + 1);
            }
        }
    }
}

#[cfg(test)]
mod handy_tray_tests {
    #[test]
    fn white_tray_pictures_replace_the_coloured_ones() {
        let t = std::env::temp_dir().join(format!("handy-tray-{}", std::process::id()));
        let r = t.join("usr/lib/Handy/resources");
        std::fs::create_dir_all(&r).unwrap();
        for (n, c) in [("handy.png", "pink"), ("recording.png", "red"), ("tray_idle.png", "white"), ("tray_recording.png", "white-rec")] {
            std::fs::write(r.join(n), c).unwrap();
        }
        super::white_tray_icons(&t, 0);
        assert_eq!(std::fs::read_to_string(r.join("handy.png")).unwrap(), "white");
        assert_eq!(std::fs::read_to_string(r.join("recording.png")).unwrap(), "white-rec");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn a_link_in_the_download_is_never_written_through() {
        let t = std::env::temp_dir().join(format!("handy-tray-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let r = t.join("app/resources");
        std::fs::create_dir_all(&r).unwrap();
        // A file elsewhere on the computer, and a "coloured picture" that is a link to it.
        std::fs::write(t.join("precious"), "keep me").unwrap();
        std::fs::write(r.join("tray_idle.png"), "white").unwrap();
        std::os::unix::fs::symlink(t.join("precious"), r.join("handy.png")).unwrap();
        super::white_tray_icons(&t.join("app"), 0);
        assert_eq!(std::fs::read_to_string(t.join("precious")).unwrap(), "keep me");
        let _ = std::fs::remove_dir_all(&t);
    }
}

/// The Dictation extra: Handy (github.com/cjpais/Handy), local speech to text.
/// Its AppImage is unpacked (no FUSE needed), `handy` and `discovery dictate`
/// start it, it starts hidden at sign-in, and Super + H toggles listening.
/// It pastes with ydotool (see discovery-ydotoold.service). It comes with a
/// speech model and its settings made, so nothing is left to do (5.135).
fn handy(q: &Queue) -> Result<()> {
    crate::handy::install_app(false)?;
    dictation_ready(&q.user)
}

/// `sudo discovery dictate setup`, and the daily app updates (`quiet`: only
/// a newer Handy, for a computer that has one).
pub fn dictation_again(user: &str, quiet: bool) -> Result<bool> {
    if quiet {
        if !Path::new(crate::dictate::HANDY).exists() {
            return Ok(false);
        }
        let new = crate::handy::install_app(true)?;
        white_tray_icons(&Path::new(HANDY_DIR).join("app"), 0);
        return Ok(new);
    }
    if !util::have("ydotoold") {
        crate::pkg::run_ok(&["pacman", "-S", "--needed", "--noconfirm", "ydotool"]).ctx("ydotool, which types the words, could not be installed")?;
    }
    crate::handy::install_app(true)?;
    dictation_ready(user)?;
    Ok(true)
}

/// Everything around the app: its launcher, start at sign-in, the paste
/// keys, the shortcut, the speech model and the person's settings.
fn dictation_ready(user: &str) -> Result<()> {
    let app = Path::new(HANDY_DIR).join("app");
    white_tray_icons(&app, 0);
    let wrapper = "#!/bin/sh\n# DiscoveryOS: the Dictation extra (Handy).\nexec /var/lib/discovery-handy/app/AppRun \"$@\"\n";
    util::write_atomic(Path::new("/usr/local/bin/handy"), wrapper.as_bytes(), 0o755)?;
    // Its picture comes with Discovery (the icon theme and hicolor), so it shows
    // with either icon choice.
    let icon_name = "org.discoveryos.Handy";
    let entry = format!("[Desktop Entry]\nType=Application\nName=Handy\nGenericName=Dictation\nComment=Speak and your words are typed, worked out on this computer. Super + H starts and stops it\nExec=handy --no-tray\nIcon={icon_name}\nCategories=Utility;Accessibility;\nKeywords=dictation;speech;voice;whisper;\n");
    util::write_atomic(Path::new("/usr/local/share/applications/org.discoveryos.Handy.desktop"), entry.as_bytes(), 0o644)?;
    // Waiting in the background from sign-in, so the first Super + H is quick.
    // No window and no tray icon (5.68): dictation should just work, unseen.
    let auto = format!("[Desktop Entry]\nType=Application\nName=Handy (dictation)\nExec=handy --start-hidden --no-tray\nIcon={icon_name}\nNoDisplay=true\n");
    util::write_atomic(Path::new("/etc/xdg/autostart/org.discoveryos.Handy.desktop"), auto.as_bytes(), 0o644)?;
    // Handy pastes by pressing the paste keys. wtype can't do that on COSMIC
    // (5.23: words were heard but never typed), so ydotool presses them through
    // the kernel's uinput device, with its helper running for whoever signs in.
    allow_uinput()?;
    let _ = util::run(&["systemctl", "--global", "enable", "discovery-ydotoold.service"]);
    // Handy tries wtype before ydotool, so the 5.10 to 5.22 copy goes.
    if util::run(&["pacman", "-Q", "wtype"]).map(|o| o.code == 0).unwrap_or(false) {
        let _ = crate::pkg::run(&["pacman", "-R", "--noconfirm", "wtype"]);
    }
    if !user.is_empty() {
        let home = home_of(user)?;
        as_person(user, || dictation_shortcut(&home))?;
    }
    // Last, being the big one: everything above already works for someone who
    // picks a model by hand while this waits for a better connection.
    let (m, lang) = crate::handy::this_computers_model();
    let model = crate::handy::fetch_model(Path::new(HANDY_DIR), m)?;
    if !user.is_empty() {
        let home = home_of(user)?;
        let version = crate::handy::installed(Path::new(HANDY_DIR)).unwrap_or_default();
        as_person(user, || {
            if crate::handy::prepare_person(&home, &model, m, &lang, &version)? {
                crate::mouse::offer_hold_to_talk(&home)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Let the person at the computer use the kernel's "uinput" device (pressing
/// keys for Solaar's button rules and Dictation), and load it at start.
fn allow_uinput() -> Result<()> {
    util::write_atomic(Path::new("/etc/modules-load.d/uinput.conf"), b"uinput\n", 0o644)?;
    util::write_atomic(
        Path::new("/etc/udev/rules.d/43-uinput.rules"),
        b"KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", OPTIONS+=\"static_node=uinput\"\n",
        0o644,
    )?;
    let _ = util::run(&["udevadm", "control", "--reload-rules"]);
    let _ = util::run(&["modprobe", "uinput"]);
    let _ = util::run(&["udevadm", "trigger", "--name-match=uinput"]);
    Ok(())
}

/// Local AI's app entry (5.83): DiscoveryOS's own chat app.
pub const LOCAL_AI_ENTRY: &str = "[Desktop Entry]\nType=Application\nName=Local AI\nGenericName=AI chat\nComment=Chat with AI models that run on this computer\nExec=local-ai %F\nIcon=org.discoveryos.LocalAI\nStartupWMClass=org.discoveryos.LocalAI\nCategories=Utility;\nKeywords=AI;chat;Ollama;assistant;LLM;\nMimeType=image/png;image/jpeg;image/webp;image/gif;image/bmp;application/pdf;text/plain;text/markdown;text/csv;application/json;\n";

/// Add a keyboard shortcut to the person's own COSMIC shortcuts, unless one
/// already runs `command`. `mods` like ["Super", "Shift"].
pub fn add_shortcut(home: &Path, mods: &[&str], key: &str, command: &str) -> Result<()> {
    let p = home.join(".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom");
    let old = util::read_opt(&p).unwrap_or_default();
    if old.contains(&format!("Spawn(\"{command}\")")) {
        return Ok(());
    }
    let m: String = mods.iter().map(|x| format!("            {x},\n")).collect();
    let entry = format!("    (\n        modifiers: [\n{m}        ],\n        key: \"{key}\",\n    ): Spawn(\"{command}\"),\n");
    let t = old.trim();
    let new = if t.is_empty() || t == "{}" {
        format!("{{\n{entry}}}\n")
    } else if let Some(body) = t.strip_suffix('}') {
        let body = body.trim_end();
        let comma = if body.ends_with(',') || body.ends_with('{') { "" } else { "," };
        format!("{body}{comma}\n{entry}}}\n")
    } else {
        return Err("the keyboard shortcuts file could not be read".into());
    };
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(&p, new.as_bytes(), 0o644)?;
    Ok(())
}

/// Do the person's own COSMIC shortcuts already use these keys for something?
pub fn shortcut_taken(home: &Path, mods: &[&str], key: &str) -> bool {
    let p = home.join(".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom");
    let all = util::read_opt(&p).unwrap_or_default();
    all.split("modifiers:").skip(1).any(|e| {
        let e = e.split("):").next().unwrap_or("");
        let Some((m, rest)) = e.split_once(']') else { return false };
        let mut have: Vec<&str> = m.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let mut want = mods.to_vec();
        have.sort_unstable();
        want.sort_unstable();
        let k = rest.split_once("key:").and_then(|(_, k)| k.split('"').nth(1)).unwrap_or("");
        have == want && k.eq_ignore_ascii_case(key)
    })
}

/// Super + H runs `discovery dictate`, added to the person's own COSMIC
/// shortcuts (theirs win over COSMIC's built-in ones, which use Super + H to
/// move focus left; Super + Left still does that).
pub fn dictation_shortcut(home: &Path) -> Result<()> {
    let p = home.join(".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom");
    let old = util::read_opt(&p).unwrap_or_default();
    if old.contains("discovery dictate") {
        return Ok(());
    }
    let entry = "    (\n        modifiers: [\n            Super,\n        ],\n        key: \"h\",\n    ): Spawn(\"discovery dictate\"),\n";
    let t = old.trim();
    let new = if t.is_empty() || t == "{}" {
        format!("{{\n{entry}}}\n")
    } else if let Some(body) = t.strip_suffix('}') {
        let body = body.trim_end();
        let comma = if body.ends_with(',') || body.ends_with('{') { "" } else { "," };
        format!("{body}{comma}\n{entry}}}\n")
    } else {
        return Err("the keyboard shortcuts file could not be read, so Super + H was not added (add it in Settings, Keyboard: discovery dictate)".into());
    };
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(&p, new.as_bytes(), 0o644)?;
    Ok(())
}

/// Accessibility choices from the installer. Each writes the person's own
/// COSMIC setting (never a locked system-wide one), so COSMIC Settings ›
/// Accessibility shows it and can turn it back.
fn accessibility(what: &str, q: &Queue) -> Result<()> {
    if q.user.is_empty() {
        return Ok(());
    }
    let home = home_of(&q.user)?;
    let cosmic = |id: &str, key: &str, value: &str| -> Result<()> {
        as_person(&q.user, || {
            let dir = home.join(".config/cosmic").join(id).join("v1");
            std::fs::create_dir_all(&dir)?;
            util::write_atomic(&dir.join(key), value.as_bytes(), 0o644)
        })
    };
    match what {
        // Orca from sign-in on. Taking the file away (or Orca's own setting) stops it.
        "reader" => {
            let dir = home.join(".config/autostart");
            let entry = "[Desktop Entry]\nType=Application\nName=Screen reader\nComment=Orca, started at sign-in (chosen when installing DiscoveryOS)\nExec=orca --replace\nNoDisplay=true\nX-GNOME-AutoRestart=true\n";
            as_person(&q.user, || {
                std::fs::create_dir_all(&dir)?;
                util::write_atomic(&dir.join("discovery-screen-reader.desktop"), entry.as_bytes(), 0o644)
            })
        }
        // COSMIC's magnifier, on from sign-in; the rest as COSMIC has it.
        "zoom" => cosmic(
            "com.system76.CosmicComp",
            "accessibility_zoom",
            "(\n    start_on_login: true,\n    show_overlay: true,\n    increment: 50,\n    view_moves: Continuously,\n    enable_mouse_zoom_shortcuts: true,\n)",
        ),
        "spacious" => cosmic("com.system76.CosmicTk", "interface_density", "Spacious"),
        "mono" => cosmic("com.system76.CosmicSettingsDaemon", "mono_sound", "true"),
        other => Err(format!("unknown accessibility choice '{other}'").into()),
    }
}

/// Android apps from F-Droid's own site, waiting to be put into Android the
/// first time it runs (android-pending does that at sign-in; installing needs
/// a running Android, which only the person's desktop session has).
pub const ANDROID_PENDING: &str = "/var/lib/discovery/android-apps";

fn android_app(id: &str) -> Result<()> {
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_') {
        return Err(format!("'{id}' is not an Android app name").into());
    }
    let dir = Path::new(ANDROID_PENDING);
    std::fs::create_dir_all(dir)?;
    let apk = dir.join(format!("{id}.apk"));
    // Only the download is skipped when the file is already here: a run that
    // stopped right after it must still leave the sign-in step below in place.
    if !apk.exists() {
        // The version F-Droid suggests, then that file from its repository.
        let o = util::run(&["curl", "-fsSL", "--connect-timeout", "30", "--max-time", "60", &format!("https://f-droid.org/api/v1/packages/{id}")])?;
        if o.code != 0 {
            return Err(format!("could not reach F-Droid for {id}; it is tried again later").into());
        }
        let v: serde_json::Value = serde_json::from_str(&o.out).map_err(|_| util::Error(format!("F-Droid's answer about {id} could not be read")))?;
        let code = v["suggestedVersionCode"].as_u64().or_else(|| v["packages"][0]["versionCode"].as_u64()).ok_or_else(|| util::Error(format!("F-Droid has no version of {id}")))?;
        let part = dir.join(format!("{id}.apk.part"));
        // A part left by an earlier try may be of an older version: never carried on from.
        let _ = std::fs::remove_file(&part);
        fetch_file(&format!("https://f-droid.org/repo/{id}_{code}.apk"), &part).ctx("an Android app store could not be downloaded")?;
        finish_download(&part, &apk)?;
    }
    util::run_ok(&["chmod", "-R", "a+rX", ANDROID_PENDING])?;
    // At sign-in, wait for Android to be opened and put the app in.
    let auto = "[Desktop Entry]\nType=Application\nName=Android app stores\nComment=Puts the app stores picked when installing into Android the first time it runs\nExec=/usr/lib/discovery/bin/android-pending\nNoDisplay=true\n";
    util::write_atomic(Path::new("/etc/xdg/autostart/org.discoveryos.AndroidApps.desktop"), auto.as_bytes(), 0o644)?;
    kick_android_pending();
    Ok(())
}

/// microG in Android, by waydroid_script (vendored in /usr/lib/discovery/waydroid_script,
/// which checks every download against its own pinned checksums).
const WAYDROID_SCRIPT: &str = "/usr/lib/discovery/waydroid_script/main.py";

/// The Android version of the Android image ("11" for LineageOS 18.1, "13" for 20).
pub fn waydroid_android_version(base_prop: &str, cfg: &str) -> &'static str {
    for l in base_prop.lines() {
        if let Some(v) = l.strip_prefix("ro.build.version.release=").or_else(|| l.strip_prefix("ro.system.build.version.release=")) {
            return if v.trim().starts_with("13") { "13" } else { "11" };
        }
    }
    if cfg.contains("lineage-20") || cfg.contains("lineage/20") || cfg.contains("waydroid_x86_64/20") {
        return "13";
    }
    "11"
}

fn microg() -> Result<()> {
    let done = Path::new("/var/lib/discovery/microg-added");
    if done.exists() {
        return Ok(());
    }
    let ver = android_version_now();
    // The Minimal bundle (5.26): microG and a hidden stand-in store. The old
    // Standard bundle also put a Google Play Store, Aurora Droid and Aurora
    // Services in the app drawer.
    step(&["env", "XDG_CACHE_HOME=/var/cache/discovery", "USER=root", "DISCOVERY_MICROG_VARIANT=Minimal", "python3", WAYDROID_SCRIPT, "-a", ver, "install", "microg"]).ctx("microG could not be added to Android; it is tried again later")?;
    if let Some(d) = done.parent() {
        std::fs::create_dir_all(d)?;
    }
    util::write_atomic(done, format!("microG (Minimal) added for Android {ver}\n").as_bytes(), 0o644)?;
    Ok(())
}

fn android_version_now() -> &'static str {
    waydroid_android_version(
        &util::read_opt(Path::new("/var/lib/waydroid/waydroid_base.prop")).unwrap_or_default(),
        &util::read_opt(Path::new("/var/lib/waydroid/waydroid.cfg")).unwrap_or_default(),
    )
}

/// Swap the old Standard microG bundle for the Minimal one, which takes the
/// Google Play Store, Aurora Droid and Aurora Services out of the app drawer
/// (`discovery fix android-store`). Android restarts while it runs.
pub fn microg_to_minimal() -> Result<()> {
    let ver = android_version_now();
    swap_microg(|what, bundle| microg_step(ver, what, bundle))?;
    util::write_atomic(Path::new("/var/lib/discovery/microg-added"), format!("microG (Minimal) added for Android {ver}\n").as_bytes(), 0o644)?;
    Ok(())
}

/// The swap's steps in order; `go` carries each one out ("fetch", "remove"
/// or "install", and the bundle's name).
fn swap_microg(mut go: impl FnMut(&str, &str) -> Result<()>) -> Result<()> {
    // The small bundle is on the drive and checked before anything is taken
    // out: offline, the swap stops here and Android is left exactly as it was.
    // (Until now the old bundle went first and was put back afterwards, which
    // needed its old download to still be there.)
    if let Err(e) = go("fetch", "Minimal") {
        util::log(&format!("microG: the small bundle could not be fetched: {e}"));
        return Err("the small microG bundle could not be fetched (is the computer online?), so nothing was changed. Try again later".into());
    }
    go("remove", "Standard").ctx("the old microG bundle could not be taken out")?;
    if let Err(e) = go("install", "Minimal") {
        // Android must not be left with no microG at all: the old bundle goes
        // back in from the download kept when it was first added (no network
        // needed), so apps work as before and the fix is offered again.
        return Err(match go("install", "Standard") {
            Ok(()) => "the small microG bundle could not be put in, so the old one was put back. Try again later".into(),
            Err(_) => util::Error(format!("microG could not be added again (is the computer online?): {e}")),
        });
    }
    Ok(())
}

/// Where waydroid_script unpacks a microG bundle, whichever one it is. It
/// copies everything it finds there into Android, so what an earlier bundle
/// left behind would go in again with the next one.
const MICROG_UNPACK: &str = "/tmp/microg";

/// Download a microG bundle with waydroid_script's own address and checksum,
/// and nothing else: python3 -I -c this SCRIPT_FOLDER BUNDLE. A bundle that is
/// here already and whole is not fetched again. (-I: only the system's own
/// Python modules, never ones lying in the folder this was started from.)
const MICROG_FETCH: &str = "import sys; sys.path.insert(0, sys.argv[1]); from stuff.microg import MicroG; MicroG('11', sys.argv[2]).download()";

fn microg_step(ver: &str, what: &str, bundle: &str) -> Result<()> {
    let variant = format!("DISCOVERY_MICROG_VARIANT={bundle}");
    let mut argv = vec!["env", "XDG_CACHE_HOME=/var/cache/discovery", "USER=root", variant.as_str(), "python3"];
    if what == "fetch" {
        let folder = Path::new(WAYDROID_SCRIPT).parent().map(util::path_str).unwrap_or("/");
        argv.extend_from_slice(&["-I", "-c", MICROG_FETCH, folder, bundle]);
    } else {
        if what == "install" {
            // A second try in the same session found the old bundle's files
            // still unpacked (it had just been put back) and copied the Play
            // Store and Aurora apps in again with the small bundle, while the
            // fix said they were gone and was never offered again.
            let _ = std::fs::remove_dir_all(MICROG_UNPACK);
        }
        argv.extend_from_slice(&[WAYDROID_SCRIPT, "-a", ver, what, "microg"]);
    }
    step(&argv)
}

fn waydroid_script(args: &[&str]) -> Result<()> {
    let mut argv = vec!["env", "XDG_CACHE_HOME=/var/cache/discovery", "USER=root", "python3", WAYDROID_SCRIPT];
    argv.extend_from_slice(args);
    step(&argv)
}

/// Let Android run apps made only for phone (ARM) chips, through the
/// translation layer that suits the processor; `other` picks the other one
/// (some apps work with only one of them). Off takes it out again.
pub fn android_arm(on: bool, other: bool) -> Result<()> {
    let root = Path::new("/");
    if !crate::waydroid::ready(root) {
        return Err("Android isn't set up yet; it is tried again later".into());
    }
    let ver = android_version_now();
    let now = crate::android::arm_layer(root);
    let cpu = util::read_opt(Path::new("/proc/cpuinfo")).unwrap_or_default();
    let mut want = crate::android::arm_layer_for(&cpu);
    if other {
        want = if now.as_deref() == Some("libhoudini") || (now.is_none() && want == "libhoudini") { "libndk" } else { "libhoudini" };
    }
    if on && now.as_deref() == Some(want) {
        return Ok(());
    }
    if let Some(old) = &now {
        waydroid_script(&["-a", ver, "remove", old]).ctx("the translation layer could not be taken out")?;
        let _ = std::fs::remove_file(root.join(crate::android::ARM_DONE));
    }
    if on {
        waydroid_script(&["-a", ver, "install", want]).ctx("the translation layer for phone apps could not be added (is the computer online?)")?;
        util::write_atomic(&root.join(crate::android::ARM_DONE), format!("{want}\n").as_bytes(), 0o644)?;
    }
    Ok(())
}

/// Each Android app in its own window (on), or everything in Android's own
/// full screen (off). Android restarts to take it in.
pub fn android_own_windows(on: bool) -> Result<()> {
    let cfg = Path::new("/var/lib/waydroid/waydroid.cfg");
    let Some(text) = util::read_opt(cfg) else { return Err("Android isn't set up yet".into()) };
    if crate::android::own_windows(&text) == on {
        return Ok(());
    }
    util::write_atomic(cfg, crate::android::with_own_windows(&text, on).as_bytes(), 0o644)?;
    let _ = util::run(&["waydroid", "upgrade", "--offline"]);
    Ok(())
}

/// Run a command in the desktop session of everyone signed in (as them).
pub fn in_each_session(unit: &str, argv: &[&str]) {
    let Ok(o) = util::run(&["loginctl", "list-users", "--no-legend"]) else { return };
    for line in o.out.lines() {
        let mut f = line.split_whitespace();
        let (Some(uid), Some(user)) = (f.next(), f.next()) else { continue };
        if uid.parse::<u32>().map(|u| u < 1000).unwrap_or(true) {
            continue;
        }
        let machine = format!("--machine={user}@.host");
        let unit = format!("--unit={unit}");
        let mut a = vec!["systemd-run", "--user", "--quiet", "--collect", machine.as_str(), unit.as_str()];
        a.extend_from_slice(argv);
        let _ = util::run(&a);
    }
}

/// Stop Android for everyone (their Android session ends; nothing is lost).
pub fn stop_android() {
    in_each_session("discovery-android-stop", &["waydroid", "session", "stop"]);
}

/// Start android-pending now for everyone signed in to a desktop. Setup runs
/// in the background after sign-in, so the copy started at sign-in has
/// usually looked and gone before the app stores finished downloading.
pub fn kick_android_pending() {
    let Ok(o) = util::run(&["loginctl", "list-users", "--no-legend"]) else { return };
    for line in o.out.lines() {
        let mut f = line.split_whitespace();
        let (Some(uid), Some(user)) = (f.next(), f.next()) else { continue };
        if uid.parse::<u32>().map(|u| u < 1000).unwrap_or(true) {
            continue;
        }
        let _ = util::run(&["systemd-run", "--user", "--quiet", "--collect", &format!("--machine={user}@.host"), "--unit=discovery-android-apps", "/usr/lib/discovery/bin/android-pending"]);
    }
}

/// Let other devices reach a service: "ssh" (a firewalld service name) or "8096/tcp".
fn open_firewall(what: &str) -> Result<()> {
    if !util::have("firewall-cmd") {
        return Ok(());
    }
    let flag = if what.contains('/') { format!("--add-port={what}") } else { format!("--add-service={what}") };
    step(&["firewall-cmd", "--permanent", &flag])?;
    let _ = util::run(&["firewall-cmd", "--reload"]);
    Ok(())
}

/// Where AUR apps are built (5.26), one folder per package, removed afterwards.
const AUR_WORK: &str = "/var/cache/discovery-aur";

/// The packages an AUR recipe needs (depends and makedepends from its
/// .SRCINFO), without version limits.
pub fn srcinfo_needs(srcinfo: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for line in srcinfo.lines() {
        let t = line.trim();
        for key in ["depends", "makedepends", "depends_x86_64", "makedepends_x86_64"] {
            if let Some(rest) = t.strip_prefix(key).map(str::trim_start).and_then(|r| r.strip_prefix('=')) {
                let name = rest.trim().split(|c| c == '<' || c == '>' || c == '=' || c == ':').next().unwrap_or("").trim().to_string();
                if !name.is_empty() && !v.contains(&name) {
                    v.push(name);
                }
            }
        }
    }
    v
}

fn installed_packages() -> Vec<String> {
    util::run(&["pacman", "-Qq"]).map(|o| o.out.lines().map(|l| l.trim().to_string()).collect()).unwrap_or_default()
}

/// Read by makepkg for the build account (its HOME is the work folder):
/// a source download that stalls for a minute is dropped, and makepkg's own
/// retries take it up again. Its downloads otherwise have no limit, and one
/// on a silent connection held the build, and every app after it, for ever
/// (5.54). Added to whatever download commands the system's makepkg.conf
/// names, so a newer makepkg keeps its own.
pub const MAKEPKG_STALL_CONF: &str = r#"# DiscoveryOS: drop a source download that stalls for a minute.
for _i in "${!DLAGENTS[@]}"; do
    case "${DLAGENTS[$_i]}" in
        http::*curl\ *|https::*curl\ *|ftp::*curl\ *)
            DLAGENTS[$_i]="${DLAGENTS[$_i]/curl /curl --connect-timeout 30 --speed-limit 1024 --speed-time 60 }" ;;
    esac
done
unset _i
"#;

/// An app from the AUR, built and installed on the system itself (5.26). For
/// apps a box can't hold, such as System76's Keyboard Configurator, which runs
/// a helper with the password. The recipe is built by the account with no
/// rights at all ("nobody"), never as the administrator; only the finished
/// package is installed, with pacman (so 'discovery undo' takes it back). The
/// build tools it needed are removed again afterwards.
pub fn aur_host(pkg: &str) -> Result<()> {
    if !pkg.chars().all(|c| c.is_ascii_alphanumeric() || "-_.+@".contains(c)) || pkg.is_empty() || pkg.starts_with(['-', '.']) {
        return Err(format!("not a package name: {pkg}").into());
    }
    if util::run(&["pacman", "-Q", pkg]).map(|o| o.code == 0).unwrap_or(false) {
        return Ok(());
    }
    let before = installed_packages();
    let work = Path::new(AUR_WORK).join(pkg);
    let r = aur_build(pkg, &work);
    // The build tools that came only for this go again, also when it did not
    // work out (5.135; what the app itself needs stays, since it is no longer
    // unneeded). A list that could not be read names nothing as ours.
    for _ in 0..if before.is_empty() { 0 } else { 3 } {
        let orphans: Vec<String> = util::run(&["pacman", "-Qdtq"]).map(|o| o.out.lines().map(|l| l.trim().to_string()).collect()).unwrap_or_default();
        let ours: Vec<&str> = orphans.iter().filter(|p| !before.contains(p)).map(|s| s.as_str()).collect();
        if ours.is_empty() {
            break;
        }
        let mut argv = vec!["pacman", "-Rns", "--noconfirm"];
        argv.extend(ours);
        let _ = crate::pkg::run(&argv);
    }
    let _ = std::fs::remove_dir_all(&work);
    r
}

fn aur_build(pkg: &str, work: &Path) -> Result<()> {
    let _ = std::fs::remove_dir_all(work);
    std::fs::create_dir_all(work)?;
    util::run_ok(&["chmod", "755", AUR_WORK])?;
    step(&["pacman", "-S", "--needed", "--noconfirm", "--asdeps", "base-devel", "git"]).ctx("the build tools could not be installed")?;
    util::run_ok(&["chown", "nobody:nobody", util::path_str(work)])?;
    let _ = std::fs::write(work.join(".makepkg.conf"), MAKEPKG_STALL_CONF);
    let home = format!("HOME={}", work.display());
    let src = work.join("src");
    let url = format!("https://aur.archlinux.org/{pkg}.git");
    let as_nobody = |dir: &Path, cmd: &[&str]| -> Result<String> {
        // git gives up on a download that stalls for a minute (5.52). It has no
        // limit of its own, and a stalled one held up every app still waiting.
        let mut argv = vec!["runuser", "-u", "nobody", "--", "env", "-C", util::path_str(dir), home.as_str(), "GIT_HTTP_LOW_SPEED_LIMIT=1000", "GIT_HTTP_LOW_SPEED_TIME=60"];
        argv.extend_from_slice(cmd);
        util::run_ok(&argv)
    };
    as_nobody(&work, &["git", "clone", "--depth", "1", &url, "src"]).ctx(format!("{pkg} could not be downloaded from the AUR"))?;
    let needs = srcinfo_needs(&as_nobody(&src, &["makepkg", "--printsrcinfo"]).ctx(format!("{pkg}'s recipe could not be read"))?);
    if !needs.is_empty() {
        let mut argv = vec!["pacman", "-S", "--needed", "--noconfirm", "--asdeps"];
        argv.extend(needs.iter().map(|s| s.as_str()));
        step(&argv).ctx(format!("what {pkg} needs could not be installed"))?;
    }
    let out = work.join("out");
    let pkgdest = format!("PKGDEST={}", out.display());
    let cargo = format!("CARGO_HOME={}", work.join("cargo").display());
    as_nobody(&src, &[pkgdest.as_str(), cargo.as_str(), "makepkg", "--noconfirm", "--nocheck", "--skippgpcheck"]).ctx(format!("{pkg} could not be built"))?;
    let files: Vec<String> = std::fs::read_dir(&out)
        .map(|d| d.flatten().map(|e| e.path().display().to_string()).filter(|p| p.contains(".pkg.tar") && !p.ends_with(".sig") && !p.contains("-debug-")).collect())
        .unwrap_or_default();
    if files.is_empty() {
        return Err(format!("{pkg} was built but no package came out").into());
    }
    let mut argv = vec!["pacman", "-U", "--needed", "--noconfirm"];
    argv.extend(files.iter().map(|s| s.as_str()));
    step(&argv).ctx(format!("{pkg} could not be installed"))?;
    Ok(())
}

/// Jobs for what was on the computer the files came back from (5.153),
/// besides the apps picked in the installer: "back/<store id>".
pub const FROM_BACKUP: &str = "back/";
pub const BACK_PACKAGES: &str = "packages-back";

pub fn jobs_from_backup(p: &crate::bringback::Pick) -> Vec<Job> {
    use crate::catalog::Actions;
    let mut v: Vec<Job> = p.other_apps.iter().map(|(id, name)| Job::new(&format!("{FROM_BACKUP}{id}"), name, Actions { flatpak: vec![id.clone()], ..Default::default() })).collect();
    if !p.packages.is_empty() {
        v.push(Job::new("back/packages", "Your other programs", Actions { run: vec![BACK_PACKAGES.into()], ..Default::default() }));
    }
    v
}

/// Programs added by hand on the earlier computer. Only names the app
/// sources have today; one that does not go in does not hold up the rest.
fn packages_back() -> Result<()> {
    let l = Layout::from_env();
    let Some(want) = crate::bringback::pending(&l).or_else(|| crate::bringback::record(&l)).map(|j| j.pick.packages) else { return Ok(()) };
    pacman_patiently(&["pacman", "-Sy", "--noconfirm"]).ctx("could not refresh the package list")?;
    let known = util::run(&["pacman", "-Slq"])?.out;
    let known: std::collections::HashSet<&str> = known.lines().collect();
    let (go, none): (Vec<&str>, Vec<&str>) = want.iter().map(|s| s.as_str()).partition(|p| known.contains(p));
    if !none.is_empty() {
        util::log(&format!("from the earlier computer, but no longer offered: {}", none.join(", ")));
    }
    if go.is_empty() {
        return Ok(());
    }
    add_each(&go, |names| pacman_patiently(&[&["pacman", "-S", "--needed", "--noconfirm", "--"], names].concat()))
}

/// All of them at once, or one by one when that does not work. One that can't
/// go in is passed over, but only for a reason of its own: offline, or with
/// pacman busy, the whole step is tried again later, or the rest of them
/// would be written off for good.
fn add_each(go: &[&str], mut add: impl FnMut(&[&str]) -> Result<()>) -> Result<()> {
    match add(go) {
        Err(e) if !is_transient(&e.0) => {}
        r => return r,
    }
    let mut later = None;
    let mut in_a_row = 0;
    for p in go {
        match add(&[p]) {
            Err(e) if is_transient(&e.0) => {
                in_a_row += 1;
                later = Some(e);
                if in_a_row == 3 {
                    break;
                }
            }
            Err(e) => util::log(&format!("from the earlier computer, not installed: {p}: {e}")),
            Ok(()) => in_a_row = 0,
        }
    }
    later.map_or(Ok(()), Err)
}

fn run_named(name: &str, q: &Queue) -> Result<()> {
    if let Some(pkg) = name.strip_prefix("aur:") {
        return aur_host(pkg);
    }
    if let Some(what) = name.strip_prefix("zim:") {
        return zim(what, q);
    }
    if let Some(what) = name.strip_prefix("firewall:") {
        return open_firewall(what);
    }
    if let Some(what) = name.strip_prefix("a11y:") {
        return accessibility(what, q);
    }
    if let Some(id) = name.strip_prefix("android-app:") {
        return android_app(id);
    }
    match name {
        "android-arm" => android_arm(true, false),
        // microG's own step, for when it is picked after Android was already
        // set up. Until now only Android's set-up ("waydroid-init", below) put
        // it in, and that has long finished by then: microG was marked ready
        // and never arrived. At first set-up it is in already when this runs,
        // and microg() finds its note and does nothing.
        "android-microg" => {
            if !crate::waydroid::ready(Path::new("/")) {
                return Err("Android isn't set up yet; it is tried again later".into());
            }
            // Android with Google Play has Google's own services.
            if q.has("android/play") {
                return Ok(());
            }
            microg()
        }
        BACK_PACKAGES => packages_back(),
        "kiwix-folder" => kiwix_folder(q).map(|_| ()),
        "claude-code" => claude_code(q),
        "handy" => handy(q),
        "waydroid-init" => {
            // Ready means all of it (5.62): a set-up cut short by a restart
            // left one image file, which used to count as done.
            if !crate::waydroid::ready(Path::new("/")) {
                let gapps = q.has("android/play");
                // The images (about 1 GB) are fetched here, carrying on after
                // a dropped connection and showing how far they are. What
                // that can't do, Waydroid's own download below still does.
                // Three failed tries here, of whatever kind, and Waydroid's
                // own download gets its turn, so a server that does not suit
                // this way of fetching can never keep Android from arriving.
                let tries_file = Path::new("/var/lib/discovery/android-image-tries");
                let tries: u32 = util::read_opt(tries_file).and_then(|t| t.trim().parse().ok()).unwrap_or(0);
                if tries < 3 {
                    match crate::waydroid::prefetch(gapps) {
                        Ok(()) => {
                            let _ = std::fs::remove_file(tries_file);
                        }
                        Err(e) if e.0.contains("free and the drive has") => return Err(e),
                        Err(e) if is_transient(&e.0) && tries < 2 => {
                            let _ = util::write_atomic(tries_file, format!("{}\n", tries + 1).as_bytes(), 0o644);
                            return Err(e);
                        }
                        Err(e) => {
                            let _ = util::write_atomic(tries_file, b"3\n", 0o644);
                            util::log(&format!("Android: fetching the images ahead did not work ({e}); Waydroid downloads them itself"));
                        }
                    }
                }
                let mut argv = vec!["waydroid", "init", "-f"];
                if gapps {
                    argv.extend_from_slice(&["-s", "GAPPS"]);
                }
                // Waydroid sets no time limit on its own download: stopped
                // when nothing has arrived for ten minutes; tried again later
                // without using up a try (5.53).
                util::run_ok_while_moving(&argv, Path::new("/var/lib/waydroid"), std::time::Duration::from_secs(600), std::time::Duration::from_secs(10))
                    .map_err(|e| util::Error(crate::waydroid::init_error(&e.0, crate::waydroid::kernel_can())))?;
                // Each app in its own window, like the computer's own apps (5.28).
                let _ = android_own_windows(true);
                crate::waydroid::draw_without_the_card_if_needed();
            }
            if q.has("android/microg") && !q.has("android/play") {
                microg()?;
            }
            step(&["systemctl", "enable", "--now", "waydroid-container.service"])?;
            // It was passed over at start-up, before Android was here: without
            // this Android never stopped by itself until the next restart.
            let _ = util::run(&["systemctl", "start", "discovery-android-idle.timer"]);
            // Let Android reach the network through the firewall.
            let _ = util::run(&["firewall-cmd", "--permanent", "--zone=trusted", "--add-interface=waydroid0"]);
            let _ = util::run(&["firewall-cmd", "--reload"]);
            Ok(())
        }
        // Solaar's button rules press keys through the kernel's "uinput" device.
        "solaar-buttons" => allow_uinput(),
        "firmware-updates" => {
            // Updates from the computer's maker. Never fatal: a computer with
            // nothing to update is simply left as it is. (On battery the job
            // is not started at all; see run_queue.)
            // A running updater may still see the startup partition read-only (5.30).
            let _ = util::run(&["systemctl", "try-restart", "fwupd.service"]);
            let _ = util::run(&["fwupdmgr", "refresh", "--force"]);
            match util::run(&["fwupdmgr", "update", "-y", "--no-reboot-check", "--no-unreported-check"]) {
                Ok(o) if o.code == 0 => util::log("firmware updates: fetched; they are applied at the next restart"),
                Ok(o) => util::log(&format!("firmware updates: nothing done (code {})", o.code)),
                Err(e) => util::log(&format!("firmware updates: {e}")),
            }
            Ok(())
        }
        "nvidia-extras" => {
            // The 32-bit half of the driver, for games. Needs the multilib
            // list of packages; without it games fall back to slower drawing.
            if crate::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "lib32-nvidia-utils"]).map(|o| o.code != 0).unwrap_or(true) {
                util::log("the 32-bit NVIDIA libraries could not be installed");
            }
            Ok(())
        }
        "ai-engine" => {
            // Use the graphics card when there is one Ollama can drive.
            let nvidia = Path::new("/usr/bin/nvidia-smi").exists();
            if nvidia && crate::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "ollama-cuda"]).map(|o| o.code != 0).unwrap_or(true) {
                util::log("local AI: the NVIDIA build of Ollama could not be installed; the processor is used instead");
            }
            // AMD (and Intel Arc) graphics with their own memory: Ollama's Vulkan
            // build (build 5.32). Much smaller than ROCm, which matters on a
            // phone hotspot, and it drives every Radeon Mesa supports.
            if !nvidia && big_gpu(Path::new("/sys/class/drm")) {
                if crate::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "ollama-vulkan"]).map(|o| o.code == 0).unwrap_or(false) {
                    let conf = "# DiscoveryOS: run local AI models on the graphics card.\n[Service]\nEnvironment=OLLAMA_VULKAN=1\n";
                    let _ = util::write_atomic(Path::new("/etc/systemd/system/ollama.service.d/discovery-gpu.conf"), conf.as_bytes(), 0o644);
                    let _ = util::run(&["systemctl", "daemon-reload"]);
                } else {
                    util::log("local AI: the Vulkan build of Ollama could not be installed; the processor is used instead");
                }
            }
            // Models go where the installer was told, if that place can be used.
            if let Some(ai) = crate::ai::Settings::load(Path::new(crate::ai::SYSTEM_SETTINGS)) {
                let dir = ai.models.trim().to_string();
                // Moved since, or on a drive that isn't connected now: left as it is.
                let chosen = Path::new(crate::localai_place::CONF).exists() || crate::localai_place::waits_for_drive(Path::new(&dir)).is_some();
                if !chosen && dir.starts_with('/') && !dir.contains("..") && !dir.chars().any(|c| c.is_control() || c == '"' || c == '\\' || c == '$' || c == '%') {
                    let made = std::fs::create_dir_all(&dir).is_ok() && util::run(&["chown", "ollama:ollama", &dir]).map(|o| o.code == 0).unwrap_or(false);
                    if made {
                        let conf = crate::localai_place::conf(&dir, None);
                        util::write_atomic(Path::new("/etc/systemd/system/ollama.service.d/discovery-models.conf"), conf.as_bytes(), 0o644)?;
                        let _ = util::run(&["systemctl", "daemon-reload"]);
                    } else {
                        util::log(&format!("local AI: {dir} could not be used for models; the usual place is used. Change it later with: discovery ai models FOLDER"));
                    }
                }
            }
            // Its hands, should "Use the computer" be turned on: until then
            // nothing runs. It only came with Dictation before.
            if crate::pkg::run(&["pacman", "-S", "--needed", "--noconfirm", "ydotool"]).map(|o| o.code != 0).unwrap_or(true) {
                util::log("local AI: ydotool, which moves the mouse and types for \"Use the computer\", could not be installed");
            }
            allow_uinput()?;
            let _ = ollama_context(false);
            let _ = ollama_speed(false);
            let _ = util::run(&["systemctl", "restart", "ollama.service"]);
            Ok(())
        }
        "ai-webui" => {
            // From 5.83 Local AI's chat is DiscoveryOS's own app (local-ai),
            // so new computers no longer download Open WebUI.
            // The step keeps its name so set-up lists from older builds still work.
            step(&["systemctl", "--global", "enable", "discovery-ai-library.service"])?;
            util::write_atomic(Path::new("/usr/local/share/applications/org.discoveryos.LocalAI.desktop"), LOCAL_AI_ENTRY.as_bytes(), 0o644)?;
            // So that "Open with" knows it (5.148).
            if util::have("update-desktop-database") {
                let _ = util::run(&["update-desktop-database", "-q", "/usr/local/share/applications"]);
            }
            Ok(())
        }
        "ai-webui-classic" => {
            // Open WebUI with its own copy of Python, kept apart from the system's.
            let base = "/var/lib/discovery-ai";
            std::fs::create_dir_all(base)?;
            step(&[
                "env",
                &format!("UV_TOOL_DIR={base}/tools"),
                &format!("UV_TOOL_BIN_DIR={base}/bin"),
                &format!("UV_PYTHON_INSTALL_DIR={base}/python"),
                "UV_CACHE_DIR=/var/cache/discovery-ai",
                "UV_NO_PROGRESS=1",
                "uv",
                "tool",
                "install",
                "--python",
                "3.11",
                "--upgrade",
                "open-webui",
            ])
            .ctx("the chat page (Open WebUI) could not be downloaded")?;
            let _ = std::fs::remove_dir_all("/var/cache/discovery-ai");
            if !Path::new(&format!("{base}/bin/open-webui")).exists() {
                return Err("the chat page (Open WebUI) did not install properly".into());
            }
            // It runs for whoever is signed in, starting with their next sign-in.
            step(&["systemctl", "--global", "enable", "discovery-ai-files.service", "discovery-ai-library.service", "discovery-ai-webui.service"])?;
            let entry = "[Desktop Entry]\nType=Application\nName=Local AI\nComment=Chat with AI models that run on this computer\nExec=xdg-open http://localhost:8080\nIcon=org.discoveryos.LocalAI\nCategories=Utility;\nKeywords=AI;chat;Ollama;assistant;\n";
            util::write_atomic(Path::new("/usr/local/share/applications/org.discoveryos.LocalAI.desktop"), entry.as_bytes(), 0o644)?;
            Ok(())
        }
        "firefox-smartcard" => {
            let p = Path::new("/etc/firefox/policies/policies.json");
            if !p.exists() {
                let text = "{\n  \"policies\": {\n    \"SecurityDevices\": {\n      \"Add\": { \"OpenSC smart card\": \"/usr/lib/opensc-pkcs11.so\" }\n    }\n  }\n}\n";
                util::write_atomic(p, text.as_bytes(), 0o644)?;
            }
            Ok(())
        }
        other => Err(format!("unknown set-up step '{other}'").into()),
    }
}

/// Words in Flatpak's errors that mean its own store of downloaded files is
/// damaged (an interrupted download or a power cut), not that the app is
/// missing or the computer is offline. A 5.22 Flatseal: "Failed to read
/// commit …: No such metadata object ….dirtree".
pub fn flatpak_store_damaged(err: &str) -> bool {
    const SIGNS: [&str; 7] = [
        "No such metadata object",
        "Failed to read commit",
        "No such object",
        "Couldn't find latest checksum",
        "Corrupted file object",
        "is corrupted",
        "Invalid checksum",
    ];
    SIGNS.iter().any(|s| err.contains(s))
}

/// What Ground Control says when the store's files are damaged.
pub const STORE_DAMAGED: &str = "the app store's downloaded files are damaged. Fix a problem has a Fix button that repairs them and tries again";

/// Install one app from Flathub. If the store's files turn out to be damaged,
/// repair them (`flatpak repair`, then an update to fetch what it threw
/// away) and try once more (5.24).
fn flatpak_install(id: &str) -> Result<()> {
    let argv = ["flatpak", "install", "--system", "--noninteractive", "--or-update", "flathub", id];
    match util::run_ok(&argv) {
        Ok(_) => Ok(()),
        Err(e) if flatpak_store_damaged(&e.0) => {
            util::log(&format!("{id}: the app store's files are damaged; repairing them and trying once more"));
            repair_flatpak_store();
            util::run_ok(&argv).map(|_| ()).map_err(|e2| {
                util::log(&format!("{id}: still failing after the repair: {e2}"));
                util::Error(if flatpak_store_damaged(&e2.0) { STORE_DAMAGED.to_string() } else { e2.0 })
            })
        }
        Err(e) => Err(e),
    }
}

/// The dark part of the GTK 3 theme, beside the light one Flatpak brings along
/// with the first app that wants it: without it LibreOffice drew a light
/// window with the dark theme's white icons on it (5.180). A miss is only
/// logged; the daily app update (flatpak-auto-update) tries again.
fn dark_theme_for_apps() {
    const LIGHT: &str = "org.gtk.Gtk3theme.adw-gtk3";
    let dark = format!("{LIGHT}-dark");
    let here = |id: &str| Path::new("/var/lib/flatpak/runtime").join(id).exists();
    if crate::layout::scratch_mode() || !here(LIGHT) || here(&dark) {
        return;
    }
    if let Err(e) = util::run_ok(&["flatpak", "install", "--system", "--noninteractive", "flathub", &dark]) {
        util::log(&format!("the dark theme for apps did not install: {e}"));
    }
}

/// Check every downloaded store file, throw away damaged ones, and download
/// them again. Safe to run at any time; failures are only logged.
pub fn repair_flatpak_store() {
    for argv in [&["flatpak", "repair", "--system"][..], &["flatpak", "update", "--system", "--noninteractive", "-y"][..]] {
        match util::run(argv) {
            Ok(o) if o.code == 0 => {}
            Ok(o) => util::log(&format!("'{}' returned {}", argv.join(" "), o.code)),
            Err(e) => util::log(&format!("'{}' could not run: {e}", argv.join(" "))),
        }
    }
}

/// A set-up error in plain words for Ground Control: always a sentence a
/// person can read, never a command or its output (5.42). The full message
/// stays in the log and in `discovery apps`.
pub fn plain_error(raw: &str) -> String {
    if raw == STORE_DAMAGED || flatpak_store_damaged(raw) {
        return STORE_DAMAGED.to_string();
    }
    let l = raw.to_lowercase();
    if crate::pkg::is_lock_error(raw) || l.contains("another app is still being installed") {
        return "another install was running at the same time. It is tried again by itself".to_string();
    }
    if is_refused(raw) {
        return "a system update is being prepared or waits for a restart. It is tried again by itself".to_string();
    }
    // Before "offline": a download that found no room says it failed too.
    if is_full_error(raw) {
        return "the drive is too full for it. Free some space and it is tried again".to_string();
    }
    if is_offline_error(raw) {
        return "it could not be downloaded (is the computer online?). It is tried again by itself".to_string();
    }
    if l.contains("android isn't set up yet") || l.contains("android is not set up") {
        return "it needs Android, which isn't ready yet. It is tried again by itself".to_string();
    }
    if l.starts_with("it needs ") && l.ends_with("which isn't set up yet") {
        return format!("{raw}. It is tried again by itself");
    }
    if l.contains("android support in the kernel") {
        return "this computer's system doesn't support Android".to_string();
    }
    if is_not_offered(raw) {
        return "one of its parts isn't offered for download right now. It is tried again after the next DiscoveryOS update".to_string();
    }
    // Anything that quotes a command, a path or a program's own output.
    let technical = raw.contains('\'') || raw.contains('/') || raw.contains('|') || l.contains("exit ") || l.contains("error:");
    if technical || raw.trim().is_empty() {
        return GENERIC_ERROR.to_string();
    }
    raw.to_string()
}

/// What Ground Control says when there is nothing more exact to say.
pub const GENERIC_ERROR: &str = "its installer stopped with an error. It is tried again by itself, and Try again does it now";

/// The package or app is not in the place it is asked from (a name that
/// changed, or one taken out). Trying again does not help; a newer catalog
/// does, and that comes with a DiscoveryOS update.
pub fn is_not_offered(raw: &str) -> bool {
    let l = raw.to_lowercase();
    ["target not found", "no remote refs found", "nothing matches", "no offline copy called", "has no version of", "has no appimage"].iter().any(|s| l.contains(s))
}

/// The drive is full, in the words of the system, pacman, Flatpak, curl and
/// DiscoveryOS's own checks.
fn is_full_error(raw: &str) -> bool {
    let l = raw.to_lowercase();
    ["no space left", "not enough free disk space", "not enough disk space", "min-free-space", "failure writing output", "failed writing"].iter().any(|s| l.contains(s))
        || (l.contains("needs") && l.contains("free and the drive has"))
}

/// The computer is offline, or a server could not be reached.
fn is_offline_error(raw: &str) -> bool {
    let l = raw.to_lowercase();
    [
        "could not resolve",
        "unable to connect",
        "timed out",
        "timeout was reached",
        "could not reach",
        "network is unreachable",
        "temporary failure in name resolution",
        "failed retrieving file",
        "connection reset",
        "operation too slow",
        "could not be downloaded",
        "the list of offline copies could not be read",
        // pacman, when its one server could not be found for a moment.
        "invalid url for server",
        "download library error",
        "failed to retrieve some files",
        "failed to synchronize",
        // Python downloads (microG, the layer for phone-chip apps).
        "max retries exceeded",
        "connectionerror",
        "connection aborted",
        "connection refused",
        "incompleteread",
        "urlopen error",
        "name or service not known",
        "something went wrong while downloading",
        // uv (the Local AI chat page) and curl.
        "error sending request",
        "failed to fetch",
        "failed to download",
        "ssl connect error",
        "returned error: 5",
        "returned error: 429",
    ]
    .iter()
    .any(|s| l.contains(s))
}

/// Errors that say nothing about the app itself: another install held the
/// package database, or the internet dropped. They are tried again without
/// using up one of the job's tries, up to TRANSIENT_LIMIT times.
/// The package manager's hook said no ('discovery guard'): an update began to
/// be prepared, or waits for its restart, since this job was started.
fn is_refused(raw: &str) -> bool {
    raw.contains("failed to run transaction hooks")
}

pub fn is_transient(raw: &str) -> bool {
    crate::pkg::is_lock_error(raw) || raw.contains("another app is still being installed") || is_offline_error(raw) || is_refused(raw)
}
const TRANSIENT_LIMIT: u32 = 30;

/// A rough download size in MB, to set up small things first so progress
/// shows straight away and a phone hotspot isn't tied up by one big file.
pub fn estimate_mb(job: &Job) -> u64 {
    let a = &job.actions;
    let mut mb: u64 = 0;
    for p in &a.pacman {
        mb += match p.as_str() {
            "steam" => 600,
            "qemu-desktop" | "qemu-full" => 300,
            "emacs-wayland" | "docker" | "jellyfin-server" | "ardour" | "zed" | "ollama" => 150,
            "lib32-vulkan-radeon" | "lib32-vulkan-intel" | "firefox" | "podman" | "libvirt" | "base-devel" | "openai-codex" | "gemini-cli" => 60,
            _ => 15,
        };
    }
    mb += 200 * a.flatpak.len() as u64;
    for r in &a.run {
        mb += match r.as_str() {
            "waydroid-init" => 1000,
            "ai-webui" => 1, // Local AI's own app (5.83): nothing to download
            "ai-engine" => 300,
            "android-arm" => 300,
            "nvidia-extras" => 300,
            "claude-code" => 80,
            "handy" => 850, // with its speech model (5.135)
            "android-microg" => 60,
            "firmware-updates" => 30,
            x if x.starts_with("aur:") => 500,
            x if x.starts_with("android-app:") => 30,
            x if x.starts_with("zim:") => zim_mb(x),
            _ => 0,
        };
    }
    mb
}

fn zim_mb(step: &str) -> u64 {
    const KNOWN: [(&str, u64); 9] = [
        ("archlinux_en_all", 30),
        ("wikipedia_en_medicine", 2_000),
        ("wikipedia_en_top", 4_000),
        ("ifixit_en_all", 3_000),
        ("askubuntu.com", 3_000),
        ("superuser.com", 3_000),
        ("wikipedia_en_all_nopic", 50_000),
        ("gutenberg_en_all", 70_000),
        ("wikipedia_en_all_maxi", 110_000),
    ];
    KNOWN.iter().find(|(k, _)| step.contains(k)).map(|(_, mb)| *mb).unwrap_or(5_000)
}

/// The part a job can't work without, when that part was picked too.
fn needs_first(id: &str) -> Option<&'static str> {
    if id.starts_with("android/") && id != "android/waydroid" {
        return Some("android/waydroid");
    }
    if id == "ai/voice" {
        return Some("ai/local");
    }
    None
}

/// The order to try jobs in: smallest first, a job always after what it
/// needs, and the built-in apps (Zen, Calculator) before everything.
pub fn work_order(q: &Queue) -> Vec<String> {
    let key = |j: &Job| -> u64 {
        if j.id.starts_with("always/") {
            return 0;
        }
        let mut k = estimate_mb(j) + 1;
        if let Some(base) = needs_first(&j.id).and_then(|b| q.jobs.iter().find(|x| x.id == b)) {
            k += estimate_mb(base) + 1;
        }
        k
    };
    let mut jobs: Vec<&Job> = q.jobs.iter().collect();
    jobs.sort_by_key(|j| key(j)); // stable: equal sizes keep the catalog's order
    jobs.into_iter().map(|j| j.id.clone()).collect()
}

/// Set-up steps that work without the internet.
const LOCAL_STEPS: [&str; 3] = ["solaar-buttons", "firefox-smartcard", "kiwix-folder"];

/// `have`: store apps that are installed already.
fn needs_network(job: &Job, have: &[String]) -> bool {
    let a = &job.actions;
    !a.pacman.is_empty() || a.flatpak.iter().any(|f| !have.contains(f)) || a.run.iter().any(|r| !LOCAL_STEPS.contains(&r.as_str()) && !r.starts_with("firewall:") && !r.starts_with("a11y:"))
}

/// The pending small jobs (under SMALL_MB) that the run can try together.
pub const SMALL_MB: u64 = 300;

/// Download the small apps' system packages in one go and their store apps
/// in one go (5.44): one package transaction instead of one per app (each
/// takes an undo copy and runs the system's hooks), parallel downloads, and
/// shared store runtimes resolved once. If a batch fails, nothing is lost:
/// each job then installs its own part as before. Returns the store apps
/// that were installed.
fn small_batch(jobs: &[&Job], synced: &mut bool, flathub: &mut bool, have: &[String]) -> Vec<String> {
    let mut pkgs: Vec<&str> = Vec::new();
    let mut apps: Vec<&str> = Vec::new();
    let (mut with_pkgs, mut with_apps) = (0, 0);
    for j in jobs {
        if !j.actions.pacman.is_empty() {
            with_pkgs += 1;
        }
        if j.actions.flatpak.iter().any(|f| !have.contains(f)) {
            with_apps += 1;
        }
        for p in &j.actions.pacman {
            if !pkgs.contains(&p.as_str()) {
                pkgs.push(p);
            }
        }
        for a in &j.actions.flatpak {
            if !apps.contains(&a.as_str()) && !have.contains(a) {
                apps.push(a);
            }
        }
    }
    if with_pkgs >= 2 {
        let ok = (*synced || step(&["pacman", "-Sy", "--noconfirm"]).is_ok()) && {
            *synced = true;
            let mut argv = vec!["pacman", "-S", "--needed", "--noconfirm"];
            argv.extend(pkgs.iter().copied());
            step(&argv).is_ok()
        };
        util::log(if ok { "small apps: system packages installed together" } else { "small apps: installing them together did not work; each one installs by itself" });
    }
    let mut done = Vec::new();
    if with_apps >= 2 {
        // Picked knowingly: their first opening asks nothing (perms.rs).
        let picked = jobs.iter().filter(|j| !j.id.starts_with(FROM_BACKUP)).flat_map(|j| j.actions.flatpak.iter().cloned());
        let _ = crate::perms::mark_picked(Path::new("/"), &picked.collect::<Vec<_>>());
    }
    if with_apps >= 2 && (*flathub || ensure_flathub().unwrap_or(false)) {
        *flathub = true;
        let mut argv = vec!["flatpak", "install", "--system", "--noninteractive", "--or-update", "flathub"];
        argv.extend(apps.iter().copied());
        if util::run_ok(&argv).is_ok() {
            dark_theme_for_apps();
            done = apps.iter().map(|s| s.to_string()).collect();
        } else {
            util::log("small apps: store apps did not install together; each one installs by itself");
        }
    }
    done
}

/// Store apps on the list that are on a plugged-in offline app drive come
/// from there (appdrive.rs), whether the computer is online or not. Returns
/// those that did. What did not work comes from Flathub like the others, and
/// the drive is let go of before any long download starts.
fn from_app_drive(l: &Layout, q: &mut Queue) -> Vec<String> {
    use crate::appdrive;
    let wanted = |q: &Queue| -> Vec<(String, String)> {
        let jobs = q.jobs.iter().filter(|j| !j.done && j.attempts < MAX_ATTEMPTS);
        jobs.flat_map(|j| j.actions.flatpak.iter().map(|f| (j.id.clone(), f.clone()))).collect()
    };
    let mut done = Vec::new();
    if wanted(q).is_empty() || !appdrive::have_tools() {
        return done;
    }
    let Some(drive) = appdrive::Source::open(l, &crate::careful::system_drives(&l.esp)) else { return done };
    let there: Vec<(String, String)> = wanted(q).into_iter().filter(|(_, f)| drive.has(f) && !appdrive::is_here(f)).collect();
    if there.is_empty() || !ensure_flathub().unwrap_or(false) {
        return done;
    }
    if !crate::layout::scratch_mode() {
        let _ = crate::perms::mark_picked(Path::new("/"), &there.iter().filter(|x| !x.0.starts_with(FROM_BACKUP)).map(|x| x.1.clone()).collect::<Vec<_>>());
    }
    let _awake = util::KeepAwake::new("DiscoveryOS", "Installing apps from a USB drive");
    for (job, app) in there {
        if done.contains(&app) {
            continue;
        }
        let name = q.jobs.iter().find(|j| j.id == job).map(|j| j.name.clone()).unwrap_or_default();
        let s = Status::of(q, "working", &name);
        s.save(l);
        live_status(l, &s);
        util::log(&format!("setting up from the app drive: {app}"));
        match drive.install(&app, &mut |_, _| ()) {
            Ok(()) => done.push(app),
            Err(e) => {
                util::log(&format!("  not installed from the drive: {e}"));
                if e.0 == appdrive::UNPLUGGED || e.0 == appdrive::STOPPED {
                    break;
                }
                // Said while it waits for the internet instead.
                let kept = edit_queue(l, |disk| {
                    if let Some(j) = disk.jobs.iter_mut().find(|j| j.id == job) {
                        j.error = Some(e.to_string());
                    }
                    Ok(disk.clone())
                });
                if let Ok(k) = kept {
                    *q = k;
                }
            }
        }
    }
    done
}

fn do_job(job: &Job, q: &Queue, synced: &mut bool, flathub: &mut bool, have_apps: &[String]) -> Result<()> {
    let a = &job.actions;
    // Picked in the installer or in Change your apps: their first opening
    // asks nothing about permissions (perms.rs). Noted before they install,
    // so the check that runs when apps change already knows.
    // Not those an earlier computer's backup named: nobody has read that
    // list app by app, so they ask like any other app.
    if !a.flatpak.is_empty() && !job.id.starts_with(FROM_BACKUP) {
        let _ = crate::perms::mark_picked(Path::new("/"), &a.flatpak);
    }
    let store: Vec<&String> = a.flatpak.iter().filter(|id| !have_apps.contains(id)).collect();
    if !store.is_empty() && !*flathub {
        if !ensure_flathub().ctx("could not add the Flathub app source")? {
            return Err("the Flathub app source could not be switched on".into());
        }
        *flathub = true;
    }
    if !a.pacman.is_empty() {
        if !*synced {
            pacman_patiently(&["pacman", "-Sy", "--noconfirm"]).ctx("could not refresh the package list")?;
            *synced = true;
        }
        let mut argv = vec!["pacman", "-S", "--needed", "--noconfirm"];
        argv.extend(a.pacman.iter().map(|s| s.as_str()));
        pacman_patiently(&argv)?;
    }
    let some = !store.is_empty();
    for id in store {
        flatpak_install(id)?;
    }
    if some {
        dark_theme_for_apps();
    }
    for unit in &a.enable {
        step(&["systemctl", "enable", "--now", unit])?;
    }
    for g in &a.groups {
        if !q.user.is_empty() {
            ensure_group(g, &q.user)?;
        }
    }
    for r in &a.run {
        run_named(r, q)?;
    }
    Ok(())
}

/// How long after its tries ran out an app is tried again by itself: a
/// day, then three days, then weekly for as long as it is on the list.
pub const RETRY_AFTER: [i64; 3] = [86_400, 3 * 86_400, 7 * 86_400];

/// Before each run (5.62), so that nothing stays failed until a person
/// presses a button:
/// - What an app needs is read from today's catalog. A list written by an
///   older build kept that build's package names for ever, so a fix in a
///   newer build never reached an app that had already failed.
/// - A newer DiscoveryOS build tries everything that failed once more.
/// - Otherwise a failed app is tried again after a day, three days, a week.
/// Returns true when the list changed.
pub fn revive(q: &mut Queue, c: &crate::catalog::Catalog, build: &str, now: i64) -> bool {
    let mut changed = false;
    let new_build = !build.is_empty() && q.build != build;
    for j in q.jobs.iter_mut().filter(|j| !j.done) {
        let mut again = false;
        if let Some(a) = c.actions_for(&j.id) {
            if a != j.actions {
                j.actions = a;
                again = j.attempts > 0;
                changed = true;
            }
        }
        if j.attempts >= MAX_ATTEMPTS {
            if j.failed_at == 0 {
                j.failed_at = now; // it failed under a build that kept no time
                changed = true;
            }
            let wait = RETRY_AFTER[(j.rounds as usize).min(RETRY_AFTER.len() - 1)];
            // A clock set back since then must not keep it waiting for years.
            if now - j.failed_at >= wait || now < j.failed_at {
                j.rounds += 1;
                again = true;
            }
        }
        if again || (new_build && j.attempts > 0) {
            if new_build {
                j.rounds = 0;
            }
            j.attempts = 0;
            j.waits = 0;
            j.failed_at = 0;
            changed = true;
        }
    }
    if new_build {
        q.build = build.to_string();
        changed = true;
    }
    changed
}

/// When the next failed app is due to be tried again by itself, if any.
pub fn next_retry(q: &Queue) -> Option<i64> {
    q.jobs.iter().filter(|j| !j.done && j.attempts >= MAX_ATTEMPTS && j.failed_at > 0).map(|j| j.failed_at + RETRY_AFTER[(j.rounds as usize).min(RETRY_AFTER.len() - 1)]).min()
}

/// Whether a failed job used up one of its tries. Not when the computer went
/// offline while it ran, and not when a big download stopped but got further:
/// both are simply carried on with later, like a job that had to wait.
fn counts_as_try(error: &str, online_after: bool) -> bool {
    online_after && !error.ends_with(CARRIES_ON)
}

/// Apps on the list that a run could still set up: not done, tries left.
pub fn left_to_try(l: &Layout) -> usize {
    Queue::read(&queue_file(l)).ok().flatten().map(|q| q.pending()).unwrap_or(0)
}

/// Work through the list. Safe to run again at any time.
pub fn run_queue(l: &Layout) -> Result<Status> {
    let r = work_through(l);
    if r.is_err() {
        // It stopped part-way (the list could not be saved: a full drive).
        // The last note must not go on saying an app is being set up.
        if let Some(s) = Status::load(l).filter(|s| s.state == "working") {
            Status { state: "waiting".into(), current: String::new(), detail: String::new(), ..s }.save(l);
        }
    }
    r
}

fn work_through(l: &Layout) -> Result<Status> {
    let path = queue_file(l);
    if Queue::read(&path)?.is_none() {
        return Ok(Status { state: "done".into(), ..Default::default() });
    }
    // Computers set up before 5.62 get the Local AI context too.
    let _ = ollama_context(true);
    // And, from 5.125, the quicker graphics-card setting.
    let _ = ollama_speed(true);
    // And, from 5.187, the rights Game Mode does its work with.
    let _ = game_mode_rights(l);
    let catalog = crate::catalog::Catalog::load();
    let build = crate::release::Release::load().version;
    let mut q = edit_queue(l, |disk| {
        if revive(disk, &catalog, &build, util::now_unix()) {
            util::log("apps set-up: the list was refreshed (what failed before is tried again)");
        }
        Ok(disk.clone())
    })?;
    let update_waiting = deploy::restart_first(l);
    let mut online_now: Option<bool> = None;
    let mut skipped: Vec<String> = Vec::new();
    let mut deferred: Vec<String> = Vec::new();
    let (mut synced, mut flathub) = (false, false);
    let mut have_apps: Vec<String> = from_app_drive(l, &mut q);
    {
        let small: Vec<&Job> = q
            .jobs
            .iter()
            .filter(|j| !j.done && j.attempts < MAX_ATTEMPTS && estimate_mb(j) < SMALL_MB)
            .filter(|j| !(update_waiting && !j.actions.pacman.is_empty()))
            .collect();
        if small.len() >= 2 && *online_now.get_or_insert_with(online) {
            let s = Status::of(&q, "working", SMALL_BATCH);
            s.save(l);
            let more = small_batch(&small, &mut synced, &mut flathub, &have_apps);
            have_apps.extend(more);
        }
    }
    loop {
        // Re-read each round: apps added meanwhile are picked up, never lost.
        // Smallest first (5.42), so progress shows early.
        let order = work_order(&q);
        let Some(job) = order
            .iter()
            .filter_map(|id| q.jobs.iter().find(|j| &j.id == id))
            .find(|j| !j.done && j.attempts < MAX_ATTEMPTS && !skipped.contains(&j.id))
            .cloned()
        else {
            break;
        };
        // What it can't work without isn't ready (Android for its extras,
        // Local AI for its voice): it waits, without using up a try. If that
        // part has failed, this fails with it and comes back with it.
        let base = needs_first(&job.id).and_then(|b| q.jobs.iter().find(|x| x.id == b && !x.done)).cloned();
        if let Some(base) = &base {
            skipped.push(job.id.clone());
            if base.attempts >= MAX_ATTEMPTS {
                q = edit_queue(l, |disk| {
                    if let Some(j) = disk.jobs.iter_mut().find(|j| j.id == job.id) {
                        j.attempts = MAX_ATTEMPTS;
                        j.failed_at = base.failed_at;
                        j.rounds = base.rounds;
                        j.error = Some(format!("it needs {}, which isn't set up yet", base.name));
                    }
                    Ok(disk.clone())
                })?;
            }
            continue;
        }
        let system_packages = !job.actions.pacman.is_empty() || job.actions.run.iter().any(|r| r.starts_with("aur:") || r == BACK_PACKAGES);
        // Looked up for each such job, not once: an update can finish
        // preparing while an earlier job (a big download) was still running.
        let wait = if system_packages && deploy::restart_first(l) {
            // System packages wait until the other version has been restarted into.
            true
        } else if job.actions.run.iter().any(|r| r == "firmware-updates") && crate::policy::on_battery() {
            util::log("firmware updates: on battery, left for another time");
            true
        } else if job.actions.run.iter().any(|r| r.starts_with("zim:")) && crate::policy::on_metered_connection() && !crate::policy::hotspot_updates(Path::new("/")) {
            // Offline copies run to many gigabytes: never over a phone hotspot
            // unless background downloads on hotspots were allowed. Waiting
            // does not use up one of the job's tries.
            util::log(&format!("{}: on a phone hotspot or metered connection, left for ordinary Wi-Fi", job.name));
            deferred.push(job.name.clone());
            true
        } else {
            needs_network(&job, &have_apps) && !*online_now.get_or_insert_with(online)
        };
        if wait {
            skipped.push(job.id.clone());
            continue;
        }
        skipped.push(job.id.clone()); // one attempt per job per run
        let now = Status { deferred: deferred.clone(), ..Status::of(&q, "working", &job.name) };
        now.save(l);
        live_status(l, &now);
        util::log(&format!("setting up: {}", job.name));
        let result = do_job(&job, &q, &mut synced, &mut flathub, &have_apps);
        let mut counted = false;
        if let Err(e) = &result {
            util::log(&format!("  failed: {e}"));
            // Look again whether the computer is still online: the connection
            // may have gone part-way (a closed lid, Wi-Fi dropping). Then this
            // was not a real try, and the jobs after it wait too.
            let online_after = !needs_network(&job, &have_apps) || *online_now.insert(online());
            counted = counts_as_try(&e.0, online_after);
        }
        q = edit_queue(l, |disk| {
            if let Some(j) = disk.jobs.iter_mut().find(|j| j.id == job.id) {
                match &result {
                    Ok(()) => {
                        j.done = true;
                        j.error = None;
                    }
                    Err(e) if is_transient(&e.0) && j.waits < TRANSIENT_LIMIT => {
                        // Not the app's fault: tried again later, without using up a try.
                        j.waits += 1;
                        j.error = Some(e.to_string());
                    }
                    Err(e) => {
                        if counted {
                            j.attempts += 1;
                        }
                        j.error = Some(e.to_string());
                        if j.attempts >= MAX_ATTEMPTS {
                            j.failed_at = util::now_unix();
                        }
                    }
                }
            }
            Ok(disk.clone())
        })?;
    }
    if State::load(l).staged.is_none() {
        usb_firefox_goes(Path::new(USB_FIREFOX));
    }
    let state = if q.jobs.iter().all(|j| j.done) {
        "done"
    } else if q.pending() > 0 {
        "waiting"
    } else {
        "attention"
    };
    let s = Status { deferred, ..Status::of(&q, state, "") };
    s.save(l);
    Ok(s)
}

/// Marks the Firefox that came with the USB stick (written by build.sh).
pub const USB_FIREFOX: &str = "/etc/discovery/usb-firefox";

/// Zen is not on the ISO (5.92), so the USB stick carries Firefox, which an
/// installed computer keeps until Zen has downloaded. Then that Firefox goes,
/// so nobody is left with two browsers. Only the copy marked as the USB
/// stick's: a Firefox the person installs later stays. Never fails set-up;
/// it is tried again on the next run. And never while Firefox is open: the
/// first thing many people do on a new computer is browse, and taking the
/// browser's files away under an open window breaks it mid-page (5.97).
/// It goes on a later run instead (set-up looks again at every start).
fn usb_firefox_goes(mark: &Path) {
    if !mark.exists() || !util::run(&["flatpak", "info", "--system", "app.zen_browser.zen"]).map(|o| o.code == 0).unwrap_or(false) {
        return;
    }
    if util::run(&["pacman", "-Q", "firefox"]).map(|o| o.code == 0).unwrap_or(false) {
        if program_open(Path::new("/proc"), &["firefox", "firefox-bin"]) {
            util::log("Zen is installed; the USB stick's Firefox is open, so it stays until it is closed (looked at again at the next start)");
            return;
        }
        if let Err(e) = crate::pkg::run_ok(&["pacman", "-Rns", "--noconfirm", "firefox"]) {
            util::log(&format!("Zen is installed, but the USB stick's Firefox could not be removed yet: {e}"));
            return;
        }
        util::log("Zen is installed, so the Firefox that came with the USB stick was removed");
    }
    let _ = std::fs::remove_file(mark);
}

/// Whether a program with one of these names is running, for anyone
/// (`proc`: /proc).
fn program_open(proc: &Path, names: &[&str]) -> bool {
    let Ok(rd) = std::fs::read_dir(proc) else { return false };
    rd.flatten()
        .filter(|e| e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
        .any(|e| std::fs::read_to_string(e.path().join("comm")).map(|c| names.contains(&c.trim())).unwrap_or(false))
}

/// How much a local AI model may keep in mind at once (its "context"), in
/// tokens, for this computer's memory. Ollama's own default is 4096 on any
/// graphics card under 24 GB, and it refuses a longer prompt outright. The
/// chat page's own instructions (with "Your files" on) are longer than
/// that, so on a 16 GB card a plain "Hello" was answered with "the prompt is
/// longer than the context length" (5.58). `vram`: the biggest card's own
/// memory, 0 without one; `ram`: the computer's memory.
pub fn ollama_context_for(vram: u64, ram: u64) -> u32 {
    const GIB: u64 = 1 << 30;
    if vram >= 22 * GIB || (vram >= 10 * GIB && ram >= 30 * GIB) {
        // The second case: what does not fit the card spills into plenty of memory.
        32_768
    } else if vram >= 10 * GIB || (vram < 4 * GIB && ram >= 30 * GIB) {
        16_384
    } else {
        8_192
    }
}

const OLLAMA_CONTEXT_CONF: &str = "/etc/systemd/system/ollama.service.d/discovery-context.conf";

/// Give Ollama a context that fits the computer (see ollama_context_for).
/// Written once: a file that is there already, changed by hand or not, is
/// left alone. `restart`: take it into use now if Ollama is running.
pub fn ollama_context(restart: bool) -> Result<()> {
    let conf = Path::new(OLLAMA_CONTEXT_CONF);
    if conf.exists() || !Path::new("/usr/bin/ollama").exists() {
        return Ok(());
    }
    let mut vram = max_vram(Path::new("/sys/class/drm"));
    if vram == 0 {
        // NVIDIA's driver does not say in /sys; its own tool does (in MiB).
        vram = util::run(&["nvidia-smi", "--query-gpu=memory.total", "--format=csv,noheader,nounits"]).ok().filter(|o| o.code == 0).and_then(|o| o.out.lines().filter_map(|l| l.trim().parse::<u64>().ok()).max()).unwrap_or(0) << 20;
    }
    let ram = util::read_opt(Path::new("/proc/meminfo")).and_then(|t| t.lines().find_map(|l| l.strip_prefix("MemTotal:")).and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())).unwrap_or(0) << 10;
    let n = ollama_context_for(vram, ram);
    let text = format!("# DiscoveryOS: how much a local AI model keeps in mind at once, sized to this\n# computer's memory. Change the number, or delete this file for Ollama's own choice.\n[Service]\nEnvironment=OLLAMA_CONTEXT_LENGTH={n}\n");
    util::write_atomic(conf, text.as_bytes(), 0o644)?;
    util::log(&format!("local AI: context set to {n} tokens"));
    let _ = util::run(&["systemctl", "daemon-reload"]);
    if restart {
        let _ = util::run(&["systemctl", "try-restart", "ollama.service"]);
    }
    Ok(())
}

const OLLAMA_SPEED_CONF: &str = "/etc/systemd/system/ollama.service.d/discovery-speed.conf";

/// Quicker answers on a Vulkan graphics card (5.125), with the same answers:
/// the parts of a model kept in ordinary memory are used where they are
/// instead of through a staging copy (llama.cpp's --no-host, which Ollama
/// passes on to its llama-server). Measured on a 16 GB Radeon with a model
/// bigger than the card: about 25 words a second became about 40.
/// Written once, like the context; deleting the file undoes it.
pub fn ollama_speed(restart: bool) -> Result<()> {
    let conf = Path::new(OLLAMA_SPEED_CONF);
    if conf.exists() || !Path::new("/usr/bin/ollama").exists() {
        return Ok(());
    }
    let vulkan = util::read_opt(Path::new("/etc/systemd/system/ollama.service.d/discovery-gpu.conf")).is_some_and(|t| uses_vulkan(&t));
    if !vulkan {
        return Ok(());
    }
    util::write_atomic(conf, speed_conf().as_bytes(), 0o644)?;
    util::log("local AI: quicker answers on the graphics card (no staging copy)");
    let _ = util::run(&["systemctl", "daemon-reload"]);
    if restart {
        let _ = util::run(&["systemctl", "try-restart", "ollama.service"]);
    }
    Ok(())
}

fn uses_vulkan(gpu_conf: &str) -> bool {
    gpu_conf.lines().any(|l| l.trim() == "Environment=OLLAMA_VULKAN=1")
}

fn speed_conf() -> String {
    "# DiscoveryOS: quicker local AI answers on this graphics card, with the same answers.\n# Model parts in ordinary memory are used in place, without a staging copy\n# (llama.cpp --no-host). Delete this file to undo.\n[Service]\nEnvironment=LLAMA_ARG_NO_HOST=1\n".to_string()
}

/// The most memory of its own any graphics card reports (AMD and Intel).
pub fn max_vram(drm: &Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(drm) else { return 0 };
    rd.flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            name.starts_with("card") && !name.contains('-')
        })
        .filter_map(|e| std::fs::read_to_string(e.path().join("device/mem_info_vram_total")).ok().and_then(|v| v.trim().parse::<u64>().ok()))
        .max()
        .unwrap_or(0)
}

/// A graphics card with at least 4 GB of its own memory that Mesa's Vulkan
/// drives (AMD 0x1002, Intel 0x8086). Integrated graphics report only a
/// small slice of shared memory and are left to the processor.
pub fn big_gpu(drm: &Path) -> bool {
    let Ok(rd) = std::fs::read_dir(drm) else { return false };
    rd.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("card") || name.contains('-') {
            return false;
        }
        let dev = e.path().join("device");
        let vendor = std::fs::read_to_string(dev.join("vendor")).unwrap_or_default();
        let vram = std::fs::read_to_string(dev.join("mem_info_vram_total")).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
        matches!(vendor.trim(), "0x1002" | "0x8086") && vram >= 4u64 << 30
    })
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_quicker_card_setting_is_only_for_vulkan() {
        assert!(uses_vulkan("# x\n[Service]\nEnvironment=OLLAMA_VULKAN=1\n"));
        assert!(!uses_vulkan("[Service]\n#Environment=OLLAMA_VULKAN=1\n"));
        assert!(speed_conf().contains("[Service]\nEnvironment=LLAMA_ARG_NO_HOST=1\n"));
    }

    use super::*;

    #[test]
    fn programs_from_the_earlier_computer_are_not_lost_to_a_bad_connection() {
        let go = ["a", "broken", "c", "d"];
        // One that can't go in at all does not hold up the rest.
        let mut inn = Vec::new();
        add_each(&go, |n| {
            if n.contains(&"broken") {
                return Err("conflicting dependencies".into());
            }
            inn.extend(n.iter().map(|x| x.to_string()));
            Ok(())
        })
        .unwrap();
        assert_eq!(inn, ["a", "c", "d"]);
        // The connection drops, or an update begins, in the middle: again later.
        for why in ["failed retrieving file 'c.pkg'", "unable to lock database", "failed to run transaction hooks"] {
            let r = add_each(&go, |n| if n.contains(&"broken") { Err("conflicting dependencies".into()) } else if n[0] == "a" { Ok(()) } else { Err(why.into()) });
            assert!(r.is_err(), "{why}");
        }
    }

    #[test]
    fn an_open_program_is_seen_by_its_name() {
        let proc = std::env::temp_dir().join(format!("discovery-proc-{}", std::process::id()));
        for (pid, comm) in [("812", "bash\n"), ("4100", "firefox\n"), ("4177", "Isolated Web Co\n"), ("self", "firefox-esr\n")] {
            std::fs::create_dir_all(proc.join(pid)).unwrap();
            std::fs::write(proc.join(pid).join("comm"), comm).unwrap();
        }
        assert!(program_open(&proc, &["firefox", "firefox-bin"]));
        assert!(!program_open(&proc, &["zen", "zen-bin"]));
        // Only real processes count, not other folders in /proc.
        assert!(!program_open(&proc, &["firefox-esr"]));
        assert!(!program_open(&proc.join("none"), &["firefox"]));
        let _ = std::fs::remove_dir_all(&proc);
    }

    #[test]
    fn source_downloads_for_aur_builds_get_a_stall_limit() {
        // makepkg reads the file with bash after its own makepkg.conf.
        let script = format!(
            r#"DLAGENTS=('file::/usr/bin/curl -qgC - -o %o %u' 'https::/usr/bin/curl -qgb "" -fLC - --retry 3 --retry-delay 3 -o %o %u' 'rsync::/usr/bin/rsync --no-motd -z %u %o')
set -eu
{MAKEPKG_STALL_CONF}
printf '%s\n' "${{DLAGENTS[@]}}"; echo "left over: ${{_i-none}}""#
        );
        let Ok(o) = util::run(&["bash", "-c", &script]) else { return };
        assert_eq!(o.code, 0, "{}", o.err);
        let lines: Vec<&str> = o.out.lines().collect();
        assert_eq!(lines[0], "file::/usr/bin/curl -qgC - -o %o %u", "a local file needs no limit");
        assert_eq!(lines[1], r#"https::/usr/bin/curl --connect-timeout 30 --speed-limit 1024 --speed-time 60 -qgb "" -fLC - --retry 3 --retry-delay 3 -o %o %u"#);
        assert_eq!(lines[2], "rsync::/usr/bin/rsync --no-motd -z %u %o");
        assert_eq!(lines[3], "left over: none");
    }

    #[test]
    fn a_radeon_with_its_own_memory_runs_local_ai() {
        let top = std::env::temp_dir().join(format!("dos-drm-{}", std::process::id()));
        let card = |n: &str, vendor: &str, vram: u64| {
            let d = top.join(n).join("device");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("vendor"), format!("{vendor}\n")).unwrap();
            std::fs::write(d.join("mem_info_vram_total"), format!("{vram}\n")).unwrap();
        };
        card("card0", "0x1002", 512 << 20); // Radeon 610M inside the processor
        std::fs::create_dir_all(top.join("card0-HDMI-A-3")).unwrap();
        assert!(!big_gpu(&top));
        card("card1", "0x1002", 16 << 30); // RX 9070 XT
        assert!(big_gpu(&top));
        let _ = std::fs::remove_dir_all(&top);
    }
    use crate::catalog::{Actions, Job};

    #[test]
    fn damaged_flatpak_store_is_recognised_and_said_plainly() {
        let ev = "'flatpak install --system --noninteractive --or-update flathub com.github.tchx84.Flatseal' failed (exit 1): Error: Failed to install org.gnome.Platform: Failed to read commit ac43a2: No such metadata object 903f48.dirtree";
        assert!(flatpak_store_damaged(ev));
        assert_eq!(plain_error(ev), STORE_DAMAGED);
        assert!(!flatpak_store_damaged("Error: Nothing matches com.example.Nope in remote flathub"));
        assert!(plain_error("'flatpak install x' failed (exit 1): Error: Unable to connect to dl.flathub.org").contains("online"));
        assert!(plain_error("'pacman -S x' failed (exit 1): error: target not found: x").contains("after the next DiscoveryOS update"));
        assert!(plain_error("'pacman -S x' failed (exit 1): error: failed to commit transaction (conflicting files)").contains("Try again"));
        assert_eq!(plain_error("could not add the Flathub app source"), "could not add the Flathub app source");
    }

    #[test]
    fn a_shortcut_the_person_uses_is_seen() {
        let home = std::env::temp_dir().join(format!("discovery-shortcut-taken-{}", std::process::id()));
        assert!(!shortcut_taken(&home, &["Super", "Shift"], "e"));
        add_shortcut(&home, &["Super"], "e", "files").unwrap();
        add_shortcut(&home, &["Super", "Shift"], "a", "local-ai").unwrap();
        assert!(!shortcut_taken(&home, &["Super", "Shift"], "e"));
        add_shortcut(&home, &["Shift", "Super"], "E", "mine").unwrap();
        assert!(shortcut_taken(&home, &["Super", "Shift"], "e"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn dictation_shortcut_is_added_once() {
        let home = std::env::temp_dir().join(format!("discovery-shortcut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let p = home.join(".config/cosmic/com.system76.CosmicSettings.Shortcuts/v1/custom");
        dictation_shortcut(&home).unwrap();
        let first = std::fs::read_to_string(&p).unwrap();
        assert!(first.starts_with("{\n") && first.contains("key: \"h\"") && first.trim_end().ends_with('}'));
        dictation_shortcut(&home).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), first, "added only once");
        // Someone's own shortcuts are kept.
        std::fs::write(&p, "{\n    (modifiers: [Super], key: \"t\"): Spawn(\"cosmic-term\")\n}").unwrap();
        dictation_shortcut(&home).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert!(t.contains("cosmic-term\"),\n") && t.contains("discovery dictate") && t.trim_end().ends_with('}'), "{t}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn newest_offline_copy_is_picked() {
        let listing = r#"<a href="wikipedia_en_top_maxi_2025-11.zim">x</a> <a href="wikipedia_en_top_maxi_2026-02.zim">x</a>
<a href="wikipedia_en_top_maxi_2026-02.zim.torrent">t</a> <a href="wikipedia_en_top_nopic_2026-05.zim">n</a> <a href="../">up</a>"#;
        assert_eq!(latest_zim(listing, "wikipedia_en_top_maxi").as_deref(), Some("wikipedia_en_top_maxi_2026-02.zim"));
        assert_eq!(latest_zim(listing, "wikipedia_en_top"), None, "a shorter name never matches a longer one");
        assert_eq!(latest_zim(listing, "gutenberg_en_all"), None);
    }

    #[test]
    fn only_this_copys_unfinished_downloads_are_cleared() {
        // A copy with a shorter name never takes a longer-named one's half-finished file.
        assert!(zim_part_of("wikipedia_en_all_2026-02.zim.part", "wikipedia_en_all"));
        assert!(!zim_part_of("wikipedia_en_all_maxi_2026-02.zim.part", "wikipedia_en_all"));
        assert!(!zim_part_of("wikipedia_en_all_nopic_2026-02.zim.part", "wikipedia_en_all"));
        assert!(zim_part_of("wikipedia_en_all_maxi_2026-02.zim.part", "wikipedia_en_all_maxi"));
        // Finished copies and other files are never touched.
        assert!(!zim_part_of("wikipedia_en_all_2026-02.zim", "wikipedia_en_all"));
        assert!(!zim_part_of("wikipedia_en_all_notes.part", "wikipedia_en_all"));
    }

    #[test]
    fn a_copy_part_way_here_is_carried_on_with_when_a_newer_month_comes_out() {
        let listing = r#"<a href="wikipedia_en_all_maxi_2026-02.zim">x</a> <a href="wikipedia_en_all_maxi_2026-05.zim">x</a>"#;
        let p = "wikipedia_en_all_maxi";
        let here = |name: &str, size: u64| vec![(name.to_string(), size), ("notes.txt".to_string(), 9 << 30)];
        // Nothing here yet: the newest.
        assert_eq!(zim_to_fetch(listing, p, &[]).as_deref(), Some("wikipedia_en_all_maxi_2026-05.zim"));
        // 60 GB of February is here and February is still offered: keep going with it.
        assert_eq!(zim_to_fetch(listing, p, &here("wikipedia_en_all_maxi_2026-02.zim.part", 60 << 30)).as_deref(), Some("wikipedia_en_all_maxi_2026-02.zim"));
        // A month no longer offered, or one barely begun, gives way to the newest.
        assert_eq!(zim_to_fetch(listing, p, &here("wikipedia_en_all_maxi_2025-11.zim.part", 60 << 30)).as_deref(), Some("wikipedia_en_all_maxi_2026-05.zim"));
        assert_eq!(zim_to_fetch(listing, p, &here("wikipedia_en_all_maxi_2026-02.zim.part", 4096)).as_deref(), Some("wikipedia_en_all_maxi_2026-05.zim"));
        // Another copy's unfinished file is not this one's.
        assert_eq!(zim_to_fetch(listing, "wikipedia_en_all", &here("wikipedia_en_all_maxi_2026-02.zim.part", 60 << 30)), None);
    }

    #[test]
    fn a_finished_download_takes_its_real_name() {
        let d = std::env::temp_dir().join(format!("discovery-finish-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (part, done) = (d.join("a.zim.part"), d.join("a.zim"));
        std::fs::write(&part, b"all of it").unwrap();
        finish_download(&part, &done).unwrap();
        assert_eq!(std::fs::read(&done).unwrap(), b"all of it");
        assert!(!part.exists());
        // Nothing to finish is an error, and makes no empty file.
        assert!(finish_download(&part, &d.join("b.zim")).is_err());
        assert!(!d.join("b.zim").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn going_offline_or_getting_further_is_not_a_failed_try() {
        assert!(counts_as_try("'pacman -S x' failed (exit 1): error: target not found: x", true));
        // The connection went while it ran (a closed lid): tried again, not counted.
        assert!(!counts_as_try("'pacman -S x' failed (exit 1): error: failed retrieving file", false));
        // A big download that stopped but grew carries on next time.
        let partly = format!("wikipedia_en_all_maxi_2026-02.zim: 41 GB so far; {CARRIES_ON}");
        assert!(!counts_as_try(&partly, true));
        assert_eq!(plain_error(&partly), partly, "shown as it is");
    }

    #[test]
    fn a_stopped_offline_copy_that_got_further_is_not_a_failed_try() {
        let further = download_stopped("wiki_2026-02.zim", 40 << 30, 41 << 30, 56, "Recv failure: Connection reset by peer");
        assert!(!counts_as_try(&further, true) && !is_transient(&further), "{further}");
        // Nothing new arrived: why it failed is kept, and it counts as before.
        let stuck = download_stopped("wiki_2026-02.zim", 40 << 30, 40 << 30, 22, "The requested URL returned error: 404");
        assert!(counts_as_try(&stuck, true) && stuck.contains("404"), "{stuck}");
    }

    #[test]
    fn a_full_drive_is_not_blamed_on_the_connection() {
        for raw in [
            "'pacman -S x' failed (exit 1): error: Partition /usr too full: 90211 blocks needed, 512 blocks free | error: failed to commit transaction (not enough free disk space)",
            "'pacman -S x' failed (exit 1): error: failed retrieving file 'x.pkg.tar.zst' from archive.archlinux.org : Failure writing output to destination | error: failed to retrieve some files",
            "an Android app store could not be downloaded: 'curl' failed (exit 23): curl: (23) Failed writing body",
            "'flatpak install x' failed (exit 1): error: Failed to install org.x: min-free-space-size 500MB would be exceeded",
            "wiki.zim needs 24 GB free and the drive has 3 GB; free some room and it is tried again",
        ] {
            assert!(plain_error(raw).contains("too full"), "{raw}");
        }
        assert!(plain_error("'pacman -S x' failed (exit 1): error: failed retrieving file 'x'").contains("online"));
    }

    #[test]
    fn aur_recipe_needs() {
        let si = "pkgbase = system76-keyboard-configurator\n\tpkgver = 1.3.12\n\tmakedepends = cargo\n\tmakedepends = systemd\n\tdepends = gtk3\n\tdepends = hidapi>=0.10\n\tdepends = xz\n\toptdepends = foo: bar\n\npkgname = system76-keyboard-configurator\n";
        assert_eq!(srcinfo_needs(si), vec!["cargo", "systemd", "gtk3", "hidapi", "xz"]);
        let j = Job::new("x", "x", Actions { run: vec!["aur:system76-keyboard-configurator".into()], ..Default::default() });
        assert!(needs_network(&j, &[]));
    }

    #[test]
    fn firewall_and_kiwix_folder_work_offline() {
        let j = Job::new("x", "x", Actions { run: vec!["firewall:ssh".into()], ..Default::default() });
        assert!(!needs_network(&j, &[]));
        let j = Job::new("x", "x", Actions { run: vec!["zim:other/archlinux_en_all_maxi".into()], ..Default::default() });
        assert!(needs_network(&j, &[]));
    }

    #[test]
    fn damaged_queue_is_left_alone() {
        let d = std::env::temp_dir().join(format!("discovery-unit-queue-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let l = Layout { top: d.join("top"), esp: d.join("esp"), state: d.join("state"), logdir: d.join("log"), run: d.join("run") };
        // A first run with no list starts one.
        edit_queue(&l, |q| {
            q.jobs.push(Job::new("app/vlc", "VLC", Actions::default()));
            Ok(())
        })
        .unwrap();
        assert!(Queue::read(&queue_file(&l)).unwrap().unwrap().has("app/vlc"));
        std::fs::write(queue_file(&l), b"{\"user\": \"al\", \"jobs\": [").unwrap();
        assert!(edit_queue(&l, |_| Ok(())).is_err());
        assert_eq!(std::fs::read(queue_file(&l)).unwrap(), b"{\"user\": \"al\", \"jobs\": [", "byte for byte unchanged");
        // A run that stops on an error does not leave "being set up" on show.
        Status { state: "working".into(), current: "VLC".into(), detail: "1 GB of 2 GB".into(), total: 1, ..Default::default() }.save(&l);
        assert!(run_queue(&l).is_err(), "the worker reports it too");
        assert_eq!(Status::load(&l).unwrap(), Status { state: "waiting".into(), total: 1, ..Default::default() });
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn local_ai_context_fits_the_memory() {
        const G: u64 = 1 << 30;
        assert_eq!(ollama_context_for(16 * G, 91 * G), 32_768); // a 16 GB card in a desktop with plenty of memory
        assert_eq!(ollama_context_for(12 * G, 16 * G), 16_384);
        assert_eq!(ollama_context_for(24 * G, 64 * G), 32_768);
        assert_eq!(ollama_context_for(8 * G, 16 * G), 8_192);
        assert_eq!(ollama_context_for(0, 16 * G), 8_192); // a laptop, on the processor
        assert_eq!(ollama_context_for(0, 64 * G), 16_384);
        assert!(ollama_context_for(0, 0) > 4_096, "never Ollama's 4096, which the chat page's own instructions overflow");
    }

    fn failed(id: &str, pacman: &[&str], at: i64) -> Job {
        let mut j = Job::new(id, id, Actions { pacman: pacman.iter().map(|s| s.to_string()).collect(), ..Default::default() });
        j.attempts = MAX_ATTEMPTS;
        j.failed_at = at;
        j.error = Some("x".into());
        j
    }

    #[test]
    fn what_failed_comes_back_by_itself() {
        let c = crate::catalog::Catalog::built_in();
        let day = 86_400;
        // A list written by 5.55: Android asked for bindfs, which pacman never has.
        let mut old = failed("android/waydroid", &["waydroid", "python-requests", "python-tqdm", "bindfs"], 0);
        old.actions.run = vec!["waydroid-init".into()];
        let mut q = Queue { user: "pat".into(), jobs: vec![old, failed("x/unknown", &["nothing"], 0)], build: String::new() };
        assert!(revive(&mut q, &c, "5.59", 1000));
        let a = &q.jobs[0];
        assert!(!a.actions.pacman.contains(&"bindfs".to_string()), "today's catalog replaces the old package names");
        assert_eq!((a.attempts, a.failed_at, q.build.as_str()), (0, 0, "5.59"));
        assert_eq!(q.jobs[1].attempts, 0, "a new build tries everything once more");
        // Same build: nothing until a day has passed, then three days, then a week.
        let mut q = Queue { user: "pat".into(), jobs: vec![failed("x/unknown", &["nothing"], 1000)], build: "5.59".into() };
        assert!(!revive(&mut q, &c, "5.59", 1000 + day - 1));
        assert_eq!(next_retry(&q), Some(1000 + day));
        assert!(revive(&mut q, &c, "5.59", 1000 + day));
        assert_eq!((q.jobs[0].attempts, q.jobs[0].rounds), (0, 1));
        q.jobs[0].attempts = MAX_ATTEMPTS;
        q.jobs[0].failed_at = 5000;
        assert!(!revive(&mut q, &c, "5.59", 5000 + 2 * day));
        assert!(revive(&mut q, &c, "5.59", 5000 + 3 * day));
        // A clock that jumped back does not leave it waiting for years.
        q.jobs[0].attempts = MAX_ATTEMPTS;
        q.jobs[0].failed_at = 9_000_000;
        assert!(revive(&mut q, &c, "5.59", 100));
        // Finished apps and apps that never failed are left as they are.
        let mut done = failed("y", &["p"], 0);
        done.done = true;
        let mut q = Queue { user: "pat".into(), jobs: vec![done, Job::new("z", "z", Actions::default())], build: "5.59".into() };
        assert!(!revive(&mut q, &c, "5.59", 99 * day));
    }

    #[test]
    fn errors_say_what_happens_next() {
        // The 5.55 desktop: one package pacman does not have.
        let p = plain_error("'pacman -S --needed --noconfirm waydroid python-requests python-tqdm bindfs' failed (exit 1): warning: python-requests-2.34.2-1 is up to date -- skipping | error: target not found: bindfs");
        assert!(p.contains("isn't offered") && !p.contains("Try again"), "{p}");
        // Its hotspot: the server's name could not be looked up for a moment.
        for raw in [
            "'pacman -S x' failed (exit 1): error: failed retrieving file 'steam.pkg.tar.zst' from archive.archlinux.org : Resolving timed out after 10005 milliseconds",
            "'pacman -S x' failed (exit 1): warning: fatal error from archive.archlinux.org, skipping for the remainder of this transaction | error: failed to commit transaction (invalid url for server)",
            "microG could not be added to Android; it is tried again later: 'env python3 main.py' failed (exit 1): requests.exceptions.ConnectionError: HTTPSConnectionPool(host='github.com', port=443): Max retries exceeded",
            "the chat page (Open WebUI) could not be downloaded: 'uv tool install' failed (exit 2): error: Failed to fetch: `https://pypi.org/simple/open-webui/`",
        ] {
            assert!(is_transient(raw), "{raw}");
            assert!(worth_another_go(raw));
        }
        assert!(worth_another_go("error: failed to commit transaction (invalid or corrupted package)"));
        assert!(!worth_another_go("error: target not found: bindfs"));
        assert!(plain_error("it needs Android, which isn't set up yet").ends_with("tried again by itself"));
        assert!(behind_sign_in_page("portal\n") && !behind_sign_in_page("full\n") && !behind_sign_in_page("limited\n"));
    }

    /// Run the microG swap with steps that only write down what was asked,
    /// failing the ones named in `fail`.
    fn swap_with(fail: &[&str]) -> (Vec<String>, Result<()>) {
        let mut asked = Vec::new();
        let r = swap_microg(|what, bundle| {
            let s = format!("{what} {bundle}");
            asked.push(s.clone());
            if fail.contains(&s.as_str()) { Err("no".into()) } else { Ok(()) }
        });
        (asked, r)
    }

    #[test]
    fn the_microg_swap_takes_nothing_out_before_the_small_bundle_is_here() {
        let (asked, r) = swap_with(&[]);
        assert!(r.is_ok());
        assert_eq!(asked, ["fetch Minimal", "remove Standard", "install Minimal"]);
        // Offline: Android is left exactly as it was, and the words say so.
        let (asked, r) = swap_with(&["fetch Minimal"]);
        assert_eq!(asked, ["fetch Minimal"]);
        let said = r.unwrap_err().0;
        assert!(said.contains("nothing was changed"), "{said}");
        assert_eq!(plain_error(&said), said, "shown as it is");
        // The old bundle would not come out: nothing more is tried.
        let (asked, r) = swap_with(&["remove Standard"]);
        assert_eq!(asked, ["fetch Minimal", "remove Standard"]);
        assert!(r.is_err());
    }

    #[test]
    fn a_microg_swap_that_fails_half_way_puts_the_old_bundle_back() {
        let (asked, r) = swap_with(&["install Minimal"]);
        assert_eq!(asked, ["fetch Minimal", "remove Standard", "install Minimal", "install Standard"]);
        // Still an error, so the note that the small bundle is in is not written.
        assert!(r.unwrap_err().0.contains("the old one was put back"));
        let (asked, r) = swap_with(&["install Minimal", "install Standard"]);
        assert_eq!(asked.len(), 4);
        assert!(r.unwrap_err().0.contains("could not be added again"));
    }

    /// The fetch step reaches into waydroid_script (stuff/microg.py). Run it
    /// for real against the copy in this source tree, with a stand-in for the
    /// network that hands over the wrong file: the script's own checksum must
    /// refuse it and keep nothing. Skipped where there is no python3 or no
    /// iso/ folder (the ISO build's copy of the source).
    #[test]
    fn the_microg_fetch_step_is_the_scripts_own_checked_download() {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs").join(WAYDROID_SCRIPT.trim_start_matches('/'));
        let Some(real) = script.parent().and_then(|d| d.canonicalize().ok()) else { return };
        if !util::have("python3") {
            return;
        }
        let d = std::env::temp_dir().join(format!("discovery-microg-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        for part in ["stuff", "tools"] {
            std::os::unix::fs::symlink(real.join(part), d.join(part)).unwrap();
        }
        std::fs::write(d.join("requests.py"), "class _R:\n    headers = {}\n    def iter_content(self, n):\n        return [b'a sign-in page']\ndef get(url, **kw):\n    open(__file__ + '.asked', 'a').write(url + '\\n')\n    return _R()\n").unwrap();
        std::fs::write(d.join("tqdm.py"), "class tqdm:\n    n = 0\n    def __init__(self, **kw):\n        pass\n    def update(self, n):\n        pass\n    def close(self):\n        pass\n").unwrap();
        let cache = format!("XDG_CACHE_HOME={}", d.join("cache").display());
        // -B: the test leaves no __pycache__ folders in the source tree.
        let Ok(o) = util::run(&["env", &cache, "USER=root", "python3", "-I", "-B", "-c", MICROG_FETCH, util::path_str(&d), "Minimal"]) else { return };
        assert_ne!(o.code, 0, "the wrong file must not count as fetched");
        assert!(o.err.contains("MinMicroG-Minimal.zip could not be downloaded"), "{}", o.err);
        assert!(is_transient(&o.err), "and it reads as a download that failed");
        let asked = std::fs::read_to_string(d.join("requests.py.asked")).unwrap_or_default();
        assert_eq!(asked.lines().count(), 3, "three goes, as the script does for an install");
        assert!(asked.lines().all(|u| u.ends_with(".zip") && u.contains("MinMicroG-Minimal-")), "{asked}");
        assert!(!d.join("cache/waydroid-script/downloads/MinMicroG-Minimal.zip").exists(), "nothing wrong is kept for the install to find");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Every named step the catalog (and the installer's hardware choices)
    /// can put on the list, and whether it needs the internet. A new step
    /// goes here too, which is the moment to decide whether it also belongs
    /// in LOCAL_STEPS: left out of it, a step that works offline waits for a
    /// network it does not need.
    #[test]
    fn every_catalog_step_says_whether_it_needs_the_internet() {
        const LOCAL: [&str; 5] = ["solaar-buttons", "firefox-smartcard", "kiwix-folder", "firewall:", "a11y:"];
        const NETWORK: [&str; 11] = ["waydroid-init", "android-arm", "android-microg", "android-app:", "zim:", "aur:", "ai-engine", "ai-webui", "claude-code", "handy", "firmware-updates"];
        let known = |list: &[&str], step: &str| list.iter().any(|k| if k.ends_with(':') { step.starts_with(k) } else { step == *k });
        let c = crate::catalog::Catalog::built_in();
        let apps: Vec<String> = c.apps().map(|a| a.id.clone()).collect();
        let parts: Vec<String> = c.extras.iter().flat_map(|e| e.parts.iter().map(move |p| format!("{}/{}", e.id, p.id))).collect();
        let mut steps: Vec<String> = c.queue("pat", &apps, &parts).jobs.into_iter().flat_map(|j| j.actions.run).collect();
        steps.extend(["nvidia-extras", "firmware-updates"].map(String::from)); // added by the installer
        assert!(steps.len() > 20);
        for s in steps {
            let (local, network) = (known(&LOCAL, &s), known(&NETWORK, &s) || s == "nvidia-extras");
            assert!(local != network, "the step '{s}' is new: say here whether it needs the internet");
            let job = Job::new("x", "x", Actions { run: vec![s.clone()], ..Default::default() });
            assert_eq!(needs_network(&job, &[]), network, "{s}");
            // And how big it is, so that the small ones go first.
            assert_eq!(estimate_mb(&job) > 0, network, "{s}");
        }
    }

    #[test]
    fn a_new_build_starts_the_waits_over_and_leaves_fresh_jobs_alone() {
        let c = crate::catalog::Catalog::built_in();
        let mut late = failed("x/unknown", &["nothing"], 1000);
        late.rounds = 2;
        late.waits = 30;
        let mut once = Job::new("x/other", "x", Actions::default());
        once.attempts = 1;
        once.waits = 4;
        let fresh = Job::new("x/fresh", "x", Actions::default());
        let mut q = Queue { user: "pat".into(), jobs: vec![late, once, fresh], build: "5.80".into() };
        assert!(revive(&mut q, &c, "5.81", 2000));
        for j in &q.jobs {
            assert_eq!((j.attempts, j.waits, j.rounds, j.failed_at), (0, 0, 0, 0), "{}", j.id);
        }
        assert_eq!(q.build, "5.81");
        // The same build again changes nothing, so nothing is retried for ever.
        assert!(!revive(&mut q, &c, "5.81", 3000));
        // Without a build number (the release file could not be read) the
        // waits still run: a week after the third round, not before.
        let mut late = failed("x/unknown", &["nothing"], 1000);
        late.rounds = 5;
        let mut q = Queue { user: "pat".into(), jobs: vec![late], build: "5.81".into() };
        assert!(!revive(&mut q, &c, "", 1000 + 7 * 86_400 - 1));
        assert!(revive(&mut q, &c, "", 1000 + 7 * 86_400));
        assert_eq!((q.jobs[0].attempts, q.jobs[0].rounds, q.build.as_str()), (0, 6, "5.81"));
    }

    #[test]
    fn a_changed_catalog_entry_reaches_a_job_and_is_then_settled() {
        let c = crate::catalog::Catalog::built_in();
        // Tried once with an older build's package names, and one never tried.
        let mut tried = Job::new("android/waydroid", "Android", Actions { pacman: vec!["waydroid".into(), "bindfs".into()], ..Default::default() });
        tried.attempts = 1;
        let untried = Job::new("app/solaar", "Solaar", Actions { flatpak: vec!["io.github.pwr_solaar.solaar".into()], ..Default::default() });
        let mut q = Queue { user: "pat".into(), jobs: vec![tried, untried], build: "5.81".into() };
        assert!(revive(&mut q, &c, "5.81", 1000));
        assert_eq!(q.jobs[0].attempts, 0);
        assert_eq!(Some(&q.jobs[0].actions), c.actions_for("android/waydroid").as_ref());
        assert_eq!(q.jobs[1].actions.pacman, vec!["solaar".to_string()]);
        // Now the list matches the catalog: a second look changes nothing.
        // (If it did, the job's tries would start over at every run.)
        assert!(!revive(&mut q, &c, "5.81", 1001));
    }

    #[test]
    fn only_some_steps_need_the_internet() {
        let local = Job::new("x", "x", Actions { run: vec!["solaar-buttons".into()], enable: vec!["a.service".into()], ..Default::default() });
        let net = Job::new("y", "y", Actions { flatpak: vec!["org.x".into()], ..Default::default() });
        assert!(!needs_network(&local, &[]));
        assert!(needs_network(&net, &[]));
    }

    #[test]
    fn smallest_first_and_android_after_its_base() {
        use crate::catalog::Actions;
        let run = |r: &[&str]| Actions { run: r.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let pac = |p: &[&str]| Actions { pacman: p.iter().map(|s| s.to_string()).collect(), ..Default::default() };
        let q = Queue {
            user: "pat".into(),
            jobs: vec![
                Job::new("library/wtop", "Wikipedia", run(&["zim:wikipedia/wikipedia_en_top_maxi"])),
                Job::new("library/archwiki", "Arch Wiki", run(&["zim:other/archlinux_en_all_maxi"])),
                Job::new("games/steam", "Steam", pac(&["lib32-vulkan-radeon", "steam"])),
                Job::new("android/clipboard", "Copy and paste", pac(&["python-pyclip", "wl-clipboard"])),
                Job::new("android/waydroid", "Android", Actions { pacman: vec!["waydroid".into()], run: vec!["waydroid-init".into()], ..Default::default() }),
                Job::new("dev/helix", "Helix", pac(&["helix"])),
                Job::new("always/zen", "Zen", Actions { flatpak: vec!["app.zen_browser.zen".into()], ..Default::default() }),
            ],
            build: String::new(),
        };
        let o = work_order(&q);
        let pos = |id: &str| o.iter().position(|x| x == id).unwrap();
        assert_eq!(o[0], "always/zen");
        assert!(pos("dev/helix") < pos("games/steam"));
        assert!(pos("library/archwiki") < pos("games/steam"));
        assert!(pos("games/steam") < pos("library/wtop"));
        assert!(pos("android/waydroid") < pos("android/clipboard"), "{o:?}");
    }

    #[test]
    fn lock_and_network_errors_are_transient_and_plain() {
        let lock = "could not refresh the package list: 'pacman -Sy --noconfirm' failed (exit 1): error: failed to synchronize all databases (unable to lock database)";
        assert!(is_transient(lock));
        assert!(plain_error(lock).starts_with("another install was running"));
        assert!(!is_transient("'pacman -S x' failed (exit 1): error: target not found: x"));
        for raw in [lock, "the build tools could not be installed: 'pacman -S --needed base-devel git' failed (exit 1): error: could not lock database: File exists | if you're sure a package manager is not already running, you can remove /usr/lib/discovery/pacman/db.lck"] {
            let p = plain_error(raw);
            assert!(!p.contains('\'') && !p.contains('/') && !p.contains("pacman"), "{p}");
        }
    }

    #[test]
    fn status_counts() {
        let mut q = Queue { user: "al".into(), jobs: vec![], build: String::new() };
        for (i, n) in ["Zen", "Steam", "Kiwix"].iter().enumerate() {
            let mut j = Job::new(&format!("j{i}"), n, Actions::default());
            j.done = i == 0;
            j.attempts = if i == 2 { MAX_ATTEMPTS } else { 0 };
            q.jobs.push(j);
        }
        let s = Status::of(&q, "working", "Steam");
        assert_eq!((s.done, s.total), (1, 3));
        assert_eq!(s.failed, vec!["Kiwix".to_string()]);
        assert_eq!(q.pending(), 1);
    }

    #[test]
    fn android_version_of_the_image() {
        assert_eq!(waydroid_android_version("ro.build.version.release=13\n", ""), "13");
        assert_eq!(waydroid_android_version("ro.build.version.release=11\n", "lineage-20"), "11");
        assert_eq!(waydroid_android_version("", "system_ota = https://ota.waydro.id/system/lineage/waydroid_x86_64/VANILLA.json"), "11");
        assert_eq!(waydroid_android_version("", "system_ota = https://ota.waydro.id/system/lineage-20/waydroid_x86_64/VANILLA.json"), "13");
    }
}
