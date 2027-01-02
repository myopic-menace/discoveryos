//! The crash catcher (5.149): when an app the person was using stops by
//! itself, one calm notice offers a bug report that is already filled in.
//!
//! systemd-coredump keeps a file for every crash and writes one line in the
//! journal. A path unit in the session (discovery-crash.path) watches the
//! folder, so nothing runs and nothing is asked until something crashes.
//! Most crashes are nobody's business but the program's own (helpers, build
//! tools, games, things run in a terminal): when in doubt, nothing is said.
//!
//! Nothing private leaves the journal: the command line is only looked at to
//! tell a browser's helper from the browser, and never kept. A report holds
//! the app's name and version, how it stopped, and names of functions.

use crate::notice::one_line;
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

/// "Process N (name) of user N dumped core."
pub const MESSAGE_ID: &str = "fc2e22bc6ee647b6b90729ab34a250b1";
/// The only parts of a crash's journal entry that are asked for.
pub const FIELDS: &str = "_UID,MESSAGE,COREDUMP_UID,COREDUMP_SIGNAL,COREDUMP_EXE,COREDUMP_COMM,COREDUMP_CMDLINE,COREDUMP_USER_UNIT,COREDUMP_CGROUP";
/// More apps than this at once is not one app's fault (the desktop ended,
/// the graphics driver started over): nothing is said.
pub const AT_ONCE: usize = 2;
const DAY: i64 = 86_400;

// ---------------------------------------------------------------- the journal

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Crash {
    /// When it was written down, in microseconds.
    pub at: u64,
    pub signal: i32,
    pub exe: String,
    pub comm: String,
    pub unit: String,
    pub cgroup: String,
    /// One of a browser's own helpers (a tab, the graphics part).
    pub helper: bool,
    /// Where in the program it stopped: functions and libraries.
    pub frames: Vec<String>,
}

/// One field: text, bytes (when it holds control characters), or the first of several.
fn field(v: &Value, key: &str) -> String {
    fn text(v: &Value) -> String {
        match v {
            Value::String(s) => s.clone(),
            Value::Array(a) if a.first().is_some_and(|x| x.is_number()) => {
                let b: Vec<u8> = a.iter().filter_map(|n| n.as_u64().and_then(|n| u8::try_from(n).ok())).collect();
                String::from_utf8_lossy(&b).to_string()
            }
            Value::Array(a) => a.first().map(text).unwrap_or_default(),
            _ => String::new(),
        }
    }
    v.get(key).map(text).unwrap_or_default()
}

/// The crashes of user `uid` in `journalctl -o json`. Everyone else's are left out.
pub fn parse_journal(out: &str, uid: u32) -> Vec<Crash> {
    let mut all = Vec::new();
    for l in out.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        let number = |key: &str| field(&v, key).trim().parse::<u32>().ok();
        // _UID is who wrote it, which journald itself notes: systemd, as root
        // or as the program's owner. Anyone else could only have made it up.
        if number("COREDUMP_UID") != Some(uid) || ![Some(0), Some(uid)].contains(&number("_UID")) {
            continue;
        }
        let cmd = field(&v, "COREDUMP_CMDLINE");
        all.push(Crash {
            at: field(&v, "__REALTIME_TIMESTAMP").parse().unwrap_or(0),
            signal: field(&v, "COREDUMP_SIGNAL").trim().parse().unwrap_or(0),
            exe: field(&v, "COREDUMP_EXE").trim_end_matches(" (deleted)").to_string(),
            comm: field(&v, "COREDUMP_COMM"),
            unit: field(&v, "COREDUMP_USER_UNIT"),
            cgroup: field(&v, "COREDUMP_CGROUP"),
            helper: cmd.split_whitespace().any(|a| a.trim_start_matches(['\'', '"']).starts_with("--type=") || a == "-contentproc"),
            frames: frames(&field(&v, "MESSAGE")),
        });
    }
    all
}

/// The first thread's functions in systemd's message, without addresses.
fn frames(message: &str) -> Vec<String> {
    let fine = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.:~<>@$+-,&*() []=!|^%{}#".contains(c));
    let mut out = Vec::new();
    let mut lines = message.lines().map(str::trim).skip_while(|l| !l.starts_with("Stack trace of thread"));
    lines.next();
    for l in lines.take_while(|l| l.starts_with('#')).take(12) {
        // "#0  0x00007f1c2a3b raise (libc.so.6 + 0x3e8f1)"
        let mut w = l.splitn(2, "0x");
        let Some(rest) = w.nth(1).and_then(|r| r.split_once(' ')).map(|r| r.1.trim()) else { continue };
        let Some((func, module)) = rest.rsplit_once(" (") else { continue };
        let module = module.split(" + ").next().unwrap_or("").trim_end_matches(')').rsplit('/').next().unwrap_or("");
        let func = if fine(func, 160) { func } else { "n/a" };
        let module = if fine(module, 60) { module } else { "n/a" };
        out.push(format!("{func} ({module})"));
    }
    out
}

