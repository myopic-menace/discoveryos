//! The Claude helpers: `discovery ask`, "Explain this" in Ground Control and
//! the launcher's "ask ...". One place decides who answers (Claude or Local
//! AI), keeps the monthly limit, and talks to Anthropic's API.
//!
//! The key is the person's own and lives only in ~/.config/discovery/claude.key
//! (readable only by them). It is never in the ISO, the source or an upgrade,
//! and it never appears on a command line: curl reads it from its standard
//! input. Without a key every Claude feature stays hidden.
//!
//! Model names, effort and prices live in a small settings file
//! (/usr/share/discovery/claude.json, overridden key by key by
//! ~/.config/discovery/claude.json), so a newer model is a one-line change.

use crate::util::{self, Result};
use crate::bail;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const SHIPPED: &str = "/usr/share/discovery/claude.json";
pub const API: &str = "https://api.anthropic.com/v1/messages";
pub const API_VERSION: &str = "2026-10-21";
const OLLAMA: &str = "http://127.0.0.1:11434";
/// Longest piece of pasted text or log sent in one question (the end is kept).
pub const MAX_INPUT: usize = 60_000;

/// What kind of question it is; each has its own model in the settings file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Explain,
    Ask,
    Think,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Explain => "explain",
            Kind::Ask => "ask",
            Kind::Think => "think",
        }
    }
    fn max_tokens(self) -> u32 {
        match self {
            Kind::Explain => 3000,
            Kind::Ask => 6000,
            Kind::Think => 16000,
        }
    }
    pub fn parse(s: &str) -> Kind {
        match s {
            "explain" => Kind::Explain,
            "think" => Kind::Think,
            _ => Kind::Ask,
        }
    }
}

/// Who answers questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Claude,
    Local,
    /// Local AI while plugged in, Claude on battery.
    Battery,
}

impl Who {
    pub fn key(self) -> &'static str {
        match self {
            Who::Claude => "claude",
            Who::Local => "local",
            Who::Battery => "battery",
        }
    }
    pub fn parse(s: &str) -> Option<Who> {
        match s {
            "claude" => Some(Who::Claude),
            "local" => Some(Who::Local),
            "battery" | "plugged-in" => Some(Who::Battery),
            _ => None,
        }
    }
    pub fn words(self) -> &'static str {
        match self {
            Who::Claude => "Always Claude",
            Who::Local => "Always Local AI",
            Who::Battery => "Local AI when plugged in, Claude on battery",
        }
    }
}

// ---------------------------------------------------------------- where things live

pub fn key_path(home: &Path) -> PathBuf {
    home.join(".config/discovery/claude.key")
}
pub fn user_settings_path(home: &Path) -> PathBuf {
    home.join(".config/discovery/claude.json")
}
fn state_dir(home: &Path) -> PathBuf {
    match std::env::var_os("XDG_STATE_HOME") {
        Some(d) if !d.is_empty() && Path::new(&d).is_absolute() => PathBuf::from(d).join("discovery"),
        _ => home.join(".local/state/discovery"),
    }
}
pub fn usage_path(home: &Path) -> PathBuf {
    state_dir(home).join("claude-usage.json")
}
pub fn last_path(home: &Path) -> PathBuf {
    state_dir(home).join("ask-last.json")
}

// ---------------------------------------------------------------- the key

/// The key, if one has been added.
pub fn key(home: &Path) -> Option<String> {
    let k = fs::read_to_string(key_path(home)).ok()?;
    let k = k.trim().to_string();
    (!k.is_empty()).then_some(k)
}

pub fn has_key(home: &Path) -> bool {
    key(home).is_some()
}

/// Does this look like an Anthropic API key at all?
pub fn key_looks_right(k: &str) -> bool {
    let k = k.trim();
    k.starts_with("sk-ant-") && k.len() > 20 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Keep the key, readable only by this person.
pub fn save_key(home: &Path, k: &str) -> Result<()> {
    let k = k.trim();
    if !key_looks_right(k) {
        bail!("that doesn't look like a Claude API key (they start with sk-ant-)");
    }
    let path = key_path(home);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    util::write_atomic(&path, format!("{k}\n").as_bytes(), 0o600)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    Ok(())
}

/// Wipe the key file.
pub fn remove_key(home: &Path) -> Result<()> {
    let path = key_path(home);
    if let Ok(meta) = fs::metadata(&path) {
        // Overwrite before removing, so the key is not left in the old blocks of a plain file.
        if let Ok(mut f) = fs::OpenOptions::new().write(true).open(&path) {
            let _ = f.write_all(&vec![0u8; meta.len() as usize]);
            let _ = f.sync_all();
        }
        fs::remove_file(&path)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- settings

/// The settings: shipped defaults with the person's own file laid over them.
#[derive(Debug, Clone)]
pub struct Settings(pub Value);

fn merge(base: &mut Value, over: &Value) {
    match (base, over) {
        (Value::Object(b), Value::Object(o)) => {
            for (k, v) in o {
                match b.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => merge(slot, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, o) => *b = o.clone(),
    }
}

/// What the settings file holds if the shipped one is missing.
pub fn defaults() -> Value {
    json!({
        "models": { "explain": "claude-haiku-5-5", "ask": "claude-sonnet-5-5", "think": "claude-opus-5-5" },
        "effort": { "explain": "low", "ask": "medium", "think": "high" },
        "prices": {
            "claude-haiku-5-5": [0.10, 0.50],
            "claude-sonnet-5-5": [2.0, 10.0],
            "claude-opus-5-5": [4.0, 20.0]
        },
        "names": {
            "claude-haiku-5-5": "Claude Haiku 5.5",
            "claude-sonnet-5-5": "Claude Sonnet 5.5",
            "claude-opus-5-5": "Claude Opus 5.5"
        },
        "who": "claude",
        "monthly_limit": 10.0,
        "local_model": ""
    })
}

impl Settings {
    pub fn load(home: &Path) -> Settings {
        Settings::load_from(Path::new(SHIPPED), &user_settings_path(home))
    }
    pub fn load_from(shipped: &Path, user: &Path) -> Settings {
        let mut v = defaults();
        if let Some(o) = util::read_opt(shipped).and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            merge(&mut v, &o);
        }
        merge(&mut v, &Value::Object(crate::localai_mend::object(user)));
        Settings(v)
    }
    pub fn model(&self, kind: Kind) -> String {
        self.0["models"][kind.key()].as_str().unwrap_or("claude-sonnet-5-5").to_string()
    }
    pub fn effort(&self, kind: Kind) -> Option<String> {
        self.0["effort"][kind.key()].as_str().filter(|s| !s.is_empty()).map(str::to_string)
    }
    /// Dollars per million tokens in and out.
    pub fn price(&self, model: &str) -> (f64, f64) {
        let p = &self.0["prices"][model];
        (p[0].as_f64().unwrap_or(5.0), p[1].as_f64().unwrap_or(25.0))
    }
    pub fn name(&self, model: &str) -> String {
        self.0["names"][model].as_str().map(str::to_string).unwrap_or_else(|| model.to_string())
    }
    pub fn who(&self) -> Who {
        self.0["who"].as_str().and_then(Who::parse).unwrap_or(Who::Claude)
    }
    /// Dollars a month; 0 means no limit.
    pub fn limit(&self) -> f64 {
        self.0["monthly_limit"].as_f64().unwrap_or(10.0).max(0.0)
    }
    pub fn local_model(&self) -> String {
        self.0["local_model"].as_str().unwrap_or("").to_string()
    }
    /// The same settings with another model for this kind of question.
    pub fn with_model(&self, kind: Kind, model: &str) -> Settings {
        let mut v = self.0.clone();
        v["models"][kind.key()] = json!(model);
        Settings(v)
    }
    /// The Claude models there are names for, as (id, name), cheapest first.
    pub fn claude_models(&self) -> Vec<(String, String)> {
        let mut m: Vec<(String, String, f64)> = self.0["names"]
            .as_object()
            .map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or(k).to_string(), self.price(k).1)).collect())
            .unwrap_or_default();
        m.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap_or(std::cmp::Ordering::Equal));
        m.into_iter().map(|(k, n, _)| (k, n)).collect()
    }
    /// The model picked last in Ground Control ("" = automatic).
    pub fn pick(&self) -> String {
        self.0["pick"].as_str().unwrap_or("").to_string()
    }
}

