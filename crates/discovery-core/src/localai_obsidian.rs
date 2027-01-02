//! Obsidian notes (build 5.133): Local AI finds and reads the notes in an
//! Obsidian vault the person shared (a vault is just a folder of Markdown
//! files), follows their [[links]] both ways, and adds to a note or today's
//! daily note as a plan step, so nothing is written before Do it.
//!
//! Everything goes through the shared-folder guard: a vault is reached only
//! once it is one of the folders shared in Settings › Tools › Your folders
//! (or inside one), and written only when that folder is "Read and edit".
//! Obsidian's own settings folder (.obsidian) is read for two things only:
//! where daily notes go and how they are named.

use crate::ai;
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct Vault {
    pub name: String,
    pub path: PathBuf,
    /// Folders inside it that are never shared.
    pub never: Vec<PathBuf>,
}

impl Vault {
    /// May this note be read? Not in a "never" folder, nor in a hidden one.
    fn open_to(&self, p: &Path) -> bool {
        !self.never.iter().any(|n| p.starts_with(n)) && p.strip_prefix(&self.path).is_ok_and(|r| !r.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.')))
    }
}

/// Most notes looked through in one vault, and most results handed back.
const MOST_NOTES: usize = 20_000;
const MOST_FOUND: usize = 10;
const MOST_TEXT: usize = 20_000;

/// The vaults Obsidian knows about on this computer (its own list, from the
/// Flatpak or a regular install), whether shared or not.
pub fn known(home: &Path) -> Vec<Vault> {
    let mut out: Vec<Vault> = Vec::new();
    for f in [".var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json", ".config/obsidian/obsidian.json"] {
        let Ok(t) = fs::read_to_string(home.join(f)) else { continue };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { continue };
        for (_, x) in v["vaults"].as_object().cloned().unwrap_or_default() {
            if let Some(p) = x["path"].as_str() {
                let p = PathBuf::from(p);
                if p.join(".obsidian").is_dir() && !out.iter().any(|o| o.path == p) {
                    out.push(Vault { name: name_of(&p), path: p, never: Vec::new() });
                }
            }
        }
    }
    out
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The vaults Local AI may read: shared folders that are vaults, vaults
/// inside shared folders (one level down, or two), and vaults from
/// Obsidian's list that lie inside a shared folder.
pub fn shared(home: &Path) -> Vec<Vault> {
    let s = ai::Settings::for_user(home);
    if !s.files {
        return Vec::new();
    }
    let g = ai::Guard::new(&s, home);
    let mut out: Vec<Vault> = Vec::new();
    let mut add = |p: PathBuf| {
        let p = fs::canonicalize(&p).unwrap_or(p);
        if p.join(".obsidian").is_dir() && g.existing(&p.to_string_lossy(), home).is_ok() && !out.iter().any(|o| o.path == p) {
            out.push(Vault { name: name_of(&p), never: g.never().iter().filter(|n| n.starts_with(&p)).cloned().collect(), path: p });
        }
    };
    for r in g.roots() {
        add(r.clone());
        for a in kids(r) {
            add(a.clone());
            for b in kids(&a) {
                add(b);
            }
        }
    }
    for v in known(home) {
        add(v.path);
    }
    out
}

fn kids(d: &Path) -> Vec<PathBuf> {
    fs::read_dir(d).map(|rd| rd.flatten().filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false) && !e.file_name().to_string_lossy().starts_with('.')).map(|e| e.path()).take(200).collect()).unwrap_or_default()
}