/// Is one of the kept crashes this user's, and new? Their names say so
/// (core.NAME.UID.BOOT.PID.TIME.zst), so a crash of someone else, or a
/// clean-up of the folder, ends here without asking the journal.
pub fn kept_for(dir: &Path, uid: u32, since: i64) -> bool {
    let Ok(rd) = fs::read_dir(dir) else { return false };
    rd.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().to_string();
        let theirs = name.split('.').nth(2) == Some(uid.to_string().as_str());
        theirs && e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).is_some_and(|t| t.as_secs() as i64 >= since)
    })
}

// ---------------------------------------------------------------- which app

#[derive(Debug, Clone, Default, PartialEq)]
pub struct App {
    pub id: String,
    pub name: String,
    pub icon: String,
    flatpak: bool,
    /// Its program and other names it goes by, for comparing.
    words: Vec<String>,
    /// People run other programs from inside it (a terminal, a code editor).
    runs_others: bool,
}

/// Only letters and numbers, without what packages add to a program's name:
/// "gimp-3.0" is gimp, "zen-bin" is zen, "soffice.bin" is soffice.
impl App {
    /// From the app store, which can update it on its own.
    pub(crate) fn from_store(&self) -> bool {
        self.flatpak
    }
}

fn plain(name: &str) -> String {
    let mut n = name.to_lowercase();
    for end in [".sh", ".py", ".bin", "-bin", "-stable", "-wrapped", ".desktop"] {
        n = n.strip_suffix(end).unwrap_or(&n).to_string();
    }
    let n: String = n.chars().filter(|c| c.is_alphanumeric()).collect();
    let short = n.trim_end_matches(|c: char| c.is_ascii_digit());
    if short.len() >= 2 { short.to_string() } else { n }
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// One desktop entry; None for what the app list doesn't show.
pub fn parse_app(id: &str, text: &str) -> Option<App> {
    let mut f: BTreeMap<&str, &str> = BTreeMap::new();
    let mut inside = false;
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l == "[Desktop Entry]";
        } else if let (true, Some((k, v))) = (inside, l.split_once('=')) {
            f.entry(k.trim()).or_insert(v.trim());
        }
    }
    let get = |k: &str| f.get(k).copied().unwrap_or("");
    // A program that runs in a terminal has no window of its own to miss.
    if get("Type") != "Application" || get("Exec").is_empty() || ["NoDisplay", "Hidden", "Terminal"].iter().any(|k| get(k) == "true") {
        return None;
    }
    let name = one_line(get("Name"), 40);
    if name.is_empty() {
        return None;
    }
    let mut cmd: Vec<&str> = get("Exec").split_whitespace().map(|w| w.trim_matches('"')).collect();
    // DiscoveryOS's own question copies (perms.rs): the app comes after "--".
    if base(cmd[0]) == "discovery" {
        let at = cmd.iter().position(|w| *w == "--")?;
        cmd.drain(..=at);
    }
    let start = cmd.iter().position(|w| base(w) != "env" && !w.contains('='))?;
    let program = cmd[start];
    let flatpak = base(program) == "flatpak";
    let mut words = vec![plain(id.rsplit('.').next().unwrap_or(id)), plain(id), plain(get("StartupWMClass"))];
    if flatpak {
        words.extend(cmd.iter().filter_map(|w| w.strip_prefix("--command=")).map(|w| plain(base(w))));
    } else {
        words.push(plain(base(program)));
        // A command can be a link to the program that runs, as "local-ai" is.
        let at = if program.starts_with('/') { PathBuf::from(program) } else { Path::new("/usr/bin").join(program) };
        words.extend(fs::canonicalize(at).ok().and_then(|p| p.file_name().map(|n| plain(&n.to_string_lossy()))));
    }
    words.retain(|w| w.len() >= 2 && !interpreter(w) && !["app", "client", "desktop", "application", "browser", "sh", "bash"].contains(&w.as_str()));
    let kinds = get("Categories");
    let runs_others = kinds.split(';').any(|c| ["TerminalEmulator", "Development", "IDE", "Debugger"].contains(&c));
    let icon = get("Icon");
    let icon = if !icon.is_empty() && icon.len() <= 100 && icon.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) { icon } else { "dialog-information" };
    Some(App { id: id.to_string(), name, icon: icon.to_string(), flatpak, words, runs_others })
}