/// Change one of the person's own settings, leaving the rest of their file alone.
pub fn set_setting(home: &Path, key: &str, value: Value) -> Result<()> {
    let path = user_settings_path(home);
    let _turn = crate::localai_mend::turn(&path.with_extension("lock"))?;
    // What can be read of a damaged one stays.
    let (mut v, _) = crate::localai_mend::read_object::<serde_json::Map<String, Value>>(&path)?;
    v.insert(key.into(), value);
    util::write_atomic(&path, serde_json::to_string_pretty(&v)?.as_bytes(), 0o644)
}

// ---------------------------------------------------------------- the monthly limit

#[derive(Debug, Clone, PartialEq)]
pub struct Usage {
    pub month: String,
    pub spent: f64,
    pub asked: u64,
}

pub fn this_month() -> String {
    util::fmt_time(util::now_unix(), "%Y-%m", true)
}

impl Usage {
    pub fn load(home: &Path) -> Usage {
        let month = this_month();
        let v = Value::Object(util::read_opt(&usage_path(home)).map(|t| crate::localai_mend::object_in(t.as_bytes()).0).unwrap_or_default());
        if v["month"].as_str() == Some(month.as_str()) {
            Usage { month, spent: v["spent"].as_f64().unwrap_or(0.0), asked: v["asked"].as_u64().unwrap_or(0) }
        } else {
            Usage { month, spent: 0.0, asked: 0 }
        }
    }
    fn add(home: &Path, cost: f64) -> Usage {
        // Helpers ask at the same time: what one spent must not be lost.
        let _turn = crate::localai_mend::turn(&usage_path(home).with_extension("lock"));
        let mut u = Usage::load(home);
        u.spent += cost;
        u.asked += 1;
        let v = json!({ "month": u.month, "spent": (u.spent * 1e6).round() / 1e6, "asked": u.asked });
        let _ = util::write_atomic(&usage_path(home), v.to_string().as_bytes(), 0o600);
        u
    }
}

/// Count money spent by another part of DiscoveryOS (the Local AI app's Claude models).
pub fn add_usage(home: &Path, cost: f64) {
    let _ = Usage::add(home, cost);
}

pub fn cost(s: &Settings, model: &str, input: u64, output: u64) -> f64 {
    let (pin, pout) = s.price(model);
    input as f64 * pin / 1e6 + output as f64 * pout / 1e6
}

/// "about 1¢", "about $0.12".
pub fn money(d: f64) -> String {
    if d < 0.005 {
        "under 1\u{a2}".into()
    } else if d < 0.995 {
        format!("about {}\u{a2}", (d * 100.0).round() as i64)
    } else {
        format!("about ${d:.2}")
    }
}

/// "$0.42 of $10 this month".
pub fn month_words(u: &Usage, limit: f64) -> String {
    if limit > 0.0 {
        let lim = if limit.fract() == 0.0 { format!("${limit:.0}") } else { format!("${limit:.2}") };
        format!("${:.2} of {lim} this month", u.spent)
    } else {
        format!("${:.2} this month", u.spent)
    }
}

// ---------------------------------------------------------------- questions and answers

