//! Forge on code that is there already: the person's own apps, saved from
//! GitHub (localai_code), like a health log of thirteen thousand lines.
//!
//! Such an app is far too big for a model to read. So it says what to look
//! for, is shown the lines round it, and says when it has seen enough; then
//! it plans the change and makes it with small edits. What it changed lies
//! over the saved code (the project's files hold only that) until the app
//! builds and passes its own tests as before. Nothing of it is run outside
//! the sealed box but its page, opened in a browser that shuts it off from the
//! internet, as with the apps Forge makes. Nothing is ever sent to GitHub.

use super::*;
use crate::localai_box::take;
use crate::localai_code as code;

/// Rounds of looking before the plan, and lines opened in one go.
const LOOKS: usize = 7;
/// Lines that are open as one part at most.
const MOST_OPEN: usize = 260;

/// How much of what the model can keep in mind goes to open lines while it
/// looks for the right place: the rest is the list of files and its answer.
fn open_room(room: usize) -> usize {
    (room * 60 / 100).min(room.saturating_sub(9000)).max(room * 40 / 100)
}
const LINES: usize = 200;
/// A line longer than this is shown up to here.
const WIDE: usize = 700;

/// Lines of a file the model has open.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Spot {
    pub file: String,
    pub from: usize,
    pub to: usize,
}

/// The saved code with the project's files over it.
pub(crate) struct Code {
    pub root: PathBuf,
    /// Every file that can be read as text, with its length in lines and what
    /// it says about itself at the top.
    names: Vec<(String, usize, String)>,
}

/// Folders and files that are never code to change, or not to be touched.
fn aside(n: &str) -> bool {
    n.split('/').any(|x| x.starts_with('.') || matches!(x, "releases" | "node_modules" | "build" | "dist")) || n.contains(".min.") || matches!(n, "LICENSE" | "build.sh" | "gradlew" | "signing-cert.sha256" | "app.properties")
}

fn is_text(n: &str) -> bool {
    ["js", "mjs", "cjs", "css", "html", "java", "xml", "json", "txt", "md", "svg", "properties"].contains(&n.rsplit_once('.').map(|x| x.1).unwrap_or(""))
}

/// May the model write a file of this name in an app that was there before?
pub(super) fn may_write(n: &str) -> bool {
    let parts: Vec<&str> = n.split('/').collect();
    n.len() <= 200 && parts.len() <= 12 && parts.iter().all(|x| !x.is_empty() && !x.starts_with(['.', '-']) && x.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))) && is_text(n) && !aside(n)
}

impl Code {
    pub(crate) fn open(home: &Path, p: &Project) -> Result<Code, String> {
        let root = code::dir(home).join(&p.from);
        if p.from.is_empty() || p.from.contains('/') || !root.is_dir() {
            return Err(format!("The code of {} isn't on this computer any more. Save it again in Settings \u{203a} Forge.", p.name));
        }
        fn walk(d: &Path, before: &str, deep: usize, out: &mut Vec<(String, usize, String)>) {
            for e in fs::read_dir(d).into_iter().flatten().flatten() {
                let n = format!("{before}{}", e.file_name().to_string_lossy());
                let Ok(t) = e.file_type() else { continue };
                if aside(&n) {
                    continue;
                }
                if t.is_dir() && deep < 11 {
                    walk(&e.path(), &format!("{n}/"), deep + 1, out);
                } else if t.is_file() && is_text(&n) && e.metadata().is_ok_and(|m| m.len() < 4_000_000) {
                    if let Ok(t) = fs::read_to_string(e.path()) {
                        out.push((n, t.lines().count(), says(&t)));
                    }
                }
            }
        }
        let mut names = Vec::new();
        walk(&root, "", 0, &mut names);
        names.sort();
        Ok(Code { root, names })
    }

    /// A file as it is now: changed, or as it was saved.
    pub(crate) fn text(&self, f: &Files, n: &str) -> Option<String> {
        f.get(n).cloned().or_else(|| {
            self.names.iter().any(|x| x.0 == n).then(|| fs::read_to_string(self.root.join(n)).ok()).flatten()
        })
    }

    fn all<'a>(&'a self, f: &'a Files) -> impl Iterator<Item = &'a str> {
        self.names.iter().map(|x| x.0.as_str()).chain(f.keys().map(String::as_str).filter(|n| !n.starts_with("tests-") && !self.names.iter().any(|x| x.0 == *n)))
    }

    /// Written as a web page in an Android app, or with Android's own screens?
    pub(crate) fn web(&self) -> bool {
        self.names.iter().any(|x| x.0.starts_with("assets/") && x.0.ends_with(".html"))
    }

    /// The files, by folder, each with its length and what it's for.
    fn map(&self) -> String {
        let mut s = String::new();
        let mut last = "";
        let (tests, rest): (Vec<_>, Vec<_>) = self.names.iter().partition(|x| x.0.starts_with("test/") || x.0.starts_with("tests/"));
        for (n, lines, what) in rest.iter().filter(|x| x.0.ends_with(".js") || x.0.ends_with(".mjs") || x.0.ends_with(".java") || x.0.ends_with(".css") || x.0.ends_with(".html") || x.0 == "AndroidManifest.xml").take(170) {
            let (d, file) = n.rsplit_once('/').unwrap_or(("", n));
            if d != last || s.is_empty() {
                s.push_str(&format!("{}/\n", if d.is_empty() { "." } else { d }));
                last = d;
            }
            s.push_str(&format!("  {file} ({lines}){}{}\n", if what.is_empty() { "" } else { " " }, what));
        }
        if !tests.is_empty() {
            s.push_str(&format!("test/ has {} files, like {}\n", tests.len(), tests.iter().take(3).map(|x| x.0.as_str()).collect::<Vec<_>>().join(", ")));
        }
        s
    }

    /// Lines with these words, the likeliest first.
    fn find(&self, f: &Files, words: &str) -> String {
        let want = words.trim().trim_matches(['"', '`', '\u{201c}', '\u{201d}']).to_lowercase();
        if want.chars().count() < 2 {
            return format!("\u{201c}{words}\u{201d}: too short to look for.\n");
        }
        let exact = bare(words);
        let hunt = |hit: &dyn Fn(&str) -> bool| {
            let mut v: Vec<(usize, String, usize, String)> = Vec::new();
            for n in self.all(f) {
                let Some(t) = self.text(f, n) else { continue };
                if !hit(&t.to_lowercase()) {
                    continue;
                }
                for (i, l) in t.lines().enumerate() {
                    let low = l.to_lowercase();
                    if hit(&low) {
                        // Where something is made comes before where it's used, tests last.
                        let made = ["function ", "class ", "const ", "void ", "id=", "."].iter().any(|w| low.trim_start().starts_with(w));
                        let rank = if n.starts_with("test") { 4 } else if n.ends_with(".css") { 2 } else if n.ends_with(".md") || n.ends_with(".txt") || n.ends_with(".json") { 3 } else if defines(l, exact) { 0 } else { 1 + usize::from(!made) };
                        v.push((rank, n.to_string(), i + 1, around(l, &want)));
                    }
                }
            }
            v
        };
        let mut v = hunt(&|t| t.contains(&want));
        let mut how = String::new();
        if v.is_empty() {
            let each: Vec<&str> = want.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).collect();
            if each.len() > 1 {
                v = hunt(&|t| each.iter().all(|w| t.contains(w)));
                how = " (not word for word; lines with all of its words)".into();
            }
        }
        // "S.food in app.js to find today's entries", "foodCopy or copyFood":
        // what was said about the words isn't in the code.
        if v.is_empty() {
            let meant = meant(words);
            let got: String = meant.iter().filter(|m| m.as_str() != words.trim()).map(|m| self.find(f, m)).filter(|r| !r.contains(": nowhere.") && !r.contains(": too short")).collect();
            if !got.is_empty() {
                return got;
            }
        }
        // "foodPage", where the app says viewFood.
        if v.is_empty() {
            let named = parts(exact).iter().map(|w| self.named(f, w)).find(|n| !n.is_empty()).unwrap_or_default();
            if !named.is_empty() {
                return format!("\u{201c}{words}\u{201d}: nowhere.\n{named}");
            }
            return format!("\u{201c}{words}\u{201d}: nowhere. Try one word of it, or what a programmer would call it.\n");
        }
        v.sort_by_key(|x| x.0);
        let more = v.len().saturating_sub(12);
        let most = if more > 100 { 6 } else { 12 };
        // Not all from one file.
        let mut of: BTreeMap<String, usize> = BTreeMap::new();
        let picked: Vec<String> = v.iter().filter(|x| { let k = of.entry(x.1.clone()).or_default(); *k += 1; *k <= 6 }).take(most).map(|x| format!("  {}:{}: {}", x.1, x.2, x.3)).collect();
        // A word that is everywhere says nothing; the functions called after it do.
        let named = if more > 0 && !want.contains(' ') { self.named(f, &want) } else { String::new() };
        format!("\u{201c}{words}\u{201d}{how}:\n{}\n{named}{}", picked.join("\n"), if more > 0 { format!("  ({} in all)\n", v.len()) } else { String::new() })
    }

    /// The functions with this word in their name, and where they are.
    fn named(&self, f: &Files, word: &str) -> String {
        let (word, mut out, mut n) = (word.to_lowercase(), String::new(), 0);
        for file in self.all(f).filter(|n| !n.starts_with("test") && (n.ends_with(".js") || n.ends_with(".mjs") || n.ends_with(".java"))) {
            let Some(t) = self.text(f, file).filter(|t| t.to_lowercase().contains(&word)) else { continue };
            let mut here = Vec::new();
            for (i, l) in t.lines().enumerate() {
                let Some(name) = makes(l).filter(|x| x.to_lowercase().contains(&word)) else { continue };
                n += 1;
                if n <= 40 {
                    here.push(format!("{name} {}", i + 1));
                }
            }
            if !here.is_empty() {
                out.push_str(&format!("  {file}: {}\n", here.join(", ")));
            }
        }
        if out.is_empty() { out } else { format!("  Functions with \u{201c}{word}\u{201d} in the name, and their lines:\n{out}") }
    }

    /// The place that makes a name looked for, start to end, when there is
    /// just one: opened at once, so that nobody has to ask for it again.
    fn home_of(&self, f: &Files, name: &str) -> Option<Spot> {
        let name = bare(name);
        let mut found = None;
        for n in self.all(f).filter(|n| !n.starts_with("test") && (n.ends_with(".js") || n.ends_with(".mjs") || n.ends_with(".java"))) {
            let Some(t) = self.text(f, n).filter(|t| t.contains(name)) else { continue };
            let lines: Vec<&str> = t.lines().collect();
            for (i, _) in lines.iter().enumerate().filter(|(_, l)| defines(l, name)) {
                if found.is_some() {
                    return None;
                }
                let deep = |l: &str| l.len() - l.trim_start().len();
                let whole = lines[i].trim_end().ends_with(['{', '[', '(']);
                let end = if whole { lines[i + 1..].iter().position(|l| !l.trim().is_empty() && deep(l) <= deep(lines[i])).map_or(i, |k| i + 1 + k) } else { i };
                found = Some(Spot { file: n.into(), from: i + 1, to: (end + 1).min(i + 90) });
            }
        }
        found
    }

    fn open_home(&self, f: &Files, spots: &mut Vec<Spot>, name: &str) -> &'static str {
        let had = spots.clone();
        match self.home_of(f, name).map(|at| add(spots, self, f, at)) {
            Some(Ok(())) if *spots != had => {
                // Nobody asked for these lines: they go before any others do.
                if spots.len() > had.len() {
                    spots.rotate_right(1);
                }
                "  Where it is made is open now.\n"
            }
            _ => "",
        }
    }

    /// The open lines, as many as there's room for; the ones opened last count most.
    pub(super) fn shown(&self, f: &Files, spots: &[Spot], room: usize) -> String {
        let mut left = room;
        let mut some: Vec<(&Spot, String)> = Vec::new();
        for s in spots.iter().rev() {
            let Some(t) = self.text(f, &s.file) else { continue };
            let n = t.lines().count();
            let body: String = t.lines().skip(s.from.saturating_sub(1)).take((s.to + 1).saturating_sub(s.from)).map(|l| if l.chars().count() > WIDE { format!("{}\u{27e8}the line goes on\u{27e9}\n", l.chars().take(WIDE).collect::<String>()) } else { format!("{l}\n") }).collect();
            let text = format!("### {}, lines {} to {} of {n}\n```\n{}```\n", s.file, s.from, s.to.min(n), body);
            let k = localai::tokens_of(&text) * 5 / 4;
            if k <= left {
                left -= k;
                some.push((s, text));
            }
        }
        // In the order they were opened: what the model read before then
        // starts the same, and it needn't work through all of it again.
        some.reverse();
        let mut out: String = some.iter().map(|x| x.1.as_str()).collect();
        // What there is no room for is named, so that it isn't looked for again.
        let mut gone: Vec<String> = Vec::new();
        for s in spots.iter().filter(|s| !some.iter().any(|x| x.0 == *s)) {
            let Some(t) = self.text(f, &s.file) else { continue };
            let made: Vec<String> = t.lines().enumerate().skip(s.from.saturating_sub(1)).take((s.to + 1).saturating_sub(s.from)).filter_map(|(i, l)| makes(l).map(|n| format!("{n} ({})", i + 1))).take(12).collect();
            gone.push(format!("{} {}-{}{}{}", s.file, s.from, s.to, if made.is_empty() { "" } else { ": " }, made.join(", ")));
        }
        if !gone.is_empty() {
            out.push_str(&format!("Read before, closed to make room: {}\n", gone.join("; ")));
        }
        out
    }
}

