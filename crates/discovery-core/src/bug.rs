//! Report a bug (build 5.10).
//!
//! One sentence from the person, the logs that match it, cleaned on the
//! laptop (name, computer name, Wi-Fi names, addresses, serial numbers), then
//! written up by Claude or Local AI into one small Markdown file in Downloads
//! that can be dropped into the Discovery project. Only offered when an AI is
//! set up (see claude::ai_set_up); `--no-claude` saves the cleaned logs alone.

use crate::claude;
use crate::util::{self, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// What a report is about, guessed from the sentence, and where to look.
struct Topic {
    name: &'static str,
    words: &'static [&'static str],
    /// System services whose log goes in.
    units: &'static [&'static str],
    /// Words a journal line must contain to go in (when no unit fits).
    grep: &'static [&'static str],
}

const TOPICS: &[Topic] = &[
    Topic { name: "Wi-Fi and network", words: &["wifi", "wi-fi", "internet", "network", "online", "offline", "hotspot", "vpn", "ethernet", "dns"], units: &["NetworkManager", "iwd", "wpa_supplicant", "systemd-resolved"], grep: &[] },
    Topic { name: "Updates and upgrades", words: &["update", "upgrade", "rollback", "roll back", "version", "pacman", "package"], units: &["discovery-auto-update", "discovery-finalize", "discovery-cleanup", "discovery-flatpak-update"], grep: &["discovery"] },
    Topic { name: "Apps and the store", words: &["app", "flatpak", "store", "flathub", "zen", "browser", "steam"], units: &["flatpak-system-helper"], grep: &["flatpak"] },
    Topic { name: "Mouse, keyboard and touchpad", words: &["mouse", "keyboard", "touchpad", "trackpad", "button", "scroll", "cursor", "pebble", "mx master", "key"], units: &["keyd"], grep: &["input", "libinput", "hid", "logitech", "solaar"] },
    Topic { name: "Display and desktop", words: &["display", "screen", "monitor", "panel", "dock", "desktop", "wallpaper", "icon", "window", "flicker", "brightness", "cosmic"], units: &[], grep: &["cosmic", "amdgpu", "i915", "xe ", "drm", "hotplug", "connector", "plymouth"] },
    Topic { name: "Sound", words: &["sound", "audio", "speaker", "microphone", "mic", "headphone", "volume", "dictation"], units: &[], grep: &["pipewire", "wireplumber", "snd", "alsa"] },
    Topic { name: "Bluetooth", words: &["bluetooth", "earbuds", "airpods", "controller", "pair"], units: &["bluetooth"], grep: &["bluetooth"] },
    Topic { name: "Battery, sleep and power", words: &["battery", "sleep", "suspend", "wake", "power", "charging", "hibernate", "lid", "fan", "hot"], units: &["power-profiles-daemon", "upower", "systemd-logind"], grep: &["suspend", "PM:", "ACPI"] },
    Topic { name: "Start-up, unlock and sign-in", words: &["boot", "start", "startup", "unlock", "password", "login", "sign in", "sign-in", "lock", "greeter", "plymouth", "fingerprint"], units: &["greetd", "systemd-logind", "fprintd"], grep: &["plymouth", "greetd", "pam"] },
    Topic { name: "Printing and scanning", words: &["print", "printer", "scan", "scanner"], units: &["cups", "avahi-daemon"], grep: &[] },
    Topic { name: "AI helpers", words: &["ai", "claude", "ollama", "ask", "explain", "local ai", "webui"], units: &["ollama"], grep: &["ollama"] },
];

/// Does the sentence hold this word? Whole words (so "ai" does not match
/// "again"), but "updates" matches "update".
pub(crate) fn says(sentence: &str, w: &str) -> bool {
    let s = format!(" {} ", sentence.to_lowercase());
    let mut rest = s.as_str();
    while let Some(i) = rest.find(w) {
        let before = rest[..i].chars().next_back().unwrap_or(' ');
        if !before.is_alphanumeric() {
            let after: String = rest[i + w.len()..].chars().take_while(|c| c.is_alphanumeric()).collect();
            if after.is_empty() || ["s", "es", "ed", "ing", "er", "ers"].contains(&after.as_str()) {
                return true;
            }
        }
        rest = &rest[i + w.len()..];
    }
    false
}

/// The topics a sentence is about, best guess first. Never empty.
pub fn topics(sentence: &str) -> Vec<&'static str> {
    let found: Vec<&'static str> = TOPICS.iter().filter(|t| t.words.iter().any(|w| says(sentence, w))).map(|t| t.name).collect();
    if found.is_empty() { vec!["General"] } else { found }
}