/// Where apps' entries are, the person's own first.
pub fn app_dirs(home: &Path) -> Vec<PathBuf> {
    vec![
        home.join(".local/share/applications"),
        home.join(".local/share/flatpak/exports/share/applications"),
        "/var/lib/flatpak/exports/share/applications".into(),
        "/usr/local/share/applications".into(),
        "/usr/share/applications".into(),
    ]
}

/// Every app the app list shows. The first folder's entry counts, also when it hides the app.
pub fn apps(dirs: &[PathBuf]) -> Vec<App> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for d in dirs {
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let file = e.file_name().to_string_lossy().to_string();
            let Some(id) = file.strip_suffix(".desktop") else { continue };
            if !seen.insert(id.to_string()) || fs::metadata(e.path()).map_or(true, |m| m.len() > 1 << 20) {
                continue;
            }
            out.extend(fs::read_to_string(e.path()).ok().and_then(|t| parse_app(id, &t)));
        }
    }
    out
}

/// Programs that run other people's programs: they only count when all of the app is gone.
fn interpreter(word: &str) -> bool {
    ["python", "gjs", "gjsconsole", "node", "electron", "java", "perl", "ruby", "mono", "dotnet", "seamonkey"].contains(&word)
}

/// The names a session unit gives its app, ready to compare with [`unit_id`].
///   app-ID@RANDOM.service (COSMIC, with every "-" as "_"), app-cosmic-ID-PID.scope,
///   app-flatpak-ID-NUMBER.scope, app-ID@autostart.service, dbus-:1.2-ID@0.service
fn names_in_unit(unit: &str) -> Vec<String> {
    let mut u = String::new();
    let mut rest = unit;
    while let Some(i) = rest.find("\\x") {
        u.push_str(&rest[..i]);
        match rest.get(i + 2..i + 4).and_then(|h| u8::from_str_radix(h, 16).ok()).filter(|b| b.is_ascii()) {
            Some(b) => {
                u.push(b as char);
                rest = &rest[i + 4..];
            }
            None => {
                u.push_str("\\x");
                rest = &rest[i + 2..];
            }
        }
    }
    u.push_str(rest);
    let name = if let Some(n) = u.strip_prefix("dbus-:") {
        n.split_once('-').and_then(|(_, n)| n.rsplit_once('@')).map(|(n, _)| n)
    } else if let Some(n) = u.strip_prefix("app-") {
        if let Some(n) = n.strip_suffix(".scope") {
            n.rsplit_once('-').map(|(n, _)| n)
        } else {
            n.strip_suffix(".service").map(|n| n.rsplit_once('@').map_or(n, |(n, _)| n))
        }
    } else {
        None
    };
    let Some(name) = name else { return Vec::new() };
    let mut out = vec![unit_id(name)];
    // Whoever started it may have put its own name in front.
    out.extend(name.split_once('-').map(|(_, n)| unit_id(n)));
    out
}

/// The app a session unit was started for.
pub(crate) fn app_of_unit<'a>(unit: &str, apps: &'a [App]) -> Option<&'a App> {
    names_in_unit(unit).iter().find_map(|n| apps.iter().find(|a| unit_id(&a.id) == *n))
}

fn unit_id(id: &str) -> String {
    id.replace('-', "_").to_lowercase()
}

/// Is `exe` the app's main program, going by its name and where it lives?
fn own_program(app: &App, exe: &str) -> bool {
    let b = plain(base(exe));
    if b.len() < 2 {
        return false;
    }
    app.words.iter().any(|w| *w == b || (b.len() >= 5 && w.ends_with(&b)))
        // /usr/lib/libreoffice/program/soffice.bin
        || Path::new(exe).parent().is_some_and(|d| d.components().any(|c| c.as_os_str().to_str().is_some_and(|c| c.len() >= 4 && app.words.contains(&plain(c)))))
}

/// Parts of an app, tools, and what games and Windows programs are made of.
fn not_an_app(c: &Crash) -> bool {
    let (path, b, comm) = (c.exe.to_lowercase(), base(&c.exe).to_lowercase(), c.comm.to_lowercase());
    c.helper
        || !c.exe.starts_with('/')
        || ["helper", "crash", "scanner", "thumbnail", "webprocess", "networkprocess", "gpuprocess", "plugin-container", "dbus-proxy", "handler", "updater", "daemon"].iter().any(|w| b.contains(w))
        || ["bwrap", "bash", "sh", "dash", "zsh", "fish", "xdg-open", "gdb", "ld", "cc1", "cc1plus", "rustc", "cargo", "make", "cmake", "ninja", "ffmpeg", "steam", "reaper"].contains(&b.as_str())
        || [&b, &comm].iter().any(|n| n.starts_with("wine") || n.ends_with(".exe") || n.starts_with("proton"))
        || ["/steamapps/", "/compatdata/", "/wine", "/proton", "pressure-vessel", "/target/debug/", "/target/release/", "/node_modules/", "/.cache/", "/.var/app/"].iter().any(|p| path.contains(p))
}