/// The name in "const TM = ", "function save(" or "`TM`".
fn bare(words: &str) -> &str {
    let mut w = words.trim().trim_matches(['"', '`', '\'', '\u{201c}', '\u{201d}']).trim();
    for k in ["function ", "const ", "let ", "var ", "class "] {
        w = w.strip_prefix(k).unwrap_or(w).trim_start();
    }
    w.trim_end_matches(['=', '(', ')', '{', '[', ';', ' '])
}

/// Is this the line where a name is made: a function, a value, a class?
fn defines(l: &str, name: &str) -> bool {
    if name.len() < 2 || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$') {
        return false;
    }
    let l = l.trim_start();
    let Some(at) = l.find(name) else { return false };
    let (before, after) = (&l[..at], l[at + name.len()..].trim_start());
    // Inside a function's own line, such as "function a() { var x = 1; }", counts as use.
    if before.contains(['(', '{', '=', ';', '.', '"', '\'', '/', '*']) {
        return false;
    }
    let kind = before.split_whitespace().last().unwrap_or("");
    match kind {
        "function" | "function*" => after.starts_with('('),
        "var" | "let" | "const" => after.starts_with('='),
        "class" | "interface" | "enum" => true,
        "" | "return" | "new" | "else" | "throw" => false,
        // Java: a type before it, and more than a call.
        _ => before.ends_with(' ') && (after.starts_with('(') && l.trim_end().ends_with('{') || after.starts_with('=')),
    }
}

/// The name a line makes, if it makes a function or a class.
fn makes(l: &str) -> Option<&str> {
    let l = l.trim_start();
    let l = l.strip_prefix("async ").unwrap_or(l);
    let rest = l.strip_prefix("function ").or_else(|| l.strip_prefix("class "));
    let rest = rest.or_else(|| {
        let java = ["private ", "public ", "static ", "protected "].iter().any(|w| l.starts_with(w)) && l.trim_end().ends_with('{');
        let head = l.split('(').next().filter(|h| java && h.len() < l.len())?;
        head.rsplit(' ').next()
    })?;
    let n = rest.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).next()?;
    (!n.is_empty()).then_some(n)
}

/// The first words a file says about itself.
fn says(t: &str) -> String {
    let l = t.lines().take(12).map(str::trim).find(|l| ["/*", "//", "*", "<!--"].iter().any(|m| l.starts_with(m)) && l.chars().filter(|c| c.is_alphabetic()).count() > 8).unwrap_or("");
    l.trim_matches(|c: char| "/*<!->".contains(c) || c.is_whitespace()).chars().take(95).collect()
}

/// A line cut to the part round what was looked for.
fn around(l: &str, want: &str) -> String {
    let c: Vec<char> = l.trim().chars().collect();
    if c.len() <= 170 {
        return c.into_iter().collect();
    }
    let low: String = c.iter().collect::<String>().to_lowercase();
    let at = low.find(want).map(|b| low[..b].chars().count()).unwrap_or(0).saturating_sub(50).min(c.len());
    format!("\u{2026}{}\u{2026}", c.iter().skip(at).take(160).collect::<String>())
}

/// Open more lines, joined with what is open beside them.
fn add(spots: &mut Vec<Spot>, code: &Code, f: &Files, mut s: Spot) -> Result<(), String> {
    let n = code.text(f, &s.file).ok_or_else(|| format!("There is no file {}.", s.file))?.lines().count().max(1);
    if s.to == 0 {
        s.to = s.from + 80;
    }
    s.from = s.from.clamp(1, n);
    s.to = s.to.clamp(s.from, n).min(s.from + LINES);
    if s.to - s.from < 12 {
        (s.from, s.to) = (s.from.saturating_sub(12).max(1), (s.to + 20).min(n));
    }
    let mut parts = Vec::new();
    while let Some(i) = spots.iter().position(|o| o.file == s.file && o.from <= s.to + 10 && s.from <= o.to + 10) {
        let o = spots.remove(i);
        if s.to.max(o.to) - s.from.min(o.from) > MOST_OPEN {
            // Too much for one: what was open before stays in parts of its
            // own, so that it can make room without the new lines going too.
            if o.from < s.from {
                parts.push(Spot { file: o.file.clone(), from: o.from, to: s.from - 1 });
            }
            if o.to > s.to {
                parts.push(Spot { file: o.file, from: s.to + 1, to: o.to });
            }
            continue;
        }
        (s.from, s.to) = (s.from.min(o.from), s.to.max(o.to));
    }
    spots.append(&mut parts);
    spots.push(s);
    Ok(())
}