fn names_display(sentence: &str) -> bool {
    let t = topics(sentence);
    t.contains(&"Display and desktop") || t.contains(&"Start-up, unlock and sign-in")
}

// ---------------------------------------------------------------- cleaning

/// Things that say who or where the person is, found on this computer.
#[derive(Debug, Default, Clone)]
pub struct Private {
    pub user: String,
    pub home: String,
    pub host: String,
    pub wifi: Vec<String>,
    pub serials: Vec<String>,
}

impl Private {
    pub fn find(home: &Path) -> Private {
        let mut p = Private { home: home.to_string_lossy().to_string(), ..Default::default() };
        p.user = home.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        p.host = util::read_opt(Path::new("/etc/hostname")).map(|s| s.trim().to_string()).unwrap_or_default();
        // Wi-Fi networks only: "Wired connection 1" and the like say
        // nothing about where the person is, and are useful in a report.
        if let Ok(o) = util::run(&["nmcli", "-t", "-f", "TYPE,NAME", "connection", "show"]) {
            p.wifi = wifi_names(&o.out);
        }
        for f in ["product_serial", "board_serial", "chassis_serial", "product_uuid"] {
            if let Some(s) = util::read_opt(&Path::new("/sys/class/dmi/id").join(f)) {
                let s = s.trim().to_string();
                if s.len() >= 4 && !s.chars().all(|c| c == '0' || c == ' ') && !s.contains("O.E.M") && !s.contains("Default") {
                    p.serials.push(s);
                }
            }
        }
        if let Some(m) = util::read_opt(Path::new("/etc/machine-id")) {
            p.serials.push(m.trim().to_string());
        }
        p
    }
}

/// The Wi-Fi names in `nmcli -t -f TYPE,NAME connection show`.
fn wifi_names(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.strip_prefix("802-11-wireless:"))
        .map(|n| n.replace("\\:", ":").replace("\\\\", "\\").trim().to_string())
        .filter(|n| n.len() >= 3)
        .collect()
}

/// Swap personal details for placeholders. Runs on the laptop, before any AI sees the text.
pub fn clean(text: &str, p: &Private) -> String {
    clean_as(text, p, true)
}

/// The person's own sentence: cleaned the same way, except that the word
/// after "password" stays ("my password prompt freezes" is not a password).
pub fn clean_sentence(text: &str, p: &Private) -> String {
    clean_as(text, p, false)
}

fn clean_as(text: &str, p: &Private, logs: bool) -> String {
    let mut t = text.to_string();
    if p.home.len() > 1 {
        t = t.replace(&p.home, "~");
    }
    // Longest first, so a Wi-Fi name that contains the user name goes whole.
    let mut names: Vec<(&str, &str)> = p.wifi.iter().map(|w| (w.as_str(), "[wifi-name]")).collect();
    for s in &p.serials {
        names.push((s.as_str(), "[serial]"));
    }
    names.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
    for (w, with) in names {
        if w.is_empty() {
            continue;
        }
        // A short Wi-Fi name ("Home") only as a whole word, so it does not
        // eat into other words of the log.
        t = if with == "[wifi-name]" && w.len() < 5 { replace_word(&t, w, with) } else { t.replace(w, with) };
    }
    if p.host.len() >= 2 {
        t = replace_word(&t, &p.host, "[computer]");
    }
    // Two letters is enough ("al"): only whole words are replaced.
    if p.user.len() >= 2 {
        t = replace_word(&t, &p.user, "[user]");
    }
    t.lines().map(|l| clean_line(&hide(l, logs))).collect::<Vec<_>>().join("\n")
}

/// Keys and passwords that show up in commands and logs: API keys
/// (sk-...), "Bearer ..." tokens, whatever follows password= / token= /
/// "password " / password: / "password": and the like, and the password in an
/// address (https://name:password@place).
pub fn hide_secrets(line: &str) -> String {
    hide(line, true)
}

/// Where the quote that opens `s` closes again (not one written as \").
fn closing(s: &str, q: char) -> Option<usize> {
    let mut escaped = false;
    s.char_indices().skip(1).find(|(_, c)| {
        let end = *c == q && !escaped;
        escaped = *c == '\\' && !escaped;
        end
    }).map(|(i, _)| i)
}