/// Where installed programs live: the system, a Flatpak, an open AppImage,
/// or a hidden folder of the home (apps that update themselves).
fn installed(exe: &str) -> bool {
    ["/usr/", "/opt/", "/app/", "/var/lib/", "/tmp/.mount_"].iter().any(|p| exe.starts_with(p)) || (exe.starts_with("/home/") && exe.split('/').nth(3).is_some_and(|d| d.starts_with('.')))
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub app: App,
    /// All of the app has to be gone, not only this program.
    whole: bool,
}

impl Found {
    pub fn still_there(&self, c: &Crash) -> bool {
        still_there(c, self.whole, Path::new("/sys/fs/cgroup"), Path::new("/proc"))
    }
}

/// The app the person lost, if this crash is one.
pub fn which(c: &Crash, apps: &[App]) -> Option<Found> {
    // Stopped by its own fault: bad instruction, trap, abort, bad memory,
    // arithmetic, forbidden call. Not asked to stop (QUIT) or over a limit.
    if ![4, 5, 6, 7, 8, 11, 31].contains(&c.signal) || not_an_app(c) || !installed(&c.exe) {
        return None;
    }
    // No app's unit: a service, a build, something from another session.
    let from = app_of_unit(&c.unit, apps)?;
    let word = plain(base(&c.exe));
    let runs_code = interpreter(&word) && c.exe.starts_with("/usr/");
    if from.flatpak {
        return (c.exe.starts_with("/app/") || runs_code).then(|| Found { app: from.clone(), whole: true });
    }
    if own_program(from, &c.exe) {
        return Some(Found { app: from.clone(), whole: false });
    }
    if from.runs_others {
        return None;
    }
    if runs_code {
        return Some(Found { app: from.clone(), whole: true });
    }
    // Opened by another app (a document double-clicked in Files). Of several
    // entries for one program, the shortest name is the program's own.
    let app = apps.iter().filter(|a| !a.flatpak && own_program(a, &c.exe)).min_by_key(|a| (a.name.len(), a.id.clone()))?;
    Some(Found { app: app.clone(), whole: false })
}

/// Is the app still there? Then only a part of it stopped, and it looked after that itself.
fn still_there(c: &Crash, whole: bool, cgroups: &Path, proc_: &Path) -> bool {
    if !c.cgroup.starts_with('/') || c.cgroup.split('/').any(|p| p == "..") || c.cgroup.trim_matches('/').is_empty() {
        return false;
    }
    let mut dirs = vec![cgroups.join(c.cgroup.trim_start_matches('/'))];
    while let Some(d) = dirs.pop() {
        for pid in fs::read_to_string(d.join("cgroup.procs")).unwrap_or_default().lines() {
            let Ok(exe) = fs::read_link(proc_.join(pid).join("exe")) else { continue };
            let exe = exe.to_string_lossy();
            let exe = exe.trim_end_matches(" (deleted)");
            if if whole { !["bwrap", "xdg-dbus-proxy"].contains(&base(exe)) } else { exe == c.exe } {
                return true;
            }
        }
        dirs.extend(fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()));
    }
    false
}

// ---------------------------------------------------------------- never nagging

/// What was said before, per app: when, and how often it was left unanswered since.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Said {
    #[serde(default)]
    apps: BTreeMap<String, (i64, u32)>,
    /// Crashes up to here were looked at.
    #[serde(default)]
    pub seen: u64,
}

pub(crate) fn state_dir(home: &Path) -> PathBuf {
    home.join(".local/state/discovery")
}