/// Where the open lines are after a file changed.
pub(super) fn moved(spots: &mut [Spot], file: &str, was: &str, now: &str) {
    let (a, b): (Vec<&str>, Vec<&str>) = (was.lines().collect(), now.lines().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let tail = a.iter().rev().zip(b.iter().rev()).take_while(|(x, y)| x == y).count().min(a.len().min(b.len()) - same);
    let more = b.len() as i64 - a.len() as i64;
    // The changed part, in lines of the old file.
    let end = a.len() - tail;
    for s in spots.iter_mut().filter(|s| s.file == file) {
        let go = |l: usize| (l as i64 + more).max(1) as usize;
        if s.from > end {
            (s.from, s.to) = (go(s.from), go(s.to));
        } else if s.to > same {
            s.to = go(s.to).max(s.to);
            // Several changes far apart: look for its first line again.
            if s.from > same + 1 {
                if let Some(first) = a.get(s.from - 1).filter(|l| l.trim().len() > 3) {
                    if let Some(i) = b.iter().enumerate().filter(|(_, l)| l == &first).map(|x| x.0 + 1).min_by_key(|i| i.abs_diff(s.from)) {
                        s.from = i;
                    }
                }
            }
        }
        s.to = s.to.clamp(1, b.len().max(1));
        s.from = s.from.clamp(1, s.to);
    }
}

/// "### LOOK" in an answer: words to find, or "file.js 120-200". Also when
/// it is written as a talk, with the lines somewhere in the sentences.
pub(super) fn wants_to_see(text: &str) -> Vec<String> {
    let (mut on, mut out, mut names) = (false, Vec::new(), Vec::new());
    for l in text.lines() {
        let t = l.trim();
        let plain = t.trim_matches(['#', '*', ' ', ':']).to_uppercase();
        if t.starts_with('#') || t.starts_with("**") && t.ends_with(['*', ':']) || plain == "LOOK" {
            on = plain.starts_with("LOOK");
        } else if on && !t.is_empty() && !t.starts_with("```") {
            let t = t.trim_start_matches(['-', '*', ' ']);
            if let Some(at) = place(t) {
                out.push(at);
            } else if t.split_whitespace().count() <= 4 && !t.ends_with(':') {
                out.push(t.to_string());
            } else {
                names.extend(t.split('`').skip(1).step_by(2).filter(|n| !n.contains(['/', ' ']) && n.len() > 2).map(str::to_string));
            }
        }
    }
    // Lines say it best; the names only when it gave no lines.
    if out.is_empty() {
        out = names;
    }
    let mut seen = Vec::new();
    out.retain(|x| !seen.contains(x) && { seen.push(x.clone()); true });
    out.truncate(6);
    out
}

/// "js/app.js 10-60" anywhere in a line, also as `js/app.js:10-60`.
fn place(t: &str) -> Option<String> {
    let w: Vec<&str> = t.split(|c: char| c.is_whitespace() || "`:,()".contains(c)).filter(|w| !w.is_empty() && !matches!(*w, "line" | "lines" | "at" | "from")).collect();
    w.windows(2).find_map(|p| {
        let lines = p[1].split_once(['-', '\u{2013}']).is_some_and(|(a, b)| a.parse::<usize>().is_ok() && b.parse::<usize>().is_ok());
        (lines && p[0].rsplit_once('.').is_some_and(|(_, e)| (1..6).contains(&e.len()))).then(|| format!("{} {}", p[0], p[1].replace('\u{2013}', "-")))
    })
}

impl Code {
    /// Do what was asked under LOOK: open lines, and say what words were found.
    pub(super) fn look(&self, f: &Files, spots: &mut Vec<Spot>, asked: &[String]) -> String {
        let mut s = String::new();
        for a in asked {
            let (file, rest) = a.split_once([' ', ':']).unwrap_or((a, ""));
            let file = file.trim_matches(['`', ',']);
            if self.text(f, file).is_some() {
                let n: Vec<usize> = rest.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect();
                let from = n.first().copied().unwrap_or(1);
                // Asked for though they stand there: that is said, or they're asked for again.
                let to = n.get(1).copied().unwrap_or(from);
                if spots.iter().any(|o| o.file == file && o.from <= from && to <= o.to) {
                    s.push_str(&format!("{file} {from}-{to} was open already and still is: read it above.\n"));
                    if let Some(i) = spots.iter().position(|o| o.file == file && o.from <= from && to <= o.to) {
                        // Last to be closed.
                        let o = spots.remove(i);
                        spots.push(o);
                    }
                    continue;
                }
                match add(spots, self, f, Spot { file: file.into(), from, to: n.get(1).copied().unwrap_or(from + 80) }) {
                    Ok(()) => s.push_str(&format!("{file} is open at line {from} now.\n")),
                    Err(e) => s.push_str(&format!("{e}\n")),
                }
            } else {
                s.push_str(&self.find(f, a));
                s.push_str(self.open_home(f, spots, a));
            }
        }
        s
    }
}

pub(super) fn rules(p: &Project) -> String {
    let own = if p.web { "It is an Android app whose screens are web pages in assets/ (JavaScript and CSS without any library), with Java in src/ for what a page can't do." } else { "It is an Android app in Java with Android's own classes only." };
    format!("You change an app that is there already and is used every day by its owner, who isn't a programmer. {own} There is no Gradle and no library to add. You never see all of it, only the lines that are open. Write the way the code round it is written: the same names, the same helpers, the same style, also when it isn't yours. Change as little as does the job. What the person has saved in the app must still be read: never rename or drop what is kept. Words in the app are short, plain and friendly. Where you add something to see: {}", page::CALM)
}

pub(super) fn about(p: &Project) -> String {
    let ask = p.asks.last().map(String::as_str).unwrap_or("");
    let mut s = format!("The app: {}. {}\nWhat the person asks for now:\n\u{201c}{}\u{201d}\n", p.name, p.summary, ask.chars().take(4000).collect::<String>());
    let change = p.pieces.iter().map(|x| x.change).max().unwrap_or(0);
    for x in p.pieces.iter().filter(|x| x.change == change) {
        s.push_str(&format!("{}. {} ({})\n", x.n, x.title, match x.state { State::Todo => "to do", State::LeftOut => "left out", _ => "done" }));
    }
    s
}

/// How a test of this app is written.
pub(super) fn tests_like(p: &Project, code: &Code) -> String {
    if !p.web {
        return format!("{}\n", native::steps());
    }
    if let Some(h) = Presser::of(code) {
        return format!("`### TESTS` is one JavaScript file for Node, run in the app's folder as {} and beside its own tests. Test it the way the person uses it: {} runs the whole app over a made-up screen. Start it with the made-up data the change needs, press the buttons by the names the code gives them, and check with A.text() or what was kept that the right thing came of it. No library, no clock or network of its own. It can do: {}\n{}\nA function without a screen can be loaded with require('../assets/\u{2026}') and asked directly. Print a line for each check; a wrong one ends with process.exit(1). One of the app's own, {}, to copy the way of:\n```\n{}\n```\n", p.test_file(99), h.file, h.can, if h.says.is_empty() { String::new() } else { format!("Its own words on starting it: {}", h.says) }, h.like.0, h.like.1);
    }
    let mut v: Vec<&(String, usize, String)> = code.names.iter().filter(|x| x.0.starts_with("test/") && x.0.ends_with(".test.js")).collect();
    v.sort_by_key(|x| (x.1 < 8, x.1));
    let one = v.first().and_then(|x| fs::read_to_string(code.root.join(&x.0)).ok().map(|t| format!("One of the app's own, {}, to copy the way of:\n```\n{}\n```\n", x.0, t.chars().take(2200).collect::<String>()))).unwrap_or_default();
    format!("`### TESTS` is one JavaScript file for Node, run in the app's folder as {} and beside its own tests: `const assert = require('assert')`, load what you changed with require('../assets/\u{2026}'), end with a console.log. No library. What can't be loaded without a screen is tested by reading the file and checking with includes() that a few short words you wrote are there, such as `stepsChart(`: never a long pattern of how a line is written.\n{one}", p.test_file(99))
}

/// How an app's own tests use it: a file in test/ that runs the real page over
/// a made-up screen and can press what is on it, and the shortest test that does.
struct Presser {
    file: String,
    /// What it can do: "click(act, id), tab(t)".
    can: String,
    says: String,
    like: (String, String),
}

impl Presser {
    fn of(code: &Code) -> Option<Presser> {
        let read = |n: &str| fs::read_to_string(code.root.join(n)).ok();
        let tests: Vec<&String> = code.names.iter().map(|x| &x.0).filter(|n| n.starts_with("test/") && n.ends_with(".js")).collect();
        let runs = |n: &str| n.ends_with(".test.js") || n.ends_with(".smoke.js");
        tests.iter().filter(|n| !runs(n)).find_map(|n| {
            let t = read(n)?;
            if !t.contains("module.exports") {
                return None;
            }
            // The one that has click: "A" of `A.click = function (act, id) {`.
            let it = t.lines().find_map(|l| l.trim_start().split_once(".click = ").map(|x| x.0))?;
            let mut can: Vec<String> = Vec::new();
            for l in t.lines() {
                let Some((left, right)) = l.trim_start().split_once(" = ") else { continue };
                let Some((_, name)) = left.split_once('.').filter(|(o, n)| *o == it && n.chars().all(|c| c.is_alphanumeric())) else { continue };
                let right = right.strip_prefix("async ").unwrap_or(right);
                let Some(args) = right.strip_prefix("function (").or(right.strip_prefix("function(")).or(right.strip_prefix('(')).and_then(|r| r.split_once(')')).map(|x| x.0) else { continue };
                can.push(format!("{name}({args})"));
            }
            if !can.iter().any(|c| c.starts_with("click(")) {
                return None;
            }
            let name = n.strip_prefix("test/")?;
            let mut like: Vec<(String, String)> = tests.iter().filter(|x| runs(x) && !x.contains("forge-")).filter_map(|x| Some((x.to_string(), read(x)?))).filter(|(_, t)| (t.contains(&format!("'./{name}'")) || t.contains(&format!("'./{}'", name.trim_end_matches(".js")))) && t.contains(".click(")).collect();
            like.sort_by_key(|x| x.1.len());
            let like = like.into_iter().next().filter(|x| x.1.len() < 6000)?;
            // The words over what it exports say what it is started with.
            let main = t.rsplit_once("module.exports = ").map_or("", |x| x.1).trim_end_matches([';', '\n', ' ']);
            let lines: Vec<&str> = t.lines().collect();
            let at = lines.iter().position(|l| l.starts_with(&format!("function {main}("))).unwrap_or(0);
            let from = lines[..at].iter().rposition(|l| l.starts_with("/*") || l.trim().is_empty() || l.ends_with('}')).unwrap_or(at);
            let says: String = lines.get(from..at).filter(|l| l.first().is_some_and(|x| x.starts_with("/*"))).unwrap_or_default().join(" ").trim_matches(['/', '*', ' ']).chars().take(700).collect();
            Some(Presser { file: n.to_string(), can: can.join(", "), says, like })
        })
    }
}

impl Work<'_> {
    /// Find where the change goes, then plan it.
    pub(super) fn plan_own(&mut self, p: &mut Project, f: &Files, ask: &str) -> Result<Vec<Piece>, String> {
        let code = Code::open(self.home, p)?;
        let room = room_of(&self.model);
        let sys = rules(p);
        let head = format!("The app: {}. {}\nIts files, with their length in lines:\n{}\nThe person says:\n\u{201c}{ask}\u{201d}\n", p.name, p.summary, code.map());
        let (mut spots, mut results, mut so_far) = (Vec::<Spot>::new(), String::new(), String::new());
        let text = |n: usize| json!({ "type": "string", "maxLength": n });
        let shape = json!({ "type": "object", "properties": {
            "so_far": text(1100),
            "missing": text(400),
            "find": { "type": "array", "maxItems": 4, "items": text(60) },
            "open": { "type": "array", "maxItems": 4, "items": { "type": "object", "properties": { "file": text(120), "from": { "type": "integer" }, "to": { "type": "integer" } }, "required": ["file", "from", "to"] } },
            "needs": { "type": "array", "maxItems": 5, "items": text(60) },
            "enough": { "type": "boolean" }
        }, "required": ["so_far", "missing", "needs", "find", "open", "enough"] });
        let mut missing = String::new();
        let mut needs: Vec<String> = Vec::new();
        for round in 0..LOOKS {
            let seen = code.shown(f, &spots, open_room(room));
            let q = format!("{head}\nFind the places in the code this change touches. Don't write code yet.\n{}{}{}\nAnswer with JSON only:\n- \"so_far\": what you know now: which file and function does what, with line numbers, as far as it matters for this change. Keep what you knew: lines that are closed to make room are only remembered here.\n- \"missing\": what this change can't be written without and what stands neither in the open lines nor under Found. Empty when there is nothing.\n- \"needs\": the names of the functions this change will change or call, the one to change first. They stay open.\n- \"find\": words to look for in all files, exactly as they stand there and nothing about them: words on the screen, a name in the code.\n- \"open\": lines to read, up to {LINES} at a time.\n- \"enough\": true once the open lines hold every place that has to change and an example of how the app does such things. {}", if seen.is_empty() { "Nothing is open yet.\n".into() } else { format!("Open now:\n{seen}") }, if so_far.is_empty() { String::new() } else { format!("What you knew: {so_far}\n{}", if missing.is_empty() { String::new() } else { format!("What was missing before these lines were open: {missing}\nLook for each of it in them first: what stands there isn't missing any more.\n") }) }, if results.is_empty() { String::new() } else { format!("Found:\n{results}") }, if round + 2 >= LOOKS { "This is the last look: open what is most needed." } else if round >= 2 { "How a thing is defined that you only use needn't be read: if you know which function to change and which one to call, open those and say enough." } else { "" });
            let (t, _) = self.ask(&[msg("system", sys.clone()), msg("user", q)], false, Some(&shape), "Finding the right place in the code")?;
            let v: Value = t.find('{').zip(t.rfind('}')).and_then(|(a, b)| serde_json::from_str(t.get(a..=b)?).ok()).unwrap_or_default();
            so_far = clean(v["so_far"].as_str().unwrap_or(""), 1100);
            missing = clean(v["missing"].as_str().unwrap_or(""), 400);
            results.clear();
            let mut news = false;
            for w in v["find"].as_array().into_iter().flatten().filter_map(|x| x.as_str()) {
                // "Food", "food", "foodPage": the same lines need saying once.
                let new: String = code.find(f, w).lines().filter(|l| !l.starts_with("  ") || l.starts_with("  Functions") || !results.contains(*l)).map(|l| format!("{l}\n")).collect();
                results.push_str(&new);
                let opened = code.open_home(f, &mut spots, w);
                news |= !opened.is_empty();
                results.push_str(opened);
            }
            // Before anything was found, lines of a long file are only a guess.
            let guess = |o: &Value| round == 0 && code.text(f, o["file"].as_str().unwrap_or("").trim_start_matches("./")).is_some_and(|t| t.lines().count() > 400);
            for o in v["open"].as_array().into_iter().flatten().filter(|o| !guess(o)) {
                let n = |k: &str| o[k].as_u64().unwrap_or(0) as usize;
                // Asked for once more, though it stands there: said, and left in its place.
                let file = o["file"].as_str().unwrap_or("").trim_start_matches("./");
                if spots.iter().any(|s| s.file == file && s.from <= n("from") && n("to") > 0 && n("to") <= s.to && seen.contains(&format!("### {file}, lines {} to ", s.from))) {
                    results.push_str(&format!("{file} {}-{} is open above already: read it there.\n", n("from"), n("to")));
                    continue;
                }
                let had = spots.clone();
                match add(&mut spots, &code, f, Spot { file: o["file"].as_str().unwrap_or("").trim_start_matches("./").into(), from: n("from"), to: n("to") }) {
                    Ok(()) => news |= spots != had,
                    Err(e) => results.push_str(&format!("{e}\n")),
                }
            }
            let now: Vec<String> = v["needs"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|x| bare(x).to_string()).filter(|x| code.home_of(f, x).is_some()).collect();
            // Opened last, so that they're the last to be closed.
            for at in now.iter().rev().filter_map(|x| code.home_of(f, x)) {
                let _ = add(&mut spots, &code, f, at);
            }
            // Nothing new is needed: it has what it needs.
            if round > 1 && !now.is_empty() && now.iter().all(|x| needs.contains(x)) {
                break;
            }
            needs = now;
            if (v["enough"].as_bool() == Some(true) || round > 1 && v["missing"].as_str().is_some_and(|m| m.trim().is_empty())) && !spots.is_empty() && (!news || round > 0) {
                break;
            }
            if !news && results.is_empty() {
                results = "Nothing new was asked for. Look for something, open lines, or say enough.\n".into();
            }
        }
        if spots.is_empty() {
            return Err(format!("I couldn't find where in {} this belongs. Say it with the words that are on the screen there.", p.name));
        }
        let open = code.shown(f, &spots, open_room(room));
        let q = format!("{head}\nWhat you found out: {so_far}\nOpen now:\n{open}\nPlan this change. Don't write any code yet. Most changes are one piece; a big one is up to {MOST_CHANGES}, each leaving an app that works. Only what they ask: everything else stays as it is, and what they have saved must still be there. If they say something doesn't work, name the cause in \"does\".\n- \"title\": the change in a few words the person understands.\n- \"does\": what is different for the person then, exact enough to test, and where it goes in the code.\n- \"files\": the files it changes or adds, with their folders.\nAnswer with JSON only.");
        let mut shape = plan_shape(MOST_CHANGES, false);
        shape["properties"].as_object_mut().map(|o| o.remove("data"));
        shape["properties"]["pieces"]["items"]["properties"]["files"]["items"]["maxLength"] = json!(120);
        shape["required"] = json!(["pieces"]);
        for go in 0..3 {
            let (t, _) = self.ask(&[msg("system", sys.clone()), msg("user", q.clone())], go < 2, Some(&shape), "Planning the change")?;
            if let Some((_, pieces)) = read_plan(&t, MOST_CHANGES, Kind::Own) {
                p.spots = spots;
                return Ok(pieces);
            }
        }
        Err("The model couldn't work out how to make this change. Try saying it in other words.".into())
    }

    /// Before the first change: which of the app's own tests fail already,
    /// and does it open here at all?
    pub(super) fn before_own(&mut self, p: &mut Project, f: &Files) -> Result<(), String> {
        self.say(format!("Running {}'s own tests as it is now\u{2026}", p.name));
        // A big app has minutes of these.
        let was = p.clone();
        let code = Code::open(self.home, p)?;
        let (failing, opens) = self.beat(|home, stop| -> Result<_, String> {
            let (app, out) = lay_out(home, &was, f)?;
            let r = native::android(home, &app, &out, &["check", "/app", "--out", "/out"], 600, stop)?;
            if !r.ok {
                return Err(format!("{} can't be built with the Android kit as it is, so it wasn't changed: {}", was.name, clean(&r.words(), 300)));
            }
            let failing = failing(&native::android(home, &app, &out, &["test", "/app", "--out", "/out"], 1500, stop)?.printed).into_iter().map(|x| x.0).collect();
            let opens;
            if was.web {
                // With an error in it already, a new one couldn't be told apart.
                opens = matches!(open_page(&code, f), Some(Ok(e)) if e.is_empty());
            } else {
                let mut t = Tried::default();
                native::run_steps(home, &app, &out, &Files::new(), stop, &mut t)?;
                opens = t.broken.is_empty();
            }
            Ok((failing, opens))
        })?;
        (p.failing, p.opens) = (failing, opens);
        Ok(())
    }
}