#[derive(Debug, Clone, PartialEq)]
pub struct Turn {
    pub user: bool,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Question {
    pub kind: Kind,
    pub turns: Vec<Turn>,
    /// Ask Local AI whatever the setting says.
    pub local: bool,
    /// Who answers, picked in Ground Control: a Claude model id, or
    /// "local:NAME" for a Local AI model. None follows the settings.
    pub pick: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Answer {
    pub text: String,
    /// "Claude Sonnet 5.5" or "Local AI (llama3.2)".
    pub by: String,
    pub cost: f64,
    pub local: bool,
    pub usage: Option<Usage>,
    /// A sentence when the answer came from Local AI because Claude couldn't be used.
    pub note: Option<String>,
}

/// Swap the person's name, home folder and computer name for neutral words,
/// so a log sent away says nothing about who they are.
pub fn tidy(text: &str, home: &Path) -> String {
    let mut t = text.to_string();
    let h = home.to_string_lossy().to_string();
    if h.len() > 1 {
        t = t.replace(&h, "~");
    }
    if let Some(user) = home.file_name().and_then(|n| n.to_str()) {
        // Two letters is enough ("al"): only whole words are replaced.
        if user.len() >= 2 {
            t = replace_word(&t, user, "you");
        }
    }
    if let Some(host) = util::read_opt(Path::new("/etc/hostname")).map(|s| s.trim().to_string()) {
        if host.len() >= 3 {
            t = replace_word(&t, &host, "this-computer");
        }
    }
    // Keys and passwords in a command or a log stay on the computer (5.78).
    t.split('\n').map(crate::bug::hide_secrets).collect::<Vec<_>>().join("\n")
}

/// Replace whole words only, so "ab" does not change "about". An end of
/// the word that is not a letter or digit itself (a Wi-Fi name ending in
/// "!") needs no gap beside it.
pub(crate) fn replace_word(text: &str, word: &str, with: &str) -> String {
    let wordy = |c: char| c.is_alphanumeric() || c == '_';
    let Some(step) = word.chars().next().map(char::len_utf8) else { return text.to_string() };
    let (first, last) = (word.chars().next().is_some_and(wordy), word.chars().next_back().is_some_and(wordy));
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    while let Some(i) = text[pos..].find(word) {
        let (a, b) = (pos + i, pos + i + word.len());
        // Looked up in the whole text, so a letter that was part of the
        // match just before still counts as standing in front.
        let before = text[..a].chars().next_back();
        let after = text[b..].chars().next();
        out.push_str(&text[pos..a]);
        if (!first || before.map_or(true, |c| !wordy(c))) && (!last || after.map_or(true, |c| !wordy(c))) {
            out.push_str(with);
            pos = b;
        } else {
            out.push_str(&text[a..a + step]);
            pos = a + step;
        }
    }
    out.push_str(&text[pos..]);
    out
}

/// Keep the end of a long log, where the error usually is.
pub fn clip(text: &str) -> String {
    if text.len() <= MAX_INPUT {
        return text.to_string();
    }
    let mut start = text.len() - MAX_INPUT;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    format!("[earlier lines left out]\n{}", &text[start..])
}

/// What every answer is told about this computer and how to answer.
pub fn system_prompt(kind: Kind, commands: &str) -> String {
    let shape = match kind {
        Kind::Explain => "You are given a log or check result that went wrong. Answer in exactly three short parts, each starting on its own line with its label:\nWhat happened: one or two sentences in plain English.\nIs anything broken: say plainly whether the computer is still fine to use (an update that failed usually leaves the running system untouched).\nNext step: the one thing to do now, with the exact command on its own line if there is one.",
        Kind::Ask | Kind::Think => "Answer in three to six short lines unless the question really needs more. Lead with the answer.",
    };
    format!(
        "You are the built-in helper of DiscoveryOS, a Linux system for one person's laptop. You answer questions about it in plain English for someone who is not a Linux expert.\n\n\
Facts about DiscoveryOS:\n\
- Based on Arch Linux, with the COSMIC desktop (Wayland). The terminal shell is bash.\n\
- The system is kept in versions: `discovery update` prepares a new version that starts at the next restart, `discovery back` returns to the one before. The running system is never changed in place by an update.\n\
- System files can be read-only; apps come from Flathub (COSMIC Store, `flatpak`). Packages from Ubuntu, Fedora, Debian or the AUR go in dev boxes (Distrobox), never straight onto the system.\n\
- Ground Control is the app for health checks, updates, switches and these AI helpers.\n\
- Ground Control pages: Home, Updates, Fix a problem, Personalization, Settings (incl. Mouse buttons), Your apps (Change your apps adds any; Android, Dev boxes and Apps on a USB drive are there too), AI helpers, Back up your files, Help and guide (remote help, Report a bug, the owner's guide, what's new). Explanations are behind the small i on a row, and rarer actions in its three dots. Point people who avoid the terminal to the page that does the same thing.\n\
- Dictation is an optional extra (Handy, worked out on this computer): Super + H starts and stops it, and so does `discovery dictate`. When it misbehaves (the microphone stays on, nothing is typed), `discovery dictate status` says what it is doing and did last. It is added in Ground Control \u{203a} Your apps, under AI assistants.\n\
- Mouse buttons (Logitech MX Master 3 = mx3, MX Master 4 = mx4, Pebble = pebble) are set in Ground Control \u{203a} Settings \u{203a} Mouse buttons, or with `discovery mouse` (shows them) and `discovery mouse set MOUSE BUTTON ACTION`. Buttons: middle (wheel click), shift (SmartShift), fwd, back, gesture; the Pebble has only middle. ACTION is default, dictate (press to start and stop dictation), dictate-hold (talk while held, MX only), or keys such as Ctrl+Insert. For dictation on a button always use dictate or dictate-hold, never the keys Super+H. `discovery mouse restart` starts the button helper over; `discovery fix mouse` reconnects a mouse that lost its buttons.\n\
- Its own `discovery` command has these subcommands:\n{commands}\n\n\
How to answer:\n\
- {shape}\n\
- Plain text for a terminal: no Markdown headings, bold, tables or code fences.\n\
- Put each command the person could run on its own line, indented by two spaces, with nothing else on that line.\n\
- Prefer `discovery` commands, flatpak and the dev boxes over raw pacman. Never suggest disabling security features or editing system files unless there is no other way, and say so if so.\n\
- You cannot run anything. Never say you ran or changed something; the person copies and runs commands themselves.\n\
- If you are not sure, say so briefly rather than guessing."
    )
}

/// Is the laptop running on mains power? (No battery at all counts as plugged in.)
pub fn plugged_in() -> bool {
    !crate::policy::on_battery()
}

/// The chat models Local AI has, if it is running (embedding models left out).
pub fn local_models() -> Vec<String> {
    let Ok(o) = Command::new("curl").args(["-sS", "--max-time", "3", &format!("{OLLAMA}/api/tags")]).stderr(Stdio::null()).output() else { return Vec::new() };
    if !o.status.success() {
        return Vec::new();
    }
    let v: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
    v["models"].as_array().map(|a| a.iter().filter_map(|m| m["name"].as_str().map(str::to_string)).filter(|n| !n.contains("embed")).collect()).unwrap_or_default()
}

/// The Local AI model to use, if Local AI is running and has one.
pub fn local_model(s: &Settings) -> Option<String> {
    let names = local_models();
    let want = s.local_model();
    named(&names, &want).or_else(|| names.into_iter().next())
}

/// The model here that is meant by `want`. By its whole name: Ollama takes
/// one without its ":3b" for ":latest", and says there is no such model.
fn named(names: &[String], want: &str) -> Option<String> {
    let latest = format!("{want}:latest");
    let by = |f: &dyn Fn(&str) -> bool| names.iter().find(|n| f(n)).cloned();
    if want.is_empty() {
        return None;
    }
    by(&|n| n == want).or_else(|| by(&|n| n == latest)).or_else(|| by(&|n| n.split(':').next() == Some(want)))
}

/// Who should answer this question, before anything is sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Route {
    Claude,
    Local(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Situation {
    pub who: Who,
    pub forced_local: bool,
    pub has_key: bool,
    pub plugged_in: bool,
    pub over_limit: bool,
    pub local: Option<String>,
}

/// Decide who answers. Returns the route and, when it differs from the
/// setting, a sentence that says why.
pub fn route(s: &Situation) -> std::result::Result<(Route, Option<String>), String> {
    let local = |why: Option<&str>| match &s.local {
        Some(m) => Ok((Route::Local(m.clone()), why.map(str::to_string))),
        None => Err(String::new()),
    };
    let wants_local = s.forced_local || s.who == Who::Local || (s.who == Who::Battery && s.plugged_in);
    if wants_local {
        if s.local.is_some() {
            return local(None);
        }
        if s.forced_local || s.who == Who::Local {
            return Err("Local AI isn't running, or has no model yet. Start it with: discovery ai on".into());
        }
        // Plugged in but Local AI is not there: Claude it is.
    }
    if !s.has_key {
        return local(Some("No Claude key, so Local AI answered.")).map_err(|_| "No Claude key yet. Add one with: discovery ask setup (or in Ground Control, AI helpers).".to_string());
    }
    if s.over_limit {
        return local(Some("This month's Claude limit is reached, so Local AI answered."))
            .map_err(|_| "This month's Claude limit is reached. Raise it with: discovery ask setup".to_string());
    }
    Ok((Route::Claude, None))
}

/// What the helper is told about this computer as it is now, so an answer
/// can say "dictation isn't set up yet" or name the button already in use.
pub fn computer_facts(home: &Path) -> String {
    let mut f = String::new();
    let dictation = Path::new("/usr/local/bin/handy").exists();
    f.push_str(if dictation { "- Dictation is set up.\n" } else { "- Dictation is not set up.\n" });
    match crate::mouse::Conf::load(home) {
        Some(c) => {
            let r = c.render();
            let lines: Vec<&str> = r.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).collect();
            if lines.is_empty() {
                f.push_str("- No mouse buttons are set.\n");
            } else {
                f.push_str("- Mouse buttons now (mouse.button = action):\n");
                for l in lines {
                    f.push_str(&format!("  {l}\n"));
                }
            }
        }
        None => f.push_str("- Mouse buttons have not been changed in Ground Control.\n"),
    }
    f
}

/// Ask, and keep the answer for a follow-up.
pub fn answer(home: &Path, q: &Question, commands: &str) -> Result<Answer> {
    let mut s = Settings::load(home);
    let mut system = format!("{}\n\nThis computer now:\n{}", system_prompt(q.kind, commands), computer_facts(home));
    if let Some(g) = q.turns.iter().rev().find(|t| t.user).filter(|_| q.kind != Kind::Explain).and_then(|t| crate::localai_help::for_ask(&t.text)) {
        system.push_str(&format!("\n\nFrom the guide of DiscoveryOS, for this question. Where it fits, answer from it, with its names of pages, buttons and commands:\n{g}"));
    }
    // A Local AI model picked by name answers straight away.
    if let Some(m) = q.pick.as_deref().and_then(|p| p.strip_prefix("local:")) {
        let a = ask_local(m, &system, &q.turns)?;
        save_last(home, q, &a);
        return Ok(a);
    }
    let picked_claude = q.pick.as_deref().filter(|p| !p.is_empty());
    if let Some(m) = picked_claude {
        s = s.with_model(q.kind, m);
    }
    let usage = Usage::load(home);
    let limit = s.limit();
    let who = if picked_claude.is_some() { Who::Claude } else { s.who() };
    let wants_local = q.local || who != Who::Claude;
    let sit = Situation {
        who,
        forced_local: q.local,
        has_key: has_key(home),
        plugged_in: plugged_in(),
        over_limit: limit > 0.0 && usage.spent >= limit,
        local: if wants_local || !has_key(home) || (limit > 0.0 && usage.spent >= limit) { local_model(&s) } else { None },
    };
    let (r, note) = route(&sit).map_err(util::Error)?;
    let mut a = match r {
        Route::Local(m) => ask_local(&m, &system, &q.turns)?,
        Route::Claude => ask_claude(home, &s, q.kind, &system, &q.turns)?,
    };
    a.note = note;
    save_last(home, q, &a);
    Ok(a)
}

/// Ask with a system prompt of the caller's own (the bug report), routed
/// like any question but not kept for follow-ups.
pub fn answer_with(home: &Path, kind: Kind, system: &str, text: &str, local_only: bool) -> Result<Answer> {
    let s = Settings::load(home);
    let usage = Usage::load(home);
    let limit = s.limit();
    let over = limit > 0.0 && usage.spent >= limit;
    let sit = Situation {
        who: s.who(),
        forced_local: local_only,
        has_key: has_key(home),
        plugged_in: plugged_in(),
        over_limit: over,
        local: if local_only || s.who() != Who::Claude || !has_key(home) || over { local_model(&s) } else { None },
    };
    let (r, note) = route(&sit).map_err(util::Error)?;
    let turns = vec![Turn { user: true, text: text.to_string() }];
    let mut a = match r {
        Route::Local(m) => ask_local(&m, system, &turns)?,
        Route::Claude => ask_claude(home, &s, kind, system, &turns)?,
    };
    a.note = note;
    Ok(a)
}

/// Is an AI set up at all: a Claude key, or Local AI installed? Things that
/// only make sense with an AI (Report a bug) stay out of sight otherwise.
pub fn ai_set_up(home: &Path) -> bool {
    has_key(home) || local_models_on_disk()
}

/// The models folder in Ollama's drop-in, written with quotes (5.78, so a
/// folder with a space in its name works) or without (before).
pub fn models_dir_in(conf: &str) -> Option<String> {
    conf.lines().find_map(|l| {
        let v = l.trim().strip_prefix("Environment=")?.trim();
        let v = v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v);
        v.strip_prefix("OLLAMA_MODELS=").map(|d| d.trim().to_string())
    })
}

/// Has Local AI got at least one model downloaded? Read from disk, so it
/// also works while Ollama is stopped.
fn local_models_on_disk() -> bool {
    if !Path::new("/usr/bin/ollama").exists() {
        return false;
    }
    let mut dirs = vec![PathBuf::from("/var/lib/ollama")];
    // A models folder chosen in the installer or with `discovery ai models`.
    if let Some(conf) = util::read_opt(Path::new("/etc/systemd/system/ollama.service.d/discovery-models.conf")) {
        if let Some(d) = models_dir_in(&conf) {
            dirs.insert(0, PathBuf::from(d));
        }
    }
    fn any_file(p: &Path, depth: u32) -> bool {
        let Ok(rd) = fs::read_dir(p) else { return false };
        rd.flatten().any(|e| {
            let p = e.path();
            if p.is_dir() { depth > 0 && any_file(&p, depth - 1) } else { true }
        })
    }
    dirs.iter().any(|d| any_file(&d.join("manifests"), 6) || any_file(&d.join("manifests-v2"), 6) || any_file(&d.join("models/manifests"), 6))
}

fn messages(turns: &[Turn]) -> Value {
    Value::Array(turns.iter().map(|t| json!({ "role": if t.user { "user" } else { "assistant" }, "content": t.text })).collect())
}

/// The request body sent to Claude.
pub fn claude_body(s: &Settings, kind: Kind, system: &str, turns: &[Turn]) -> Value {
    let mut body = json!({
        "model": s.model(kind),
        "max_tokens": kind.max_tokens(),
        "system": system,
        "messages": messages(turns),
        "thinking": { "type": "adaptive" }
    });
    if let Some(e) = s.effort(kind) {
        body["output_config"] = json!({ "effort": e });
    }
    body
}

/// A private temporary file for the request body (it holds the question, never the key).
fn private_file(data: &[u8]) -> Result<PathBuf> {
    let dir = util::runtime_dir();
    // A counter in the name: two questions sent in the same second by one
    // window (a chat and "Explain this") each get their own file (5.52).
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = dir.join(format!("discovery-ask-{}-{}-{seq}.json", std::process::id(), util::now_unix()));
    let mut f = fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&path)?;
    f.write_all(data)?;
    Ok(path)
}