impl Said {
    pub fn load(home: &Path) -> Said {
        util::read_opt(&state_dir(home).join("crashes.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, home: &Path) -> util::Result<()> {
        fs::create_dir_all(state_dir(home))?;
        util::write_atomic(&state_dir(home).join("crashes.json"), serde_json::to_string(self).unwrap_or_default().as_bytes(), 0o600)
    }

    /// Once a day at most; left unanswered, once a week and then once a month.
    pub fn may(&self, id: &str, now: i64) -> bool {
        let Some((when, left)) = self.apps.get(id) else { return true };
        let gap = [1, 7, 30][(*left).min(2) as usize] * DAY;
        // A clock that was set back does not silence it for good.
        now - when >= gap || when - now > DAY
    }

    pub fn told(&mut self, id: &str, now: i64) {
        let left = self.apps.get(id).map_or(0, |a| a.1);
        self.apps.insert(id.to_string(), (now, left + 1));
        self.apps.retain(|_, a| now - a.0 < 60 * DAY);
    }

    pub fn answered(&mut self, id: &str) {
        if let Some(a) = self.apps.get_mut(id) {
            a.1 = 0;
        }
    }
}

// ---------------------------------------------------------------- the report

/// Everything a crash's bug report says. Kept in the person's own state
/// folder between the notice and Ground Control.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Facts {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// "3.0.4 from the COSMIC Store", "firefox 144.0-1", or nothing.
    pub version: String,
    pub signal: i32,
    pub when: String,
    pub frames: Vec<String>,
}

fn facts_file(home: &Path) -> PathBuf {
    state_dir(home).join("crash.json")
}

impl Facts {
    pub fn of(f: &Found, c: &Crash) -> Facts {
        Facts {
            id: one_line(&f.app.id, 80),
            name: f.app.name.clone(),
            icon: f.app.icon.clone(),
            version: version_of(&f.app, &c.exe),
            signal: c.signal,
            when: util::fmt_time((c.at / 1_000_000) as i64, "%Y-%m-%d %H:%M", true),
            frames: c.frames.clone(),
        }
    }

    pub fn save(&self, home: &Path) -> util::Result<()> {
        fs::create_dir_all(state_dir(home))?;
        util::write_atomic(&facts_file(home), serde_json::to_string(self).unwrap_or_default().as_bytes(), 0o600)
    }

    pub fn load(home: &Path) -> Option<Facts> {
        util::read_opt(&facts_file(home)).and_then(|t| serde_json::from_str(&t).ok())
    }

    pub fn forget(home: &Path) {
        let _ = fs::remove_file(facts_file(home));
    }

    /// What the report's sentence starts as.
    pub fn sentence(&self) -> String {
        format!("{} closed unexpectedly", self.name)
    }

    /// The part of the report about the crash.
    pub fn text(&self) -> String {
        let how = match self.signal {
            4 => "SIGILL (an instruction this processor doesn't have)",
            5 => "SIGTRAP (it stopped itself after an error)",
            6 => "SIGABRT (it stopped itself after an error)",
            7 => "SIGBUS (it lost the file or memory it was reading)",
            8 => "SIGFPE (a sum that can't be done)",
            11 => "SIGSEGV (it used memory it shouldn't)",
            31 => "SIGSYS (it asked for something it isn't allowed)",
            _ => "a crash",
        };
        let mut t = format!("App: {} ({})\nVersion: {}\nWhen: {}\nHow it stopped: {how}\n", self.name, self.id, if self.version.is_empty() { "not known" } else { &self.version }, self.when);
        if !self.frames.is_empty() {
            t.push_str("Where in the program:\n");
            for (i, f) in self.frames.iter().enumerate() {
                t.push_str(&format!("  {i}  {f}\n"));
            }
        }
        t
    }
}

/// The app's version, asked from whoever installed it.
fn version_of(app: &App, exe: &str) -> String {
    let said = if app.flatpak {
        util::run(&["flatpak", "info", "--", &app.id])
            .ok()
            .filter(|o| o.code == 0)
            .and_then(|o| o.out.lines().find_map(|l| l.trim().strip_prefix("Version:").map(|v| format!("{} from the COSMIC Store", v.trim()))))
    } else {
        util::run(&["pacman", "-Qqo", "--", exe])
            .ok()
            .filter(|o| o.code == 0)
            .and_then(|o| o.out.lines().next().map(str::to_string))
            .and_then(|p| util::run(&["pacman", "-Q", "--", p.trim()]).ok())
            .filter(|o| o.code == 0)
            .map(|o| o.out)
    };
    one_line(&said.unwrap_or_default(), 80)
}

#[cfg(test)]
mod tests {
    use super::*;

    const UID: u32 = 1000;

    fn entry(v: Value) -> String {
        format!("{v}\n")
    }

    fn crash(exe: &str, unit: &str) -> Crash {
        Crash { at: 1, signal: 11, exe: exe.into(), comm: base(exe).chars().take(15).collect(), unit: unit.into(), cgroup: "/x".into(), ..Default::default() }
    }