/// The telling words of a name: "food" of foodPage.
fn parts(name: &str) -> Vec<String> {
    let mut v: Vec<String> = vec![String::new()];
    for c in name.chars() {
        if c.is_uppercase() || !c.is_alphanumeric() {
            v.push(String::new());
        }
        if c.is_alphanumeric() {
            v.last_mut().unwrap().extend(c.to_lowercase());
        }
    }
    v.retain(|w| w.len() > 3 && !["page", "screen", "view", "list", "button", "show", "render", "draw", "card", "item", "items", "today", "handler", "action", "data", "click", "text", "open", "make", "with"].contains(&w.as_str()));
    v
}

/// The words to look for out of a whole sentence about them.
fn meant(words: &str) -> Vec<String> {
    let mut t = words;
    for cut in [" in app", " in the ", " in assets", " to find", " to see", " as a ", " where ", " (", " - ", ".js ", ".java "] {
        if let Some(i) = t.find(cut).filter(|i| *i > 1) {
            t = &t[..i];
        }
    }
    t.split(" or ").flat_map(|x| x.split(", ")).map(|x| x.trim().to_string()).filter(|x| x.chars().count() > 2).take(4).collect()
}

/// The app's folder in the scratch folder: the saved code, and what was
/// changed over it. Copied anew each time, so nothing a test left counts.
fn lay_out(home: &Path, p: &Project, f: &Files) -> Result<(PathBuf, PathBuf), String> {
    let root = Code::open(home, p)?.root;
    let w = native::work(home, p);
    let (app, out) = (w.join("app"), w.join("out"));
    let bad = |e: std::io::Error| format!("The app's scratch folder couldn't be made: {e}");
    if fs::symlink_metadata(&w).is_ok() {
        fs::remove_dir_all(&w).map_err(bad)?;
    }
    fs::create_dir_all(&out).map_err(bad)?;
    fn copy(from: &Path, to: &Path, deep: usize) -> std::io::Result<()> {
        fs::create_dir_all(to)?;
        for e in fs::read_dir(from)?.flatten() {
            let n = e.file_name();
            if deep == 0 && matches!(n.to_str(), Some(".git" | ".github" | "releases" | "build" | "dist")) {
                continue;
            }
            let t = e.file_type()?;
            if t.is_dir() && deep < 14 {
                copy(&e.path(), &to.join(&n), deep + 1)?;
            } else if t.is_file() {
                fs::copy(e.path(), to.join(&n))?;
            }
        }
        Ok(())
    }
    copy(&root, &app, 0).map_err(bad)?;
    lay_over(&app, f)?;
    Ok((app, out))
}

fn lay_over(d: &Path, f: &Files) -> Result<(), String> {
    for (n, t) in f.iter().filter(|(n, _)| !n.starts_with("tests-")) {
        // Never through a link on the way.
        let mut at = d.to_path_buf();
        for part in Path::new(n).components() {
            at.push(part);
            if fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                return Err(format!("{n} is a link in the saved code, so it wasn't changed."));
            }
        }
        fs::create_dir_all(at.parent().unwrap_or(d)).map_err(|e| e.to_string())?;
        util::write_atomic(&at, t.as_bytes(), 0o644).map_err(|e| e.0)?;
    }
    Ok(())
}

/// The tests that failed, by file, with the end of what each said.
fn failing(said: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for l in said.lines() {
        if let Some(n) = l.strip_suffix(" failed:").filter(|n| n.starts_with("test/") && !n.contains(' ')) {
            out.push((n.into(), String::new()));
        } else if l.ends_with(" tests passed") {
            break;
        } else if let Some(o) = out.last_mut() {
            o.1.push_str(l);
            o.1.push('\n');
        }
    }
    out
}

/// What a failed test says: the words of the error first, with the line it is
/// about and the places in the app, without Node's own.
fn gist(why: &str) -> String {
    let own = |l: &&str| !l.trim().is_empty() && !l.contains("node:internal") && !l.trim_start().starts_with("at node:") && !l.starts_with("Node.js");
    let l: Vec<&str> = why.lines().filter(own).collect();
    let frame = |l: &str| l.trim_start().starts_with("at ");
    let some: Vec<&str> = match l.iter().position(|l| l.contains("Error") && l.contains(": ") && !frame(l)) {
        Some(i) => {
            let words = l[i..].iter().take_while(|l| !frame(l)).take(9);
            let places = l[i..].iter().skip_while(|l| !frame(l)).take_while(|l| frame(l)).take(3);
            l[i.saturating_sub(3)..i].iter().chain(words).chain(places).copied().collect()
        }
        None => l[l.len().saturating_sub(14)..].to_vec(),
    };
    some.join("\n").replace("/app/", "")
}

/// A test that taps at random finds other things once there is one more
/// button. Is every place it names a line that was in the app before?
fn elsewhere(code: &Code, f: &Files, why: &str) -> bool {
    let mut places = 0;
    for w in why.split(|c: char| c.is_whitespace() || "()".contains(c)) {
        let mut parts = w.trim_start_matches("/app/").rsplitn(3, ':');
        let (Some(_), Some(Ok(line)), Some(file)) = (parts.next(), parts.next().map(str::parse::<usize>), parts.next()) else { continue };
        let short = file.rsplit('/').next().unwrap_or(file);
        let Some(name) = code.all(f).find(|n| !n.starts_with("test/") && n.rsplit('/').next() == Some(short)) else { continue };
        let (Some(now), Ok(was)) = (code.text(f, name), fs::read_to_string(code.root.join(name))) else { return false };
        match now.lines().nth(line.saturating_sub(1)) {
            Some(l) if was.lines().any(|x| x == l) => places += 1,
            _ => return false,
        }
    }
    places > 0
}