/// POST JSON with curl. Headers (and so the key) go in on standard input.
fn post(url: &str, headers: &[String], body: &Value, secs: u32) -> Result<(u32, String)> {
    let file = private_file(body.to_string().as_bytes())?;
    let mut cfg = format!("url = \"{url}\"\nrequest = \"POST\"\nsilent\nshow-error\nmax-time = {secs}\nwrite-out = \"\\n%{{http_code}}\"\ndata-binary = \"@{}\"\n", file.display());
    for h in headers {
        cfg.push_str(&format!("header = \"{}\"\n", h.replace('\\', "\\\\").replace('"', "\\\"")));
    }
    let child = Command::new("curl").args(["--config", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn();
    let result = (|| {
        let mut child = child.map_err(|e| util::Error(format!("could not start curl: {e}")))?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(cfg.as_bytes())?;
        }
        let o = child.wait_with_output()?;
        curl_answer(o.status.code(), &String::from_utf8_lossy(&o.stdout), &String::from_utf8_lossy(&o.stderr))
    })();
    let _ = fs::remove_file(&file);
    result
}

/// What curl came back with: the HTTP status and the reply. curl prints the
/// status even when it fails ("000" when no reply came at all), so a failure
/// shows in how curl ended, never in empty output.
fn curl_answer(exit: Option<i32>, out: &str, err: &str) -> Result<(u32, String)> {
    let (text, code) = out.rsplit_once('\n').unwrap_or(("", out));
    let code: u32 = code.trim().parse().unwrap_or(0);
    if exit == Some(28) {
        bail!("no answer in time. Try again in a moment.");
    }
    if exit != Some(0) && code == 0 {
        bail!("couldn't reach the service. Are you online? ({})", err.trim().trim_start_matches("curl: "));
    }
    Ok((code, text.to_string()))
}

/// Read Claude's reply: the text, and the tokens used.
pub fn read_reply(code: u32, body: &str) -> Result<(String, u64, u64)> {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    if code != 200 {
        let kind = v["error"]["type"].as_str().unwrap_or("");
        let msg = v["error"]["message"].as_str().unwrap_or("").to_string();
        let low = msg.to_lowercase();
        bail!(
            "{}",
            match (code, kind) {
                (401, _) | (_, "authentication_error") => "Claude didn't accept the key. Check it with: discovery ask setup".to_string(),
                (403, _) | (_, "permission_error") => format!("this key isn't allowed to do that ({msg})"),
                _ if low.contains("credit balance") => "your Claude API credit has run out. Add credit in your Claude Console billing settings.".to_string(),
                (429, _) => "too many questions at once. Wait a minute and try again.".to_string(),
                (529, _) | (_, "overloaded_error") => "Claude is busy right now. Try again in a minute.".to_string(),
                (404, _) | (_, "not_found_error") => format!("Claude doesn't know that model name. Check models in {SHIPPED} or ~/.config/discovery/claude.json ({msg})"),
                _ => format!("Claude said: {} (HTTP {code})", if msg.is_empty() { "something went wrong" } else { msg.as_str() }),
            }
        );
    }
    let text: Vec<&str> = v["content"].as_array().map(|c| c.iter().filter(|b| b["type"] == "text").filter_map(|b| b["text"].as_str()).collect()).unwrap_or_default();
    let used_in = v["usage"]["input_tokens"].as_u64().unwrap_or(0)
        + v["usage"]["cache_creation_input_tokens"].as_u64().unwrap_or(0)
        + v["usage"]["cache_read_input_tokens"].as_u64().unwrap_or(0);
    let used_out = v["usage"]["output_tokens"].as_u64().unwrap_or(0);
    let mut answer = text.join("\n").trim().to_string();
    match v["stop_reason"].as_str() {
        Some("refusal") if answer.is_empty() => answer = "Claude can't help with that one.".into(),
        Some("max_tokens") => answer.push_str("\n\n(The answer was cut short. Ask a narrower question, or follow up with: discovery ask more)"),
        _ => {}
    }
    if answer.is_empty() {
        bail!("Claude sent an empty answer. Try asking again.");
    }
    Ok((answer, used_in, used_out))
}

fn ask_claude(home: &Path, s: &Settings, kind: Kind, system: &str, turns: &[Turn]) -> Result<Answer> {
    let Some(k) = key(home) else { bail!("no Claude key yet. Add one with: discovery ask setup") };
    let body = claude_body(s, kind, system, turns);
    let headers = vec![format!("x-api-key: {k}"), format!("anthropic-version: {API_VERSION}"), "content-type: application/json".to_string()];
    // Test builds can point at a stand-in server; release builds always use Anthropic's.
    let url = if cfg!(debug_assertions) { std::env::var("DISCOVERY_TEST_CLAUDE_API").unwrap_or_else(|_| API.to_string()) } else { API.to_string() };
    let (code, reply) = post(&url, &headers, &body, 300)?;
    let (text, used_in, used_out) = read_reply(code, &reply)?;
    let model = s.model(kind);
    let c = cost(s, &model, used_in, used_out);
    let usage = Usage::add(home, c);
    Ok(Answer { text, by: s.name(&model), cost: c, local: false, usage: Some(usage), note: None })
}

fn ask_local(model: &str, system: &str, turns: &[Turn]) -> Result<Answer> {
    let mut msgs = vec![json!({ "role": "system", "content": system })];
    if let Value::Array(m) = messages(turns) {
        msgs.extend(m);
    }
    // The same settings as Local AI's chats, so the model isn't loaded again.
    let body = json!({ "model": model, "messages": msgs, "stream": false, "options": crate::localai::run_options(model) });
    let (code, reply) = post(&format!("{OLLAMA}/api/chat"), &["content-type: application/json".to_string()], &body, 600)?;
    let v: Value = serde_json::from_str(&reply).unwrap_or(Value::Null);
    if code != 200 {
        bail!("Local AI said: {}", v["error"].as_str().unwrap_or("something went wrong"));
    }
    let text = v["message"]["content"].as_str().unwrap_or("").trim();
    // Some local models write their thinking first.
    let text = match text.rfind("</think>") {
        Some(i) => text[i + 8..].trim(),
        None => text,
    };
    if text.is_empty() {
        bail!("Local AI sent an empty answer. Try asking again.");
    }
    Ok(Answer { text: text.to_string(), by: format!("Local AI ({model})"), cost: 0.0, local: true, usage: None, note: None })
}

// ---------------------------------------------------------------- the last question, for follow-ups

fn save_last(home: &Path, q: &Question, a: &Answer) {
    let mut turns: Vec<Value> = q.turns.iter().map(|t| json!({ "user": t.user, "text": t.text })).collect();
    turns.push(json!({ "user": false, "text": a.text }));
    // Keep a follow-up chain from growing without end.
    while turns.len() > 12 {
        turns.drain(0..2);
    }
    let v = json!({ "kind": q.kind.key(), "local": q.local, "turns": turns, "by": a.by, "when": util::now_unix() });
    let _ = util::write_atomic(&last_path(home), v.to_string().as_bytes(), 0o600);
}

/// The last question and its answer, for "discovery ask more" and Ground Control.
pub fn last(home: &Path) -> Option<(Kind, bool, Vec<Turn>, String)> {
    let v: Value = serde_json::from_str(&util::read_opt(&last_path(home))?).ok()?;
    let turns: Vec<Turn> = v["turns"].as_array()?.iter().map(|t| Turn { user: t["user"].as_bool().unwrap_or(true), text: t["text"].as_str().unwrap_or("").to_string() }).collect();
    if turns.is_empty() {
        return None;
    }
    Some((Kind::parse(v["kind"].as_str().unwrap_or("ask")), v["local"].as_bool().unwrap_or(false), turns, v["by"].as_str().unwrap_or("").to_string()))
}

/// A follow-up to the last question.
pub fn follow_up(home: &Path, text: &str) -> Option<Question> {
    let (kind, local, mut turns, _) = last(home)?;
    turns.push(Turn { user: true, text: text.to_string() });
    Some(Question { kind: if kind == Kind::Explain { Kind::Ask } else { kind }, turns, local, pick: None })
}

// ---------------------------------------------------------------- past chats

/// One past chat in Ground Control's list.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatInfo {
    pub id: String,
    pub title: String,
    pub when: i64,
}