fn hide(line: &str, after_bare_words: bool) -> String {
    // ASCII only: to_lowercase() can change how long a letter is ("İ", "K"),
    // and the places found in it are used on the line itself.
    let lower = line.to_ascii_lowercase();
    let mut cut: Vec<(usize, usize)> = Vec::new();
    let end_of = |from: usize| line[from..].find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '&' || c == ';').map(|i| from + i).unwrap_or(line.len());
    for key in ["password=", "passwd=", "passphrase=", "token=", "secret=", "api_key=", "api-key=", "apikey=", "psk=", "password ", "passphrase ", "bearer ", "x-api-key: ", "authorization: "] {
        if !after_bare_words && (key == "password " || key == "passphrase ") {
            continue;
        }
        let mut at = 0;
        while let Some(i) = lower[at..].find(key) {
            let mut start = at + i + key.len();
            // password="two words": everything up to the closing quote.
            let quote = if key.ends_with('=') { line[start..].chars().next().filter(|c| *c == '"' || *c == '\'') } else { None };
            let end = match quote {
                Some(q) => {
                    start += 1;
                    line[start..].find(q).map(|j| start + j).unwrap_or(line.len())
                }
                None => end_of(start),
            };
            if end > start {
                cut.push((start, end));
            }
            at = start;
        }
    }
    // password: hunter2, and "password": "two words" as settings files have it.
    // "token:" and "secret:" only in quotes: in plain words they are mostly
    // about something else (unexpected token: ...).
    for (key, plain) in [("password", true), ("passwd", true), ("passphrase", true), ("api_key", true), ("api-key", true), ("apikey", true), ("token", false), ("secret", false), ("psk", false)] {
        let mut at = 0;
        while let Some(i) = lower[at..].find(key) {
            at += i + key.len();
            let rest = &line[at..];
            let after = rest.trim_start_matches(['"', '\'']);
            let Some(value) = after.trim_start().strip_prefix(':') else { continue };
            if !plain && after.len() == rest.len() {
                continue;
            }
            let value = value.trim_start();
            let start = line.len() - value.len();
            let (start, end) = match value.chars().next().filter(|c| *c == '"' || *c == '\'') {
                Some(q) => (start + 1, closing(value, q).map_or(line.len(), |j| start + j)),
                None => (start, end_of(start)),
            };
            if end > start {
                cut.push((start, end));
            }
        }
    }
    // https://name:password@place
    let mut at = 0;
    while let Some(i) = line[at..].find("://") {
        at += i + 3;
        let place = &line[at..end_of(at)];
        let place = &place[..place.find(['/', '?', '#']).unwrap_or(place.len())];
        if let Some((colon, sign)) = place.find(':').zip(place.rfind('@')).filter(|(c, s)| s > &(c + 1)) {
            cut.push((at + colon + 1, at + sign));
        }
    }
    let mut at = 0;
    while let Some(i) = line[at..].find("sk-") {
        let start = at + i;
        let before_ok = line[..start].chars().next_back().map_or(true, |c| !c.is_alphanumeric());
        let end = line[start..].find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_')).map(|j| start + j).unwrap_or(line.len());
        if before_ok && end - start >= 20 {
            cut.push((start, end));
        }
        at = start + 3;
    }
    if cut.is_empty() {
        return line.to_string();
    }
    cut.sort();
    let mut out = String::new();
    let mut pos = 0;
    for (a, b) in cut {
        if a < pos {
            pos = pos.max(b);
            continue;
        }
        out.push_str(&line[pos..a]);
        out.push_str("[hidden]");
        pos = b;
    }
    out.push_str(&line[pos..]);
    out
}

fn replace_word(text: &str, word: &str, with: &str) -> String {
    crate::claude::replace_word(text, word, with)
}