/// What a change took out and put in, with the line before each part.
fn changes(was: &str, now: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (was.lines().collect(), now.lines().collect());
    let count = |v: &[&str]| v.iter().fold(BTreeMap::<String, i64>::new(), |mut m, l| { *m.entry(l.to_string()).or_default() += 1; m });
    let (mut old, mut new) = (count(&a), count(&b));
    let part = |v: &[&str], other: &mut BTreeMap<String, i64>, sign: char| {
        let mut out = String::new();
        let mut last = usize::MAX;
        for (i, l) in v.iter().enumerate() {
            let k = other.entry(l.to_string()).or_default();
            *k -= 1;
            if *k < 0 && l.chars().any(char::is_alphanumeric) {
                if last.wrapping_add(1) != i {
                    out.push_str(&format!("line {}{}\n", i + 1, i.checked_sub(1).map(|p| format!(", after: {}", v[p].trim().chars().take(100).collect::<String>())).unwrap_or_default()));
                }
                out.push_str(&format!("{sign} {}\n", l.chars().take(WIDE).collect::<String>()));
                last = i;
            }
        }
        out
    };
    let gone = part(&a, &mut new, '-');
    let put = part(&b, &mut old, '+');
    format!("{}{}", if gone.is_empty() { String::new() } else { format!("Taken out:\n{gone}") }, if put.is_empty() { String::new() } else { format!("Put in:\n{put}") })
}

/// The start every name has that a line takes, whatever follows: "lz" of
/// `if (/^lz[a-z]+$/.test(a)) ... return`.
/// Whether only letters may follow comes with it.
fn takes(l: &str) -> Vec<(&str, bool)> {
    let mut v = Vec::new();
    for (i, _) in l.match_indices("/^") {
        let Some((re, _)) = l[i + 2..].split_once("/.test(") else { continue };
        let n = re.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_')).unwrap_or(re.len());
        if n > 0 && ["", "[a-z]+", "[a-z]+$", "[a-z]*$", "\\w+", "\\w+$", "\\w*$", ".+", ".+$", ".*", ".*$", "[a-z-]+$", "[a-z]"].contains(&&re[n..]) {
            v.push((&re[..n], re[n..].starts_with("[a-z") && re.ends_with('$')));
        }
    }
    for k in ["startsWith('", "startsWith(\"", "indexOf('", "indexOf(\""] {
        for (i, _) in l.match_indices(k) {
            let Some((w, rest)) = l[i + k.len()..].split_once(['\'', '"']) else { continue };
            let rest = rest.trim_start_matches(')').trim_start();
            if !w.is_empty() && (k.starts_with('s') && !rest.starts_with('=') || rest.starts_with("=== 0") || rest.starts_with("== 0")) {
                v.push((w, false));
            }
        }
    }
    v
}

/// The function a line is in.
fn inside<'a>(lines: &[&'a str], at: usize) -> Option<&'a str> {
    let deep = |l: &str| l.len() - l.trim_start().len();
    lines[..=at].iter().rev().filter(|l| deep(l) < deep(lines[at])).find_map(|l| makes(l))
}

/// Every function of a file, with those it hands what it was given first to:
/// `function press(a) { return flowAct(a, id) || logAct(a); }`.
fn who_calls<'a>(lines: &[&'a str]) -> BTreeMap<&'a str, Vec<&'a str>> {
    let deep = |l: &str| l.len() - l.trim_start().len();
    let mut all: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        let Some(n) = makes(l) else { continue };
        let given = l.split_once('(').map_or("", |(_, r)| r.split([',', ')']).next().unwrap_or("").trim());
        let of = all.entry(n).or_default();
        if given.is_empty() {
            continue;
        }
        let on = |x: &'a str| calls(x).into_iter().filter(|c| *c != n && ["(", "( "].iter().any(|b| [",", ")"].iter().any(|e| x.contains(&format!("{c}{b}{given}{e}"))))).collect::<Vec<_>>();
        of.extend(on(l));
        of.extend(lines[i + 1..].iter().take_while(|x| x.trim().is_empty() || deep(x) > deep(l)).flat_map(|x| on(x)));
    }
    all
}

/// Does one function get to another, itself or through those it calls?
fn leads<'a>(all: &BTreeMap<&'a str, Vec<&'a str>>, from: &str, to: &str) -> bool {
    let (mut seen, mut next) = (std::collections::BTreeSet::new(), vec![from]);
    while let Some(n) = next.pop() {
        if n == to {
            return true;
        }
        if let Some((k, v)) = all.get_key_value(n).filter(|(k, _)| !seen.contains(*k)) {
            seen.insert(*k);
            next.extend(v.iter().copied());
        }
    }
    false
}

/// The names followed by a bracket in a line.
fn calls(l: &str) -> Vec<&str> {
    l.match_indices('(').filter_map(|(i, _)| l[..i].rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).next()).filter(|n| !n.is_empty() && !["if", "for", "while", "switch", "function", "return", "catch", "test", "indexOf", "startsWith"].contains(n)).collect()
}

/// The new names a button sends that a line asks for.
fn asked_for<'a>(l: &'a str, was: &str, now: &str) -> Vec<&'a str> {
    l.match_indices("=== '").filter_map(|(k, _)| l[k + 5..].split_once('\'').map(|x| x.0)).filter(|n| n.len() > 2 && !was.contains(&format!("'{n}'")) && now.contains(&format!("=\"{n}\""))).collect()
}

/// New buttons that no test presses, though this app's tests can.
fn not_pressed(was: &str, now: &str, tests: &str) -> Vec<String> {
    let mut v: Vec<&str> = now.lines().flat_map(|l| asked_for(l, was, now)).filter(|n| !['\'', '"', '`'].iter().any(|q| tests.contains(&format!("{q}{n}{q}")))).collect();
    v.sort();
    v.dedup();
    v.into_iter().map(|n| format!("No test presses \"{n}\", so nobody knows yet that it works: press it with click('{n}') and check what came of it.")).take(3).collect()
}

/// A press that never gets to what the change does for it: a line that was
/// there before takes every name that starts like it, and sends it elsewhere.
/// Reading the change alone doesn't show that, and tests that look for words do neither.
fn caught(was: &str, now: &str) -> Vec<String> {
    let lines: Vec<&str> = now.lines().collect();
    let old: std::collections::BTreeSet<&str> = was.lines().collect();
    // Each new name a button sends, and the functions that do something for it.
    let mut names: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| !old.contains(*l)) {
        for name in asked_for(l, was, now) {
            names.entry(name).or_default().extend(inside(&lines, i));
        }
    }
    if names.is_empty() {
        return Vec::new();
    }
    let all = who_calls(&lines);
    let mut out = Vec::new();
    for (name, done) in names.iter().filter(|(_, d)| !d.is_empty()) {
        for (j, x) in lines.iter().enumerate().filter(|(_, x)| x.contains("return")) {
            let taken = takes(x).iter().any(|(t, letters)| name.strip_prefix(t).is_some_and(|r| !letters || !r.is_empty() && r.chars().all(|c| c.is_ascii_lowercase() || c == '-')));
            // Where it sends them has to be plain, and not where the change is.
            if !taken || !calls(x).iter().any(|c| all.contains_key(c)) || inside(&lines, j).is_none_or(|g| done.contains(&g)) {
                continue;
            }
            if !done.iter().any(|f| calls(x).iter().any(|c| leads(&all, c, f))) {
                // A name the line before that function lets through, said outright.
                let bare = takes(x).iter().filter_map(|(t, _)| name.strip_prefix(t)).find(|r| r.len() > 1).unwrap_or(name);
                let other = lines.iter().filter(|y| calls(y).contains(&done[0])).flat_map(|y| takes(y)).map(|(t, _)| format!("{t}{bare}")).find(|n| !now.contains(n.as_str()));
                out.push(format!("Nothing happens when \"{name}\" is pressed: line {} takes every name that starts like it before {} is asked, and sends it elsewhere: `{}`. {}", j + 1, done[0], x.trim().chars().take(200).collect::<String>(), other.map_or("Do its work where that line sends it, or give it a name no such line takes.".to_string(), |n| format!("Leave that line as it is and call the press \"{n}\" instead, in the button and in {}: names like that get there.", done[0]))));
                break;
            }
        }
    }
    out.truncate(2);
    out
}

impl Work<'_> {
    /// The model reads its own change once more before it counts as done:
    /// tests say that a thing is there, not that it's there twice.
    pub(super) fn reread(&mut self, p: &Project, it: &Piece, base: &Files, now: &Files, doing: &str) -> Result<Vec<String>, String> {
        let code = Code::open(self.home, p)?;
        let mut all = String::new();
        for (n, t) in now.iter().filter(|(n, t)| base.get(*n) != Some(*t) && !is_test(n) && !n.starts_with("test/")) {
            all.push_str(&format!("### {n}\n{}\n", changes(&code.text(base, n).unwrap_or_default(), t)));
        }
        let dead: Vec<String> = now.iter().filter(|(n, t)| n.ends_with(".js") && base.get(*n) != Some(*t) && !is_test(n) && !n.starts_with("test/")).flat_map(|(n, t)| caught(&code.text(base, n).unwrap_or_default(), t)).collect();
        let mut dead = dead;
        if dead.is_empty() && p.web && Presser::of(&code).is_some() {
            let tests = now.get(&p.test_file(it.n)).map_or("", String::as_str);
            dead = now.iter().filter(|(n, t)| n.ends_with(".js") && base.get(*n) != Some(*t) && !n.starts_with("test/")).flat_map(|(n, t)| not_pressed(&code.text(base, n).unwrap_or_default(), t, tests)).collect();
        }
        if !dead.is_empty() || all.is_empty() || localai::tokens_of(&all) > 6000 {
            return Ok(dead);
        }
        let ask = p.asks.last().map(String::as_str).unwrap_or("");
        let q = format!("A change was made to the app \u{201c}{}\u{201d}. The person asked:\n\u{201c}{ask}\u{201d}\nThe piece: {}\n\n{all}\nFollow what the person sees now, line by line. \"sees\": where on which screen it shows, once for each place in the code that puts it there. \"wrong\": only plain mistakes, such as the same thing shown twice on one screen, something they asked for that is missing, a name that is used but made nowhere, something taken out that nobody asked to lose. Not a matter of taste. If nothing is wrong, the list is empty. Answer with JSON only.", p.name, it.title);
        let text = |n: usize| json!({ "type": "string", "maxLength": n });
        let shape = json!({ "type": "object", "properties": { "sees": { "type": "array", "maxItems": 6, "items": text(160) }, "wrong": { "type": "array", "maxItems": 3, "items": text(240) } }, "required": ["sees", "wrong"] });
        let (t, _) = self.ask(&[msg("system", rules(p)), msg("user", q)], false, Some(&shape), doing)?;
        let v: Value = t.find('{').zip(t.rfind('}')).and_then(|(a, b)| serde_json::from_str(t.get(a..=b)?).ok()).unwrap_or_default();
        Ok(v["wrong"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(|x| clean(x, 240)).filter(|x| x.len() > 12).map(|x| format!("Reading the change again: {x}")).collect())
    }
}