/// Every note in a vault (Markdown files outside hidden folders).
fn notes(v: &Vault) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![v.path.clone()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') {
                continue;
            }
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                if v.open_to(&e.path()) {
                    stack.push(e.path());
                }
            } else if t.is_file() && n.to_lowercase().ends_with(".md") {
                out.push(e.path());
                if out.len() >= MOST_NOTES {
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

/// A note's name as Obsidian shows it: the file name without .md.
pub fn note_name(p: &Path) -> String {
    let n = name_of(p);
    n.strip_suffix(".md").or(n.strip_suffix(".MD")).unwrap_or(&n).to_string()
}

/// Front matter tags and aliases, and #tags in the text.
fn tags_and_aliases(text: &str) -> (Vec<String>, Vec<String>) {
    let mut tags = Vec::new();
    let mut aliases = Vec::new();
    let mut body = text;
    if let Some(rest) = text.strip_prefix("---\n") {
        if let Some(end) = rest.find("\n---") {
            let head = &rest[..end];
            body = &rest[end + 4..];
            let mut list: Option<&str> = None;
            for line in head.lines() {
                let l = line.trim_end();
                let item = |v: &str| v.trim().trim_matches(|c| c == '"' || c == '\'' || c == '#').to_string();
                if let Some(x) = l.strip_prefix("tags:").or(l.strip_prefix("tag:")) {
                    list = Some("t");
                    for v in x.trim().trim_matches(['[', ']']).split(',').map(item).filter(|v| !v.is_empty()) {
                        tags.push(v.to_lowercase());
                    }
                } else if let Some(x) = l.strip_prefix("aliases:").or(l.strip_prefix("alias:")) {
                    list = Some("a");
                    for v in x.trim().trim_matches(['[', ']']).split(',').map(item).filter(|v| !v.is_empty()) {
                        aliases.push(v);
                    }
                } else if let (Some(k), Some(v)) = (list, l.trim_start().strip_prefix("- ")) {
                    if k == "t" {
                        tags.push(item(v).to_lowercase());
                    } else {
                        aliases.push(item(v));
                    }
                } else {
                    list = None;
                }
            }
        }
    }
    let mut prev = ' ';
    let chars: Vec<char> = body.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '#' && (prev.is_whitespace() || prev == '(') && chars.get(i + 1).is_some_and(|c| c.is_alphanumeric()) {
            let mut t = String::new();
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_alphanumeric() || matches!(chars[j], '_' | '-' | '/')) {
                t.push(chars[j]);
                j += 1;
            }
            // #2026 alone is a number, not a tag, in Obsidian too.
            if t.chars().any(|c| !c.is_ascii_digit()) {
                tags.push(t.to_lowercase());
            }
            i = j;
            prev = ' ';
            continue;
        }
        prev = chars[i];
        i += 1;
    }
    tags.sort();
    tags.dedup();
    (tags, aliases)
}

/// The [[links]] in a note, by the note name they point to.
pub fn links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(a) = rest.find("[[") {
        let after = &rest[a + 2..];
        let Some(b) = after.find("]]") else { break };
        let inner = &after[..b];
        let target = inner.split(['|', '#', '^']).next().unwrap_or("").trim();
        let target = target.rsplit('/').next().unwrap_or(target);
        let target = target.strip_suffix(".md").unwrap_or(target);
        if !target.is_empty() && !inner.contains('\n') && !out.iter().any(|o: &String| o.eq_ignore_ascii_case(target)) {
            out.push(target.to_string());
        }
        rest = &after[b + 2..];
    }
    out
}

fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

/// A link that opens the note in Obsidian.
pub fn open_link(v: &Vault, p: &Path) -> String {
    let rel = p.strip_prefix(&v.path).unwrap_or(p).to_string_lossy().into_owned();
    let rel = rel.strip_suffix(".md").unwrap_or(&rel).to_string();
    format!("obsidian://open?vault={}&file={}", enc(&v.name), enc(&rel))
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        return s.to_string();
    }
    s.chars().take(n).collect::<String>() + "\n(cut short)"
}

