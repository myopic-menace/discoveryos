//! Skills (build 5.132): ways of doing a kind of job that Local AI can pick
//! up when a request fits, like "how I like a letter explained" or "my
//! weekly review". Each skill is a folder with a SKILL.md: a short name, a
//! line saying when to use it, and the steps. That's the same layout Claude
//! and other assistants use, so a skill folder from elsewhere can be added
//! as it is.
//!
//! Only the names and their "when to use it" lines go into every chat; the
//! steps are read when a request needs them (the use_skill tool), so a long
//! list of skills costs a small model almost nothing.
//!
//! Skills come from two places: a few that come with DiscoveryOS
//! (/usr/share/discovery/skills) and the person's own
//! (~/.local/share/discovery/local-ai/skills), which win on the same name.
//! Nothing in a skill folder is ever run: scripts are only read, as text.

use crate::localai;
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Skill {
    /// short-name-with-hyphens
    pub name: String,
    /// When to use it, in a sentence.
    pub description: String,
    /// The steps.
    pub body: String,
    pub dir: PathBuf,
    /// Came with DiscoveryOS (can be switched off, not deleted).
    pub builtin: bool,
    /// A guide of the playbook: which requests it is for, and which only
    /// sound like it (localai_playbook.rs). Empty for any other skill.
    pub fits: String,
    pub not: String,
}

impl Skill {
    /// A guide as it came. One they wrote themselves, or changed, is theirs:
    /// it is listed like any other skill, and picked for its requests too.
    pub fn guide(&self) -> bool {
        self.builtin && !self.fits.is_empty()
    }
}

/// What stands before the person's words, kept as they said them.
pub const OWN_WORDS: &str = "The person's own words, which count over the steps above:";

/// Most skills listed in a chat, and most characters of a "when to use it" line.
const MOST_LISTED: usize = 40;
const LINE: usize = 240;
/// Most characters handed over from a skill's steps or one of its files.
const MOST_TEXT: usize = 24_000;

pub fn own_dir(home: &Path) -> PathBuf {
    localai::data_dir(home).join("skills")
}

#[cfg(test)]
thread_local! {
    /// The built-in skills of one test only: others run beside it.
    pub(crate) static TRY: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

fn builtin_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TRY.with_borrow(Clone::clone) {
        return d;
    }
    std::env::var_os("DISCOVERY_SKILLS_DIR").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/usr/share/discovery/skills"))
}

/// A name a skill can have: lowercase letters, digits and hyphens, up to 64.
pub fn tidy_name(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    let mut out: String = out.trim_matches('-').chars().take(64).collect();
    while out.ends_with('-') {
        out.pop();
    }
    out
}

/// The name in words, for the app: "plain-letter" → "Plain letter".
pub fn title(name: &str) -> String {
    let s = name.replace(['-', '_'], " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Read a SKILL.md: the front matter between --- lines (name, description)
/// and the steps after it. Other front-matter keys are left alone.
pub fn parse(text: &str, folder_name: &str) -> Option<(String, String, String)> {
    let text = text.trim_start_matches('\u{feff}');
    let (head, body) = if let Some(rest) = text.trim_start().strip_prefix("---") {
        let end = rest.find("\n---")?;
        let after = &rest[end + 4..];
        (rest[..end].to_string(), after.trim_start_matches(|c| c == '-').trim_start_matches(['\r', '\n']).to_string())
    } else {
        (String::new(), text.to_string())
    };
    let mut name = String::new();
    let mut description = String::new();
    let mut in_desc = false;
    for line in head.lines() {
        let l = line.trim_end();
        if let Some(v) = l.strip_prefix("name:") {
            name = unquote(v);
            in_desc = false;
        } else if let Some(v) = l.strip_prefix("description:") {
            let v = v.trim();
            in_desc = v.is_empty() || v == "|" || v == ">" || v == ">-" || v == "|-";
            description = if in_desc { String::new() } else { unquote(v) };
        } else if in_desc && (l.starts_with(' ') || l.starts_with('\t')) {
            if !description.is_empty() {
                description.push(' ');
            }
            description.push_str(l.trim());
        } else {
            in_desc = false;
        }
    }
    let name = tidy_name(if name.is_empty() { folder_name } else { &name });
    if name.is_empty() || description.trim().is_empty() {
        return None;
    }
    Some((name, description.trim().to_string(), body.trim().to_string()))
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"')).or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\''))).unwrap_or(v);
    v.replace("\\\"", "\"").trim().to_string()
}

/// One more line of a SKILL.md's front matter, or nothing.
fn head_line(text: &str, key: &str) -> String {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    let Some(head) = t.strip_prefix("---").and_then(|r| r.split_once("\n---")).map(|x| x.0) else { return String::new() };
    head.lines().find_map(|l| l.strip_prefix(key)).unwrap_or("").trim().to_string()
}

pub(crate) fn read_dir(dir: &Path, builtin: bool) -> Vec<Skill> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let d = e.path();
        let Ok(t) = fs::read_to_string(d.join("SKILL.md")) else { continue };
        let folder = e.file_name().to_string_lossy().into_owned();
        if let Some((name, description, body)) = parse(&t, &folder) {
            out.push(Skill { name, description, body, dir: d, builtin, fits: head_line(&t, "match:"), not: head_line(&t, "not:") });
        }
    }
    out
}