/// One chat: its turns and, for each answer, who wrote it ("" for questions).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub turns: Vec<Turn>,
    pub by: Vec<String>,
}

/// Past chats are kept this long, on this computer only.
pub const CHAT_DAYS: i64 = 30;
const CHATS_SHOWN: usize = 20;

pub fn chats_dir(home: &Path) -> PathBuf {
    state_dir(home).join("chats")
}

/// A short title from the first question.
pub fn chat_title(turns: &[Turn]) -> String {
    let q = turns.iter().find(|t| t.user).map(|t| t.text.as_str()).unwrap_or("");
    let line = q.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    if line.chars().count() > 48 {
        format!("{}\u{2026}", line.chars().take(47).collect::<String>().trim_end())
    } else {
        line.to_string()
    }
}

/// Keep a chat (readable only by this person).
pub fn save_chat(home: &Path, c: &Chat) -> Result<()> {
    let dir = chats_dir(home);
    fs::create_dir_all(&dir)?;
    let _ = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700));
    let turns: Vec<Value> = c.turns.iter().enumerate().map(|(i, t)| json!({ "user": t.user, "text": t.text, "by": c.by.get(i).cloned().unwrap_or_default() })).collect();
    let v = json!({ "id": c.id, "title": c.title, "when": util::now_unix(), "turns": turns });
    util::write_atomic(&dir.join(format!("{}.json", c.id)), v.to_string().as_bytes(), 0o600)
}