/// Find notes by title, alias, tag and words inside, best first.
pub fn find(vaults: &[Vault], query: &str) -> Vec<Value> {
    let q = query.to_lowercase();
    let terms: Vec<String> = q.split(|c: char| !c.is_alphanumeric() && c != '#' && c != '-' && c != '_').filter(|w| w.chars().count() > 1).map(|w| w.trim_start_matches('#').to_string()).filter(|w| !w.is_empty()).collect();
    if terms.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(i64, Value)> = Vec::new();
    for v in vaults {
        for p in notes(v) {
            let name = note_name(&p);
            let lname = name.to_lowercase();
            let Ok(text) = fs::read_to_string(&p) else { continue };
            let low = text.to_lowercase();
            let (tags, aliases) = tags_and_aliases(&text);
            let mut score = 0i64;
            if lname == q.trim() || aliases.iter().any(|a| a.to_lowercase() == q.trim()) {
                score += 30;
            }
            for t in &terms {
                if lname.contains(t.as_str()) {
                    score += 8;
                }
                if aliases.iter().any(|a| a.to_lowercase().contains(t.as_str())) {
                    score += 6;
                }
                if tags.iter().any(|g| g == t || g.split('/').any(|x| x == t)) {
                    score += 6;
                }
                score += (low.matches(t.as_str()).count() as i64).min(5);
            }
            // Every word somewhere counts for more than one word many times.
            if terms.iter().all(|t| lname.contains(t.as_str()) || low.contains(t.as_str())) {
                score += 4 * terms.len() as i64;
            }
            if score == 0 {
                continue;
            }
            let snippet = text.lines().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with("---") && terms.iter().any(|t| l.to_lowercase().contains(t.as_str()))).unwrap_or("").chars().take(200).collect::<String>();
            let rel = p.strip_prefix(&v.path).unwrap_or(&p).to_string_lossy().into_owned();
            let modified = fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            scored.push((score, json!({ "note": name, "vault": v.name, "path": p.display().to_string(), "folder": Path::new(&rel).parent().map(|x| x.display().to_string()).unwrap_or_default(), "tags": tags, "snippet": snippet, "changed": crate::util::fmt_time(modified, "%Y-%m-%d", true), "open_in_obsidian": open_link(v, &p) })));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    scored.into_iter().take(MOST_FOUND).map(|x| x.1).collect()
}

/// Where a note is, from its name ("Garden plan"), a path inside the vault
/// ("Projects/Garden plan.md") or a full path.
pub fn locate(vaults: &[Vault], asked: &str) -> Option<(Vault, PathBuf)> {
    let a = asked.trim().trim_start_matches("[[").trim_end_matches("]]");
    let a = a.split('|').next().unwrap_or(a).trim();
    if a.is_empty() {
        return None;
    }
    for v in vaults {
        for cand in [PathBuf::from(a), v.path.join(a), v.path.join(format!("{a}.md"))] {
            if cand.is_file() {
                let real = fs::canonicalize(&cand).unwrap_or(cand);
                if v.open_to(&real) {
                    return Some((v.clone(), real));
                }
            }
        }
    }
    let want = a.rsplit('/').next().unwrap_or(a).trim_end_matches(".md").to_lowercase();
    for v in vaults {
        let all = notes(v);
        if let Some(p) = all.iter().find(|p| note_name(p).to_lowercase() == want) {
            return Some((v.clone(), p.clone()));
        }
        if let Some(p) = all.iter().find(|p| fs::read_to_string(p).map(|t| tags_and_aliases(&t).1.iter().any(|x| x.to_lowercase() == want)).unwrap_or(false)) {
            return Some((v.clone(), p.clone()));
        }
    }
    None
}

/// A note in full, with what it links to and what links to it.
pub fn read(vaults: &[Vault], asked: &str) -> Result<Value, String> {
    let (v, p) = locate(vaults, asked).ok_or_else(|| format!("There is no note called \u{201c}{asked}\u{201d}. Use find_notes to look for it."))?;
    let text = fs::read_to_string(&p).map_err(|e| e.to_string())?;
    let name = note_name(&p);
    let mut back = Vec::new();
    for q in notes(&v) {
        if q == p {
            continue;
        }
        if let Ok(t) = fs::read_to_string(&q) {
            if links(&t).iter().any(|l| l.eq_ignore_ascii_case(&name)) {
                back.push(note_name(&q));
                if back.len() >= 30 {
                    break;
                }
            }
        }
    }
    let (tags, _) = tags_and_aliases(&text);
    Ok(json!({ "note": name, "vault": v.name, "path": p.display().to_string(), "text": clip(&text, MOST_TEXT), "tags": tags, "links_to": links(&text), "linked_from": back, "open_in_obsidian": open_link(&v, &p) }))
}

// ---------------------------------------------------------------- daily notes

/// Obsidian's (moment.js) date format, as strftime. Covers what people use
/// for daily notes; anything else is kept as it is.
pub fn moment_to_strftime(f: &str) -> String {
    let mut out = String::new();
    let c: Vec<char> = f.chars().collect();
    let mut i = 0;
    let starts = |i: usize, t: &str| c[i..].iter().take(t.chars().count()).collect::<String>() == t;
    while i < c.len() {
        if c[i] == '[' {
            let mut j = i + 1;
            while j < c.len() && c[j] != ']' {
                out.push_str(if c[j] == '%' { "%%" } else { "" });
                if c[j] != '%' {
                    out.push(c[j]);
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        let tokens: [(&str, &str); 24] = [("YYYY", "%Y"), ("YY", "%y"), ("MMMM", "%B"), ("MMM", "%b"), ("MM", "%m"), ("M", "%-m"), ("DDDD", "%j"), ("DD", "%d"), ("Do", "%-d\u{1}"), ("D", "%-d"), ("dddd", "%A"), ("ddd", "%a"), ("ww", "%V"), ("gggg", "%G"), ("WW", "%V"), ("GGGG", "%G"), ("HH", "%H"), ("H", "%-H"), ("hh", "%I"), ("h", "%-I"), ("mm", "%M"), ("ss", "%S"), ("A", "%p"), ("a", "%P")];
        if let Some((t, s)) = tokens.iter().find(|(t, _)| starts(i, t)) {
            out.push_str(s);
            i += t.chars().count();
            continue;
        }
        if c[i] == '%' {
            out.push_str("%%");
        } else {
            out.push(c[i]);
        }
        i += 1;
    }
    out
}

/// A moment written in Obsidian's format ("dddd, MMMM Do").
fn in_format(unix: i64, format: &str) -> String {
    let day: u32 = crate::util::fmt_time(unix, "%-d", true).parse().unwrap_or(1);
    let th = match (day % 10, day % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    crate::util::fmt_time(unix, &moment_to_strftime(format), true).replace('\u{1}', th)
}

/// Today's daily note in a vault: (its path, the template to start it from, if any).
pub fn daily_path(v: &Vault, unix: i64) -> (PathBuf, Option<PathBuf>) {
    // The core Daily notes plugin's settings, or the Periodic Notes plugin's.
    let read = |f: &str| fs::read_to_string(v.path.join(".obsidian").join(f)).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let mut folder = String::new();
    let mut format = String::new();
    let mut template = String::new();
    if let Some(s) = read("daily-notes.json") {
        folder = s["folder"].as_str().unwrap_or("").into();
        format = s["format"].as_str().unwrap_or("").into();
        template = s["template"].as_str().unwrap_or("").into();
    } else if let Some(s) = read("plugins/periodic-notes/data.json") {
        let d = &s["daily"];
        folder = d["folder"].as_str().unwrap_or("").into();
        format = d["format"].as_str().unwrap_or("").into();
        template = d["template"].as_str().unwrap_or("").into();
    }
    if format.trim().is_empty() {
        format = "YYYY-MM-DD".into();
    }
    let name = in_format(unix, &format);
    let folder = folder.trim_matches('/');
    let dir = if folder.is_empty() { v.path.clone() } else { v.path.join(folder) };
    let tpl = (!template.trim().is_empty()).then(|| {
        let t = template.trim_matches('/');
        v.path.join(if t.to_lowercase().ends_with(".md") { t.to_string() } else { format!("{t}.md") })
    });
    (dir.join(format!("{name}.md")), tpl.filter(|t| t.is_file()))
}

/// The text a note has after adding to it: the new part after a blank line.
pub fn appended(old: &str, add: &str) -> String {
    let add = add.trim_matches('\n');
    if old.trim().is_empty() {
        return format!("{add}\n");
    }
    let mut s = old.trim_end_matches('\n').to_string();
    s.push_str("\n\n");
    s.push_str(add);
    s.push('\n');
    s
}

/// Add to a note (made if it's new) through the guard: earlier contents kept for undo.
pub fn add_to(home: &Path, path: &Path, add: &str, start: Option<&Path>) -> Result<Vec<crate::localai_undo::Change>, String> {
    let s = ai::Settings::for_user(home);
    let g = ai::Guard::new(&s, home);
    let mut changes: Vec<crate::localai_undo::Change> = path.ancestors().skip(1).take_while(|p| !p.exists()).map(|p| crate::localai_undo::Change::Folder { path: p.into() }).collect();
    changes.reverse();
    if let Some(dir) = path.parent() {
        if !dir.exists() {
            let d = g.writable(&dir.display().to_string(), home)?;
            fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        }
    }
    let old = if path.is_file() { fs::read_to_string(path).map_err(|e| e.to_string())? } else { start.and_then(|t| fs::read_to_string(t).ok()).map(|t| fill_template(&t, &note_name(path), crate::util::now_unix())).unwrap_or_default() };
    let (code, v) = ai::handle(&g, home, "/write", &json!({ "path": path.display().to_string(), "content": appended(&old, add) }));
    if code == 200 {
        changes.push(crate::localai_undo::wrote(path, v["earlier_copy"].as_str().unwrap_or("")));
        Ok(changes)
    } else {
        Err(v["error"].as_str().unwrap_or("it couldn't be saved").to_string())
    }
}

/// {{date}}, {{time}} and {{title}} in a daily-note template, also with a
/// format of their own: {{date:dddd, MMMM Do}}.
fn fill_template(t: &str, title: &str, now: i64) -> String {
    let mut out = String::new();
    let mut rest = t;
    while let Some(i) = rest.find("{{") {
        out.push_str(&rest[..i]);
        let Some(n) = rest[i..].find("}}") else {
            rest = &rest[i..];
            break;
        };
        let whole = &rest[i..i + n + 2];
        let inner = whole[2..whole.len() - 2].trim();
        let (what, format) = inner.split_once(':').unwrap_or((inner, ""));
        out.push_str(&match what.trim().to_lowercase().as_str() {
            "title" => title.to_string(),
            "date" => in_format(now, if format.is_empty() { "YYYY-MM-DD" } else { format }),
            "time" => in_format(now, if format.is_empty() { "HH:mm" } else { format }),
            _ => whole.to_string(),
        });
        rest = &rest[i + n + 2..];
    }
    out + rest
}

/// A note for a plan step: an existing one by name, or a new one at the
/// vault's top (or the path given).
pub fn target(vaults: &[Vault], asked: &str) -> Result<PathBuf, String> {
    if let Some((_, p)) = locate(vaults, asked) {
        return Ok(p);
    }
    let v = vaults.first().ok_or("No Obsidian vault is shared with Local AI.")?;
    let a = asked.trim().trim_start_matches("[[").trim_end_matches("]]").trim_start_matches('/');
    if a.is_empty() || a.split('/').any(|x| x == "..") {
        return Err("Name the note.".into());
    }
    let p = if Path::new(a).is_absolute() { PathBuf::from(a) } else { v.path.join(a) };
    Ok(if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")) { p } else { p.with_file_name(format!("{}.md", name_of(&p))) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_is_filled_in_as_obsidian_does() {
        let now = 1_798_050_000;
        let day = |f: &str| crate::util::fmt_time(now, f, true);
        let t = fill_template("# {{title}}\n{{date:dddd, MMMM Do [at] HH:mm}}\n{{date}} {{ time }} {{weather}} {{", "Wed 23", now);
        let nth = in_format(now, "Do");
        assert_eq!(t, format!("# Wed 23\n{}, {} {nth} at {}\n{} {} {{{{weather}}}} {{{{", day("%A"), day("%B"), day("%H:%M"), day("%Y-%m-%d"), day("%H:%M")));
        assert!(["22nd", "23rd", "24th"].contains(&nth.as_str()), "{nth}");
    }

    #[test]
    fn notes_are_found_read_linked_and_added_to() {
        let h = std::env::temp_dir().join(format!("obsidian-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        let vault = h.join("Documents/Brain");
        fs::create_dir_all(vault.join(".obsidian")).unwrap();
        fs::create_dir_all(vault.join("Garden")).unwrap();
        fs::create_dir_all(vault.join("Templates")).unwrap();
        fs::write(vault.join("Garden/Tomatoes.md"), "---\ntags: [garden, veg]\naliases:\n  - Toms\n---\nPlant after the last frost, mid May. See [[Seed list|seeds]].\n").unwrap();
        fs::write(vault.join("Seed list.md"), "# Seeds\n- San Marzano #garden/2027\n- Basil\nBack to [[Garden/Tomatoes]].").unwrap();
        fs::write(vault.join("Templates/Daily.md"), "# {{date}}\n").unwrap();
        fs::write(vault.join(".obsidian/daily-notes.json"), r#"{"folder":"Journal","format":"YYYY-MM-DD dddd","template":"Templates/Daily"}"#).unwrap();
        // Obsidian (the Flatpak) lists it; it is reachable once Documents is shared.
        let cfg = h.join(".var/app/md.obsidian.Obsidian/config/obsidian");
        fs::create_dir_all(&cfg).unwrap();
        fs::write(cfg.join("obsidian.json"), format!(r#"{{"vaults":{{"a1":{{"path":"{}","ts":1}}}}}}"#, vault.display())).unwrap();
        assert_eq!(known(&h).len(), 1);
        assert!(shared(&h).is_empty(), "not shared yet");
        fs::create_dir_all(h.join(".config/discovery")).unwrap();
        ai::Settings { folders: vec!["Documents".into()], editable: Some(vec!["Documents".into()]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        let vs = shared(&h);
        assert_eq!(vs.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), vec!["Brain"]);
        // Finding: title and alias beat a passing mention; tags count.
        let f = find(&vs, "tomatoes frost");
        assert_eq!(f[0]["note"], "Tomatoes");
        assert_eq!(f[0]["tags"], json!(["garden", "veg"]));
        assert!(f[0]["open_in_obsidian"].as_str().unwrap().ends_with("vault=Brain&file=Garden%2FTomatoes"));
        assert_eq!(find(&vs, "#garden").len(), 2);
        // Reading: by name, by alias; links both ways.
        let r = read(&vs, "toms").unwrap();
        assert_eq!(r["note"], "Tomatoes");
        assert_eq!(r["links_to"], json!(["Seed list"]));
        assert_eq!(r["linked_from"], json!(["Seed list"]));
        assert!(read(&vs, "Nothing").is_err());
        assert_eq!(tags_and_aliases("Year #2027 and #todo/later").0, vec!["todo/later"]);
        // Daily notes: the vault's own folder, name format and template.
        assert_eq!(moment_to_strftime("YYYY-MM-DD dddd [week] ww"), "%Y-%m-%d %A week %V");
        let t = 1_797_000_000; // a moment in December 2026
        let (p, tpl) = daily_path(&vs[0], t);
        assert_eq!(p, vs[0].path.join("Journal").join(format!("{}.md", crate::util::fmt_time(t, "%Y-%m-%d %A", true))));
        assert!(tpl.is_some());
        add_to(&h, &p, "- Called the plumber", tpl.as_deref()).unwrap();
        let day = fs::read_to_string(&p).unwrap();
        assert!(day.starts_with("# 20") && day.ends_with("\n\n- Called the plumber\n"), "{day:?}");
        // Adding to a note keeps what was there.
        let seed = target(&vs, "Seed list").unwrap();
        add_to(&h, &seed, "- Chillies", None).unwrap();
        assert!(fs::read_to_string(&seed).unwrap().ends_with("[[Garden/Tomatoes]].\n\n- Chillies\n"));
        assert_eq!(target(&vs, "Ideas/New one").unwrap(), vs[0].path.join("Ideas/New one.md"));
        // Read-only folder: nothing is written.
        ai::Settings { folders: vec!["Documents".into()], editable: Some(vec![]), ..Default::default() }.save(&h.join(".config/discovery/ai.json")).unwrap();
        assert!(add_to(&h, &seed, "- More", None).is_err());
        let _ = fs::remove_dir_all(&h);
    }
}