/// Every skill on this computer, the person's own first, by name.
pub fn all(home: &Path) -> Vec<Skill> {
    let mut v = read_dir(&own_dir(home), false);
    for b in read_dir(&builtin_dir(), true) {
        match v.iter_mut().find(|s| s.name == b.name) {
            // Their own version of a guide is picked for the same requests.
            Some(own) if own.fits.is_empty() => (own.fits, own.not) = (b.fits, b.not),
            Some(_) => {}
            None => v.push(b),
        }
    }
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// The skills a chat may use: all but the ones switched off.
pub fn on(home: &Path, prefs: &localai::Prefs) -> Vec<Skill> {
    all(home).into_iter().filter(|s| !prefs.skills_off.contains(&s.name)).collect()
}

pub fn find(home: &Path, name: &str) -> Option<Skill> {
    let n = tidy_name(name);
    all(home).into_iter().find(|s| s.name == n)
}

/// The person's own skill of this name. Its folder may be called otherwise:
/// one put there by hand, or whose name was changed in its file.
pub fn own(home: &Path, name: &str) -> Option<Skill> {
    let n = tidy_name(name);
    read_dir(&own_dir(home), false).into_iter().find(|s| s.name == n)
}

/// The skill a model means by a name: that one, or the only one whose name
/// has the same words, or that is described by them.
pub fn meant(skills: Vec<Skill>, name: &str) -> Option<Skill> {
    let want = tidy_name(name);
    if let Some(k) = skills.iter().find(|k| k.name == want) {
        return Some(k.clone());
    }
    let words: Vec<String> = want.split('-').filter(|w| w.len() > 2 && !["the", "for", "and", "skill"].contains(w)).map(str::to_string).collect();
    if words.is_empty() {
        return None;
    }
    let all_in = |t: &str| { let t = tidy_name_long(t); words.iter().all(|w| t.contains(&format!("-{w}-"))) };
    let one = |v: Vec<&Skill>| if let [k] = v.as_slice() { Some((*k).clone()) } else { None };
    one(skills.iter().filter(|k| all_in(&k.name)).collect()).or_else(|| one(skills.iter().filter(|k| all_in(&format!("{} {}", k.name, k.description))).collect()))
}

/// A text's words between hyphens, also before the first and after the last.
fn tidy_name_long(s: &str) -> String {
    format!("-{}-", s.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-"))
}

/// The skill these words are clearly for: they name it ("my weekly review"),
/// or they are what it was made for once. Small models have the list of
/// skills before them and still go their own way.
pub fn called_for<'a>(skills: &'a [Skill], asked: &str) -> Option<&'a Skill> {
    let asked_l = tidy_name_long(asked);
    // "How do I…", "delete my skill": about it, not for it.
    if asked_l.contains("-skill-") || asked_l.contains("-skills-") || asked.len() > 600 {
        return None;
    }
    let set = |t: &str| t.split('-').filter(|w| !w.is_empty() && !["the", "a", "an", "my", "me", "this", "that", "please", "can", "could", "you", "to"].contains(w)).map(str::to_string).collect::<std::collections::BTreeSet<_>>();
    let words = set(&asked_l);
    let same = |k: &Skill| k.description.split('\u{201c}').skip(1).filter_map(|p| p.split_once('\u{201d}')).any(|(e, _)| {
        let e = set(&tidy_name_long(e));
        e.len() >= 3 && e.intersection(&words).count() * 4 >= e.union(&words).count() * 3
    });
    let named = |k: &Skill| { let n = k.name.trim_end_matches("-skill"); n.contains('-') && asked_l.contains(&format!("-{n}-")) };
    skills.iter().filter(|k| named(k)).max_by_key(|k| k.name.len()).or_else(|| skills.iter().find(|k| same(k)))
}

/// The lines added to a chat's instructions: what skills there are and when
/// to load one. Empty with none.
pub fn prompt_lines(skills: &[Skill]) -> String {
    // Guides come with the question they are for.
    let skills: Vec<&Skill> = skills.iter().filter(|k| !k.guide()).collect();
    if skills.is_empty() {
        return String::new();
    }
    let mut s = String::from("\n\nSkills: the person's own ways of doing certain jobs. When a request matches one, call use_skill with its name first and follow its steps (they win over your usual way; \"I\" in them is the person):");
    for k in skills.iter().take(MOST_LISTED) {
        let d: String = k.description.chars().take(LINE).collect();
        s.push_str(&format!("\n- {}: {}", k.name, d));
    }
    s
}