/// Addresses in one line: MAC addresses, IPv4 (except 127.x and 0.0.0.0) and IPv6.
fn clean_line(line: &str) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        out.push_str(&clean_token(w));
        w.clear();
    };
    for c in line.chars() {
        if c.is_ascii_hexdigit() || c == ':' || c == '.' || c == '-' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn clean_token(w: &str) -> String {
    // Keep a trailing full stop or colon out of the address.
    let core = w.trim_end_matches(['.', ':', '-']);
    let tail = &w[core.len()..];
    let lead = core.len() - core.trim_start_matches(['.', ':', '-']).len();
    let (head, core) = core.split_at(lead);
    let is_mac = |s: &str, sep: char| {
        let parts: Vec<&str> = s.split(sep).collect();
        parts.len() == 6 && parts.iter().all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let replaced = if is_mac(core, ':') || is_mac(core, '-') {
        Some("[mac]")
    } else if is_ipv4(core) {
        if core.starts_with("127.") || core == "0.0.0.0" { None } else { Some("[ip]") }
    } else if is_ipv6(core) {
        if core == "::1" || core == "::" { None } else { Some("[ip]") }
    } else {
        None
    };
    // An address with a port (192.168.1.20:8080): the port stays.
    if replaced.is_none() {
        if let Some((ip, port)) = core.rsplit_once(':') {
            if is_ipv4(ip) && !port.is_empty() && port.len() <= 5 && port.chars().all(|c| c.is_ascii_digit()) && !ip.starts_with("127.") && ip != "0.0.0.0" {
                return format!("{head}[ip]:{port}{tail}");
            }
        }
    }
    match replaced {
        Some(r) => format!("{head}{r}{tail}"),
        None => w.to_string(),
    }
}

fn is_ipv4(s: &str) -> bool {
    let parts: Vec<&str> = s.split('.').collect();
    parts.len() == 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 3 && p.chars().all(|c| c.is_ascii_digit()) && p.parse::<u16>().map_or(false, |n| n <= 255))
}

fn is_ipv6(s: &str) -> bool {
    // At least three colons, only hex groups of up to four, at most one "::".
    let colons = s.matches(':').count();
    colons >= 3
        && s.matches("::").count() <= 1
        && s.split(':').all(|g| g.len() <= 4 && g.chars().all(|c| c.is_ascii_hexdigit()))
        && s.split(':').filter(|g| !g.is_empty()).count() >= 2
}

// ---------------------------------------------------------------- gathering

pub struct Section {
    pub title: String,
    pub body: String,
}

fn out_of(argv: &[&str]) -> String {
    let mut c = Command::new(argv[0]);
    // A report reads the same whatever language the computer is set to.
    util::plain_words(&mut c);
    c.args(&argv[1..])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim_end().to_string())
        .unwrap_or_default()
}

fn tail(path: &Path, lines: usize) -> Option<String> {
    let text = util::read_opt(path)?;
    let all: Vec<&str> = text.lines().collect();
    let from = all.len().saturating_sub(lines);
    Some(all[from..].join("\n"))
}

/// What this computer runs, and its screens when the sentence is about them.
fn versions(sentence: &str, screens: bool) -> Section {
    let r = crate::release::Release::load();
    let dmi = |f: &str| util::read_opt(&Path::new("/sys/class/dmi/id").join(f)).map(|s| s.trim().to_string()).unwrap_or_default();
    let mut v = format!("DiscoveryOS {}\nKernel {}\nComputer: {} {}\n", r.title(), out_of(&["uname", "-r"]), dmi("sys_vendor"), dmi("product_name"));
    let pkgs = out_of(&["pacman", "-Q", "cosmic-comp", "cosmic-session", "mesa", "linux-firmware", "flatpak"]);
    if !pkgs.is_empty() {
        v.push_str(&pkgs);
        v.push('\n');
    }
    if screens && names_display(sentence) {
        v.push_str(&format!("Unlock screen: {}\n", crate::gpu::describe(Path::new("/sys"))));
        let screens = out_of(&["cosmic-randr", "list"]);
        if !screens.is_empty() {
            v.push_str("Screens:\n");
            v.push_str(&screens);
            v.push('\n');
        }
    }
    Section { title: "Versions".into(), body: v }
}