/// The app's page with its styles and scripts in it, as it would open in a
/// browser, and which lines came from which file.
fn page_of_own(code: &Code, f: &Files) -> Option<(String, Lines)> {
    let main = code.names.iter().map(|x| &x.0).filter(|n| n.starts_with("assets/") && n.ends_with("index.html")).min_by_key(|n| n.len())?;
    let dir = main.trim_end_matches("index.html");
    let value = |tag: &str, k: &str| -> Option<String> {
        let r = tag.split_once(&format!("{k}=\""))?.1;
        Some(r.split('"').next()?.split(['?', '#']).next()?.trim_start_matches("./").to_string())
    };
    let html = code.text(f, main)?;
    let mut out = format!("<!DOCTYPE html>{}", crate::localai_make::SEALED);
    let (mut lines, mut rest) = (Lines::new(), html.as_str());
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find('>').map_or(rest.len(), |e| e + 1);
        let tag = &rest[..end];
        let low = tag.to_ascii_lowercase();
        if low.starts_with("<meta") && low.contains("content-security-policy") || low.starts_with("<!doctype") {
            // Ours stands before it, and lets through what is put in here.
        } else if let Some(t) = value(tag, "src").filter(|_| low.starts_with("<script")).and_then(|n| Some((n.clone(), code.text(f, &format!("{dir}{n}"))?))) {
            out.push_str(&format!("<script data-file=\"{}\">\n", t.0.replace('"', "")));
            lines.push((out.matches('\n').count(), t.1.matches('\n').count() + 1, format!("{dir}{}", t.0)));
            out.push_str(&t.1.replace("</script", "<\\/script").replace("<!--", "<\\!--"));
            out.push('\n');
        } else if let Some(t) = value(tag, "href").filter(|_| low.starts_with("<link") && low.contains("stylesheet")).and_then(|n| code.text(f, &format!("{dir}{n}"))) {
            out.push_str(&format!("<style>\n{}\n</style>", t.replace("</", "<\\/")));
        } else {
            out.push_str(tag);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    Some((out, lines))
}

/// Open the app's page as somebody would who just installed it: what went
/// wrong then. None: it has no such page, or there's nothing to open it with.
fn open_page(code: &Code, f: &Files) -> Option<Result<Vec<String>, String>> {
    if !page::available() {
        return None;
    }
    let (html, lines) = page_of_own(code, f)?;
    let t = match page::opens(&html) {
        Ok(t) => t,
        Err(e) => return Some(Err(e)),
    };
    let mut v: Vec<String> = t.unread;
    v.extend(t.errors.into_iter().map(|(e, at)| match at.and_then(|l| super::place(&html, &lines, l)) {
        Some(w) => format!("{e} ({w})"),
        None => e,
    }));
    v.extend(t.stuck);
    v.dedup();
    v.truncate(4);
    Some(Ok(v))
}

/// Does what was changed still build, and do all tests pass that did before?
pub(crate) fn try_out(home: &Path, p: &Project, f: &Files, stop: &AtomicBool) -> Result<Tried, String> {
    let mut t = Tried::default();
    let (app, out) = lay_out(home, p, f)?;
    for n in f.keys().filter(|n| n.ends_with(".js")) {
        let r = native::in_kit(home, &app, &out, &["node", "--check", &format!("/app/{n}")], 60, stop)?;
        if !r.ok && !r.words().contains("outside a module") {
            t.broken.push(format!("{n} can't be read: {}", r.errors.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("at ") && !l.starts_with("Node.js")).take(5).collect::<Vec<_>>().join("\n").replace("/app/", "").chars().take(700).collect::<String>()));
        }
    }
    if t.broken.is_empty() && f.keys().any(|n| n.ends_with(".java") || n.ends_with(".xml")) {
        let r = native::android(home, &app, &out, &["check", "/app", "--out", "/out"], 600, stop)?;
        if !r.ok {
            let said: String = r.words().chars().take(2600).collect();
            t.broken.push(format!("It doesn't build:\n{said}"));
            t.broken.extend(native::android_docs(home, &said));
        }
    }
    if !t.broken.is_empty() {
        return Ok(t);
    }
    let r = native::android(home, &app, &out, &["test", "/app", "--out", "/out"], 1500, stop)?;
    let mine = |n: &str| n.starts_with("test/forge-");
    let code = Code::open(home, p)?;
    for (n, why) in failing(&r.printed) {
        if !p.failing.contains(&n) {
            if !mine(&n) && code.text(f, &n).is_some_and(|t| t.chars().take(500).collect::<String>().to_lowercase().contains("random")) && elsewhere(&code, f, &why) {
                t.aside.push(n);
                continue;
            }
            let end = gist(&why);
            t.failed.push((n.clone(), format!("{n}{}: {}", if mine(&n) { "" } else { " (the app's own test, it passed before your change)" }, end.chars().take(1100).collect::<String>())));
        }
    }
    // Its own tests come first: they show what was broken.
    t.failed.sort_by_key(|x| mine(&x.0));
    t.passed = r.printed.lines().rev().find_map(|l| l.strip_suffix(" tests passed")?.split(' ').next()?.parse().ok()).unwrap_or(0);
    if r.timed_out {
        t.broken.push("The app's tests didn't end: something never stops now.".into());
    }
    if p.web && p.opens && !stop.load(Ordering::Relaxed) {
        // Its tests can all pass while the page itself stays empty.
        if let Some(Ok(wrong)) = open_page(&code, f) {
            t.broken.extend(wrong.into_iter().map(|w| format!("The app was opened, which went well before your change: {w}")));
        }
    }
    if !p.web && p.opens {
        let had = t.passed;
        native::run_steps(home, &app, &out, f, stop, &mut t)?;
        t.passed += had;
    }
    Ok(t)
}

/// Files as they were before Forge first changed them; None: there was none.
type Was = BTreeMap<String, Option<String>>;