    fn list() -> Vec<App> {
        let e = |id: &str, name: &str, exec: &str, more: &str| parse_app(id, &format!("[Desktop Entry]\nType=Application\nName={name}\nExec={exec}\n{more}\n[Desktop Action x]\nName=No\nExec=no\n")).unwrap();
        vec![
            e("org.gimp.GIMP", "GIMP", "gimp-3.0 %U", "Categories=Graphics;"),
            e("com.system76.CosmicTerm", "Terminal", "cosmic-term", "Categories=COSMIC;System;TerminalEmulator;"),
            e("com.system76.CosmicFiles", "Files", "cosmic-files %U", ""),
            e("libreoffice-writer", "LibreOffice Writer", "libreoffice --writer %U", ""),
            e("libreoffice-startcenter", "LibreOffice", "libreoffice %U", ""),
            e("app.zen_browser.zen", "Zen Browser", "/usr/bin/discovery app-open app.zen_browser.zen -- /usr/bin/flatpak run --branch=stable --command=launch-script.sh --file-forwarding app.zen_browser.zen @@u %u @@", ""),
            e("google-chrome", "Google Chrome", "/usr/bin/google-chrome-stable %U", ""),
            e("steam", "Steam", "/usr/bin/steam %U", "Categories=Game;"),
            e("Hades", "Hades", "steam steam://rungameid/1145360", "Categories=Game;"),
            e("code-oss", "Code", "code-oss %F", "Categories=TextEditor;Development;IDE;"),
            e("solaar", "Solaar", "env FOO=1 solaar", ""),
            e("com.usebottles.bottles", "Bottles", "/usr/bin/flatpak run --command=bottles com.usebottles.bottles", ""),
        ]
    }

    fn name(exe: &str, unit: &str) -> Option<String> {
        which(&crash(exe, unit), &list()).map(|f| f.app.name)
    }

    #[test]
    fn apps_are_found_the_way_cosmic_starts_them() {
        let is = |exe: &str, unit: &str, want: &str| assert_eq!(name(exe, unit).as_deref(), Some(want), "{exe} in {unit}");
        is("/usr/bin/gimp-3.0", "app-org.gimp.GIMP@aB3dE6gH.service", "GIMP");
        is("/usr/bin/gimp-3.0", "app-cosmic-org.gimp.GIMP-4242.scope", "GIMP");
        is("/usr/bin/gimp-3.0", "app-gnome-org.gimp.GIMP-4242.scope", "GIMP");
        is("/usr/bin/gimp-3.0", "dbus-:1.2-org.gimp.GIMP@0.service", "GIMP");
        is("/app/zen/zen", "app-flatpak-app.zen_browser.zen-3145.scope", "Zen Browser");
        // COSMIC writes "-" as "_", others as \x2d.
        is("/usr/lib/libreoffice/program/soffice.bin", "app-libreoffice_writer@aB3dE6gH.service", "LibreOffice Writer");
        is("/opt/google/chrome/chrome", "app-google\\x2dchrome@autostart.service", "Google Chrome");
        // An app that runs in Python, and one opened from Files.
        is("/usr/bin/python3.14", "app-solaar@autostart.service", "Solaar");
        is("/usr/lib/libreoffice/program/soffice.bin", "app-com.system76.CosmicFiles@x.service", "LibreOffice");
        is("/tmp/.mount_GimpX/usr/bin/gimp", "app-org.gimp.GIMP@x.service", "GIMP");
    }

