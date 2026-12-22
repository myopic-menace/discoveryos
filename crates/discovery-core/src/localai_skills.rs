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
}

/// Most skills listed in a chat, and most characters of a "when to use it" line.
const MOST_LISTED: usize = 40;
const LINE: usize = 240;
/// Most characters handed over from a skill's steps or one of its files.
const MOST_TEXT: usize = 24_000;

pub fn own_dir(home: &Path) -> PathBuf {
    localai::data_dir(home).join("skills")
}

fn builtin_dir() -> PathBuf {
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

fn read_dir(dir: &Path, builtin: bool) -> Vec<Skill> {
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let d = e.path();
        let Ok(t) = fs::read_to_string(d.join("SKILL.md")) else { continue };
        let folder = e.file_name().to_string_lossy().into_owned();
        if let Some((name, description, body)) = parse(&t, &folder) {
            out.push(Skill { name, description, body, dir: d, builtin });
        }
    }
    out
}

/// Every skill on this computer, the person's own first, by name.
pub fn all(home: &Path) -> Vec<Skill> {
    let mut v = read_dir(&own_dir(home), false);
    for b in read_dir(&builtin_dir(), true) {
        if !v.iter().any(|s| s.name == b.name) {
            v.push(b);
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

/// The lines added to a chat's instructions: what skills there are and when
/// to load one. Empty with none.
pub fn prompt_lines(skills: &[Skill]) -> String {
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
    let d = own_dir(home).join(&n);
    fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    util::write_atomic(&d.join("SKILL.md"), file_text(&n, description, body).as_bytes(), 0o600).map_err(|e| e.to_string())?;
    find(home, &n).filter(|k| !k.builtin).ok_or_else(|| "The skill was saved but couldn't be read back.".to_string())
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
    let n = tidy_name(name);
    let d = own_dir(home).join(&n);
    if n.is_empty() || !d.join("SKILL.md").is_file() {
        return Err("Only your own skills can be removed; switch this one off instead.".into());
    }
    fs::remove_dir_all(&d).map_err(|e| e.to_string())
}

/// Is there a built-in skill under this name (so removing the person's copy brings it back)?
pub fn has_original(name: &str) -> bool {
    builtin_dir().join(tidy_name(name)).join("SKILL.md").is_file()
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
}