/// Collect what matters for this sentence. `last` is the command just run and its exit status.
pub fn gather(home: &Path, sentence: &str, last: Option<(String, String)>) -> Vec<Section> {
    let mut out = vec![versions(sentence, true)];

    if let Some((cmd, status)) = last {
        out.push(Section { title: "The command just run".into(), body: format!("{cmd}\nexit status: {status}") });
    }

    let failed = [out_of(&["systemctl", "--failed", "--no-legend", "--plain"]), out_of(&["systemctl", "--user", "--failed", "--no-legend", "--plain"])]
        .into_iter()
        .filter(|s| !s.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    out.push(Section { title: "Services that failed".into(), body: if failed.is_empty() { "none".into() } else { failed } });

    let names = topics(sentence);
    for t in TOPICS.iter().filter(|t| names.contains(&t.name)) {
        let mut body = String::new();
        if !t.units.is_empty() {
            let mut argv = vec!["journalctl", "-b", "--no-pager", "-q", "-o", "short", "-n", "120"];
            for u in t.units {
                argv.push("-u");
                argv.push(u);
            }
            body.push_str(&out_of(&argv));
        }
        if !t.grep.is_empty() {
            let pat = t.grep.join("|");
            let g = out_of(&["journalctl", "-b", "--no-pager", "-q", "-o", "short", "--since", "-2h", "-n", "120", "--case-sensitive=false", "-g", &pat]);
            if !g.is_empty() {
                if !body.is_empty() {
                    body.push_str("\n...\n");
                }
                body.push_str(&g);
            }
        }
        if !body.trim().is_empty() {
            out.push(Section { title: format!("Log: {}", t.name), body });
        }
    }

    let warn = out_of(&["journalctl", "-b", "--no-pager", "-q", "-o", "short", "--since", "-30min", "-p", "warning", "-n", "200"]);
    out.push(Section { title: "Warnings and errors, last 30 minutes".into(), body: if warn.is_empty() { "none".into() } else { warn } });

    // Discovery's own logs: the person's (upgrades, Ground Control) and the system's.
    let mut own = Vec::new();
    if let Ok(rd) = fs::read_dir(home.join(".local/state/discovery")) {
        own.extend(rd.flatten().map(|e| e.path()).filter(|p| p.extension().map_or(false, |x| x == "log")));
    }
    own.push(PathBuf::from("/var/log/discovery/discovery.log"));
    for p in own {
        if let Some(t) = tail(&p, 60) {
            if !t.trim().is_empty() {
                out.push(Section { title: format!("Discovery log: {}", p.file_name().and_then(|n| n.to_str()).unwrap_or("log")), body: t });
            }
        }
    }
    out
}

// ---------------------------------------------------------------- the report

pub fn bugs_dir(home: &Path) -> PathBuf {
    home.join(".local/state/discovery/bugs")
}

/// The Downloads folder (XDG's name for it, when set).
pub fn downloads(home: &Path) -> PathBuf {
    crate::release::configured_downloads(home).unwrap_or_else(|| home.join("Downloads"))
}

/// Where reports to send are put: Downloads/discovery-reports, easy to
/// find, upload and delete afterwards (5.50; before, loose in Downloads).
pub fn reports_dir(home: &Path) -> PathBuf {
    downloads(home).join("discovery-reports")
}

/// The next report number (01, 02, ...).
pub fn next_number(home: &Path) -> u32 {
    list(home).iter().map(|r| r.number).max().unwrap_or(0) + 1
}

const SYSTEM: &str = "You turn a bug report from the owner of a DiscoveryOS laptop into a short report a developer can act on. DiscoveryOS is the owner's own Arch Linux based system with the COSMIC desktop: versioned updates (`discovery update`, `discovery back`), read-only system files, Flatpak apps, dev boxes (Distrobox), Ground Control (its settings and health app, crates/ground-control), Local AI (its chat app, crates/local-ai), the `discovery` command (crates/discovery/src/main.rs, logic in crates/discovery-core/src/), the installer, and files under iso/airootfs/.\n\n\
You get the owner's sentence and logs that were cleaned on the laptop ([user], [computer], [wifi-name], [ip], [mac], [serial] are placeholders, not errors).\n\n\
Write Markdown with exactly these sections, each short:\n\
## What happened\nOne or two sentences in plain English.\n\
## Likely cause\nYour best reading of the logs, saying how sure you are. If the logs show nothing related, say so plainly.\n\
## Where in Discovery\nThe part of Discovery or of the system most likely involved (a service, a `discovery` command, Ground Control page, package or file).\n\
## Steps to reproduce\nA numbered guess from the sentence; keep it short.\n\
## Evidence\nUp to eight log lines that matter, quoted exactly in a code block, or \"Nothing in the logs points at this.\"\n\n\
Do not invent log lines. Do not add a title or anything outside these sections.";

pub struct Made {
    pub number: u32,
    pub path: PathBuf,
    pub copy: PathBuf,
    /// The screenshot's copies, beside the report and beside its copy.
    pub shots: Vec<PathBuf>,
    pub text: String,
    /// "Claude Sonnet 5.5", "Local AI (...)" or "" without an AI.
    pub by: String,
    /// Why the AI part is missing, when it is.
    pub note: Option<String>,
}

/// Gather, clean, write up and save. `use_ai` false saves the cleaned logs only.
pub fn make(home: &Path, sentence: &str, last: Option<(String, String)>, use_ai: bool, screenshot: Option<PathBuf>) -> Result<Made> {
    let sentence = sentence.trim();
    if sentence.is_empty() {
        crate::bail!("say what went wrong in a sentence");
    }
    write_up(home, sentence, gather(home, sentence, last), use_ai, screenshot)
}

/// A report about an app that crashed (crash.rs). Only what is known about
/// the crash goes in and none of the logs, which can name the files that were open.
pub fn make_crash(home: &Path, sentence: &str, crash: &crate::crash::Facts, use_ai: bool) -> Result<Made> {
    let sentence = Some(sentence.trim()).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| crash.sentence());
    let sections = vec![versions(&sentence, false), Section { title: "The crash".into(), body: crash.text() }];
    write_up(home, &sentence, sections, use_ai, None)
}