    #[test]
    fn everything_else_is_left_alone() {
        let term = "app-com.system76.CosmicTerm@x.service";
        for (exe, unit) in [
            // From a terminal, a code editor, a service, the system or nowhere.
            ("/usr/bin/gimp-3.0", term),
            ("/usr/bin/python3.14", term),
            ("/usr/bin/gimp-3.0", "app-code_oss@x.service"),
            ("/usr/bin/gimp-3.0", "run-u12.service"),
            ("/usr/bin/gimp-3.0", ""),
            ("/usr/bin/cosmic-comp", "cosmic-session.service"),
            // Tests and build tools.
            ("/home/al/code/target/debug/gimp", "app-org.gimp.GIMP@x.service"),
            ("/home/al/gimp", "app-org.gimp.GIMP@x.service"),
            ("/usr/lib/gcc/x86_64-pc-linux-gnu/16/cc1plus", "app-code_oss@x.service"),
            // Games, Wine, and Steam's own parts.
            ("/home/al/.local/share/Steam/steamapps/common/Hades/Hades", "app-Hades@x.service"),
            ("/home/al/.local/share/Steam/steamapps/common/Hades/Hades", "app-steam@x.service"),
            ("/home/al/.local/share/Steam/ubuntu12_64/steamwebhelper", "app-steam@x.service"),
            ("/usr/bin/wine64-preloader", "app-Hades@x.service"),
            ("/app/bin/wineserver", "app-flatpak-com.usebottles.bottles-12.scope"),
            ("/home/al/.var/app/com.usebottles.bottles/data/runners/x/bin/thing", "app-flatpak-com.usebottles.bottles-12.scope"),
            // Helpers.
            ("/usr/lib/webkit2gtk-4.1/WebKitWebProcess", "app-org.gimp.GIMP@x.service"),
            ("/usr/bin/bwrap", "app-flatpak-app.zen_browser.zen-3145.scope"),
            ("/usr/bin/xdg-dbus-proxy", "app-flatpak-app.zen_browser.zen-3145.scope"),
            // Not in the app list any more.
            ("/app/bin/x", "app-flatpak-org.gone.App-1.scope"),
        ] {
            assert_eq!(name(exe, unit), None, "{exe} in {unit}");
        }
        let unit = "app-org.gimp.GIMP@x.service";
        // Asked to stop: Ctrl+\, or over a limit.
        for signal in [0, 1, 2, 3, 9, 15, 24, 25] {
            assert_eq!(which(&Crash { signal, ..crash("/usr/bin/gimp-3.0", unit) }, &list()), None);
        }
        assert_eq!(which(&Crash { helper: true, ..crash("/usr/bin/gimp-3.0", unit) }, &list()), None);
        assert_eq!(which(&Crash { comm: "Game.exe".into(), ..crash("/usr/bin/gimp-3.0", unit) }, &list()), None);
        // Hidden entries, terminal programs and entries of other kinds are no apps.
        for more in ["NoDisplay=true", "Hidden=true", "Terminal=true"] {
            assert_eq!(parse_app("a", &format!("[Desktop Entry]\nType=Application\nName=A\nExec=a\n{more}\n")), None);
        }
        for t in ["", "[Desktop Entry]\nType=Link\nName=A\nExec=a", "[Desktop Entry]\nType=Application\nName=\u{202e}\nExec=a", "[Desktop Entry]\nType=Application\nName=A\nExec=   ", "Exec=\n="] {
            assert_eq!(parse_app("a", t), None, "{t}");
        }
    }

    #[test]
    fn the_journal_is_read_safely() {
        let good = serde_json::json!({
            "__REALTIME_TIMESTAMP": "1798000000000000", "_UID": "1000", "COREDUMP_UID": "1000", "COREDUMP_SIGNAL": "11",
            "COREDUMP_EXE": "/usr/bin/gimp-3.0 (deleted)", "COREDUMP_COMM": "gimp-3.0", "COREDUMP_USER_UNIT": "app-org.gimp.GIMP@x.service",
            "COREDUMP_CGROUP": "/user.slice/user-1000.slice/user@1000.service/app.slice/app-org.gimp.GIMP@x.service",
            "COREDUMP_CMDLINE": "gimp-3.0 /home/al/Secret/letter.xcf",
            "MESSAGE": "Process 12 (gimp-3.0) of user 1000 dumped core.\n\nModule /home/al/x.so without build-id.\nStack trace of thread 12:\n#0  0x00007f81 gimp_image_get (gimp-3.0 + 0x1f)\n#1  0x00007f82 n/a (libc.so.6 + 0x2a)\n#2  0x01 std::vec<int, a>::push(int const&) (libfoo.so.1 + 0x3)\n#3  0x02 evil\u{1b}[2J (/home/al/a b/lib\u{7}.so + 0x1)\n#4 junk\n\nStack trace of thread 13:\n#0  0x3 other (x + 0x1)\nELF object binary architecture: AMD x86-64",
        });
        let mut other = good.clone();
        other["COREDUMP_UID"] = "1001".into();
        let mut forged = good.clone();
        forged["_UID"] = "1001".into();
        let mut bytes = good.clone();
        bytes["COREDUMP_COMM"] = serde_json::json!([103, 27, 255, 10]);
        bytes["COREDUMP_CMDLINE"] = serde_json::json!(["/opt/x/x --type=renderer --lang=en", "second"]);
        bytes["MESSAGE"] = Value::Null;
        let text = [entry(good), entry(other), entry(forged), "not json\n".into(), "{}\n".into(), "[]\n".into(), "{\"COREDUMP_UID\":{}}\n".into(), entry(bytes)].concat();
        let c = parse_journal(&text, UID);
        assert_eq!(c.len(), 2, "someone else's crash stays theirs");
        assert_eq!((c[0].exe.as_str(), c[0].signal, c[0].at, c[0].helper), ("/usr/bin/gimp-3.0", 11, 1798000000000000, false));
        assert_eq!(c[0].frames, ["gimp_image_get (gimp-3.0)", "n/a (libc.so.6)", "std::vec<int, a>::push(int const&) (libfoo.so.1)", "n/a (n/a)"]);
        assert!(!format!("{:?}", c[0]).contains("letter"), "the command line is not kept");
        assert!(c[1].helper && c[1].comm.starts_with('g') && c[1].frames.is_empty());
        // Very long.
        let long = serde_json::json!({"_UID": "0", "COREDUMP_UID": "1000", "COREDUMP_EXE": "/usr/".repeat(200_000), "COREDUMP_USER_UNIT": "app-\\x2".repeat(50_000), "COREDUMP_SIGNAL": "11", "COREDUMP_CGROUP": "/a/../../x"});
        let c = parse_journal(&entry(long), UID);
        assert_eq!(which(&c[0], &list()), None);
        assert!(!still_there(&c[0], true, Path::new("/"), Path::new("/proc")));
    }