/// The files that come with a skill, besides SKILL.md (relative paths).
pub fn extra_files(k: &Skill) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(base: &Path, d: &Path, out: &mut Vec<String>, depth: u8) {
        let Ok(rd) = fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() && depth < 3 {
                walk(base, &p, out, depth + 1);
            } else if ft.is_file() {
                if let Ok(r) = p.strip_prefix(base) {
                    let r = r.to_string_lossy().into_owned();
                    if r != "SKILL.md" && out.len() < 100 {
                        out.push(r);
                    }
                }
            }
        }
    }
    walk(&k.dir, &k.dir, &mut out, 0);
    out.sort();
    out
}

/// Read one of a skill's own files, as text. Only files inside its folder.
pub fn read_file(k: &Skill, rel: &str) -> Result<String, String> {
    let rel = rel.trim().trim_start_matches("./");
    if rel.is_empty() || rel.starts_with('/') || rel.split('/').any(|p| p == "..") {
        return Err("Name a file inside the skill's folder, as use_skill listed it.".into());
    }
    let p = k.dir.join(rel);
    let real = p.canonicalize().map_err(|_| format!("The skill has no file called {rel}."))?;
    let base = k.dir.canonicalize().map_err(|e| e.to_string())?;
    if !real.starts_with(&base) || !real.is_file() {
        return Err(format!("The skill has no file called {rel}."));
    }
    let b = fs::read(&real).map_err(|e| e.to_string())?;
    if b.len() > 4 << 20 || b.iter().take(4096).any(|&c| c == 0) {
        return Err(format!("{rel} isn't a text file, so it can't be read."));
    }
    Ok(clip(&String::from_utf8_lossy(&b)))
}

fn clip(s: &str) -> String {
    if s.chars().count() <= MOST_TEXT {
        return s.to_string();
    }
    let mut t: String = s.chars().take(MOST_TEXT).collect();
    t.push_str("\n(cut short)");
    t
}

/// A skill's steps for the model, with the list of its other files.
pub fn instructions(k: &Skill) -> serde_json::Value {
    let files = extra_files(k);
    let mut v = serde_json::json!({ "skill": k.name, "steps": clip(&k.body) });
    if !files.is_empty() {
        v["files"] = serde_json::json!(files);
        v["note"] = "Read one of these with use_skill and file when the steps point to it. Nothing in a skill is run: use the text.".into();
    }
    v
}

/// The text of a SKILL.md.
pub fn file_text(name: &str, description: &str, body: &str) -> String {
    let d = description.replace('\n', " ").replace('"', "\\\"");
    format!("---\nname: {}\ndescription: \"{}\"\n---\n\n{}\n", tidy_name(name), d.trim(), body.trim())
}

/// Save one of the person's own skills (new, or a change to one). A
/// built-in skill saved under its own name becomes their copy, which wins.
pub fn save(home: &Path, name: &str, description: &str, body: &str) -> Result<Skill, String> {
    save_as(home, "", name, description, body)
}

/// The same for a skill that was called `was`: it stays in its folder, with
/// the files that came with it.
pub fn save_as(home: &Path, was: &str, name: &str, description: &str, body: &str) -> Result<Skill, String> {
    let n = tidy_name(name);
    if n.is_empty() {
        return Err("Give the skill a short name.".into());
    }
    if description.trim().is_empty() {
        return Err("Say when the skill should be used.".into());
    }
    if body.trim().is_empty() {
        return Err("Write the skill's steps.".into());
    }
    let (old, there) = (own(home, was), own(home, &n));
    if old.is_some() && there.as_ref().is_some_and(|k| k.name != tidy_name(was)) {
        return Err(format!("You already have a skill called {}.", title(&n)));
    }
    let to = own_dir(home).join(&n);
    let d = old.or(there).map(|k| k.dir).unwrap_or_else(|| {
        // Another skill may live in a folder of this name.
        (2..100).map(|i| own_dir(home).join(format!("{n}-{i}"))).fold(to.clone(), |d, next| if d.join("SKILL.md").exists() { next } else { d })
    });
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    util::write_atomic(&d.join("SKILL.md"), file_text(&n, description, body).as_bytes(), 0o600).map_err(|e| e.to_string())?;
    // The folder takes the new name too; when it can't, the file's name counts.
    if d != to && !to.exists() {
        let _ = fs::rename(&d, &to);
    }
    own(home, &n).ok_or_else(|| "The skill was saved but couldn't be read back.".to_string())
}

/// Add a skill folder from elsewhere (with a SKILL.md), copied in whole.
pub fn add_folder(home: &Path, from: &Path) -> Result<Skill, String> {
    let t = fs::read_to_string(from.join("SKILL.md")).map_err(|_| "That folder has no SKILL.md, so it isn't a skill.".to_string())?;
    let folder = from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (name, _, _) = parse(&t, &folder).ok_or_else(|| "Its SKILL.md doesn't say when to use it (description), so it can't be added.".to_string())?;
    let to = own_dir(home).join(&name);
    if to.exists() {
        return Err(format!("You already have a skill called {name}. Remove it first to replace it."));
    }
    fs::create_dir_all(own_dir(home)).map_err(|e| e.to_string())?;
    let tmp = own_dir(home).join(format!(".adding-{name}"));
    let _ = fs::remove_dir_all(&tmp);
    copy_tree(from, &tmp, 0).map_err(|e| {
        let _ = fs::remove_dir_all(&tmp);
        e
    })?;
    util::settle_on(&tmp);
    fs::rename(&tmp, &to).map_err(|e| e.to_string())?;
    find(home, &name).ok_or_else(|| "The skill was copied but couldn't be read.".to_string())
}