fn write_up(home: &Path, sentence: &str, sections: Vec<Section>, use_ai: bool, screenshot: Option<PathBuf>) -> Result<Made> {
    let private = Private::find(home);
    let sentence_clean = clean_sentence(sentence, &private);
    let sections: Vec<Section> = sections
        .into_iter()
        .map(|s| Section { title: s.title, body: clean(&s.body, &private) })
        .collect();
    let mut logs = String::new();
    for s in &sections {
        logs.push_str(&format!("### {}\n```\n{}\n```\n\n", s.title, s.body.replace("```", "'''")));
    }
    let (mut ai_text, mut by, mut note) = (String::new(), String::new(), None);
    if use_ai {
        let input = claude::clip(&format!("The owner's sentence: {sentence_clean}\nTopics guessed: {}\n\n{logs}", topics(sentence).join(", ")));
        match claude::answer_with(home, claude::Kind::Ask, SYSTEM, &input, false) {
            Ok(a) => {
                ai_text = a.text.trim().to_string();
                by = a.by;
                note = a.note;
            }
            Err(e) => note = Some(format!("No AI summary: {}. The cleaned logs are saved; the project's Claude can read them.", e.0)),
        }
    }
    let number = next_number(home);
    let r = crate::release::Release::load();
    let when = util::fmt_time(util::now_unix(), "%Y-%m-%d %H:%M", true);
    let mut text = format!("# Bug report {number:02}: {sentence_clean}\n\n");
    text.push_str(&format!("DiscoveryOS {} \u{b7} {when} \u{b7} topics: {}", r.version, topics(sentence).join(", ")));
    if !by.is_empty() {
        text.push_str(&format!(" \u{b7} written up by {by}"));
    }
    text.push_str("\n\n");
    let shot_name = screenshot.as_ref().map(|s| format!("discovery-bug-{number:02}.{}", s.extension().and_then(|e| e.to_str()).unwrap_or("png")));
    if let Some(n) = &shot_name {
        text.push_str(&format!("Screenshot beside this file: {n} (never sent to an AI).\n\n"));
    }
    if !ai_text.is_empty() {
        text.push_str(&ai_text);
        text.push_str("\n\n");
    } else if let Some(n) = &note {
        text.push_str(&format!("_{n}_\n\n"));
    }
    text.push_str("## Cleaned logs\nName, computer name, Wi-Fi names, addresses and serial numbers were replaced on the laptop.\n\n");
    text.push_str(&logs);
    let name = format!("discovery-bug-{number:02}.md");
    let dir = bugs_dir(home);
    fs::create_dir_all(&dir)?;
    let path = dir.join(&name);
    util::write_atomic(&path, text.as_bytes(), 0o600)?;
    let dl = reports_dir(home);
    let _ = fs::create_dir_all(&dl);
    let copy = dl.join(&name);
    // Private like the original: only the owner can read it.
    util::write_atomic(&copy, text.as_bytes(), 0o600)?;
    let mut shots = Vec::new();
    if let (Some(s), Some(n)) = (screenshot, shot_name) {
        use std::os::unix::fs::PermissionsExt;
        // Private like the report: a screenshot shows whatever was open.
        let private_copy = |to: &Path| {
            let done = fs::copy(&s, to).is_ok();
            if done {
                let _ = fs::set_permissions(to, fs::Permissions::from_mode(0o600));
            }
            done
        };
        let shot = dl.join(&n);
        if private_copy(&shot) {
            shots.push(shot);
            let kept = dir.join(&n);
            if private_copy(&kept) {
                shots.push(kept);
            }
            // Our own screenshot (bug::screenshot) goes, with its folder.
            if s.parent().and_then(|d| d.file_name()).and_then(|d| d.to_str()).map_or(false, |d| d.starts_with("discovery-shot-")) {
                let _ = fs::remove_file(&s);
                if let Some(d) = s.parent() {
                    let _ = fs::remove_dir(d);
                }
            }
        }
    }
    Ok(Made { number, path, copy, shots, text, by, note })
}

/// Take a screenshot of the whole screen in a few seconds (COSMIC's own tool).
pub fn screenshot(delay_secs: u64) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join(format!("discovery-shot-{}", std::process::id()));
    fs::create_dir_all(&dir).ok()?;
    std::thread::sleep(std::time::Duration::from_secs(delay_secs));
    let _ = Command::new("cosmic-screenshot")
        .args(["--interactive=false", "--modal=false", "--notify=false", "--save-dir"])
        .arg(&dir)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().map_or(false, |x| x == "png"))
}