    #[test]
    fn a_report_holds_nothing_private() {
        let c = Crash { frames: vec!["raise (libc.so.6)".into()], ..crash("/home/al/.apps/gimp", "app-org.gimp.GIMP@x.service") };
        let f = which(&c, &list()).unwrap();
        let facts = Facts::of(&f, &c);
        assert_eq!(facts.sentence(), "GIMP closed unexpectedly");
        let t = facts.text();
        assert!(t.contains("GIMP (org.gimp.GIMP)") && t.contains("SIGSEGV") && t.contains("0  raise (libc.so.6)"), "{t}");
        assert!(!t.contains("/home") && !t.contains("al/"), "{t}");
        let home = std::env::temp_dir().join(format!("discovery-crash-{}", std::process::id()));
        facts.save(&home).unwrap();
        assert_eq!(Facts::load(&home), Some(facts));
        Facts::forget(&home);
        assert_eq!(Facts::load(&home), None);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_part_that_stopped_is_not_the_app() {
        let t = std::env::temp_dir().join(format!("discovery-crash-cg-{}", std::process::id()));
        let _ = fs::remove_dir_all(&t);
        fs::create_dir_all(t.join("cg/app/sub")).unwrap();
        for (pid, exe) in [("7", "/usr/bin/bwrap"), ("8", "/usr/bin/gimp-3.0 (deleted)")] {
            fs::create_dir_all(t.join("proc").join(pid)).unwrap();
            std::os::unix::fs::symlink(exe, t.join("proc").join(pid).join("exe")).unwrap();
        }
        let c = Crash { cgroup: "/app".into(), ..crash("/usr/bin/gimp-3.0", "") };
        let there = |whole| still_there(&c, whole, &t.join("cg"), &t.join("proc"));
        assert!(!there(false) && !there(true), "everything is gone");
        fs::write(t.join("cg/app/cgroup.procs"), "7\n9\n").unwrap();
        assert!(!there(true) && !there(false), "only the sandbox's own program is left");
        fs::write(t.join("cg/app/sub/cgroup.procs"), "8\n").unwrap();
        assert!(there(false) && there(true));
        fs::remove_dir_all(&t).unwrap();
    }

    #[test]
    fn never_a_stream() {
        let mut s = Said::default();
        let t = 1_800_000_000;
        assert!(s.may("a", t));
        s.told("a", t);
        assert!(!s.may("a", t + 60) && s.may("b", t));
        // Left unanswered: a week, then a month.
        assert!(!s.may("a", t + 2 * DAY));
        assert!(s.may("a", t + 7 * DAY));
        s.told("a", t + 7 * DAY);
        assert!(!s.may("a", t + 20 * DAY) && s.may("a", t + 38 * DAY));
        // Answered: once a day again.
        s.answered("a");
        assert!(!s.may("a", t + 7 * DAY + 60) && s.may("a", t + 8 * DAY));
        // A clock set back a year.
        assert!(s.may("a", t - 365 * DAY));
    }

    #[test]
    fn only_a_new_crash_of_ones_own_counts() {
        let d = std::env::temp_dir().join(format!("discovery-crash-kept-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("core.gimp-3\\x2e0.1001.f00.12.1798000000000000.zst"), "").unwrap();
        assert!(!kept_for(&d, UID, 0) && kept_for(&d, 1001, 0) && !kept_for(&d, 1001, i64::MAX));
        assert!(!kept_for(&d.join("no"), UID, 0));
        fs::remove_dir_all(&d).unwrap();
    }
}