fn copy_tree(from: &Path, to: &Path, depth: u8) -> Result<(), String> {
    if depth > 4 {
        return Ok(());
    }
    fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for e in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let name = e.file_name();
        if name.to_string_lossy().starts_with(".git") {
            continue;
        }
        if ft.is_dir() {
            copy_tree(&e.path(), &to.join(&name), depth + 1)?;
        } else if ft.is_file() {
            if e.metadata().map(|m| m.len()).unwrap_or(0) > 20 << 20 {
                return Err(format!("{} is over 20 MB; a skill's files should be small.", name.to_string_lossy()));
            }
            fs::copy(e.path(), to.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Remove one of the person's own skills. A built-in one can only be
/// switched off; removing their copy of one brings the original back.
pub fn remove(home: &Path, name: &str) -> Result<(), String> {
    let Some(k) = own(home, name) else {
        return Err("Only your own skills can be removed; switch this one off instead.".into());
    };
    fs::remove_dir_all(&k.dir).map_err(|e| e.to_string())
}

/// Is there a built-in skill under this name (so removing the person's copy brings it back)?
pub fn has_original(name: &str) -> bool {
    builtin_dir().join(tidy_name(name)).join("SKILL.md").is_file()
}

// ---------------------------------------------------------------- from a hard job (5.151)

/// Tools that say nothing about how a job was done.
const SMALL_STEPS: [&str; 11] = ["checked", "guide", "more_tools", "remember", "forget", "set_timer", "timers", "stopwatch", "dates", "schedule_job", "scheduled_jobs"];

/// The messages the offer is about: what was asked and done since the last
/// time the person answered it.
fn job_of(chat: &localai::Chat) -> &[localai::Msg] {
    &chat.msgs[chat.skill_seen.min(chat.msgs.len())..]
}

/// Was what just got done hard enough to be worth writing down? It took many
/// steps with more than one tool, or the person had to put it right a few
/// times. Counted from what happened: no model is asked, so it costs nothing.
pub fn worth_saving(chat: &localai::Chat, prefs: &localai::Prefs) -> bool {
    if prefs.skill_offers_off || !prefs.tool_on("skills") || chat.tools_off.iter().any(|g| g == "skills") || chat.temporary || chat.research || !chat.parent.is_empty() {
        return false;
    }
    let job = job_of(chat);
    let Some(last) = job.last().filter(|m| !m.user && !m.stopped && m.error.is_empty() && !m.text.trim().is_empty()) else { return false };
    if last.by.ends_with(crate::localai_schedule::SIGN) || last.liked == Some(false) {
        return false;
    }
    let steps: Vec<&localai::ToolNote> = job.iter().flat_map(|m| &m.tools).filter(|t| !SMALL_STEPS.contains(&t.name.as_str())).collect();
    // It followed a skill: there is one already. Forge knows its own way.
    if steps.iter().any(|t| ["use_skill", "build_app"].contains(&t.name.as_str())) || last.tools.is_empty() && last.files.is_empty() {
        return false;
    }
    let mut kinds: Vec<&str> = steps.iter().map(|t| t.name.as_str()).collect();
    kinds.sort();
    kinds.dedup();
    let asked = job.iter().filter(|m| m.user).count();
    steps.len() >= 5 && kinds.len() >= 2 || asked >= 3 && steps.len() >= 4
}

/// The person answered the offer (saved it, or not now): it isn't made again
/// for the same job.
pub fn offer_answered(chat: &mut localai::Chat) {
    chat.skill_offer = false;
    chat.skill_seen = chat.msgs.len();
}

/// A skill written down from a chat, for the person to look over. Nothing is
/// saved by making one.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Draft {
    pub name: String,
    pub when: String,
    pub steps: String,
}

/// What the model is asked: the job as it went, and how to write it down.
pub fn draft_ask(chat: &localai::Chat, room: usize) -> String {
    let job = job_of(chat);
    // The questions matter most, then the way it was done, then the answers.
    let each = (room / job.len().max(1)).clamp(400, 4000);
    let mut s = String::new();
    for m in job {
        if m.user {
            s.push_str(&format!("\nThe person asked:\n{}\n", crate::library::clip(m.text.trim(), each).0));
            for a in &m.attachments {
                s.push_str(&format!("(with the file {})\n", a.name));
            }
        } else {
            for t in m.tools.iter().filter(|t| !SMALL_STEPS.contains(&t.name.as_str()) && !t.words.is_empty()) {
                s.push_str(&format!("- {}\n", t.words));
            }
            for f in &m.files {
                s.push_str(&format!("- Made the file {}\n", Path::new(f).file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
            }
            s.push_str(&format!("It answered:\n{}\n", crate::library::clip(m.text.trim(), each / 2).0));
        }
    }
    let s = crate::library::clip(&s, room).0;
    format!(
        "Below is a job an assistant did for a person. Write down how to do this kind of job, so that next time it goes right the first time. Write for the assistant.\n\n\
         - Give the steps in the order that worked, each a short order. Leave out detours that led nowhere.\n\
         - What the person corrected or asked for later (the form, the order, the length, what to leave out) is how they want it every time: put it in as a fixed step, like \"Leave out the rent\". Never write that the assistant should ask about it.\n\
         - It will be used for other cases of the same kind: leave out what was only true this time (names, numbers, dates, private details), and say where to find such things instead.\n\
         - Only what the job below shows. Between 3 and 10 steps.\n\n\
         Answer in exactly this form and nothing else:\n\
         NAME: two to four words for the kind of job (like Monthly budget check), without this time's place, person or date\n\
         WHEN: one sentence that starts with \"When\", saying which requests this is for, wide enough for the next one of its kind\n\
         STEPS:\n1. ...\n2. ...\n\n\
         The job:\n{s}"
    )
}

/// Read what the model wrote.
pub fn read_draft(text: &str) -> Option<Draft> {
    let mut d = Draft::default();
    let mut steps: Vec<&str> = Vec::new();
    let mut in_steps = false;
    for line in text.lines() {
        let bare = line.trim().trim_start_matches(['*', '#', ' ']);
        let (head, rest) = bare.split_once(':').map(|(h, r)| (h.trim_matches(['*', ' ']).to_uppercase(), r.trim().trim_matches('*').trim())).unwrap_or_default();
        match head.as_str() {
            "NAME" if !in_steps => d.name = rest.trim_matches(['"', '\u{201c}', '\u{201d}', '.']).chars().take(60).collect(),
            "WHEN" if !in_steps => d.when = rest.chars().take(LINE).collect(),
            "STEPS" if !in_steps => {
                in_steps = true;
                if !rest.is_empty() {
                    steps.push(rest);
                }
            }
            _ if in_steps && !line.trim().starts_with("```") => steps.push(line.trim_end()),
            _ => {}
        }
    }
    // What the writer was told, copied in as a step: "Remove specific names
    // and dates; replace them with variables".
    steps.retain(|l| {
        let l = l.to_lowercase();
        !(["variable", "placeholder"].iter().any(|w| l.contains(w)) && ["name", "date", "path"].iter().any(|w| l.contains(w)) && ["replace", "remove", "instead"].iter().any(|w| l.contains(w)))
    });
    d.steps = steps.join("\n").trim().to_string();
    (!tidy_name(&d.name).is_empty() && !d.when.is_empty() && !d.steps.is_empty()).then_some(d)
}

/// The file dropped this time is another one next time: small models write
/// its name into the steps all the same.
fn for_any_file(mut d: Draft, chat: &localai::Chat) -> Draft {
    let mut names: Vec<&str> = job_of(chat).iter().filter(|m| m.user).flat_map(|m| m.attachments.iter().map(|a| a.name.as_str())).filter(|n| n.contains('.')).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for n in names {
        for t in [&mut d.name, &mut d.when, &mut d.steps] {
            // "October.csv", and the file is october.csv.
            while let Some(i) = t.to_ascii_lowercase().match_indices(&n.to_ascii_lowercase()).map(|x| x.0).find(|i| t.get(*i..i + n.len()).is_some_and(|x| x != n)) {
                t.replace_range(i..i + n.len(), n);
            }
            for (open, close) in [("`", "`"), ("\"", "\""), ("\u{201c}", "\u{201d}"), ("[", "]"), ("", "")] {
                *t = t.replace(&format!("{open}{n}{close}"), "the file");
            }
            *t = t.replace("a file like the file", "a file").replace("a file such as the file", "a file");
        }
    }
    d
}

/// The same words next time are for this skill, whatever the model made of
/// them: "when asked to summarize spending from a CSV file" wasn't known
/// again in "Sum up my spending from this file".
fn with_their_words(mut d: Draft, chat: &localai::Chat) -> Draft {
    let first = job_of(chat).iter().find(|m| m.user).map(|m| m.text.trim()).unwrap_or("");
    let line = format!(" For example: \u{201c}{first}\u{201d}");
    let plain = (8..=90).contains(&first.chars().count()) && any_day(first);
    if plain && !d.when.contains(first) && d.when.chars().count() + line.chars().count() <= LINE {
        d.when.push_str(&line);
    }
    // What they corrected, as they said it: a model made "ask which ones to
    // leave out" of "without the rent".
    let later: Vec<String> = job_of(chat).iter().filter(|m| m.user).skip(1).map(|m| m.text.trim()).filter(|s| (4..=40).contains(&s.split_whitespace().count()) && !s.ends_with('?') && any_day(s) && !d.steps.contains(s)).map(|s| format!("\u{201c}{s}\u{201d}")).take(3).collect();
    if !later.is_empty() {
        d.steps.push_str(&format!("\n\n{OWN_WORDS} {}", later.join(" ")));
    }
    d
}

/// Words that fit another day as well: names, numbers and long stories are
/// of that day.
fn any_day(s: &str) -> bool {
    let mut starts = true;
    !s.contains(|c: char| c.is_ascii_digit() || matches!(c, '\n' | '/' | '@' | '"')) && s.split_whitespace().all(|w| {
        let fine = starts || w == "I" || w.starts_with("I'") || w.starts_with("I\u{2019}") || !w.starts_with(char::is_uppercase);
        starts = w.ends_with(['.', '!', '?', ':']);
        fine
    })
}

/// Write down how the chat's last job was done. Asked for by the person;
/// takes one answer from the model.
pub fn draft(home: &Path, model: &localai::Model, chat: &localai::Chat, stop: &std::sync::atomic::AtomicBool) -> Result<Draft, String> {
    // Letters, at four to a token, with half the room left for writing.
    let ask = draft_ask(chat, (localai::room_for(model) * 2).clamp(4_000, 40_000));
    let mut why = String::new();
    // A small model misses the form now and then.
    for _ in 0..2 {
        match localai::one_answer(home, model, &ask, stop) {
            Ok(t) => {
                if let Some(d) = read_draft(&t) {
                    return Ok(with_their_words(for_any_file(d, chat), chat));
                }
                why = "It couldn't be put into steps. Try again, or write it yourself in Settings \u{203a} Skills.".into();
            }
            Err(e) => why = if e == "empty" { "The model wrote nothing. Try again.".into() } else { e },
        }
        if stop.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
    }
    Err(why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skills_are_read_listed_saved_and_kept_inside_their_folder() {
        let h = std::env::temp_dir().join(format!("skills-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        assert_eq!(tidy_name("  My Weekly Review!! "), "my-weekly-review");
        assert_eq!(title("plain-letter"), "Plain letter");
        // A Claude-style skill with a folded description and extra keys.
        let (n, d, b) = parse("---\nname: pdf-tidy\ndescription: >\n  Use when the person\n  has a PDF.\nlicense: MIT\n---\n\n# Steps\n1. Read it.", "x").unwrap();
        assert_eq!((n.as_str(), d.as_str(), b.as_str()), ("pdf-tidy", "Use when the person has a PDF.", "# Steps\n1. Read it."));
        assert!(parse("---\nname: x\n---\nno description", "x").is_none());
        assert_eq!(parse("---\ndescription: \"Say \\\"hi\\\"\"\n---\nbody", "From Folder").unwrap().0, "from-folder");
        // Saving, and what a chat is told.
        let k = save(&h, "Weekly Review", "When the person asks for their weekly review.", "1. Read the Today list.\n2. Sum up the week.").unwrap();
        assert_eq!(k.name, "weekly-review");
        assert!(!k.builtin);
        let lines = prompt_lines(&all(&h));
        assert!(lines.contains("- weekly-review: When the person asks for their weekly review."), "{lines}");
        assert_eq!(instructions(&k)["steps"], "1. Read the Today list.\n2. Sum up the week.");
        // A folder from elsewhere, with a reference file; nothing outside it can be read.
        let src = h.join("src/letter-skill");
        fs::create_dir_all(src.join("reference")).unwrap();
        fs::write(src.join("SKILL.md"), "---\nname: plain-letter\ndescription: Explain an official letter.\n---\nSee reference/words.md").unwrap();
        fs::write(src.join("reference/words.md"), "arrears = money owed").unwrap();
        let k = add_folder(&h, &src).unwrap();
        assert_eq!(extra_files(&k), vec!["reference/words.md".to_string()]);
        assert_eq!(read_file(&k, "reference/words.md").unwrap(), "arrears = money owed");
        assert!(read_file(&k, "../weekly-review/SKILL.md").is_err());
        assert!(read_file(&k, "/etc/hostname").is_err());
        assert!(add_folder(&h, &src).unwrap_err().contains("already have"));
        // A new name keeps its files (they were deleted with the old folder),
        // and never takes another skill's place.
        assert!(save_as(&h, "plain-letter", "Weekly review", "x", "y").unwrap_err().contains("already have"));
        let k = save_as(&h, "plain-letter", "Hard letters", "Explain a letter.", "See reference/words.md").unwrap();
        assert_eq!(read_file(&k, "reference/words.md").unwrap(), "arrears = money owed");
        assert!(find(&h, "plain-letter").is_none() && own_dir(&h).join("hard-letters").is_dir());
        let k = save_as(&h, "hard-letters", "Plain letter", &k.description, &k.body).unwrap();
        assert_eq!(extra_files(&k).len(), 1);
        // One put there by hand, in a folder with another name: changed where
        // it is, and removed like any other.
        let by_hand = own_dir(&h).join("My Things");
        fs::create_dir_all(&by_hand).unwrap();
        fs::write(by_hand.join("SKILL.md"), "---\nname: tea\ndescription: When I ask for tea.\n---\nBoil it.").unwrap();
        save(&h, "tea", "When I ask for tea.", "Warm the pot.").unwrap();
        assert_eq!(all(&h).iter().filter(|k| k.name == "tea").map(|k| k.body.as_str()).collect::<Vec<_>>(), ["Warm the pot."]);
        remove(&h, "tea").unwrap();
        assert!(find(&h, "tea").is_none() && !by_hand.exists());
        // Switched off, it isn't offered.
        let mut p = localai::Prefs::default();
        p.skills_off.push("plain-letter".into());
        assert_eq!(on(&h, &p).iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), vec!["weekly-review"]);
        remove(&h, "plain-letter").unwrap();
        assert!(find(&h, "plain-letter").is_none());
        assert!(remove(&h, "nothing-here").is_err());
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_hard_job_is_offered_once_and_an_easy_one_never() {
        use crate::localai::{Chat, Msg, Prefs, ToolNote};
        let tool = |n: &str| ToolNote { name: n.into(), words: format!("Did {n}"), ..Default::default() };
        let answer = |tools: &[&str]| Msg { text: "Here it is.".into(), tools: tools.iter().map(|t| tool(t)).collect(), ..Default::default() };
        let p = Prefs::default();
        let mut c = Chat { msgs: vec![Msg::ask("Compare my bills"), answer(&["search_my_files", "read_file", "read_file", "calculate"])], ..Default::default() };
        assert!(!worth_saving(&c, &p), "four steps are not a hard job");
        c.msgs[1].tools.push(tool("save_file"));
        assert!(worth_saving(&c, &p));
        // Never when it failed, was stopped, disliked, private or followed a skill.
        for spoil in [|m: &mut Msg| m.error = "x".into(), |m: &mut Msg| m.stopped = true, |m: &mut Msg| m.liked = Some(false), |m: &mut Msg| m.tools.push(ToolNote { name: "use_skill".into(), words: String::new(), ..Default::default() }), |m: &mut Msg| m.by = format!("M 7B{}", crate::localai_schedule::SIGN)] {
            let mut x = c.clone();
            spoil(&mut x.msgs[1]);
            assert!(!worth_saving(&x, &p));
        }
        let mut forge = c.clone();
        forge.msgs.last_mut().unwrap().tools.push(ToolNote { name: "build_app".into(), ..Default::default() });
        assert!(!worth_saving(&forge, &p), "an app was built");
        assert!(!worth_saving(&Chat { temporary: true, ..c.clone() }, &p));
        assert!(!worth_saving(&c, &Prefs { skill_offers_off: true, ..Default::default() }));
        // Looking the same thing up five times is one kind of step.
        assert!(!worth_saving(&Chat { msgs: vec![Msg::ask("x"), answer(&["web_search"; 6])], ..Default::default() }, &p));
        // Put right twice by the person: worth keeping with fewer steps.
        let turns = [Msg::ask("a"), answer(&["save_file", "edit_file"]), Msg::ask("b"), answer(&["edit_file"]), Msg::ask("c"), answer(&["edit_file"])];
        assert!(worth_saving(&Chat { msgs: turns.to_vec(), ..Default::default() }, &p));
        // Answered: not for the same job again, nor for the thanks after it.
        offer_answered(&mut c);
        assert!(!worth_saving(&c, &p));
        c.msgs.extend([Msg::ask("Thanks"), answer(&[])]);
        assert!(!worth_saving(&c, &p));
        c.msgs.extend([Msg::ask("Now the phone"), answer(&["read_file", "read_file", "calculate", "calculate", "save_file"])]);
        assert!(worth_saving(&c, &p));
        // A chat cut shorter than what was answered for doesn't trip.
        c.msgs.truncate(1);
        assert!(!worth_saving(&c, &p));
    }

    #[test]
    fn what_the_model_writes_down_is_read_with_or_without_decoration() {
        let d = read_draft("NAME: Compare bills\nWHEN: When I ask which bill went up.\nSTEPS:\n1. Find both bills.\n2. Note: the total is on page 2.\n   - Skip the ads.").unwrap();
        assert_eq!((d.name.as_str(), d.when.as_str()), ("Compare bills", "When I ask which bill went up."));
        assert_eq!(d.steps, "1. Find both bills.\n2. Note: the total is on page 2.\n   - Skip the ads.");
        let d = read_draft("```\n**Name:** \"Compare bills\"\n**When:** When bills differ\n**Steps:**\n1. Read them\n```").unwrap();
        assert_eq!((d.name.as_str(), d.when.as_str(), d.steps.as_str()), ("Compare bills", "When bills differ", "1. Read them"));
        let chat = localai::Chat { msgs: vec![localai::Msg { user: true, attachments: vec![localai::Attachment { name: "october.csv".into(), ..Default::default() }], ..Default::default() }], ..Default::default() };
        let any = for_any_file(Draft { name: "Sum".into(), when: "When a file comes".into(), steps: "1. Read `october.csv`.\n2. Say the total of october.csv.".into() }, &chat);
        let named = for_any_file(Draft { name: "Sum".into(), when: "When asked for totals from a file like October.csv, \u{201c}OCTOBER.CSV\u{201d} too".into(), steps: "1. x".into() }, &chat);
        assert_eq!(named.when, "When asked for totals from a file, the file too");
        assert_eq!(any.steps, "1. Read the file.\n2. Say the total of the file.");
        for (said, kept) in [("Sum up my spending from this file.", true), ("Write to Sam Miller about the rent", false), ("Sum up the 312 dollars", false)] {
            let chat = localai::Chat { msgs: vec![localai::Msg { user: true, text: said.into(), ..Default::default() }], ..Default::default() };
            let d = with_their_words(Draft { when: "When asked about spending.".into(), ..Default::default() }, &chat);
            assert_eq!(d.when.contains(said), kept, "{said}");
        }
        let ask = |s: &str| localai::Msg { user: true, text: s.into(), ..Default::default() };
        let chat = localai::Chat { msgs: vec![ask("Sum up my spending from this file."), ask("Biggest first please, and without the rent. Put the total in the first line."), ask("Thanks!"), ask("And what did Anna pay in March?"), ask("Send it to Anna Miller at once")], ..Default::default() };
        let d = with_their_words(Draft { steps: "1. Ask what to leave out.".into(), ..Default::default() }, &chat);
        assert!(d.steps.ends_with("over the steps above: \u{201c}Biggest first please, and without the rent. Put the total in the first line.\u{201d}"), "{}", d.steps);
        let all = [Skill { name: "expense-report".into(), description: "When asked to sum up. For example: \u{201c}Sum up my spending from this file.\u{201d}".into(), ..Default::default() }, Skill { name: "trip-sheet".into(), description: "For trips".into(), ..Default::default() }, Skill { name: "recipe".into(), ..Default::default() }, Skill { name: "packing-list-skill".into(), ..Default::default() }];
        for (said, name) in [("Sum up my spending from this file", "expense-report"), ("sum up the spending from this file please", "expense-report"), ("Give me a trip sheet for Lisbon.", "trip-sheet"), ("Is there a packing list for Rome?", "packing-list-skill"), ("Give me a recipe for soup", ""), ("Sum up this page", ""), ("Delete my trip sheet skill", ""), ("", "")] {
            assert_eq!(called_for(&all, said).map(|k| k.name.as_str()).unwrap_or(""), name, "{said}");
        }
        let k = |name: &str, description: &str| Skill { name: name.into(), description: description.into(), ..Default::default() };
        let all = vec![k("skills", "trip sheet for a place"), k("weekly-review", "When the week is summed up"), k("weekly-menu", "When planning food")];
        let is = |n: &str| meant(all.clone(), n).map(|k| k.name).unwrap_or_default();
        assert_eq!((is("Weekly review").as_str(), is("trip sheet for a place").as_str(), is("menu").as_str()), ("weekly-review", "skills", "weekly-menu"));
        assert_eq!((is("weekly").as_str(), is("zebra").as_str(), is("the").as_str(), is("").as_str()), ("", "", "", ""));
        // What the writer was told isn't a step of the job.
        let d = read_draft("NAME: Monthly spending\nWHEN: When asked to sum up.\nSTEPS:\n1. Add up the amounts.\n2. Remove specific names, dates, and raw file paths; replace them with variables like \"[date]\".\n3. Replace the old total.").unwrap();
        assert_eq!(d.steps, "1. Add up the amounts.\n3. Replace the old total.");
        assert!(read_draft("Sure! Here are some steps.").is_none() && read_draft("NAME: x\nWHEN: y\nSTEPS:").is_none());
        let c = localai::Chat { msgs: vec![localai::Msg::ask("Old"), localai::Msg::ask("Compare the bills")], skill_seen: 1, ..Default::default() };
        let a = draft_ask(&c, 5000);
        assert!(a.contains("Compare the bills") && !a.contains("Old"));
    }

    #[test]
    fn the_skills_that_come_with_discoveryos_read_cleanly() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iso/airootfs/usr/share/discovery/skills");
        // The image build compiles from a copy of the source without the
        // image's files; the checks on the whole repository read them.
        if !dir.parent().is_some_and(|p| p.is_dir()) {
            eprintln!("no image files in this source copy; skipped");
            return;
        }
        let ks = read_dir(&dir, true);
        assert!(ks.len() >= 3, "{}", dir.display());
        for k in ks {
            assert_eq!(k.dir.file_name().unwrap().to_string_lossy(), k.name, "folder and name differ");
            assert!(k.description.len() < LINE && !k.body.is_empty(), "{}", k.name);
        }
    }

    #[test]
    fn an_added_skill_is_whole_after_a_power_cut() {
        util::power::cut(
            "skill",
            |m| {
                fs::create_dir_all(m.join("from/trip")).unwrap();
                fs::write(m.join("from/trip/SKILL.md"), file_text("trip", "Plans trips.", "Ask where to.")).unwrap();
            },
            |m| {
                add_folder(m, &m.join("from/trip")).unwrap();
            },
            |m| assert!(!own_dir(m).join("trip").exists() || own(m, "trip").is_some()),
        );
    }
}