pub struct Saved {
    pub number: u32,
    pub title: String,
    pub when: String,
    /// "5.11" when a build's change log names this report.
    pub fixed_in: Option<String>,
    pub path: PathBuf,
}

/// Saved reports, newest first.
pub fn list(home: &Path) -> Vec<Saved> {
    let r = crate::release::Release::load();
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(bugs_dir(home)) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        let Some(num) = name.strip_prefix("discovery-bug-").and_then(|n| n.strip_suffix(".md")).and_then(|n| n.parse::<u32>().ok()) else { continue };
        let text = util::read_opt(&p).unwrap_or_default();
        let first = text.lines().next().unwrap_or("");
        let title = first.split_once(": ").map(|(_, t)| t.to_string()).unwrap_or_else(|| first.trim_start_matches("# ").to_string());
        let when = text.lines().nth(2).and_then(|l| l.split(" \u{b7} ").nth(1)).unwrap_or("").to_string();
        let tag = format!("bug report {num:02}");
        let fixed_in = r.history.iter().rev().find(|b| b.changes.iter().any(|c| c.to_lowercase().contains(&tag))).map(|b| b.version.clone());
        out.push(Saved { number: num, title, when, fixed_in, path: p });
    }
    out.sort_by(|a, b| b.number.cmp(&a.number));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_passwords_are_hidden() {
        assert_eq!(hide_secrets("nmcli device wifi connect Home password hunter22"), "nmcli device wifi connect Home password [hidden]");
        assert_eq!(hide_secrets("curl -H 'Authorization: Bearer abc.def' https://x"), "curl -H 'Authorization: [hidden] abc.def' https://x".replace("[hidden] abc.def", "[hidden] [hidden]"));
        assert_eq!(hide_secrets(concat!("key sk-ant", "-api03-AAAAAAAAAAAAAAAAAAAAAAAA used")), "key [hidden] used");
        assert_eq!(hide_secrets("mount -o password=abc,ro //nas/x"), "mount -o password=[hidden] //nas/x");
        assert_eq!(hide_secrets("nothing secret here"), "nothing secret here");
        // As settings files and prompts write them.
        assert_eq!(hide_secrets("password: hunter2 ok"), "password: [hidden] ok");
        assert_eq!(hide_secrets(r#"{"user": "a", "password": "hunt \"er 2", "port": 1}"#), r#"{"user": "a", "password": "[hidden]", "port": 1}"#);
        assert_eq!(hide_secrets(r#"{"access_token":"abc","n":2}"#), r#"{"access_token":"[hidden]","n":2}"#);
        assert_eq!(hide_secrets("unexpected token: comma"), "unexpected token: comma");
        assert_eq!(hide_secrets("psk=hunter22"), "psk=[hidden]");
        // In an address.
        assert_eq!(hide_secrets("clone https://ann:hun@ter2@example.org/x.git"), "clone https://ann:[hidden]@example.org/x.git");
        assert_eq!(hide_secrets("open http://localhost:8080/a@b"), "open http://localhost:8080/a@b");
        // Letters that change length in lower case used to shift the cut (and could stop the report).
        assert_eq!(hide_secrets("\u{130}stanbul \u{212a} password=\u{e9}t\u{e9} ok"), "\u{130}stanbul \u{212a} password=[hidden] ok");
        assert_eq!(hide_secrets("\u{1e9e} PASSWORD=abc"), "\u{1e9e} PASSWORD=[hidden]");
        let two = Private { user: "al".into(), home: "/home/al".into(), host: "ALLT".into(), wifi: vec![], serials: vec![] };
        assert_eq!(clean("al@ALLT ran all alerts in /home/al/x", &two), "[user]@[computer] ran all alerts in ~/x");
    }

    fn private() -> Private {
        Private {
            user: "alex".into(),
            home: "/home/alex".into(),
            host: "framework".into(),
            wifi: vec!["Alex's Home 5G".into()],
            serials: vec!["FRANBMCP0A1234".into()],
        }
    }

    #[test]
    fn cleans_personal_details() {
        let p = private();
        let t = clean("alex@framework: wlan0 joined \"Alex's Home 5G\" from 192.168.1.20 (gw 192.168.1.1) mac aa:bb:cc:dd:ee:ff serial FRANBMCP0A1234 file /home/alex/x.txt fe80::1c2b:3cff:fe4d:5e6f", &p);
        assert!(!t.contains("alex"), "{t}");
        assert!(!t.contains("Home 5G") && t.contains("[wifi-name]"), "{t}");
        assert!(!t.contains("192.168") && t.contains("[ip]"), "{t}");
        assert!(t.contains("[mac]") && !t.contains("aa:bb"), "{t}");
        assert!(t.contains("[serial]") && t.contains("~/x.txt") && t.contains("[user]@[computer]"), "{t}");
        assert!(!t.contains("fe80"), "{t}");
        // Things that only look like addresses stay: times, versions, localhost.
        let k = clean("12:30:45 kernel 7.3.6 build 5.10 at 127.0.0.1 port ::1", &p);
        assert_eq!(k, "12:30:45 kernel 7.3.6 build 5.10 at 127.0.0.1 port ::1");
        // A user name inside a longer word is left alone.
        assert_eq!(clean("alexsville", &p), "alexsville");
    }

    #[test]
    fn guesses_topics() {
        assert_eq!(topics("Wi-Fi drops after sleep")[..2], ["Wi-Fi and network", "Battery, sleep and power"]);
        assert_eq!(topics("the update failed again"), vec!["Updates and upgrades"]);
        assert_eq!(topics("something odd"), vec!["General"]);
        assert!(topics("Pebble buttons stopped working").contains(&"Mouse, keyboard and touchpad"));
    }

    #[test]
    fn a_crash_report_has_no_logs_in_it() {
        let home = std::env::temp_dir().join(format!("discovery-bug-crash-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        // Discovery's own log is in every other report.
        fs::create_dir_all(home.join(".local/state/discovery")).unwrap();
        fs::write(home.join(".local/state/discovery/x.log"), "opened letter.pdf").unwrap();
        let c = crate::crash::Facts { id: "org.gimp.GIMP".into(), name: "GIMP".into(), signal: 11, frames: vec!["draw (gimp-3.0)".into()], ..Default::default() };
        let m = make_crash(&home, "  ", &c, false).unwrap();
        assert!(m.text.starts_with("# Bug report 01: GIMP closed unexpectedly\n") && m.text.contains("### The crash") && m.text.contains("0  draw (gimp-3.0)"), "{}", m.text);
        assert!(!m.text.contains("letter") && !m.text.contains("Warnings and errors"));
        assert_eq!(m.text.matches("\n### ").count(), 2);
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn numbers_and_lists_reports() {
        let home = std::env::temp_dir().join(format!("discovery-bug-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        assert_eq!(next_number(&home), 1);
        fs::create_dir_all(bugs_dir(&home)).unwrap();
        fs::write(bugs_dir(&home).join("discovery-bug-03.md"), "# Bug report 03: The dock vanished\n\nDiscoveryOS 5.10 \u{b7} 2026-12-05 21:00 \u{b7} topics: Display\n").unwrap();
        let l = list(&home);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].title, "The dock vanished");
        assert_eq!(l[0].when, "2026-12-05 21:00");
        assert_eq!(next_number(&home), 4);
        let _ = fs::remove_dir_all(&home);
    }

    /// 5.78: the person's sentence keeps its words, quoted secrets go whole,
    /// an address keeps only its port, and only Wi-Fi names are swapped.
    #[test]
    fn gemini_audit_cleaning() {
        let p = Private { wifi: vec!["Home".into(), "Cafe Central".into()], ..Default::default() };
        assert_eq!(clean_sentence("My password prompt freezes", &p), "My password prompt freezes");
        assert_eq!(clean_sentence("it shows token=abc123 now", &p), "it shows token=[hidden] now");
        assert_eq!(clean("login password hunter2 failed", &p), "login password [hidden] failed");
        assert_eq!(hide_secrets("mount -o password=\"hunter 2\",rw x"), "mount -o password=\"[hidden]\",rw x");
        assert_eq!(hide_secrets("x --token='a b' y"), "x --token='[hidden]' y");
        assert_eq!(clean("connect to 192.168.1.20:8080 failed, 127.0.0.1:11434 fine", &p), "connect to [ip]:8080 failed, 127.0.0.1:11434 fine");
        assert_eq!(clean("Homepage loaded on Home; Cafe Central joined", &p), "Homepage loaded on [wifi-name]; [wifi-name] joined");
        assert_eq!(wifi_names("802-3-ethernet:Wired connection 1\n802-11-wireless:My\\:Net\nbridge:waydroid0\n802-11-wireless:ab\n"), vec!["My:Net".to_string()]);
    }
}