fn chat_ok(id: &str) -> bool {
    !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn load_chat(home: &Path, id: &str) -> Option<Chat> {
    if !chat_ok(id) {
        return None;
    }
    let v: Value = serde_json::from_str(&util::read_opt(&chats_dir(home).join(format!("{id}.json")))?).ok()?;
    let arr = v["turns"].as_array()?;
    Some(Chat {
        id: id.to_string(),
        title: v["title"].as_str().unwrap_or("").to_string(),
        turns: arr.iter().map(|t| Turn { user: t["user"].as_bool().unwrap_or(true), text: t["text"].as_str().unwrap_or("").to_string() }).collect(),
        by: arr.iter().map(|t| t["by"].as_str().unwrap_or("").to_string()).collect(),
    })
}

/// The newest chats first. Chats older than CHAT_DAYS are deleted on the way.
pub fn list_chats(home: &Path) -> Vec<ChatInfo> {
    chats_at(home, util::now_unix(), util::may_age)
}

fn chats_at(home: &Path, now: i64, may: impl Fn(i64, &[i64]) -> bool) -> Vec<ChatInfo> {
    let (mut out, mut old) = (Vec::new(), Vec::new());
    for e in fs::read_dir(chats_dir(home)).into_iter().flatten().flatten() {
        let p = e.path();
        let Some(v) = util::read_opt(&p).and_then(|t| serde_json::from_str::<Value>(&t).ok()) else { continue };
        let when = v["when"].as_i64().unwrap_or(0);
        if now - when > CHAT_DAYS * 86_400 {
            old.push(p);
        }
        let id = v["id"].as_str().unwrap_or("").to_string();
        if chat_ok(&id) {
            out.push(ChatInfo { id, title: v["title"].as_str().unwrap_or("").to_string(), when });
        }
    }
    if !old.is_empty() && may(now, &out.iter().map(|c| c.when).collect::<Vec<_>>()) {
        out.retain(|c| now - c.when <= CHAT_DAYS * 86_400);
        for p in old {
            let _ = fs::remove_file(p);
        }
    }
    out.sort_by(|a, b| b.when.cmp(&a.when));
    out.truncate(CHATS_SHOWN);
    out
}

pub fn forget_chat(home: &Path, id: &str) {
    if chat_ok(id) {
        let _ = fs::remove_file(chats_dir(home).join(format!("{id}.json")));
    }
}

/// The turns sent with a follow-up: the latest ones, starting with a question.
pub fn recent_turns(turns: &[Turn]) -> Vec<Turn> {
    let mut start = turns.len().saturating_sub(12);
    while start < turns.len() && !turns[start].user {
        start += 1;
    }
    turns[start..].to_vec()
}

/// Is any helper able to answer right now (a key, Local AI chosen, or
/// Local AI with a model: without a key it answers, see `route`)?
pub fn available(home: &Path) -> bool {
    has_key(home) || Settings::load(home).who() == Who::Local || local_models_on_disk()
}

/// The lines of an answer that are commands (indented by two spaces).
pub fn commands_in(answer: &str) -> Vec<String> {
    answer
        .lines()
        .filter(|l| (l.starts_with("  ") || l.starts_with('\t')) && !l.trim().is_empty())
        .map(|l| l.trim().trim_start_matches("$ ").to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Helpers ask at the same time, and the window and the terminal too:
    /// what was forgotten here went past the monthly limit.
    #[test]
    fn nothing_spent_is_forgotten() {
        let h = std::env::temp_dir().join(format!("dl-spent-{}", std::process::id()));
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    for _ in 0..10 {
                        add_usage(&h, 0.01);
                        crate::localai_online::add_usage(&h, "openai", 3, 1);
                    }
                });
            }
        });
        let u = Usage::load(&h);
        assert_eq!((u.asked, (u.spent * 100.0).round()), (80, 80.0));
        assert_eq!(crate::localai_online::usage(&h).used["openai"], (240, 80));
        let _ = std::fs::remove_dir_all(&h);
    }

    /// Two settings changed at once are both kept, and a slip in a file
    /// edited by hand costs only what can't be read.
    #[test]
    fn the_other_settings_stay() {
        let h = std::env::temp_dir().join(format!("dl-claude-set-{}", std::process::id()));
        std::thread::scope(|s| {
            for n in 0..8 {
                let h = &h;
                s.spawn(move || set_setting(h, &format!("k{n}"), json!(n)).unwrap());
            }
        });
        let now = util::read_opt(&user_settings_path(&h)).unwrap();
        assert!((0..8).all(|n| now.contains(&format!("\"k{n}\""))), "{now}");
        util::write_atomic(&user_settings_path(&h), b"{\n  \"monthly_limit\": 3.0,\n  \"who\": \"claude\"\n  \"pick\": \"x\"\n}\n", 0o644).unwrap();
        set_setting(&h, "local_model", json!("small")).unwrap();
        let s = Settings::load(&h);
        assert_eq!((s.limit(), s.local_model().as_str()), (3.0, "small"));
        let _ = std::fs::remove_dir_all(&h);
    }

    fn sit() -> Situation {
        Situation { who: Who::Claude, forced_local: false, has_key: true, plugged_in: true, over_limit: false, local: None }
    }

    #[test]
    fn a_local_model_is_asked_by_its_whole_name() {
        let here: Vec<String> = ["other:1b", "small:3b", "small:latest", "big:70b"].map(String::from).to_vec();
        assert_eq!(named(&here, "big").as_deref(), Some("big:70b"));
        assert_eq!(named(&here, "small").as_deref(), Some("small:latest"));
        assert_eq!(named(&here, "small:3b").as_deref(), Some("small:3b"));
        assert_eq!(named(&here, "gone"), None);
        assert_eq!(named(&here, ""), None);
    }

    #[test]
    fn routes_questions() {
        assert_eq!(route(&sit()).unwrap().0, Route::Claude);
        // No key and no Local AI: say how to add one.
        assert!(route(&Situation { has_key: false, ..sit() }).unwrap_err().contains("discovery ask setup"));
        // No key but Local AI: it answers, and says why.
        let (r, why) = route(&Situation { has_key: false, local: Some("llama3.2".into()), ..sit() }).unwrap();
        assert_eq!(r, Route::Local("llama3.2".into()));
        assert!(why.unwrap().contains("No Claude key"));
        // Over the limit.
        assert!(route(&Situation { over_limit: true, ..sit() }).unwrap_err().contains("limit"));
        // Battery: local when plugged in, Claude on battery, Claude when local is missing.
        let b = Situation { who: Who::Battery, local: Some("m".into()), ..sit() };
        assert_eq!(route(&b).unwrap().0, Route::Local("m".into()));
        assert_eq!(route(&Situation { plugged_in: false, ..b.clone() }).unwrap().0, Route::Claude);
        assert_eq!(route(&Situation { local: None, ..b }).unwrap().0, Route::Claude);
        // --local never falls back to Claude.
        assert!(route(&Situation { forced_local: true, ..sit() }).unwrap_err().contains("discovery ai on"));
    }

    #[test]
    fn reads_claude_replies() {
        let ok = r#"{"content":[{"type":"thinking","thinking":""},{"type":"text","text":"Zen is a browser."}],"stop_reason":"end_turn","usage":{"input_tokens":1000,"output_tokens":200}}"#;
        assert_eq!(read_reply(200, ok).unwrap(), ("Zen is a browser.".to_string(), 1000, 200));
        let bad = r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        assert!(read_reply(401, bad).unwrap_err().0.contains("didn't accept the key"));
        let broke = r#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}"#;
        assert!(read_reply(400, broke).unwrap_err().0.contains("credit has run out"));
        let refused = r#"{"content":[],"stop_reason":"refusal","usage":{"input_tokens":5,"output_tokens":0}}"#;
        assert!(read_reply(200, refused).unwrap().0.contains("can't help"));
    }

    #[test]
    fn prices_and_words() {
        let s = Settings(defaults());
        assert!((cost(&s, "claude-sonnet-5-5", 1_000_000, 0) - 2.0).abs() < 1e-9);
        assert!((cost(&s, "claude-haiku-5-5", 2000, 400) - 0.0004).abs() < 1e-9);
        assert_eq!(money(0.004), "under 1\u{a2}");
        assert_eq!(money(0.012), "about 1\u{a2}");
        assert_eq!(money(1.5), "about $1.50");
        assert_eq!(month_words(&Usage { month: "x".into(), spent: 0.42, asked: 3 }, 10.0), "$0.42 of $10 this month");
    }

    #[test]
    fn settings_layer() {
        let dir = std::env::temp_dir().join(format!("claude-set-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("ship.json"), r#"{"models":{"ask":"claude-sonnet-9"},"who":"local"}"#).unwrap();
        fs::write(dir.join("user.json"), r#"{"models":{"think":"claude-opus-9"},"monthly_limit":5}"#).unwrap();
        let s = Settings::load_from(&dir.join("ship.json"), &dir.join("user.json"));
        assert_eq!(s.model(Kind::Ask), "claude-sonnet-9");
        assert_eq!(s.model(Kind::Think), "claude-opus-9");
        assert_eq!(s.model(Kind::Explain), "claude-haiku-5-5");
        assert_eq!(s.who(), Who::Local);
        assert_eq!(s.limit(), 5.0);
        let b = claude_body(&s, Kind::Explain, "sys", &[Turn { user: true, text: "hi".into() }]);
        assert_eq!(b["output_config"]["effort"], "low");
        assert_eq!(b["thinking"]["type"], "adaptive");
        assert_eq!(b["messages"][0]["role"], "user");
        fs::remove_dir_all(&dir).unwrap();
    }

    // Test keys are split with concat! so the source never holds anything
    // that looks like a real key (the weekly agent refuses to push those).
    #[test]
    fn keys_stay_private() {
        let home = std::env::temp_dir().join(format!("claude-key-{}", std::process::id()));
        assert!(!has_key(&home));
        assert!(save_key(&home, "not a key").is_err());
        save_key(&home, concat!("  sk-ant", "-api03-abcdefghijklmnopqrstuvwxyz_0123  ")).unwrap();
        let mode = fs::metadata(key_path(&home)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(key(&home).unwrap(), concat!("sk-ant", "-api03-abcdefghijklmnopqrstuvwxyz_0123"));
        remove_key(&home).unwrap();
        assert!(!has_key(&home));
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn being_offline_is_said_plainly() {
        // What curl really prints with no network: an empty reply and status 000.
        let e = curl_answer(Some(6), "\n000", "curl: (6) Could not resolve host: api.anthropic.com").unwrap_err().0;
        assert!(e.contains("Are you online?") && e.contains("Could not resolve host"), "{e}");
        assert!(curl_answer(Some(7), "\n000", "curl: (7) Failed to connect").unwrap_err().0.contains("Are you online?"));
        // Too slow, with or without the start of a reply.
        assert!(curl_answer(Some(28), "\n000", "").unwrap_err().0.contains("in time"));
        assert!(curl_answer(Some(28), "{\"content\":[\n200", "").unwrap_err().0.contains("in time"));
        // A reply, good or bad, is handed on for read_reply to put into words.
        assert_eq!(curl_answer(Some(0), "{\"a\":\n1}\n200", "").unwrap(), (200, "{\"a\":\n1}".to_string()));
        assert_eq!(curl_answer(Some(0), "{}\n401", "").unwrap().0, 401);
    }

    #[test]
    fn whole_words_only() {
        assert_eq!(replace_word("guest and guests, guest2, a_guest; guest.", "guest", "you"), "you and guests, guest2, a_guest; you.");
        // A word that ends in the name twice over is still another word.
        assert_eq!(replace_word("banana for na", "na", "you"), "banana for you");
        // A name with its own punctuation at the end needs no gap after it.
        assert_eq!(replace_word("joined Cafe!now", "Cafe!", "[x]"), "joined [x]now");
        assert_eq!(replace_word("abc", "", "x"), "abc");
    }

    #[test]
    fn tidies_logs() {
        let t = tidy("error in /home/guest/x for guest; guests stays", Path::new("/home/guest"));
        assert_eq!(t, "error in ~/x for you; guests stays");
        assert!(clip(&"x".repeat(MAX_INPUT + 10)).starts_with("[earlier lines left out]"));
        assert_eq!(commands_in("Do this:\n  discovery update\nthen\n  $ flatpak list"), vec!["discovery update", "flatpak list"]);
    }

    #[test]
    fn the_helper_knows_dictation_and_mouse_buttons() {
        let p = system_prompt(Kind::Ask, "");
        assert!(p.contains("Super + H"), "dictation shortcut");
        assert!(p.contains("never the keys Super+H"), "dictation on a mouse button uses the dictate action");
        let home = std::env::temp_dir().join(format!("disc-facts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        assert!(computer_facts(&home).contains("have not been changed"));
        let mut c = crate::mouse::Conf::default();
        c.set(crate::mouse::Model::Mx3, "middle", crate::mouse::Action::Dictate);
        c.save(&home).unwrap();
        assert!(computer_facts(&home).contains("mx3.middle = dictate"), "{}", computer_facts(&home));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn chats_are_kept_listed_and_forgotten() {
        let home = std::env::temp_dir().join(format!("disc-chats-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let turns = vec![Turn { user: true, text: "Why does my Wi-Fi drop after sleep? It happens every single morning".into() }, Turn { user: false, text: "Often power saving.".into() }];
        let c = Chat { id: "c1".into(), title: chat_title(&turns), turns: turns.clone(), by: vec![String::new(), "Claude Haiku 5.5".into()] };
        assert!(c.title.ends_with('\u{2026}') && c.title.chars().count() <= 48, "{}", c.title);
        save_chat(&home, &c).unwrap();
        assert_eq!(load_chat(&home, "c1"), Some(c.clone()));
        assert_eq!(list_chats(&home).len(), 1);
        assert_eq!(load_chat(&home, "../x"), None, "ids never name other files");
        // A clock years ahead: shown, and not thrown away.
        let now = util::now_unix();
        let ahead = now + 5 * 365 * 86_400;
        let unsure = |n: i64, t: &[i64]| util::may_age_when(n, t, false, Some(now));
        assert_eq!(chats_at(&home, ahead, unsure).len(), 1);
        save_chat(&home, &Chat { id: "c2".into(), ..c.clone() }).unwrap();
        assert!(!util::may_age_when(ahead, &[ahead], false, Some(now)), "one made under the wrong clock proves nothing");
        assert!(util::may_age_when(ahead, &[now], true, None));
        assert_eq!(chats_at(&home, now, unsure).len(), 2);
        assert!(chats_at(&home, now + 40 * 86_400, unsure).is_empty(), "the clock is right and they are old");
        save_chat(&home, &c).unwrap();
        forget_chat(&home, "c1");
        assert!(list_chats(&home).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn follow_ups_send_recent_turns_from_a_question() {
        let t: Vec<Turn> = (0..15).map(|i| Turn { user: i % 2 == 0, text: i.to_string() }).collect();
        let r = recent_turns(&t);
        assert!(r[0].user && r.len() <= 12);
        assert_eq!(r.last(), t.last());
    }

    #[test]
    fn a_picked_model_replaces_the_setting() {
        let s = Settings(defaults());
        assert_eq!(s.with_model(Kind::Ask, "claude-opus-5-5").model(Kind::Ask), "claude-opus-5-5");
        let names: Vec<String> = s.claude_models().into_iter().map(|m| m.1).collect();
        assert_eq!(names, ["Claude Haiku 5.5", "Claude Sonnet 5.5", "Claude Opus 5.5"]);
    }

    /// 5.78: a models folder with a space in its name, and secrets tidied away.
    #[test]
    fn models_folder_is_quoted_and_read_both_ways() {
        let conf = crate::localai_place::conf("/mnt/My Drive/AI Models", None);
        assert!(conf.contains("Environment=\"OLLAMA_MODELS=/mnt/My Drive/AI Models\"\n"));
        assert_eq!(models_dir_in(&conf).as_deref(), Some("/mnt/My Drive/AI Models"));
        assert_eq!(models_dir_in("[Service]\nEnvironment=OLLAMA_MODELS=/mnt/big/models\n").as_deref(), Some("/mnt/big/models"));
        assert_eq!(models_dir_in("[Service]\nEnvironment=OLLAMA_VULKAN=1\n"), None);
        let t = tidy("curl -H 'Authorization: Bearer abcdef123456' https://x\nnext", Path::new("/home/alex"));
        assert!(!t.contains("abcdef123456") && t.ends_with("\nnext"), "{t}");
    }
}