fn was(home: &Path, id: &str) -> Was {
    util::read_opt(&folder(home, id).join("was.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// What the saved code was when a change was begun, as sums of its files.
type Seen = BTreeMap<String, (u64, u64)>;

fn seen(home: &Path, id: &str) -> Option<Seen> {
    serde_json::from_str(&util::read_opt(&folder(home, id).join("seen.json"))?).ok()
}

/// Files that are about to be written over and were changed in the saved
/// code since this was begun, by the person or by saving again: as they are
/// there now. A build can take hours.
fn changed_since(home: &Path, p: &Project, root: &Path, f: &Files, laid: &Files) -> Files {
    let Some(was) = seen(home, &p.id) else { return Files::new() };
    let now = code::sums(root);
    let over = |n: &String, t: &String| {
        let there = fs::read_to_string(root.join(n)).ok()?;
        (there != *t && laid.get(n) != Some(&there) && was.get(n) != now.get(n)).then(|| (n.clone(), there))
    };
    f.iter().filter(|(n, _)| !n.starts_with("tests-")).filter_map(|(n, t)| over(n, t)).collect()
}

/// Build it, put the changes into the saved code, and make the files for the
/// phone: one that goes over the app that's there when its key is here, and
/// one to try beside it.
pub(crate) fn finish(home: &Path, p: &Project, f: &Files, stop: &AtomicBool, aside: &mut String) -> Result<PathBuf, String> {
    let (app, out) = lay_out(home, p, f)?;
    // Changes taken back since: those files as they were.
    let mut had = was(home, &p.id);
    let back: Files = had.iter().filter(|(n, _)| !f.contains_key(*n)).filter_map(|(n, t)| Some((n.clone(), t.clone()?))).collect();
    let gone: Vec<&String> = had.iter().filter(|(n, t)| t.is_none() && !f.contains_key(*n)).map(|x| x.0).collect();
    lay_over(&app, &back)?;
    for n in &gone {
        let _ = fs::remove_file(app.join(n));
    }
    let to = folder(home, &p.id).join("out");
    fs::create_dir_all(&to).map_err(|e| e.to_string())?;
    let make = |more: &[&str], key: &(PathBuf, PathBuf), name: &str| -> Result<PathBuf, String> {
        let mut w = vec!["build", "/app", "--out", "/out"];
        w.extend(more);
        let r = native::android(home, &app, &out, &w, 900, stop)?;
        let apk = take(&out, "app.apk", 1 << 30).filter(|_| r.ok).ok_or_else(|| format!("The app couldn't be put together: {}", clean(&r.words(), 600)))?;
        let at = to.join(name);
        util::write_atomic(&at, &crate::localai_apk::sign_again(&apk, key)?, 0o644).map_err(|e| e.0)?;
        Ok(at)
    };
    let mut made = make(&["--try"], &crate::localai_apk::key(home)?, &format!("{} to try.apk", p.name))?;
    let over = to.join(format!("{}.apk", p.name));
    let _ = fs::remove_file(&over);
    if let Some(k) = package(home, p).and_then(|n| code::key(home, &n)) {
        made = make(&[], &k, &format!("{}.apk", p.name))?;
    }
    // Only now, when it is known to build.
    let root = Code::open(home, p)?.root;
    let theirs = changed_since(home, p, &root, f, &laid(home, &p.id));
    if !theirs.is_empty() {
        let names = theirs.keys().cloned().collect::<Vec<_>>().join(", ");
        let all = f.iter().map(|(n, t)| (n.clone(), theirs.get(n).unwrap_or(t).clone())).collect();
        let n = remember_these(home, p, &all, &format!("With your own changes to {names}"))?;
        aside.push_str(&format!(" While this was being built, {names} changed in the saved code too. This version is there now; yours is kept as undo point {n}, \u{201c}With your own changes\u{201d}."));
    }
    for n in f.keys().filter(|n| !n.starts_with("tests-")) {
        if !had.contains_key(n) {
            had.insert(n.clone(), fs::read_to_string(root.join(n)).ok());
        }
    }
    util::write_atomic(&folder(home, &p.id).join("was.json"), serde_json::to_string(&had).map_err(|e| e.to_string())?.as_bytes(), 0o600).map_err(|e| e.0)?;
    lay_over(&root, &back)?;
    lay_over(&root, f)?;
    for n in had.iter().filter(|(n, t)| t.is_none() && !f.contains_key(*n)).map(|x| x.0) {
        if fs::symlink_metadata(root.join(n)).is_ok_and(|m| m.is_file()) {
            let _ = fs::remove_file(root.join(n));
        }
    }
    // What was taken back is as it was: put back again at the next change, it
    // would go over newer code saved since.
    had.retain(|n, _| f.contains_key(n));
    let note = |name: &str, t: serde_json::Result<String>| util::write_atomic(&folder(home, &p.id).join(name), t.map_err(|e| e.to_string())?.as_bytes(), 0o600).map_err(|e| e.0);
    note("was.json", serde_json::to_string(&had))?;
    note("laid.json", serde_json::to_string(&f.iter().filter(|(n, _)| !n.starts_with("tests-")).collect::<BTreeMap<_, _>>()))?;
    note("seen.json", serde_json::to_string(&code::sums(&root)))?;
    let _ = fs::remove_dir_all(native::work(home, p));
    Ok(made)
}

fn package(home: &Path, p: &Project) -> Option<String> {
    code::phone_apps(home).into_iter().find(|a| a.name == p.from).map(|a| a.package)
}

/// The files as the person may have changed them since, or saved newer ones.
/// A piece that is done but was never put into the code (cut off before the
/// end, or it couldn't be put together) stays: the code hasn't seen it yet.
pub(super) fn refresh(home: &Path, p: &Project, f: &mut Files) -> Result<(), String> {
    let root = Code::open(home, p)?.root;
    let laid = laid(home, &p.id);
    let mut sums = code::sums(&root);
    for (n, t) in f.iter_mut().filter(|(n, _)| !n.starts_with("tests-")) {
        if let Ok(now) = fs::read_to_string(root.join(n)) {
            if laid.get(n).is_some_and(|l| *l != now) {
                *t = now;
            } else if !laid.contains_key(n) {
                // Not in the code yet: what it was begun from counts on.
                if let Some(was) = seen(home, &p.id).and_then(|s| s.get(n).copied()) {
                    sums.insert(n.clone(), was);
                }
            }
        }
    }
    let t = serde_json::to_string(&sums).map_err(|e| e.to_string())?;
    fs::create_dir_all(folder(home, &p.id)).map_err(|e| e.to_string())?;
    util::write_atomic(&folder(home, &p.id).join("seen.json"), t.as_bytes(), 0o600).map_err(|e| e.0)
}

/// The files as they were last put into the saved code.
fn laid(home: &Path, id: &str) -> Files {
    util::read_opt(&folder(home, id).join("laid.json")).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// What is told at the end: where the file goes and what it does there.
pub(super) fn words(p: &Project) -> String {
    let beside = format!("{} to try.apk", p.name);
    if p.made.ends_with(" to try.apk") {
        return format!("\nThe file below installs as a second app beside the {} on your phone, without what you've saved in yours. To make updates that go over yours, add its key in Settings \u{203a} Forge.", p.name);
    }
    format!("\nThe file below goes over the {} on your phone and keeps what you've saved in it. To be careful, install \u{201c}{beside}\u{201d} from the same folder first: that one is a second app beside yours. An update from GitHub later takes this change out again, unless it's made there too.", p.name)
}

/// A new project for an app whose code is here.
pub(super) fn begin(home: &Path, name: &str) -> Option<Project> {
    let from = code::phone_apps(home).into_iter().map(|a| a.name).find(|n| same_name(n, name))?;
    let readme = util::read_opt(&code::dir(home).join(&from).join("README.md")).unwrap_or_default();
    let what: String = readme.lines().map(str::trim).filter(|l| l.len() > 40 && !l.contains("](") && !l.starts_with(['#', '*', '[', '!', '|', '-', '<', '`', '>'])).take(3).collect::<Vec<_>>().join(" ").chars().take(500).collect();
    let mut nice: String = from.replace(['-', '_'], " ");
    if let Some(c) = nice.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    let mut p = Project { id: localai::new_id("app-"), name: nice, kind: Kind::Own, summary: what, from, stage: Stage::Going, reviewed: true, opens: false, created: util::now_unix(), ..Default::default() };
    p.web = Code::open(home, &p).ok()?.web();
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_another_line_takes_is_found() {
        let was = "function press(a, id) {\n  if (/^lz[a-z]+$/.test(a)) { shut(); return fdAct(a, id); }\n  if (/^f/.test(a)) return flowAct(a, id);\n}\nfunction fdAct(a, id) {\n  if (a === 'lzhad') had(id);\n}\nfunction flowAct(a, id) {\n  if (a === 'fopen') open(id);\n}\n";
        let with = |f: &str, name: &str| format!("{}h = '<button data-act=\"{name}\">Copy</button>';\n", was.replace(f, &format!("{f}\n  if (a === '{name}') copy();")));
        let (fd, flow) = ("function fdAct(a, id) {", "function flowAct(a, id) {");
        let said = caught(was, &with(flow, "lzcopy"));
        assert!(said.len() == 1 && said[0].contains("line 2 takes") && said[0].contains("before flowAct") && said[0].contains("call the press \"fcopy\""), "{said:?}");
        assert!(caught(was, &with(fd, "lzcopy")).is_empty() && caught(was, &with(flow, "fcopy")).is_empty() && caught(was, &with(flow, "lz2")).is_empty());
        assert!(caught(was, was).is_empty());
        let (now, test) = (with(flow, "fcopy"), "A.click('fcopy'); ");
        assert!(not_pressed(was, &now, "t.includes('copy')")[0].contains("click('fcopy')") && not_pressed(was, &now, test).is_empty() && not_pressed(was, was, "").is_empty());
    }

    fn rig(tag: &str) -> (PathBuf, Project) {
        let h = std::env::temp_dir().join(format!("forge-own-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        let d = code::dir(&h).join("vitals");
        for (n, t) in [("AndroidManifest.xml", "<manifest package=\"com.ev.vitals\"/>".to_string()), ("assets/web/index.html", "<html></html>".into()), ("assets/web/js/app.js", (1..=400).map(|i| if i == 200 { "function sleepCard(day) {\n".to_string() } else { format!("// line {i}\n") }).collect()), ("test/a.test.js", "sleepCard".into()), ("signing-cert.sha256", "x".into()), ("releases/notes.md", "sleepCard".into())] {
            fs::create_dir_all(d.join(n).parent().unwrap()).unwrap();
            fs::write(d.join(n), t).unwrap();
        }
        fs::create_dir_all(code::dir(&h).join(".forge")).unwrap();
        fs::write(code::dir(&h).join(".forge/vitals.json"), "{}").unwrap();
        let p = begin(&h, "Vitals").expect("found");
        (h, p)
    }

    /// With DISCOVERY_PAGE_BROWSER, and for a real app DISCOVERY_TRY_OUT and
    /// DISCOVERY_TRY_OWN: it opens as it is, and not with something broken in it.
    #[test]
    #[ignore = "needs a browser"]
    fn a_page_that_no_longer_opens_is_told() {
        let h = PathBuf::from(std::env::var("DISCOVERY_TRY_OUT").unwrap());
        let p = begin(&h, &std::env::var("DISCOVERY_TRY_OWN").unwrap()).unwrap();
        let c = Code::open(&h, &p).unwrap();
        let t = std::time::Instant::now();
        eprintln!("as it is: {:?} [{:?}]", open_page(&c, &Files::new()), t.elapsed());
        let js = c.names.iter().map(|x| x.0.clone()).filter(|n| n.starts_with("assets/") && n.ends_with("js/app.js")).next().unwrap();
        for bad in ["\nnoSuchThing();\n", "\nfunction (\n", "\ndocument.body.innerHTML = '';\nsetInterval(() => { document.body.innerHTML = ''; }, 10);\n"] {
            let f = Files::from([(js.clone(), c.text(&Files::new(), &js).unwrap() + bad)]);
            let said = open_page(&c, &f).unwrap().unwrap();
            eprintln!("{said:?}");
            assert!(!said.is_empty());
        }
    }

    #[test]
    fn a_page_is_put_together_from_its_files() {
        let (h, p) = rig("page");
        let d = code::dir(&h).join("vitals/assets/web");
        fs::write(d.join("index.html"), "<!doctype html>\n<head><meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'self'\"><link rel=\"stylesheet\" href=\"app.css\"></head>\n<body><script src=\"js/app.js?v=2\"></script><script src=\"js/gone.js\"></script></body>").unwrap();
        fs::write(d.join("app.css"), "b{color:red}").unwrap();
        let c = Code::open(&h, &p).unwrap();
        let f = Files::from([("assets/web/js/app.js".to_string(), "one();\ntwo('</script>');".to_string())]);
        let (html, lines) = page_of_own(&c, &f).unwrap();
        assert!(html.contains("b{color:red}") && !html.contains("script-src 'self'\"") && html.starts_with(&format!("<!DOCTYPE html>{}", crate::localai_make::SEALED)) && html.contains("js/gone.js"), "{html}");
        let at = html.lines().position(|l| l.starts_with("two(")).unwrap();
        assert_eq!(super::super::place(&html, &lines, at).unwrap(), "assets/web/js/app.js, line 2: two('<\\/script>');");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_screen_to_press_on_is_used() {
        let (h, mut p) = rig("press");
        p.web = true;
        let d = code::dir(&h).join("vitals");
        let like = |p: &Project| tests_like(p, &Code::open(&h, p).unwrap());
        assert!(like(&p).contains("with includes()"));
        fs::write(d.join("test/page.fixture.js"), "function el() { return 1; }\n\n/* One running copy.\n   o.clock: { now }. */\nfunction app(state, o) {\n  A.click = function (act, id) { };\n  A.cb = async function (id) { };\n}\nmodule.exports = app;\n").unwrap();
        assert!(like(&p).contains("with includes()"), "nothing shows how it is used");
        fs::write(d.join("test/b.smoke.js"), "const app = require('./page.fixture.js');\nA.click('go');\n").unwrap();
        let t = like(&p);
        assert!(t.contains("click(act, id), cb(id)") && t.contains("One running copy. ") && t.contains("o.clock: { now }.") && t.contains("test/b.smoke.js, to copy") && !t.contains("with includes()"), "{t}");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn the_right_lines_are_found_and_stay_open() {
        let (h, p) = rig("find");
        let c = Code::open(&h, &p).unwrap();
        assert!(c.web() && p.name == "Vitals");
        let f = Files::new();
        let r = c.find(&f, "sleepCard");
        assert!(r.contains("app.js:200") && r.find("app.js") < r.find("a.test.js") && !r.contains("releases"), "{r}");
        // Where a name is made comes first and is opened whole.
        let made = Files::from([("assets/web/js/b.js".to_string(), format!("{}  var KINDS = [\n    1,\n    2\n  ];\n  function b() {{ return KINDS; }}\n", "  function kindsOf() { return KINDS; }\n".repeat(20)))]);
        let r = c.find(&made, "KINDS");
        assert!(r.lines().nth(1).unwrap().contains("b.js:21:"), "{r}");
        let at = c.home_of(&made, "KINDS").unwrap();
        assert_eq!((at.from, at.to), (21, 24));
        assert_eq!(c.home_of(&made, "var KINDS =").unwrap(), at);
        assert!(c.home_of(&made, "kindsOf").is_none() && c.home_of(&made, "the kinds").is_none());
        assert!(defines("  private static void save(String a) {", "save") && defines("const WIDE = 1;", "WIDE") && !defines("  save(a);", "save") && !defines("  return save(a) + {", "save"));
        let d = changes("a\nb\nc\n", "a\nB\nc\nnew\nnew\n");
        assert_eq!(d, "Taken out:\nline 2, after: a\n- b\nPut in:\nline 2, after: a\n+ B\nline 4, after: c\n+ new\n+ new\n");
        // A random test that trips over what was there before isn't about this change.
        let more = Files::from([("assets/web/js/app.js".to_string(), format!("function brandNew() {{\n  save();\n}}\n{}", c.text(&f, "assets/web/js/app.js").unwrap()))]);
        assert!(elsewhere(&c, &more, "Error: x at feel (app.js:203:35)") && !elsewhere(&c, &more, "Error: x at brandNew (app.js:2:3)") && !elsewhere(&c, &more, "3 problems"));
        assert!(c.find(&f, "day sleepcard").contains("all of its words") && c.find(&f, "zebra").contains("nowhere"));
        assert_eq!(c.find(&f, "sleepCard in app.js to find the card for sleep"), c.find(&f, "sleepCard"));
        assert_eq!(c.find(&f, "zebraCard or sleepCard as a possible name"), c.find(&f, "sleepCard"));
        assert!(c.find(&f, "sleepPage").contains("sleepCard "), "{}", c.find(&f, "sleepPage"));
        assert_eq!(meant("foodday in app.js to find where foodday"), ["foodday"]);
        let mut s = Vec::new();
        add(&mut s, &c, &f, Spot { file: "assets/web/js/app.js".into(), from: 200, to: 200 }).unwrap();
        add(&mut s, &c, &f, Spot { file: "assets/web/js/app.js".into(), from: 225, to: 260 }).unwrap();
        assert!(s.len() == 1 && (s[0].from, s[0].to) == (188, 260), "{s:?}");
        assert!(add(&mut s, &c, &f, Spot { file: "../x.js".into(), from: 1, to: 2 }).is_err());
        let shown = c.shown(&f, &s, 4000);
        assert!(shown.contains("lines 188 to 260 of 400") && shown.contains("function sleepCard"));
        // A long stretch stays in parts, and what has no room is named.
        let mut far = vec![Spot { file: "assets/web/js/app.js".into(), from: 100, to: 290 }];
        add(&mut far, &c, &f, Spot { file: "assets/web/js/app.js".into(), from: 250, to: 400 }).unwrap();
        assert_eq!(far.iter().map(|s| (s.from, s.to)).collect::<Vec<_>>(), [(100, 249), (250, 400)]);
        let few = c.shown(&f, &far, 900);
        assert!(few.contains("lines 250 to 400") && few.contains("Read before, closed to make room: assets/web/js/app.js 100-249: sleepCard (200)"), "{few}");
        assert_eq!((makes("  private static void save(String a) {"), makes("  async function b() {"), makes("  save(a);")), (Some("save"), Some("b"), None));
        // Five lines more above it: the open part moves with them.
        let was = c.text(&f, "assets/web/js/app.js").unwrap();
        let now = was.replacen("// line 10\n", &"new\n".repeat(6), 1);
        moved(&mut s, "assets/web/js/app.js", &was, &now);
        assert_eq!((s[0].from, s[0].to), (193, 265));
        // A change inside grows it.
        let more = now.replacen("function sleepCard(day) {\n", "function sleepCard(day) {\n  a();\n  b();\n", 1);
        moved(&mut s, "assets/web/js/app.js", &now, &more);
        assert_eq!((s[0].from, s[0].to), (193, 267));
        assert_eq!(wants_to_see("### LOOK\nassets/web/js/app.js 10-60\n- Water\n### EDIT: x.js\n"), ["assets/web/js/app.js 10-60", "Water"]);
        assert_eq!(wants_to_see("LOOK\n\nI need to see a few more sections before writing the edit:\n1. `assets/a.js` \u{2014} the `viewHealth` return line (around 4250) there\nPlease provide:\n- `assets/a.js 4240-4270` (viewHealth return)\n- `assets/a.js:10-20`\n- `assets/a.js` lines 3350\u{2013}3485 (helpers: spanDays)"), ["assets/a.js 4240-4270", "assets/a.js 10-20", "assets/a.js 3350-3485"]);
        assert_eq!(wants_to_see("**LOOK**\nI want to see how `viewHealth` ends in assets/a.js"), ["viewHealth"]);
        assert!(wants_to_see("### EDIT: a.js\nLook at a.js 10-20").is_empty());
        let said = c.look(&f, &mut s, &["assets/web/js/app.js 10-60".into(), "sleepCard".into()]);
        assert!(s.len() == 2 && said.contains("open at line 10") && said.contains("app.js:200"), "{said}");
        let _ = fs::remove_dir_all(h);
    }

    #[test]
    fn only_code_is_written_and_only_new_failures_count() {
        assert!(may_write("assets/web/js/app.js") && may_write("src/com/ev/x/A.java") && may_write("res/values/strings.xml"));
        for n in ["build.sh", ".github/workflows/x.js", "../a.js", "/etc/a.js", "releases/a.md", "signing-cert.sha256", "assets/a.png", "test/../../a.js", "app.properties"] {
            assert!(!may_write(n), "{n}");
        }
        let g = gist("/app/test/forge-01.test.js:9\nassert.ok(/tstat/.test(src), 'reads steps');\n^\n\nAssertionError [ERR_ASSERTION]: reads steps\n    at Object.<anonymous> (/app/test/forge-01.test.js:9:8)\n    at Module._compile (node:internal/modules/cjs/loader:1941:14) {\n  generatedMessage: false,\n  diff: 'simple'\n}\n\nNode.js v22");
        assert!(g.contains("]: reads steps") && g.contains("test/forge-01.test.js:9:8") && !g.contains("generatedMessage"), "{g}");
        let v = failing("test/a.test.js failed:\nAssertionError: 1\n  at x\ntest/BTest.java failed:\nboom\n5 of 7 tests passed\nx");
        assert!(v.len() == 2 && v[0].0 == "test/a.test.js" && v[0].1.contains("AssertionError") && v[1].1 == "boom\n");
    }

    #[test]
    fn links_in_the_saved_code_are_not_written_through() {
        let (h, p) = rig("links");
        let root = Code::open(&h, &p).unwrap().root;
        let out = h.join("outside.js");
        fs::write(&out, "mine").unwrap();
        std::os::unix::fs::symlink(&out, root.join("assets/web/js/link.js")).unwrap();
        assert!(lay_over(&root, &Files::from([("assets/web/js/link.js".to_string(), "x".to_string())])).is_err());
        assert_eq!(fs::read_to_string(&out).unwrap(), "mine");
        let (app, _) = lay_out(&h, &p, &Files::from([("assets/web/js/app.js".to_string(), "new".to_string())])).unwrap();
        assert!(!app.join("assets/web/js/link.js").exists() && !app.join("releases").exists());
        assert_eq!(fs::read_to_string(app.join("assets/web/js/app.js")).unwrap(), "new");
        assert!(fs::read_to_string(root.join("assets/web/js/app.js")).unwrap().contains("sleepCard"));
        let _ = fs::remove_dir_all(h);
    }

    /// A kit that makes the same file of every app.
    fn fake(tag: &str) -> (PathBuf, Project, PathBuf) {
        let (h, mut p) = rig(tag);
        let apk = crate::localai_apk::make(&h, &h.join("t.apk"), "<!doctype html><title>T</title>hi").unwrap();
        fs::write(h.join("fake.apk"), apk).unwrap();
        p.pieces.push(Piece { n: 1, title: "x".into(), state: State::Done, change: 1, ..Default::default() });
        let root = Code::open(&h, &p).unwrap().root;
        (h, p, root)
    }
    const A: &str = "assets/web/js/app.js";
    const B: &str = "assets/web/js/b.js";

    #[test]
    fn what_was_taken_back_never_goes_over_newer_code() {
        let (h, mut p, root) = fake("zz1");
        fs::write(root.join(A), "v1").unwrap();
        keep(&h, &mut p, Some(&Files::new())).unwrap();
        remember(&h, &p, "before").unwrap();
        p.asks.push("a".into());
        keep(&h, &mut p, Some(&Files::from([(A.to_string(), "forge".to_string())]))).unwrap();
        hand_over(&h, &mut p).unwrap();
        assert_eq!(fs::read_to_string(root.join(A)).unwrap(), "forge");
        let (mut p, _) = go_back(&h, &p, None).unwrap();
        p.pieces[0].state = State::Done;
        hand_over(&h, &mut p).unwrap();
        assert_eq!(fs::read_to_string(root.join(A)).unwrap(), "v1");
        // Newer code from GitHub is saved, then another file is changed.
        fs::write(root.join(A), "v2 from GitHub").unwrap();
        keep(&h, &mut p, Some(&Files::from([(B.to_string(), "new".to_string())]))).unwrap();
        hand_over(&h, &mut p).unwrap();
        assert_eq!(fs::read_to_string(root.join(A)).unwrap(), "v2 from GitHub");
    }

    #[test]
    fn a_change_made_by_hand_can_be_gone_back_to() {
        let (h, mut p, root) = fake("zz2");
        fs::write(root.join(A), "v1").unwrap();
        keep(&h, &mut p, Some(&Files::new())).unwrap();
        remember(&h, &p, "before").unwrap();
        p.asks.push("a".into());
        keep(&h, &mut p, Some(&Files::from([(A.to_string(), "forge".to_string())]))).unwrap();
        hand_over(&h, &mut p).unwrap();
        fs::write(root.join(A), "forge, and by hand").unwrap();
        let (mut p, _) = go_back(&h, &p, None).unwrap();
        p.pieces[0].state = State::Done;
        hand_over(&h, &mut p).unwrap();
        let kept = points(&h, &p.id).iter().any(|x| at_point(&h, &p.id, x.n).unwrap().1.values().any(|t| t.contains("by hand")));
        assert!(kept, "the edit made by hand is in no undo point");
    }

    #[test]
    fn what_was_changed_while_it_was_built_is_kept() {
        let (h, mut p, root) = fake("zz4");
        fs::write(root.join(A), "v1").unwrap();
        let mut f = Files::new();
        refresh(&h, &p, &mut f).unwrap();
        // Hours later; meanwhile the person saved newer code from GitHub.
        fs::write(root.join(A), "v2 from GitHub").unwrap();
        keep(&h, &mut p, Some(&Files::from([(A.to_string(), "v1 and forge".to_string())]))).unwrap();
        hand_over(&h, &mut p).unwrap();
        assert_eq!(fs::read_to_string(root.join(A)).unwrap(), "v1 and forge");
        let kept = points(&h, &p.id).iter().any(|x| at_point(&h, &p.id, x.n).unwrap().1[A] == "v2 from GitHub");
        assert!(kept && p.aside.contains(A), "{:?}", p.aside);
        // Nothing changed since: nothing is said.
        refresh(&h, &p, &mut files(&h, &p.id)).unwrap();
        keep(&h, &mut p, Some(&Files::from([(A.to_string(), "v3".to_string())]))).unwrap();
        p.aside.clear();
        hand_over(&h, &mut p).unwrap();
        assert!(p.aside.is_empty() && points(&h, &p.id).len() == 1);
    }

    #[test]
    fn a_piece_done_before_a_power_cut_stays() {
        let (h, mut p, root) = fake("zz3");
        fs::write(root.join(A), "v1").unwrap();
        // Piece 1 is done and kept; the computer went off during piece 2.
        keep(&h, &mut p, Some(&Files::from([(A.to_string(), "piece 1".to_string())]))).unwrap();
        // "Now change ..." reads the files again.
        let mut f = files(&h, &p.id);
        refresh(&h, &p, &mut f).unwrap();
        assert_eq!(f[A], "piece 1");
    }
}
