//! Making things (build 5.137): web pages, infographics, documents, slide
//! decks and spreadsheets, all on this computer. The model writes one text
//! (a page, or Markdown) and this turns it into the file asked for, looks it
//! over the way a person would, and hands back what's wrong so the model can
//! put it right before the person sees it.
//!
//! What the model wrote is kept beside a file that can't be read back (a
//! deck, a picture, a PDF), so "make slide 3 shorter" changes a few words
//! instead of writing the whole thing again.

use crate::localai::{self, Chat};
use crate::localai_apk as apk;
use crate::localai_doc as doc;
use crate::localai_page as page;
use crate::localai_poster as poster;
use crate::localai_slides as slides;
use crate::localai_tools::{safe_name, unique, Ctx};
use crate::util;
use std::fs;
use std::path::{Path, PathBuf};

/// A file that was made, and what to say about it to the model.
#[derive(Debug, Clone, Default)]
pub struct Made {
    pub path: PathBuf,
    /// The file it took the place of, when that had another name.
    pub instead_of: Option<PathBuf>,
    /// What the model must know to tell the person the truth.
    pub note: Option<String>,
    /// After a change: the lines that are new, for the model to see.
    pub now: String,
    /// What's wrong with it, for the model to put right.
    pub problems: Vec<String>,
    /// A small picture of how it looks (a PNG), for a model that sees.
    pub look: Option<PathBuf>,
}

/// After this many tries at one file, what's still wrong is told, not fixed.
const TRIES: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Page,
    Infographic,
    Slides,
    Document,
    Android,
}

const PAGE: &str = "Call save_file with a name ending in .html and the whole page as its content, one self-contained file: all CSS and JavaScript inside, nothing from the internet (no CDN, web fonts or linked pictures; draw with inline SVG or CSS). Finish every feature: no placeholders, no buttons that do nothing. It must fit a 390-pixel phone and a wide screen, keep what the person enters in localStorage, work with the keyboard and be easy to read. Pick a look that suits the subject: two or three colors, one clear focus, generous space, system fonts. Avoid purple gradients, emoji as icons and rows of identical cards.";
const DOCUMENT: &str = "Call save_file with a name ending in .docx (or .pdf) and the whole text as its content, in Markdown: one `# Title`, `## Sections`, lists, `| tables |`, `> quotes`, `![what it shows](picture.png)` for a picture made in this chat, and \\pagebreak on its own line for a new page. Say the point first and everything once: no opening about what follows, no end that repeats it. Things of a kind go in one list or table, a line each. Write the whole text, ready to use: no [placeholders] unless a fact is really missing, and then name them in your answer. Quotes, sources and figures only from the person or what you know for certain: never make one up.";

/// A page that works something out, quiet and whole: a small model follows an
/// example where it reads past the rules (docs/QUIET-SCREENS.md).
const WORKS_OUT: &str = r#" If it works something out, build it like this one, with its own title, names, sums and two colors, and the boxes it needs:
<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Fuel cost</title><style>
:root{color-scheme:light dark;--accent:light-dark(#23695a,#8fd8c3);--line:light-dark(#0002,#fff3);--fill:light-dark(#0000000d,#ffffff14)}
body{font:17px/1.5 system-ui;max-width:420px;margin:0 auto;padding:28px 20px}
h1{font-size:20px;margin:0}
output{display:block;font-size:54px;font-weight:300;color:var(--accent);margin:4px 0 16px}
label,summary{display:flex;justify-content:space-between;align-items:center;min-height:56px;border-top:1px solid var(--line)}
summary{cursor:pointer}summary::after{content:"\203a"}
input{font:inherit;width:6em;padding:8px 10px;text-align:right;border:0;border-radius:8px;background:var(--fill);color:inherit}
</style></head><body><h1>Fuel cost</h1><output id="out"></output>
<form id="f"><label>Miles <input name="miles" type="number" min="0" step="any" value="120"></label>
<details><summary>More details</summary><label>Miles per gallon <input name="mpg" type="number" min="1" step="any" value="30"></label><label>Price per gallon <input name="price" type="number" min="0" step="any" value="3.50"></label></details></form>
<script>
const f = document.getElementById('f'), out = document.getElementById('out'), kept = JSON.parse(localStorage.getItem('fuel') || '{}');
for (const k in kept) if (f.elements[k]) f.elements[k].value = kept[k];
function draw() {
  const v = {}; for (const e of f.elements) if (e.name) v[e.name] = Number(e.value) || 0;
  out.textContent = v.mpg ? '$' + (v.miles / v.mpg * v.price).toFixed(2) : '\u2013';
  localStorage.setItem('fuel', JSON.stringify(v));
}
f.addEventListener('input', draw); f.addEventListener('submit', e => e.preventDefault()); draw();
</script></body></html>
"#;

/// "Work out how much paint I need", "a tip calculator".
fn works_out(text: &str) -> bool {
    let t = text.to_lowercase();
    ["work out", "works out", "calculat", "convert", "figure out how", "how much", "how many"].iter().any(|w| t.contains(w))
}

/// What the person's message asks to have made, if anything.
pub fn asked_for(text: &str) -> Option<Kind> {
    let t = format!(" {} ", text.to_lowercase().replace(['.', ',', '?', '!', '\n', '"'], " "));
    let has = |w: &[&str]| w.iter().any(|w| t.contains(w));
    if has(&["android", " apk", "app for my phone", "app on my phone", "phone app", "mobile app"]) {
        Some(Kind::Android)
    } else if has(&["infographic", "info graphic", " poster", " flyer", " flier", "one-pager", "one pager"]) {
        Some(Kind::Infographic)
    } else if has(&["slide", "powerpoint", "pptx", " deck", "presentation"]) && !has(&["html presentation", "presentation as html", ".html"]) {
        Some(Kind::Slides)
    } else if has(&["html", "web page", "webpage", "website", "web site", "landing page", "web app", " an app", " app that", " app for", "small app", "little app", "calculator", " tracker", " a game", "dashboard", "converter"]) || has(&[" a page to ", " a page that ", " a page where ", " a page for ", " a page with ", " a small page", " a little page", " a simple page"]) && !has(&[" write", " document", " pdf", " word "]) {
        Some(Kind::Page)
    } else if has(&["word document", "word doc", "word letter", "word file", "docx", " a document", "page document", "short document", "page letter", "page report", "page guide", "page summary", "page handout", " a handout", "a letter", " letter to ", "cover letter", "resume", " a report", "handbook", "a memo", "as a pdf", "a pdf", " flyer", "checklist i can print"]) {
        Some(Kind::Document)
    } else {
        None
    }
}

fn kind_of(file: &str) -> Option<Kind> {
    Some(match ext_of(file).as_str() {
        "html" | "htm" => Kind::Page,
        "png" => Kind::Infographic,
        "pptx" => Kind::Slides,
        "apk" => Kind::Android,
        "docx" | "odt" | "pdf" => Kind::Document,
        _ => return None,
    })
}

/// "**Slide 2: When we meet**" and what is on it, as a deck: `# When we
/// meet` with --- before it. The offer to save it at the end goes.
fn spoken_slides(text: &str) -> Option<String> {
    let title = |l: &str| -> Option<String> {
        let l = l.trim().trim_matches(|c| c == '#' || c == '*' || c == ' ');
        let rest = l.get(..6).filter(|s| s.eq_ignore_ascii_case("slide ")).map(|_| &l[6..])?;
        let n = rest.chars().take_while(char::is_ascii_digit).count();
        let t = rest.get(n..)?.trim_start_matches([':', '.', '-', '\u{2013}', '\u{2014}', ' ', '*']).trim();
        (n > 0 && !t.is_empty()).then(|| t.to_string())
    };
    if text.lines().filter(|l| title(l).is_some()).count() < 3 || text.lines().any(|l| l.trim_start().starts_with("# ")) {
        return None;
    }
    let mut out = String::new();
    let mut any = false;
    for l in text.trim().lines().filter(|l| l.trim() != "---") {
        if let Some(t) = title(l) {
            out.push_str(&if any { format!("\n---\n\n# {t}\n") } else { format!("# {t}\n") });
            any = true;
        } else {
            out.push_str(l.trim_end());
            out.push('\n');
        }
    }
    let out = out.trim_end();
    Some(match out.rsplit_once("\n\n") {
        Some((a, last)) if last.ends_with('?') && !last.contains('\n') => a.trim_end().to_string(),
        _ => out.to_string(),
    })
}

#[test]
fn slides_told_in_words_become_a_deck() {
    let chat = Chat { msgs: vec![localai::Msg::ask("Make a three-slide deck about our book club.")], ..Default::default() };
    let told = "Here it is:\n\n**Slide 1: Welcome**  \n- Led by Priya  \n\n**Slide 2: When we meet**\n- First Tuesday\n\n### Slide 3 - The book\n- Middlemarch\n\nWould you like me to save this as a `.pptx` file?";
    let (before, name, body, after) = written_out(&chat, told).unwrap();
    assert_eq!((before.as_str(), name.as_str(), after.as_str()), ("Here it is:", "welcome.pptx", ""));
    let d = slides::read(&body);
    assert!(d.slides.len() == 3 && body.contains("# The book\n- Middlemarch") && !body.contains("Would you"), "{body}");
    assert!(spoken_slides("Slide 2 is too full.").is_none());
}

/// A file written into the answer instead of saved, as small models do: what
/// came before it, its name, the file itself, and what came after.
pub fn written_out(chat: &Chat, text: &str) -> Option<(String, String, String, String)> {
    if let Some(w) = their_table(chat, text) {
        return Some(w);
    }
    let asked = chat.msgs.iter().rev().find(|m| m.user)?.text.to_lowercase();
    let k = asked_for(&asked)?;
    let named = |w: &[&str]| w.iter().any(|w| asked.contains(w));
    // "Turn these notes into a proper one-page Word document", not "what
    // does the Word document say".
    let ws: Vec<&str> = asked.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let to_be = |kind: &dyn Fn(usize) -> bool| (0..ws.len()).any(|i| {
        kind(i) && ws[i.saturating_sub(6)..i].iter().rposition(|w| ["as", "into", "make", "create", "write", "give", "build", "prepare"].contains(w)).is_some_and(|k| {
            !ws[i.saturating_sub(6) + k..i].iter().any(|w| ["this", "the", "my", "attached", "from", "of", "about", "that"].contains(w))
        })
    });
    let as_pdf = to_be(&|i| ws[i] == "pdf");
    let as_file = as_pdf || to_be(&|i| ws[i] == "docx" || ws[i] == "word" && ws.get(i + 1).is_some_and(|w| ["doc", "document", "file", "letter"].contains(w)));
    let spoken = Some(text).filter(|_| k == Kind::Slides).and_then(spoken_slides);
    let text = spoken.as_deref().unwrap_or(text);
    let low = text.to_ascii_lowercase();
    let (from, to) = match k {
        Kind::Infographic if !low.contains("<html") => {
            let from = if text.starts_with("# ") { 0 } else { text.find("\n# ")? + 1 };
            if !poster::is_one(&text[from..]) {
                return None;
            }
            (from, text.len())
        }
        Kind::Page | Kind::Infographic | Kind::Android => {
            let from = low.find("<!doctype html").or_else(|| low.find("<html"))?;
            (from, low.rfind("</html>").filter(|e| *e > from)? + 7)
        }
        Kind::Slides => {
            let mut at = 0;
            let from = text.split_inclusive('\n').find_map(|l| {
                let here = at;
                at += l.len();
                let t = l.trim().to_lowercase();
                (t.starts_with("# ") || t.starts_with("style:")).then_some(here)
            })?;
            let count = |f: &dyn Fn(&str) -> bool| text[from..].lines().filter(|l| f(l.trim())).count();
            if count(&|l| l == "---") < 2 || count(&|l| l.starts_with("# ") || l.starts_with("## ") || l.starts_with("### ")) < 3 {
                return None;
            }
            (from, text.len())
        }
        Kind::Document => {
            let from = if text.starts_with("# ") { 0 } else { text.find("\n# ")? + 1 };
            // A short list is a document too when they said it is to be one;
            // "summarize this Word document" asks for none.
            if text.len() - from < if as_file { 60 } else { 600 } || !as_file && named(&["this word", "the word doc", "my word doc", "attached word", "this pdf", "the pdf", "my pdf", "attached pdf", "this docx", "the docx"]) {
                return None;
            }
            // "Save it whenever you like!" isn't part of it.
            let end = text.trim_end().rfind("\n\n").filter(|i| *i > from && text.len() - i < 400 && {
                let last = text[*i..].trim().to_lowercase();
                !last.starts_with(['#', '-', '*', '|', '>', '1']) && ["save it", "save this", "would you like", "let me know", "want me to", "if you'd like", "feel free to"].iter().any(|w| last.contains(w))
            });
            (from, end.unwrap_or(text.len()))
        }
    };
    let (mut before, mut body, mut after) = (text[..from].trim_end(), text[from..to].trim(), text[to..].trim());
    // The fence round it goes too.
    let (b, last) = before.rsplit_once('\n').unwrap_or(("", before));
    if last.trim_start().starts_with("```") {
        before = b.trim_end();
        match after.strip_prefix("```") {
            Some(a) => after = a.trim(),
            None => body = body.strip_suffix("```").unwrap_or(body).trim_end(),
        }
    }
    let ext = match k {
        Kind::Page => "html",
        Kind::Infographic => "png",
        Kind::Slides => "pptx",
        Kind::Document if as_pdf => "pdf",
        Kind::Document => "docx",
        Kind::Android => "apk",
    };
    // The offer to save it goes: it is saved.
    if k == Kind::Document {
        after = "";
    }
    let title = if !is_page(body) {
        body.lines().find_map(|l| l.trim().strip_prefix("# ")).unwrap_or_default().to_string()
    } else {
        let l = body.to_ascii_lowercase();
        l.find("<title>").and_then(|i| l[i..].find("</title").map(|e| body[i + 7..i + e].to_string())).unwrap_or_default()
    };
    let name: Vec<String> = title.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).take(5).map(str::to_lowercase).collect();
    let name = if name.is_empty() { "file".to_string() } else { name.join("-") };
    Some((before.to_string(), format!("{name}.{ext}"), body.to_string(), after.to_string()))
}

/// "Sort my reading list and give me the file back", "add a column": the
/// table they dropped in, changed, written into the answer and not saved.
fn their_table(chat: &Chat, text: &str) -> Option<(String, String, String, String)> {
    let m = chat.msgs.iter().rev().find(|m| m.user)?;
    let q = m.text.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    let [a] = &m.attachments.iter().filter(|a| crate::localai_read::is_table(&a.name)).collect::<Vec<_>>()[..] else { return None };
    let back = has(&["file back", "list back", "sheet back", "as a file", "save it", "save the", "new file", "updated file", "corrected file"]);
    let change = ["sort ", "add a column", "add a row", "add another column", "add a total", "clean up", "remove the", "take out the", "fix the"].iter().any(|w| q.trim_start().strip_prefix("please ").unwrap_or(q.trim_start()).starts_with(w));
    if !back && (!change || q.trim_end().ends_with('?')) || has(&["in the chat", "just show", "only show", "just tell"]) {
        return None;
    }
    // The table: a fenced block, or lines that start with a bar.
    let (from, to, body) = if let Some(i) = text.find("```csv") {
        let b = i + text[i..].find('\n')? + 1;
        let e = b + text[b..].find("```")?;
        (i, e + 3, text[b..e].trim().to_string())
    } else {
        let i = if text.starts_with('|') { 0 } else { text.find("\n|")? + 1 };
        let e = i + text[i..].split_inclusive('\n').take_while(|l| l.trim_start().starts_with('|')).map(str::len).sum::<usize>();
        // Two tables: not plain which one it is.
        if text[e..].contains("\n|") {
            return None;
        }
        (i, e, text[i..e].trim().to_string())
    };
    // It is theirs, and all of it: most of its headings, and every row that
    // the answer doesn't say it left out.
    let cells = |l: &str| l.trim().trim_matches('|').split(['|', ',', ';', '\t']).map(|c| c.trim().trim_matches(['"', '*']).to_lowercase()).filter(|c| !c.is_empty()).collect::<Vec<_>>();
    let old = fs::read_to_string(&a.path).ok().filter(|t| t.len() < 200_000);
    let head = cells(body.lines().next()?);
    let count = body.lines().filter(|l| !l.trim().is_empty() && !l.chars().all(|c| "|-: ".contains(c))).count();
    if count < 3 || body.contains("...") || body.contains('\u{2026}') {
        return None;
    }
    if let Some(o) = old {
        let was = cells(o.lines().next()?);
        let rows = o.lines().filter(|l| !l.trim().is_empty()).count();
        let fewer = has(&["remove", "take out", "clean", "duplicate", "double", "delete", "only the"]);
        if was.iter().filter(|w| head.contains(w)).count() * 2 < was.len() || !fewer && count < rows {
            return None;
        }
    }
    let stem = Path::new(&a.name).file_stem()?.to_string_lossy().into_owned();
    let name = next_version(&format!("{stem}.{}", if matches!(ext_of(&a.name).as_str(), "csv" | "tsv") { "csv" } else { "xlsx" }));
    Some((text[..from].trim_end().to_string(), name, body, text[to..].trim().to_string()))
}

/// How to make what the last message asks for (or to change what was made
/// before), to go with the instructions. Nothing for any other chat.
pub fn guide(chat: &Chat) -> Option<String> {
    let last = chat.msgs.iter().rev().find(|m| m.user)?;
    if crate::localai_book::wanted(chat) {
        return Some(crate::localai_book::HOW.into());
    }
    let before = || chat.msgs.iter().rev().flat_map(|m| m.files.iter().rev()).find_map(|f| kind_of(f).filter(|k| *k != Kind::Infographic || source_file(Path::new(f)).exists()));
    let k = asked_for(&last.text).or_else(before)?;
    let how = match k {
        Kind::Page => PAGE,
        Kind::Infographic => poster::HOW,
        Kind::Slides => slides::HOW,
        Kind::Document => DOCUMENT,
        Kind::Android => apk::HOW,
    };
    let what = match k {
        Kind::Page => "a web page or small app",
        Kind::Infographic => "an infographic",
        Kind::Slides => "a slide deck",
        Kind::Document => "a document",
        Kind::Android => "an Android app",
    };
    let calm = if matches!(k, Kind::Page | Kind::Android) { format!(" If it is something to use, not something to read: {} What it works out stands large on one line and changes while they type, without a button for it; a box starts with its usual value; a label is a name and its unit. No emoji.", page::CALM) } else { String::new() };
    let like = if k == Kind::Page && asked_for(&last.text).is_some() && works_out(&last.text) { WORKS_OUT } else { "" };
    Some(format!("\n\nIf this asks for {what}: {how}{calm}{like} The content goes in save_file only, never in your answer: written there, the person gets no file. Once it's saved, answer in a sentence or two. To change a file you made, use edit_file with small find-and-replace changes instead of writing it all again."))
}

fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default()
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Where what the model wrote is kept, beside the file it became.
fn source_file(made: &Path) -> PathBuf {
    made.with_file_name(".written").join(format!("{}.txt", name_of(made)))
}

/// What a made file was written as: its own text, or what was kept beside it.
pub fn written(made: &Path) -> Option<PathBuf> {
    let s = source_file(made);
    if s.is_file() {
        return Some(s);
    }
    let binary = matches!(ext_of(&name_of(made)).as_str(), "pptx" | "docx" | "odt" | "pdf" | "xlsx" | "ods" | "png" | "jpg" | "jpeg" | "webp" | "apk" | "zip");
    (!binary && made.is_file()).then(|| made.to_path_buf())
}

/// "page.html" → "page-v2.html" → "page-v3.html".
fn next_version(name: &str) -> String {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "txt"));
    let cut = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    match cut.strip_suffix("-v").and_then(|s| stem[cut.len()..].parse::<u32>().ok().map(|n| (s, n))) {
        Some((s, n)) => format!("{s}-v{}.{ext}", n.saturating_add(1)),
        None => format!("{stem}-v2.{ext}"),
    }
}

/// The version of this file that this answer made last, if it made one.
fn version_of<'a>(from: &Path, made: impl Iterator<Item = &'a Path>) -> Option<PathBuf> {
    let parts = |p: &Path| {
        let n = name_of(p);
        let (stem, ext) = n.rsplit_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((n, String::new()));
        let cut = stem.trim_end_matches(|c: char| c.is_ascii_digit());
        match cut.strip_suffix("-v").and_then(|s| Some((s.to_string(), stem[cut.len()..].parse::<u32>().ok()?))) {
            Some((s, v)) => (s, ext, v),
            None => (stem, ext, 1),
        }
    };
    let (stem, ext, v) = parts(from);
    let made: Vec<&Path> = made.collect();
    if made.contains(&from) {
        return None;
    }
    made.into_iter().filter(|p| { let (s, e, w) = parts(p); s == stem && e == ext && w > v }).max_by_key(|p| parts(p).2).map(Path::to_path_buf)
}

#[test]
fn the_next_change_goes_on_from_the_last_one() {
    let p = |n: &str| PathBuf::from("/made").join(n);
    let of = |from: &str, made: &[&str]| { let m: Vec<PathBuf> = made.iter().map(|n| p(n)).collect(); version_of(&p(from), m.iter().map(PathBuf::as_path)) };
    assert_eq!(of("plan.pptx", &["plan-v2.pptx"]), Some(p("plan-v2.pptx")));
    assert_eq!(of("plan-v2.pptx", &["plan-v3.pptx", "plan-v4.pptx", "plan-v4.pdf"]), Some(p("plan-v4.pptx")));
    assert_eq!(of("plan.pptx", &["plan.pptx", "plan-v2.pptx"]), None);
    assert_eq!(of("plan-v3.pptx", &["plan-v2.pptx", "other-v4.pptx"]), None);
}

/// Every file of this chat the model may read back or change, newest first:
/// what it made (this answer's too), then what the person dropped in.
fn files(ctx: &Ctx) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ctx.trail.borrow().made.iter().rev().map(|m| m.0.clone()).collect();
    v.extend(ctx.chat.msgs.iter().rev().flat_map(|m| m.files.iter().rev()).map(PathBuf::from));
    v.extend(ctx.chat.msgs.iter().rev().flat_map(|m| m.attachments.iter().filter(|a| !a.image)).map(|a| PathBuf::from(&a.path)));
    v.retain(|p| written(p).is_some());
    v
}

/// Is there anything here to change?
pub fn any_to_change(ctx: &Ctx) -> bool {
    !files(ctx).is_empty()
}

/// A file by the name the model uses for it ("" = the newest).
fn find(ctx: &Ctx, name: &str) -> Result<PathBuf, String> {
    let all = files(ctx);
    let want = name.rsplit('/').next().unwrap_or("").trim().to_lowercase();
    let same = |p: &&PathBuf| name_of(p).to_lowercase() == want;
    let hit = if want.is_empty() { all.first() } else { all.iter().find(same) };
    hit.cloned().ok_or_else(|| {
        let names: Vec<String> = all.iter().take(8).map(|p| name_of(p)).collect();
        if names.is_empty() { "There's no file in this chat to change yet: make it with save_file.".into() } else { format!("There's no file called {name} in this chat. There is: {}.", names.join(", ")) }
    })
}

/// A picture of this chat by its name, for a deck or a document.
fn picture_in<'a>(ctx: &'a Ctx) -> impl Fn(&str) -> Option<PathBuf> + 'a {
    move |name: &str| {
        let want = name.rsplit('/').next().unwrap_or("").to_lowercase();
        let made = ctx.trail.borrow().made.iter().map(|m| m.0.clone()).collect::<Vec<_>>();
        let from_chat = ctx.chat.msgs.iter().flat_map(|m| m.files.iter().cloned().chain(m.attachments.iter().map(|a| a.path.clone()))).map(PathBuf::from);
        let all: Vec<PathBuf> = made.into_iter().chain(from_chat).filter(|p| localai::is_image(p) && p.is_file()).collect();
        // Models don't always know the picture's real name: one picture is that one.
        all.iter().rev().find(|p| name_of(p).to_lowercase() == want).or(if all.len() == 1 { all.first() } else { None }).cloned()
    }
}

const ICS: &str = "BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:What it is\nDTSTART:20270119T153000\nDTEND:20270119T163000\nLOCATION:Where\nEND:VEVENT\nEND:VCALENDAR";

/// A calendar file as calendars take it: the lines they insist on are put in
/// where the model left them out. Err: what is missing that only it can know.
fn calendar(text: &str) -> Result<String, String> {
    let wrong = |what: &str| Err(format!("{what} Write it like this, one VEVENT for each event:\n{ICS}"));
    // A long line goes on in the next one, which starts with a space.
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines().map(|l| l.trim_end_matches('\r')) {
        match l.strip_prefix([' ', '\t']).filter(|_| lines.last().is_some_and(|p| !p.to_uppercase().starts_with("BEGIN:") && !p.to_uppercase().starts_with("END:"))) {
            // A model indents its lines now and then: those begin with a property's name.
            Some(rest) if !rest.trim_start().split_once([':', ';']).is_some_and(|(k, _)| k.len() > 1 && k.chars().all(|c| c.is_ascii_uppercase() || c == '-')) => lines.last_mut().unwrap().push_str(rest),
            _ if l.trim().is_empty() => {}
            // A space at the end may stand between two words of a folded line.
            _ => lines.push(l.trim_start().to_string()),
        }
    }
    lines.iter_mut().for_each(|l| l.truncate(l.trim_end().len()));
    let key = |l: &str| l.split([':', ';']).next().unwrap_or("").to_uppercase();
    let when = |v: &str| -> bool {
        let v = v.trim_end_matches('Z');
        let (d, t) = v.split_once('T').unwrap_or((v, "000000"));
        let n = |s: &str| s.parse::<u32>().unwrap_or(99);
        d.len() == 8 && t.len() == 6 && d.chars().chain(t.chars()).all(|c| c.is_ascii_digit()) && (1..=12).contains(&n(&d[4..6])) && (1..=31).contains(&n(&d[6..])) && n(&t[..2]) < 24 && n(&t[2..4]) < 60
    };
    let now = crate::util::fmt_time(crate::util::now_unix(), "%Y%m%dT%H%M%SZ", false);
    let mut out = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//DiscoveryOS//Local AI//EN".into()];
    let (mut event, mut events, mut inside): (Vec<String>, usize, bool) = (Vec::new(), 0, false);
    for l in lines {
        let up = l.to_uppercase();
        if up == "BEGIN:VEVENT" {
            (event, inside) = (Vec::new(), true);
        } else if up == "END:VEVENT" && inside {
            inside = false;
            events += 1;
            let value = |k: &str| event.iter().find(|l| key(l) == k).and_then(|l| l.split_once(':')).map(|x| x.1.trim().to_string());
            let Some(from) = value("DTSTART") else { return wrong("An event has no DTSTART.") };
            if !when(&from) { return wrong(&format!("\u{201c}{from}\u{201d} isn't a date and time a calendar can read.")); }
            if let Some(to) = value("DTEND") {
                if !when(&to) { return wrong(&format!("\u{201c}{to}\u{201d} isn't a date and time a calendar can read.")); }
                // By the clocks of two places a flight can land before it left.
                let place = |k: &str| event.iter().find(|l| key(l) == k).map(|l| (l.to_uppercase().split(':').next().unwrap_or("").split_once("TZID=").map(|x| x.1.to_string()), l.ends_with('Z')));
                if to < from && place("DTSTART") == place("DTEND") { return wrong("An event ends before it begins."); }
            }
            if value("SUMMARY").is_none_or(|s| s.is_empty()) { return wrong("An event has no SUMMARY, which is its name."); }
            out.push("BEGIN:VEVENT".into());
            if value("UID").is_none() { out.push(format!("UID:{}@discoveryos", localai::new_id("event-"))); }
            if value("DTSTAMP").is_none() { out.push(format!("DTSTAMP:{now}")); }
            for l in event.drain(..) {
                // A day without a time has to say so.
                let day = matches!(key(&l).as_str(), "DTSTART" | "DTEND") && l.split_once(':').is_some_and(|(k, v)| v.trim().len() == 8 && !k.to_uppercase().contains("VALUE"));
                out.push(if day { l.replacen(':', ";VALUE=DATE:", 1) } else { l });
            }
            out.push("END:VEVENT".into());
        } else if inside {
            event.push(l);
        } else if !matches!(key(&l).as_str(), "VERSION" | "PRODID") && up != "BEGIN:VCALENDAR" && up != "END:VCALENDAR" && l.contains(':') {
            out.push(l);
        }
    }
    if events == 0 || inside { return wrong("There is no whole event in it."); }
    out.push("END:VCALENDAR".into());
    Ok(out.iter().map(|l| format!("{}\r\n", folded(l))).collect())
}

/// A calendar file with its long lines whole, as a model reads and wrote them.
fn unfolded(text: &str) -> String {
    text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "")
}

/// A calendar file that was changed, folded and checked again. One that
/// holds no event we know (a list of tasks) is only folded.
fn calendar_again(before: &str, text: &str) -> Result<String, String> {
    match calendar(text) {
        Err(e) if calendar(before).is_ok() => Err(e),
        Err(_) => Ok(text.lines().map(|l| format!("{}\r\n", folded(l))).collect()),
        ok => ok,
    }
}

/// Lines of at most 75 bytes, as calendars want them.
fn folded(l: &str) -> String {
    let (mut out, mut n) = (String::new(), 0);
    for c in l.chars() {
        if n + c.len_utf8() > 74 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(c);
        n += c.len_utf8();
    }
    out
}

#[test]
fn a_calendar_file_is_one_a_calendar_opens() {
    let s = calendar("BEGIN:VCALENDAR\nBEGIN:VEVENT\nSUMMARY:Vet\nDTSTART:20270119T153000\nDTEND:20270119T163000\nEND:VEVENT\nEND:VCALENDAR").unwrap();
    for w in ["VERSION:2.0\r\n", "PRODID:", "UID:event-", "DTSTAMP:2", "SUMMARY:Vet\r\n", "END:VEVENT\r\nEND:VCALENDAR\r\n"] { assert!(s.contains(w), "{w} {s}"); }
    assert_eq!((s.matches("BEGIN:VCALENDAR").count(), s.matches("VERSION").count()), (1, 1));
    assert_eq!(calendar(&s).unwrap(), s, "one that is right stays as it is");
    assert!(calendar("BEGIN:VEVENT\nSUMMARY:Trip\nDTSTART:20270119\nEND:VEVENT").unwrap().contains("DTSTART;VALUE=DATE:20270119"));
    let long = format!("BEGIN:VEVENT\nSUMMARY:{}\nDTSTART:20270119\nEND:VEVENT", "\u{e9}t\u{e9} ".repeat(40));
    assert!(calendar(&long).unwrap().lines().all(|l| l.len() <= 75));
    for bad in ["Vet, January 19", "BEGIN:VEVENT\nSUMMARY:Vet\nEND:VEVENT", "BEGIN:VEVENT\nSUMMARY:Vet\nDTSTART:January 19\nEND:VEVENT", "BEGIN:VEVENT\nSUMMARY:Vet\nDTSTART:20270119T153000\nDTEND:20270119T143000\nEND:VEVENT", "BEGIN:VEVENT\nSUMMARY:Vet\nDTSTART:20270119T153000"] {
        assert!(calendar(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_calendar_file_keeps_its_words_and_times() {
    let of = |x: &str| format!("BEGIN:VCALENDAR\nVERSION:2.0\nBEGIN:VEVENT\nUID:1\nDTSTAMP:20270101T000000Z\n{x}\nEND:VEVENT\nEND:VCALENDAR\n");
    let flat = |s: &str| s.replace("\r\n ", "");
    // Folded at a space, and a line that goes on with capitals.
    let s = calendar(&of("DTSTART:20270119T153000\nSUMMARY:Lunch with \r\n Ana and the \r\n BOARD")).unwrap();
    assert!(flat(&s).contains("SUMMARY:Lunch with Ana and the BOARD\r\n"), "{s}");
    let long = of(&format!("DTSTART:20270119T153000\nSUMMARY:{}end", "a few words ".repeat(20)));
    let once = calendar(&long).unwrap();
    assert_eq!(calendar(&once).unwrap(), once, "saved again it is the same");
    // A flight over the date line lands before it left, by the clocks there.
    assert!(calendar(&of("DTSTART;TZID=Asia/Tokyo:20270119T170000\nDTEND;TZID=America/Los_Angeles:20270119T100000\nSUMMARY:Flight")).is_ok());
    assert!(calendar(&of("DTSTART;TZID=Asia/Tokyo:20270119T170000\nDTEND;TZID=Asia/Tokyo:20270119T100000\nSUMMARY:Flight")).is_err());
}

/// Save a file the model wrote. The same name again in the same answer
/// takes the earlier one's place (it's the model putting it right).
pub fn save(ctx: &Ctx, name: &str, content: &str) -> Result<Made, String> {
    let asked = ctx.chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.to_lowercase()).unwrap_or_default();
    let mut name = safe_name(name);
    if ext_of(&name) == "epub" {
        return Err("Text can't be saved as an EPUB. make_book makes one of a PDF in this chat; for text you wrote, save it as .docx or .pdf.".into());
    }
    // A calendar opens an .ics, and only one that is written as it should be.
    let asks_calendar = [".ics", "calendar file", "calendar invite", "calendar event file", "ics file", "file for my calendar", "file for the calendar"].iter().any(|w| asked.contains(w));
    if asks_calendar && matches!(ext_of(&name).as_str(), "docx" | "txt" | "md" | "pdf" | "html") && !["word", "docx", "pdf", "web page"].iter().any(|w| asked.contains(w)) {
        return Err(format!("A calendar can't open that. Call save_file again with the name {} and this as the content, filled in with what the person said (date and time as in 20270119T153000, one VEVENT for each event, no times that they didn't give):\n{ICS}", name_of(&Path::new(&name).with_extension("ics"))));
    }
    let event = if ext_of(&name) == "ics" { Some(calendar(&unfenced(content))?) } else { None };
    let content = event.as_deref().unwrap_or(content);
    // "A spreadsheet" is one that opens as one, with sums that work.
    if ext_of(&name) == "csv" && ["spreadsheet", "excel"].iter().any(|w| asked.contains(w)) && !asked.contains("csv") {
        name = name_of(&Path::new(&name).with_extension("xlsx"));
    }
    let columns = Some(unfenced(content)).filter(|_| matches!(ext_of(&name).as_str(), "csv" | "xlsx")).and_then(|t| as_commas(t).or_else(|| thousands(t)));
    let content = columns.as_deref().unwrap_or(content);
    let total = with_total(&name, content, &asked);
    let content = total.as_deref().unwrap_or(content);
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let again = ctx.trail.borrow().made.iter().map(|m| m.0.clone()).find(|p| name_of(p) == name);
    let target = again.clone().unwrap_or_else(|| unique(&dir.join(&name)));
    let old = again.as_ref().and_then(|p| written(p)).and_then(|p| fs::read_to_string(p).ok());
    let mut m = write(ctx, &target, content, again)?;
    if let Some(gone) = old.and_then(|o| written_over(&o, content)).filter(|_| m.problems.is_empty() && matches!(ext_of(&name).as_str(), "pptx" | "docx" | "pdf" | "md")) {
        m.problems.push(format!("This took the place of what you saved under that name a moment ago, so these parts are gone: {gone}. If they belong in the file, call save_file again with everything in one go."));
    }
    let sheet = matches!(ext_of(&name).as_str(), "csv" | "xlsx");
    let notes = ctx.chat.msgs.iter().rev().find(|m| m.user).and_then(|m| match &m.attachments[..] {
        [a] if !a.image && matches!(ext_of(&a.name).as_str(), "txt" | "md") => fs::read_to_string(&a.path).ok(),
        _ => None,
    });
    let gone = notes.filter(|_| matches!(ext_of(&name).as_str(), "docx" | "pdf" | "md" | "odt")).and_then(|n| left_out(&asked, &n, content));
    let m = match gone.or_else(|| wider_rows(content).filter(|_| sheet)).or_else(|| no_total(&name, content, &asked)).or_else(|| wrong_total(content).or_else(|| counts_itself(content)).filter(|_| sheet)).filter(|_| m.problems.is_empty() && !tried_enough(ctx, &m.path)) {
        Some(what) => Made { problems: vec![what], ..m },
        None => m,
    };
    ctx.trail.borrow_mut().to_fix = m.problems.clone();
    Ok(match total.as_deref().and_then(|t| t.trim_end().lines().last()).filter(|_| m.now.is_empty()) {
        Some(l) => Made { now: format!("The app put the last row under it: {l}"), ..m },
        None => m,
    })
}

/// A table typed with spaces or bars between its cells, as commas have it.
/// Models send one for a sheet now and then, and every row would land in
/// one cell. "$1,340.00" becomes a number that sums work on, with the sign
/// in the column's name.
fn as_commas(text: &str) -> Option<String> {
    let bars = text.lines().filter(|l| l.contains('|')).count() > 2;
    // Without a bar in front of every row, one there means an empty cell.
    let lead = text.lines().filter(|l| l.contains('|')).all(|l| l.trim().starts_with('|'));
    let cells = |l: &str| -> Vec<String> {
        if bars {
            let l = l.trim();
            let l = if lead { l.strip_prefix('|').unwrap_or(l) } else { l };
            return l.strip_suffix('|').unwrap_or(l).split('|').map(|c| c.trim().replace("**", "")).collect();
        }
        l.trim().replace('\t', "  ").split("  ").map(|c| c.trim().to_string()).filter(|c| !c.is_empty()).collect()
    };
    // "Total: £1,451 per month" under a table with bars is no row of it.
    let text = if bars { &text[..text.rfind('|').map_or(text.len(), |i| i + text[i..].find('\n').unwrap_or(text.len() - i))] } else { text };
    let mut rows: Vec<Vec<String>> = text.lines().filter(|l| !l.trim().is_empty()).map(cells).filter(|r| !r.iter().all(|c| c.chars().all(|x| matches!(x, '-' | ':' | '=')))).collect();
    // One line above the table is its title, which the file's name says.
    if rows.first().is_some_and(|r| r.len() == 1) {
        rows.remove(0);
    }
    let wide = rows.first()?.len();
    // Every row as wide as the first, or it isn't plainly a table. Commas
    // elsewhere than in numbers mean that it has commas already.
    let commas = |c: &str| c.contains(',') && crate::localai_read::number(c).is_none();
    if rows.len() < 3 || wide < 2 || rows.iter().any(|r| r.len() != wide) || (!bars && rows.iter().flatten().any(|c| commas(c))) {
        return None;
    }
    for c in 0..wide {
        for sign in ['$', '\u{20ac}', '\u{a3}'] {
            if rows[1..].iter().all(|r| r[c].contains(sign) && crate::localai_read::number(&r[c]).is_some()) {
                rows[0][c].push_str(&format!(" ({sign})"));
                rows[1..].iter_mut().for_each(|r| r[c] = r[c].replace(sign, ""));
            }
        }
        if rows[1..].iter().all(|r| r[c].starts_with('=') || crate::localai_read::number(&r[c]).is_some()) {
            rows[1..].iter_mut().filter(|r| !r[c].starts_with('=')).for_each(|r| r[c] = r[c].replace(',', "").trim().to_string());
        }
    }
    let cell = |c: &String| if c.contains([',', '"']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() };
    Some(rows.iter().map(|r| format!("{}\n", r.iter().map(cell).collect::<Vec<_>>().join(","))).collect())
}

#[test]
fn a_table_typed_with_spaces_or_bars_gets_its_columns() {
    let want = "Item,Amount ($)\nRent,1340.00\nPhone,25.00\nTotal,1365.00\n";
    assert_eq!(as_commas("Monthly Bills\n\nItem   Amount\nRent       $1,340.00\nPhone        $25.00\nTotal      $1,365.00").unwrap(), want);
    assert_eq!(as_commas("| Item | Amount |\n|---|---:|\n| Rent | $1,340.00 |\n| Phone | $25.00 |\n| **Total** | $1,365.00 |\n").unwrap(), want);
    assert_eq!(as_commas("| A | B |\n|---|---|\n| x, y | 007 |\n| z | =SUM(1,2) |").unwrap(), "A,B\n\"x, y\",007\nz,\"=SUM(1,2)\"\n");
    assert_eq!(as_commas("Item | Amount\n---|---\nRent | $1,340.00\nPhone | $25.00\nTotal | $1,365.00").unwrap(), want);
    assert_eq!(as_commas("Bill | When | Cost\nRent | Monthly | $1,340\nPhone | Monthly | $25\n   | Total | $1,365").unwrap(), "Bill,When,Cost ($)\nRent,Monthly,1340\nPhone,Monthly,25\n,Total,1365\n");
    assert_eq!(as_commas("\u{c9}cole budget\n\n| Item | Amount |\n|---|---|\n| Rent | $1,340.00 |\n| Phone | $25.00 |\n| Total | $1,365.00 |").unwrap(), want);
    assert_eq!(as_commas("Monthly Bills Summary\n\n| Item | Amount |\n|---|---|\n| Rent | $1,340.00 |\n| Phone | $25.00 |\n| **Total** | **$1,365.00** |\n\nTotal: $1,365 per month").unwrap(), want);
    assert_eq!(row_as_commas("| Phone | $25.00 |\n| Net | 45 |"), "Phone,25.00\nNet,45");
    assert_eq!(row_as_commas("Phone        $1,025.00"), "Phone,1025.00");
    for as_is in ["Item,Amount\nRent,1340\nPhone,25\n", "a,  b\nc,  d\ne,  f\n", "Dear Ana\nHello  there\nBye", "Item  Amount\nRent  1\nTax  2  3\n"] {
        assert!(as_commas(as_is).is_none(), "{as_is}");
    }
}

/// The same for the rows in one change.
fn row_as_commas(t: &str) -> String {
    let bars = t.contains('|');
    let cell = |c: &str| {
        let c = c.trim().replace("**", "");
        // As the columns of the saved table have it.
        if crate::localai_read::number(&c).is_some() { c.replace([',', '$', '\u{20ac}', '\u{a3}'], "") } else { c }
    };
    let row = |l: &str| if bars { l.trim().trim_matches('|').split('|').map(cell).collect::<Vec<_>>() } else { l.trim().split("  ").filter(|c| !c.trim().is_empty()).map(cell).collect() }.join(",");
    t.lines().map(row).collect::<Vec<_>>().join("\n")
}

/// "Rent,$1,340.00" is two cells, not three: the comma of the thousands goes
/// in rows that come out wider than the first.
fn thousands(text: &str) -> Option<String> {
    let wide = slides::read_csv(text.lines().next()?).first()?.len();
    let mut any = false;
    let new: String = text.lines().map(|l| {
        let r: Vec<&str> = l.split(',').collect();
        let mut i = 0;
        while !l.contains('"') && r.len() > wide && i + 1 < r.len() {
            let (a, b) = (r[i].trim(), r[i + 1].trim_end());
            let start = a.trim_start_matches(['$', '\u{20ac}', '\u{a3}', '-']);
            let three = b.len() >= 3 && b.is_char_boundary(3) && b[..3].bytes().all(|x| x.is_ascii_digit()) && (b.len() == 3 || b[3..].starts_with('.'));
            if a != start && (1..4).contains(&start.len()) && start.bytes().all(|x| x.is_ascii_digit()) && three {
                let both = format!("{a}{b}");
                let mut row: Vec<String> = r.iter().map(|x| x.to_string()).collect();
                row.splice(i..i + 2, [both]);
                any = true;
                return format!("{}\n", row.join(","));
            }
            i += 1;
        }
        format!("{l}\n")
    }).collect();
    any.then_some(new)
}

#[test]
fn the_comma_of_thousands_makes_no_cell() {
    assert_eq!(thousands("Item,Amount\nRent,$1,340.00\nPhone,$25.00\n").unwrap(), "Item,Amount\nRent,$1340.00\nPhone,$25.00\n");
    for as_is in ["Item,Amount\nRent,\"$1,340.00\"\n", "a,b,c\n$1,340,2\n", "a,b\nx,1,340\n", ""] {
        assert!(thousands(as_is).is_none(), "{as_is}");
    }
}

/// The headings of the last text, when the new one has none of them: a file
/// sent part by part, each part over the one before.
fn written_over(old: &str, new: &str) -> Option<String> {
    let heads = |t: &str| t.lines().filter_map(|l| l.strip_prefix('#')).map(|l| l.trim_matches(|c| c == '#' || c == ' ').to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let (o, n) = (heads(old), heads(new));
    (!o.is_empty() && !o.iter().any(|h| n.contains(h))).then(|| o.iter().take(8).cloned().collect::<Vec<_>>().join("; "))
}

/// They asked for the total, and the sheet has none: models say it in the
/// answer and leave it out of the file.
fn wants_total_row(asked: &str) -> bool {
    ["total at the", "total on the last", "total row", "and a total", "and the total", "grand total", "total in the last", "total below"].iter().any(|w| asked.contains(w))
}

/// The sheet with the last row it was asked for and didn't get: the sum of
/// the column that is money or a total, not of prices for one piece. Told to
/// add it, a small model put it in the wrong cells three times and gave up.
fn with_total(name: &str, text: &str, asked: &str) -> Option<String> {
    if !wants_total_row(asked) {
        return None;
    }
    no_total(name, text, asked)?;
    let text = text.trim_end();
    let rows = slides::read_csv(text);
    let wide = rows.first()?.len();
    if rows.iter().any(|r| r.len() != wide) || rows.len() < 3 {
        return None;
    }
    let sum = |c: usize| rows[1..].iter().map(|r| crate::localai_read::number(&r[c])).sum::<Option<f64>>();
    let named = |c: &usize| { let h = rows[0][*c].to_lowercase(); ["total", "amount", "cost", "sum", "hours", "paid", "spent"].iter().any(|w| h.contains(w)) && !["each", "per ", "unit"].iter().any(|w| h.contains(w)) };
    let c = (1..wide).filter(|c| sum(*c).is_some()).filter(named).next_back().or_else(|| match (1..wide).filter(|c| sum(*c).is_some()).collect::<Vec<_>>()[..] { [c] => Some(c), _ => None })?;
    let mut last = vec![String::new(); wide];
    last[0] = "Total".into();
    last[c] = crate::localai_tools::fmt_num((sum(c)? * 100.0).round() / 100.0);
    Some(format!("{text}\n{}\n", last.join(",")))
}

fn no_total(name: &str, text: &str, asked: &str) -> Option<String> {
    // A column called "Total cost" is no row with the total.
    let row = wants_total_row(asked);
    let low = if row { text.trim_start().split_once('\n').map_or("", |t| t.1) } else { text }.to_lowercase();
    if !matches!(ext_of(name).as_str(), "csv" | "xlsx") || !asked.split(|c: char| !c.is_alphanumeric()).any(|w| w == "total" || w == "totals") || ["total", "sum(", "altogether"].iter().any(|w| low.contains(w)) {
        return None;
    }
    let rows = slides::read_csv(text);
    let last = rows.last()?;
    let sums: Vec<String> = (1..last.len()).filter_map(|c| {
        let all: Vec<f64> = rows[1..].iter().filter_map(|r| r.get(c).and_then(|x| crate::localai_read::number(x))).collect();
        (rows.len() > 2 && all.len() == rows.len() - 1).then(|| format!("{} {:.2}", rows[0].get(c).map_or("", |s| s.trim()), all.iter().sum::<f64>()))
    }).collect();
    (!sums.is_empty()).then(|| format!("The person asked for the total and the sheet has none. Add a last row that starts with Total. The columns add up to: {}.", sums.join(", ")))
}

/// "Turn these notes into a document", and half of what they say isn't in
/// it: a small model wrote of a scholarship where the notes had a start in
/// February and six weeks. Told by the numbers, which stay what they are.
fn left_out(asked: &str, notes: &str, text: &str) -> Option<String> {
    let has = |w: &[&str]| w.iter().any(|w| asked.contains(w));
    if notes.len() > 4_000 || !has(&["turn th", "turn my", "these notes", "my notes", "this into", "these into", "it into"]) || has(&["summar", "short", "only", "just the", "translate"]) {
        return None;
    }
    const WORDS: [&str; 13] = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let numbers = |t: &str| -> std::collections::HashSet<String> {
        let c: Vec<char> = t.to_lowercase().chars().collect();
        // "18,400" is 18400.
        let plain: String = c.iter().enumerate().filter(|(i, x)| !(**x == ',' && *i > 0 && c[i - 1].is_ascii_digit() && c.get(i + 1).is_some_and(char::is_ascii_digit))).map(|x| *x.1).collect();
        plain.split(|c: char| !c.is_alphanumeric()).flat_map(|w| {
            let digits: String = w.chars().take_while(char::is_ascii_digit).collect();
            [Some(digits).filter(|d| !d.is_empty()), WORDS.iter().position(|n| *n == w).map(|n| n.to_string())]
        }).flatten().collect()
    };
    let there = numbers(text);
    let told: Vec<(&str, bool)> = notes.lines().map(str::trim).filter_map(|l| {
        let n = numbers(l);
        (l.chars().any(|c| c.is_ascii_digit()) && !n.is_empty()).then(|| (l, n.iter().any(|x| there.contains(x))))
    }).collect();
    let gone: Vec<String> = told.iter().filter(|t| !t.1).map(|t| crate::library::clip(t.0, 120).0).take(6).collect();
    (gone.len() >= 2 && gone.len() * 2 >= told.len()).then(|| format!("It leaves out much of what they gave you: \u{201c}{}\u{201d}. Write it again from their text alone, with everything that stands there, and take out whatever doesn't.", gone.join("\u{201d}, \u{201c}")))
}

/// "Aziz, Omar, 555-0121" under Name and Phone: the comma in a name made
/// two cells of it, and every number stands one column too far right.
fn wider_rows(text: &str) -> Option<String> {
    let rows = slides::read_csv(text);
    let wide = rows.first()?.len();
    let off: Vec<&Vec<String>> = rows[1..].iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    if wide < 2 || off.len() < 2 || off.iter().any(|r| r.iter().rposition(|c| !c.trim().is_empty()).is_none_or(|i| i < wide)) {
        return None;
    }
    Some(format!("The heading has {wide} cells and the rows have {}, like \u{201c}{}\u{201d}, so they don't stand under their headings. Put a cell with a comma in it in \"quotes\", or leave the comma out, and check that every row is one from the person's own list.", off[0].len(), off[0].iter().map(|c| c.trim()).collect::<Vec<_>>().join(",")))
}

fn tried_enough(ctx: &Ctx, p: &Path) -> bool {
    ctx.trail.borrow().made.iter().any(|m| m.0 == p && m.1 > TRIES)
}

/// A sum that counts its own cell, like =SUM(2:4) in row 2: whoever opens
/// the sheet sees an error or 0 there.
fn counts_itself(text: &str) -> Option<String> {
    // "$B12" is column 2, row 12; a missing part is 0.
    let at = |c: &str| -> Option<(usize, usize)> {
        let c = c.replace('$', "").to_uppercase();
        let n = c.find(|x: char| !x.is_ascii_uppercase()).unwrap_or(c.len());
        let (col, row) = c.split_at(n);
        (col.len() < 4 && !c.is_empty()).then_some(())?;
        Some((col.bytes().fold(0, |a, b| a * 26 + (b - b'A') as usize + 1), if row.is_empty() { 0 } else { row.parse().ok()? }))
    };
    let within = |a: usize, b: usize, x: usize| a == 0 || b == 0 || (a.min(b)..=a.max(b)).contains(&x);
    slides::read_csv(text).iter().enumerate().find_map(|(r, row)| row.iter().enumerate().find_map(|(c, cell)| {
        let f = cell.trim().strip_prefix('=').filter(|f| !f.contains(['!', '"', '\'']))?;
        f.split(|x: char| !(x.is_ascii_alphanumeric() || x == '$' || x == ':')).filter_map(|p| p.split_once(':')).any(|(a, b)| {
            at(a).zip(at(b)).is_some_and(|(a, b)| within(a.0, b.0, c + 1) && within(a.1, b.1, r + 1))
        }).then(|| format!("\u{201c}{}\u{201d} in row {} counts its own cell, so it shows an error instead of a number. Name the cells to add up by column letter and row number, without its own, like =SUM(A2:C2) for cells beside it or =SUM(B2:B5) for cells above it.", cell.trim(), r + 1))
    }))
}

#[test]
fn a_sum_that_counts_itself_is_noticed() {
    assert!(counts_itself("Rent,Power,Phone,Total\n1340,86,25,=SUM(2:4)\n").unwrap().contains("row 2"));
    assert!(counts_itself("a,b\nx,1\nTotal,=SUM(B2:B3)\n").is_some() && counts_itself("a,b\nx,1\nTotal,=SUM(B:B)\n").is_some());
    for fine in ["a,b\nx,1\nTotal,=SUM(B2:B2)\n", "a,b,c\n1,2,=SUM(A2:B2)\n", "a,b\n1,=SUM(A:A)\n", "a,b\n10:30,=A2*2\n", "a\n=SUM(Sheet2!A:A)\n", "a\n=TEXT(1,\"2:30\")\n"] {
        assert!(counts_itself(fine).is_none(), "{fine}");
    }
}

/// The last row is the total, and it isn't what the rows add up to, or its
/// formula stops short of the last of them.
fn wrong_total(text: &str) -> Option<String> {
    let rows = slides::read_csv(text);
    let last = rows.len().checked_sub(1).filter(|n| *n >= 3)?;
    if let Some(w) = total_in_words(&rows).or_else(|| wrong_product(&rows)) {
        return Some(w);
    }
    if !["total", "totals", "sum", "grand total"].contains(&rows[last].iter().find(|c| !c.trim().is_empty())?.trim().trim_end_matches(':').to_lowercase().as_str()) {
        return None;
    }
    (1..rows[last].len()).find_map(|c| {
        let cell = rows[last][c].trim().to_uppercase();
        let head = rows[0].get(c).map_or("", |s| s.trim());
        // =SUM(B2:B5) in row 7 leaves row 6 out.
        if let Some(to) = cell.strip_prefix("=SUM(").and_then(|r| r.strip_suffix(')')).and_then(|r| r.split_once(':')).and_then(|(_, b)| b.trim_start_matches(|x: char| x.is_ascii_alphabetic() || x == '$').parse::<usize>().ok()) {
            return (to != last).then(|| format!("The total of \u{201c}{head}\u{201d} adds up to row {to}, and the last row above it is row {last}. Put the formula right."));
        }
        let all: Option<Vec<f64>> = rows[1..last].iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).map(|r| crate::localai_read::number(r.get(c)?)).collect();
        let (all, said) = (all?, crate::localai_read::number(&rows[last][c])?);
        let sum: f64 = all.iter().sum();
        ((sum - said).abs() > 0.011).then(|| format!("The total of \u{201c}{head}\u{201d} says {}, but the rows above it add up to {}. Put it right.", rows[last][c].trim(), crate::localai_tools::fmt_num((sum * 100.0).round() / 100.0)))
    })
}

/// "Grand total: 72 items, 90.8 total" in one cell, where no column adds up
/// to 90.8.
fn total_in_words(rows: &[Vec<String>]) -> Option<String> {
    let (end, body) = rows.split_last()?;
    let said = end.iter().filter(|c| !c.trim().is_empty()).map(|c| c.trim()).collect::<Vec<_>>();
    said.first().filter(|c| { let l = c.to_lowercase(); (l.starts_with("total") || l.starts_with("grand total") || l.starts_with("sum")) && c.chars().any(|c| c.is_ascii_digit()) })?;
    // "Total 2026,140,96" has its numbers in their places.
    if said[1..].iter().any(|c| crate::localai_read::number(c).is_some() || c.starts_with('=')) {
        return None;
    }
    let one = said.join(", ");
    let body: Vec<&Vec<String>> = body[1..].iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let sums: Vec<(&str, f64)> = rows[0].iter().enumerate().filter_map(|(c, h)| Some((h.trim(), body.iter().map(|r| crate::localai_read::number(r.get(c)?)).collect::<Option<Vec<f64>>>()?.iter().sum()))).collect();
    let fits = |n: f64| n == body.len() as f64 || (1900.0..2100.0).contains(&n) && n.fract() == 0.0 || sums.iter().any(|s| (s.1 - n).abs() < 0.011);
    let off = one.split_whitespace().filter_map(|w| crate::localai_read::number(w.trim_matches(|c: char| matches!(c, ',' | '.' | ':' | ';' | '(' | ')')))).any(|n| !fits(n));
    (off && !sums.is_empty()).then(|| format!("The last row says \u{201c}{one}\u{201d}, and the rows above it add up to {}. Put each total in its own cell, under the numbers it is for.", sums.iter().map(|(h, s)| format!("{} for \u{201c}{h}\u{201d}", crate::localai_tools::fmt_num((s * 100.0).round() / 100.0))).collect::<Vec<_>>().join(", ")))
}

/// Quantity times price, right in most rows and wrong in one.
fn wrong_product(rows: &[Vec<String>]) -> Option<String> {
    let wide = rows[0].len();
    let n = |r: &Vec<String>, c: usize| r.get(c).and_then(|x| crate::localai_read::number(x));
    for c in 2..wide.min(12) {
        for a in 0..c {
            for b in a + 1..c {
                let all: Vec<(&Vec<String>, f64, f64)> = rows[1..].iter().filter_map(|r| Some((r, n(r, a)? * n(r, b)?, n(r, c)?))).collect();
                let right = all.iter().filter(|(_, p, x)| (p - x).abs() < 0.0101).count();
                // By chance, 1 times anything fits a row or two.
                if right < 3 || right * 4 < all.len() * 3 {
                    continue;
                }
                if let Some((r, p, x)) = all.iter().find(|(_, p, x)| (p - x).abs() > 0.0101 + p.abs() * 0.0005) {
                    let what = r.iter().find(|c| !c.trim().is_empty()).map_or("", |c| c.trim());
                    let head = |c: usize| rows[0][c].trim();
                    return Some(format!("In the row \u{201c}{what}\u{201d}, {} times {} is {}, not {}. Put it right, and every total with it.", head(a), head(b), crate::localai_tools::fmt_num((p * 100.0).round() / 100.0), crate::localai_tools::fmt_num(*x)));
                }
            }
        }
    }
    None
}

#[test]
fn totals_in_words_and_lines_are_checked() {
    let t = "Item,Quantity,Price each,Total per line\nEnvelopes,12,0.35,4.2\nPaper,5,6.9,34.5\nPens,24,1.15,27.6\nStapler,1,14.5,14.5\nFolders,30,0.6,18\n";
    assert!(wrong_total(t).is_none());
    let w = wrong_total(&format!("{t},,\nGrand total: 72 items, 90.8 total\n")).unwrap();
    assert!(w.contains("98.8 for \u{201c}Total per line\u{201d}"), "{w}");
    assert!(wrong_total(&format!("{t}Grand total: 72 items, 98.8 total\n")).is_none());
    assert!(wrong_total("Month,2025,2026\nMay,5,7\nJune,6,8\nJuly,1,2\nTotal 2026,12,17\n").is_none());
    assert!(wrong_total(&format!("{t},,,\nTotal,72,,90.8\n")).unwrap().contains("add up to 98.8"));
    assert!(wrong_total(&t.replace("27.6", "26.7")).unwrap().contains("\u{201c}Pens\u{201d}, Quantity times Price each is 27.6, not 26.7"));
    assert!(wrong_total("day,a,b,c\n1,2,3,4\n2,3,4,5\n3,4,5,6\n4,5,6,7\n").is_none());
}

/// A row came or went and the total stayed as it was: put right here, when
/// it was right before. Small models leave it, and say it is done.
fn total_put_right(before: &str, after: &str) -> Option<String> {
    let has_total = |t: &str| slides::read_csv(t).last().and_then(|r| r.iter().find(|c| !c.trim().is_empty()).map(|c| c.trim().to_lowercase().starts_with("total"))).unwrap_or(false);
    if !has_total(before) || wrong_total(before).is_some() || wrong_total(after).is_none() {
        return None;
    }
    let rows = slides::read_csv(after);
    let last = rows.len() - 1;
    let body = after.trim_end();
    let (head, line) = body.rsplit_once('\n')?;
    let mut cells: Vec<String> = line.split(',').map(str::to_string).collect();
    if cells.len() != rows[last].len() {
        return None;
    }
    for (c, cell) in cells.iter_mut().enumerate().skip(1) {
        let old = cell.trim().to_string();
        if old.to_uppercase().starts_with("=SUM(") {
            let (from, to) = old.split_once(':')?;
            let col: String = to.chars().take_while(|x| x.is_ascii_alphabetic() || *x == '$').collect();
            // "*1.08" behind it stays.
            let rest = to[col.len()..].trim_start_matches(|x: char| x.is_ascii_digit() || x == '$');
            *cell = format!("{from}:{col}{last}{rest}");
        } else if old.parse::<f64>().is_ok() {
            let sum: f64 = rows[1..last].iter().map(|r| crate::localai_read::number(r.get(c)?)).collect::<Option<Vec<f64>>>()?.iter().sum();
            let places = old.split_once('.').map_or(0, |(_, d)| d.len()).max(if (sum - sum.round()).abs() > 0.001 { 2 } else { 0 });
            *cell = format!("{sum:.places$}");
        }
    }
    let new = format!("{head}\n{}\n", cells.join(","));
    wrong_total(&new).is_none().then_some(new)
}

#[test]
fn a_total_goes_with_its_rows() {
    let old = "Item,Amount\nRent,1340\nPower,86\nPhone,25\nTotal,=SUM(B2:B4)\n";
    let new = old.replace("Phone,25\n", "Phone,25\nInternet,45\n");
    assert_eq!(total_put_right(old, &new).unwrap(), new.replace("B4", "B5"));
    // What stands behind the sum stays.
    let two = "Item,Amount,With tax\nRent,10,10\nPower,20,20\nPhone,30,30\nTotal,=SUM(B2:B4),=SUM(C2:C4)*1.08\n";
    let t = total_put_right(two, &two.replace("Phone,30,30\n", "Phone,30,30\nInternet,40,40\n"));
    assert_eq!(t.unwrap().lines().last(), Some("Total,=SUM(B2:B5),=SUM(C2:C5)*1.08"));
    let sums = |t: &str| t.replace("=SUM(B2:B4)", "1451");
    assert_eq!(total_put_right(&sums(old), &sums(&new)).unwrap(), new.replace("=SUM(B2:B4)", "1496"));
    assert!(total_put_right(old, old).is_none() && total_put_right("a,b\nx,1\n", &sums(&new)).is_none());
    let t = "Item,Amount\nRent,1340\nPower,86\nPhone,25\n";
    assert!(wrong_total(&format!("{t}Total,1451\n")).is_none() && wrong_total(t).is_none());
    assert!(wrong_total(&format!("{t}Internet,45\nTotal,1451\n")).unwrap().contains("add up to 1496"));
    assert!(wrong_total(&format!("{t}Total,=SUM(B2:B4)\n")).is_none());
    assert!(wrong_total("a,b,c\nx,m,5\ny,m,6\n,Total,12\n").unwrap().contains("add up to 11"));
    assert!(wrong_total(&format!("{t}Internet,45\nTotal,=SUM(B2:B4)\n")).unwrap().contains("row 4, and the last row above it is row 5"));
}

#[test]
fn missing_totals_and_lost_parts_are_noticed() {
    assert_eq!(written_over("style: warm\n# Hello\n- a\n", "# Who\n- b\n").as_deref(), Some("Hello"));
    assert!(written_over("# Hello\n- a\n", "# Hello\n- a\n---\n# Who\n").is_none() && written_over("words", "# A").is_none());
    let t = "Invoice,Amount,Due\nA,486.00,2027-01-08\nB,139.75,2027-01-12\n";
    assert!(no_total("x.csv", t, "a sheet with the total").unwrap().contains("Amount 625.75."));
    assert!(no_total("x.csv", "Item,Each,Total Cost\nLamp,24.50,73.50\nRug,189,189\n", "add a column with what each line costs in all, and a total at the bottom.").unwrap().contains("Total Cost 262.50"));
    assert!(no_total("x.csv", t, "a sheet").is_none() && no_total("x.csv", &format!("{t}Total,625.75,\n"), "the total").is_none());
}

/// Turn a page made in this chat, or dropped in, into an Android app.
pub fn app_from(ctx: &Ctx, page_name: &str, app_name: &str) -> Result<Made, String> {
    let from = find(ctx, page_name)?;
    let html = written(&from).and_then(|p| fs::read_to_string(p).ok()).filter(|t| is_page(t)).ok_or("Only a web page can become an Android app.")?;
    let name = if app_name.trim().is_empty() { from.with_extension("apk") } else { PathBuf::from(safe_name(app_name)).with_extension("apk") };
    save(ctx, &name_of(&name), &html)
}

/// The same from the button under a page, outside any answer.
pub fn app_of(home: &Path, page: &Path) -> Result<PathBuf, String> {
    let html = fs::read_to_string(page).map_err(|_| "The page couldn't be read.".to_string())?;
    let to = page.with_extension("apk");
    util::write_atomic(&to, &apk::make(home, &to, &html)?, 0o644).map_err(|e| e.0)?;
    let src = source_file(&to);
    fs::create_dir_all(src.parent().expect("a folder")).map_err(|e| e.to_string())?;
    util::write_atomic(&src, html.as_bytes(), 0o644).map_err(|e| e.0)?;
    Ok(to)
}

/// Change a file with find-and-replace. A file from an earlier answer (or
/// one the person dropped in) is left as it was: the change is a new version.
pub fn edit(ctx: &Ctx, name: &str, changes: &[(String, String)]) -> Result<Made, String> {
    let asked = ctx.chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.clone()).unwrap_or_default();
    let called = new_name(&asked);
    // "Call it \"Our new kitchen\"": models ask for the file under the name it
    // is yet to get.
    let from = find(ctx, name).or_else(|e| {
        let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        if called.as_ref().is_some_and(|c| c.to_lowercase() == stem) { find(ctx, "") } else { Err(e) }
    })?;
    // The first change of this answer made plan-v2; the next one still says
    // "plan". Made to the old one, each change would lose the one before.
    let from = version_of(&from, ctx.trail.borrow().made.iter().map(|m| m.0.as_path())).unwrap_or(from);
    let src = written(&from).ok_or("That file can't be changed this way.")?;
    let mut text = fs::read_to_string(&src).map_err(|_| "That file isn't text, so it can't be changed this way.".to_string())?;
    let ics = ext_of(&name_of(&from)) == "ics";
    if ics {
        text = unfolded(&text);
    }
    let old = text.clone();
    if changes.is_empty() {
        return Err("Say what to change: a list of find and replace.".into());
    }
    let sheet = matches!(ext_of(&name_of(&from)).as_str(), "csv" | "xlsx");
    // The table was put into commas when it was saved; the model still has
    // it as it typed it.
    let plain = sheet && !text.contains('|') && !text.contains("  ");
    for (n, (f, r)) in changes.iter().enumerate() {
        let typed = plain && !text.contains(f.as_str()) && (f.contains('|') || f.trim().contains("  "));
        // A line break written as a backslash and an n, and the file has real ones.
        let slashed = !text.contains(f.as_str()) && f.contains("\\n") && text.contains(&f.replace("\\n", "\n"));
        let (f, r) = &if slashed {
            (f.replace("\\n", "\n"), r.replace("\\n", "\n"))
        } else if typed {
            (row_as_commas(f), row_as_commas(r))
        } else {
            (f.clone(), r.clone())
        };
        // "pine stool,26.50" taken out means the row it starts.
        if let Some(t) = Some(&text).filter(|_| sheet && r.trim().is_empty()).and_then(|t| without_row(t, f)) {
            text = t;
            continue;
        }
        // A row that is there again, taken out of a list with doubles: the
        // first one stays.
        if let Some(t) = Some(&text).filter(|_| sheet && r.trim().is_empty() && crate::localai_read::about_doubles(&asked)).and_then(|t| without_doubles(t, f)) {
            text = t;
            continue;
        }
        // "Change garlic to onions", and the line is there twice: both.
        if text.matches(f.as_str()).count() > 1 && everywhere(&asked, &text, &[(f.clone(), r.clone())]) {
            text = text.replace(f.as_str(), r);
            continue;
        }
        text = replace_one(&text, f, r).map_err(|e| format!("Change {} of {}: {e} Nothing was changed{}.", n + 1, changes.len(), if changes.len() > 1 { ", by the other changes neither: send all of them again" } else { "" }))?;
    }
    let before = old;
    if ics {
        // "Move it an hour later", and now it ends before it begins.
        text = unfolded(&calendar_again(&before, &text).map_err(|e| format!("{e}\nNothing was changed: send all the changes again."))?);
    }
    if matches!(ext_of(&name_of(&from)).as_str(), "csv" | "xlsx") {
        // Taking a whole row out leaves its empty line.
        if !before.trim_end().lines().any(|l| l.trim().is_empty()) {
            text = text.lines().filter(|l| !l.trim().is_empty()).map(|l| format!("{l}\n")).collect();
        }
        let twice = ["again", "another", "copy", "duplicate", "twice", "repeat"].iter().any(|w| asked.to_lowercase().contains(w));
        if let Some(t) = put_in_twice(&before, &text).filter(|_| !twice) {
            text = t;
        }
        if let Some(row) = broken_row(&before, &text) {
            return Err(format!("That would leave a broken row behind: \u{201c}{row}\u{201d}. To take a row out, put the whole row in find, with every cell. Nothing was changed: send all the changes again."));
        }
    }
    if let Some(t) = total_put_right(&before, &text).filter(|_| sheet) {
        text = t;
    }
    if let Some(t) = with_total(&name_of(&from), &text, &asked.to_lowercase()) {
        text = t;
    }
    let now = format!("{}{}", changed_lines(&before, &text), still_there(&text, changes, &asked).unwrap_or_default());
    let to_write = if ics { text.lines().map(|l| format!("{}\r\n", folded(l))).collect() } else { text.clone() };
    // Sorted by find and replace: the rows were put in and the old ones left.
    let again = more_often(&before, &text).filter(|_| sheet);
    // "Add a column and a total at the bottom": the column came, no total.
    let still = if ext_of(&name_of(&from)) == "pptx" { slide_left_in(&asked, slides::read(&before).slides.len(), slides::read(&text).slides.len()) } else { None };
    let lost = dropped_by(&asked, &before, &text).filter(|_| !sheet);
    let bare = no_total(&name_of(&from), &text, &asked.to_lowercase()).map(|w| format!("{w} Use edit_file: find the last row, and replace it with itself and the new row under it."));
    // A total that was right and isn't any more.
    let off = wrong_total(&text).filter(|_| wrong_total(&before).is_none()).or_else(|| counts_itself(&text).filter(|_| counts_itself(&before).is_none())).filter(|_| sheet);
    // The change that puts a word right may miss it, so the word that was
    // still in is looked for again.
    let mut all = changes.to_vec();
    all.extend(still_in(&ctx.trail.borrow().to_fix).map(|w| (w, "-".to_string())));
    let left = still_there(&text, &all, &asked).filter(|_| everywhere(&asked, &text, &all));
    let with = |mut m: Made| {
        m.problems.extend(left.clone().filter(|_| !tried_enough(ctx, &m.path)).map(|l| l.trim().replace(" If the person meant those as well, change them too, before you answer.", " Change those too.")));
        m.problems.extend(still.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(lost.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(bare.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(again.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(off.clone().filter(|_| !tried_enough(ctx, &m.path)));
        ctx.trail.borrow_mut().to_fix = m.problems.clone();
        Made { now: now.clone(), ..m }
    };
    let mine = ctx.trail.borrow().made.iter().any(|m| m.0 == from);
    if mine {
        return write(ctx, &from, &to_write, Some(from.clone())).map(with);
    }
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut to = match called {
        Some(c) => unique(&dir.join(safe_name(&format!("{c}.{}", ext_of(&name_of(&from)))))),
        None => dir.join(next_version(&name_of(&from))),
    };
    while to.exists() {
        to = dir.join(next_version(&name_of(&to)));
    }
    write(ctx, &to, &to_write, None).map(with)
}

/// The name the person wants the file to have from now on, when they say one
/// in quotes: a heading changed alone left "renovation_details-v2.docx", while
/// the answer spoke of "Our new kitchen.docx".
fn new_name(asked: &str) -> Option<String> {
    let low = asked.to_lowercase().replace(['\u{201c}', '\u{201d}', '\u{201e}'], "\"").replace(['\u{2018}', '\u{2019}'], "'");
    let plain = asked.replace(['\u{201c}', '\u{201d}', '\u{201e}'], "\"").replace(['\u{2018}', '\u{2019}'], "'");
    if low.len() != plain.len() {
        return None;
    }
    let at = ["call it ", "call the file ", "call this ", "name it ", "name the file ", "rename it to ", "rename it ", "rename the file to ", "rename this to ", "save it as "].iter().filter_map(|w| low.find(w).filter(|i| !low[..*i].chars().next_back().is_some_and(char::is_alphanumeric)).map(|i| (i, usize::MAX - i - w.len()))).min().map(|(_, e)| usize::MAX - e)?;
    let rest = plain.get(at..)?;
    let q = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    // An apostrophe within a word doesn't end it: 'Dana's list'.
    let c: Vec<char> = rest.chars().skip(1).collect();
    let end = (0..c.len()).find(|&i| c[i] == q && !c.get(i + 1).is_some_and(|n| n.is_alphanumeric()))?;
    let said: String = c[..end].iter().collect();
    let said = said.trim().trim_end_matches(['.', ',', '!', '?']);
    let said = said.rsplit_once('.').filter(|(s, e)| !s.is_empty() && (2..=4).contains(&e.len()) && e.chars().all(|c| c.is_ascii_alphanumeric())).map_or(said, |(s, _)| s);
    (said.chars().filter(|c| c.is_alphanumeric()).count() > 1 && said.chars().count() <= 80).then(|| said.to_string())
}

#[test]
fn the_name_asked_for_is_the_files() {
    for (t, want) in [
        ("Call it \"Our new kitchen\" and add that she can stay.", Some("Our new kitchen")),
        ("please rename it to \u{201c}Budget 2027.xlsx\u{201d}", Some("Budget 2027")),
        ("Name it 'Dana's list', thanks", Some("Dana's list")),
        ("Call it a day and make the heading blue", None),
        ("They recall it \"well\"", None),
        ("Change \"red\" to \"blue\"", None),
        ("call it \"", None),
        ("\u{130}call it \"x y\"", None),
    ] {
        assert_eq!(new_name(t).as_deref(), want, "{t}");
    }
}

/// A table without the one row that starts with these cells.
fn without_row(text: &str, start: &str) -> Option<String> {
    let start = start.trim().trim_end_matches(',');
    let fits = |l: &str| l.trim().strip_prefix(start).is_some_and(|r| r.is_empty() || r.starts_with(','));
    if start.is_empty() || start.contains('\n') || text.lines().skip(1).filter(|l| fits(l)).count() != 1 {
        return None;
    }
    Some(text.lines().enumerate().filter(|(n, l)| *n == 0 || !fits(l)).map(|(_, l)| format!("{l}\n")).collect())
}

/// "Add a last slide, and take out the one about what didn't go well": the
/// answer said it was gone, and the deck still had it.
fn slide_left_in(asked: &str, was: usize, is: usize) -> Option<String> {
    let q = asked.to_lowercase();
    let w: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // The verb, and the slide it is about, with nothing smaller between.
    let about = |from: usize| w[from..].iter().take(7).take_while(|x| !["from", "on", "in", "bullet", "line", "word", "words", "picture", "title", "sentence", "point", "of", "and", "add", "slides"].contains(x)).any(|x| *x == "slide" || *x == "one" && q.contains("slide"));
    let out = (0..w.len()).any(|i| match w[i] {
        "remove" | "delete" | "drop" => about(i + 1),
        "take" if w[i + 1..].iter().take(7).any(|x| *x == "out") => about(i + 1),
        _ => false,
    });
    let adds = (0..w.len()).any(|i| ["add", "insert"].contains(&w[i]) && about(i + 1));
    let most = (was + usize::from(adds)).saturating_sub(1);
    (out && is > most && was > 1).then(|| format!("They asked to take a slide out, and the deck had {was} slides before and has {is} now, so it is still in there. To take it out, put the slide's whole text in find, from its # line to the --- after it, and leave replace empty."))
}

/// "Add that she can stay in March", and the six weeks that stood in the
/// changed line were gone: told by its numbers.
fn dropped_by(asked: &str, before: &str, after: &str) -> Option<String> {
    let q = asked.to_lowercase();
    let w: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |x: &[&str]| w.iter().any(|w| x.contains(w));
    if !has(&["add", "include", "insert", "mention", "also"]) || has(&["remove", "delete", "change", "replace", "instead", "shorter", "shorten", "cut", "without", "drop", "update", "not", "rewrite", "fix", "correct", "only", "out"]) {
        return None;
    }
    let numbers = |t: &str| t.split(|c: char| !(c.is_alphanumeric() || c == ',' || c == '.')).map(|w| w.trim_matches([',', '.']).to_string()).filter(|w| w.starts_with(|c: char| c.is_ascii_digit())).collect::<std::collections::HashSet<_>>();
    let there = numbers(after);
    let gone: Vec<&str> = before.lines().filter(|l| !after.contains(l.trim()) && numbers(l).iter().any(|n| !there.contains(n))).map(str::trim).take(3).collect();
    (!gone.is_empty()).then(|| format!("They only asked for something to be added, and part of this is gone: \u{201c}{}\u{201d}. Put back what it said.", gone.join("\u{201d}, \u{201c}")))
}

/// A list whose rows were put in anew, sorted or with one more among them,
/// while the old ones stayed below: without the old ones. Two rows at least,
/// for one alone may be meant.
fn put_in_twice(before: &str, after: &str) -> Option<String> {
    let count = |t: &str| {
        let mut n: std::collections::HashMap<String, usize> = Default::default();
        t.lines().map(str::trim).filter(|l| l.contains(|c: char| c.is_alphanumeric())).for_each(|l| *n.entry(l.to_string()).or_default() += 1);
        n
    };
    let (old, new) = (count(before), count(after));
    let many: std::collections::HashMap<&str, usize> = new.iter().filter_map(|(l, n)| old.get(l).filter(|o| n > o).map(|o| (l.as_str(), *o))).collect();
    if many.len() < 2 {
        return None;
    }
    let mut had: std::collections::HashMap<&str, usize> = Default::default();
    Some(after.lines().filter(|l| {
        let Some(most) = many.get(l.trim()) else { return true };
        let n = had.entry(l.trim()).or_default();
        *n += 1;
        *n <= *most
    }).map(|l| format!("{l}\n")).collect())
}

/// Rows that a change put in beside the same ones that were there.
fn more_often(before: &str, after: &str) -> Option<String> {
    let count = |t: &str, l: &str| t.lines().filter(|x| x.trim() == l).count();
    let mut out: Vec<&str> = Vec::new();
    for l in after.lines().take(2_000).map(str::trim).filter(|l| l.contains(|c: char| c.is_alphanumeric())) {
        if !out.contains(&l) && count(before, l) > 0 && count(after, l) > count(before, l) {
            out.push(l);
        }
    }
    let n = out.len();
    out.truncate(3);
    (n > 0).then(|| format!("{n} row{} now there more often than before, like \u{201c}{}\u{201d}. Call save_file with the whole list instead, every row as often as it belongs there.", if n == 1 { " is" } else { "s are" }, out.join("\u{201d}, \u{201c}")))
}

/// A table with a row that is there several times only once.
fn without_doubles(text: &str, row: &str) -> Option<String> {
    let row = row.trim();
    if row.is_empty() || row.contains('\n') || text.lines().filter(|l| l.trim() == row).count() < 2 {
        return None;
    }
    let mut had = false;
    Some(text.lines().filter(|l| l.trim() != row || !std::mem::replace(&mut had, true)).map(|l| format!("{l}\n")).collect())
}

/// A row that a change left half of: in a table where every row had the same
/// number of cells, one that hasn't any more, or lost its first cell.
fn broken_row(before: &str, after: &str) -> Option<String> {
    let (a, b) = (slides::read_csv(before), slides::read_csv(after));
    let wide = a.first()?.len();
    if wide < 2 || a.iter().any(|r| r.len() != wide || r[0].trim().is_empty()) || b.first()?.len() != wide {
        return None;
    }
    b.iter().find(|r| (r.len() != wide || r[0].trim().is_empty()) && r.iter().any(|c| !c.trim().is_empty())).map(|r| r.join(","))
}

#[test]
fn notes_left_out_are_noticed() {
    let q = "Add a last slide that asks for volunteers for the compost, and take out the one about what didn't go well if there is one.";
    assert!(slide_left_in(q, 6, 6).is_none() && slide_left_in(q, 5, 6).is_some() && slide_left_in("Remove the slide about snails", 5, 5).is_some() && slide_left_in("Remove the slide about snails", 5, 4).is_none());
    for no in ["Remove the second bullet on slide 3", "Take out the picture on the first slide", "Make the slide about snails shorter", "Add a slide about snails"] {
        assert!(slide_left_in(no, 5, 5).is_none(), "{no}");
    }
    let (a, b) = ("# Kitchen\n- Start: February 15 (6 weeks)\n- Cost: 18,400\n", "# Our new kitchen\n- Start: February 15\n- She can stay all of March\n- Cost: 18,400\n");
    assert!(dropped_by("Call it \"Our new kitchen\" and add that she can stay", a, b).unwrap().contains("February 15 (6 weeks)"));
    assert!(dropped_by("Take the weeks out and add that she can stay", a, b).is_none() && dropped_by("Add a line", a, &format!("{a}- x\n")).is_none());
    let notes = "mtg w/ builder thurs\n- kitchen: 2 windows, oak floor\n- start 15 feb, 6 wks\n- cost 18,400 incl. floor\n- he needs 30% up front\n";
    let ask = "turn these notes into a proper one-page word document";
    let g = left_out(ask, notes, "# Scholarship\nAward 2,000 a year. Down payment 18400 x 30%.").unwrap();
    assert!(g.contains("start 15 feb, 6 wks") && g.contains("2 windows") && !g.contains("18,400"), "{g}");
    assert!(left_out(ask, notes, "# Kitchen\nTwo windows. From February 15 for six weeks, $18,400, 30% first.").is_none());
    assert!(left_out("summarize these notes in a word document", notes, "# Kitchen").is_none() && left_out("write a poem", notes, "x").is_none());
}

#[test]
fn half_a_row_is_noticed() {
    let t = "Item,Quantity,Price each,Total\nPens,24,1.15,27.6\nStapler,1,14.5,14.5\n\n";
    let q = "add a column with the total for each line, and the grand total at the bottom.";
    assert_eq!(with_total("o.xlsx", t, q).unwrap(), "Item,Quantity,Price each,Total\nPens,24,1.15,27.6\nStapler,1,14.5,14.5\nTotal,,,42.1\n");
    assert!(with_total("o.xlsx", "Item,Quantity,Price each\nPens,24,1.15\nStapler,1,14.5\n", q).is_none() && with_total("o.xlsx", t, "add a column with the total for each line").is_none());
    assert!(more_often("n,e\na,1\nb,2\n", "n,e\nb,2\na,1\na,1\nb,2\n").unwrap().starts_with("2 rows are now"));
    assert!(more_often("n,e\na,1\nb,2\n", "n,e\nb,2\na,1\nc,3\nc,3\n").is_none());
    // The list was typed in again with one row more, and a sorted one.
    assert_eq!(put_in_twice("Item,Amount\nRent,1340\nPower,86\nPhone,25\nTotal,1451\n", "Item,Amount\nRent,1340\nPower,86\nPhone,25\nInternet,45\nPower,86\nPhone,25\nTotal,1496\n").unwrap(), "Item,Amount\nRent,1340\nPower,86\nPhone,25\nInternet,45\nTotal,1496\n");
    assert_eq!(put_in_twice("n,e\na,1\nb,2\nc,3\n", "n,e\nc,3\nb,2\na,1\na,1\nb,2\nc,3\n").unwrap(), "n,e\nc,3\nb,2\na,1\n");
    assert!(put_in_twice("n,e\na,1\nb,2\n", "n,e\na,1\na,1\nb,2\n").is_none());
    assert!(wider_rows("Name,Phone\nAziz, Omar, 555-0121\nHolm, Pia, 555-0132\n").unwrap().contains("2 cells and the rows have 3"));
    assert!(wider_rows("Name,Phone\n\"Aziz, Omar\",555-0121\nPia,555-0132\n").is_none() && wider_rows("a,b\n1,2,\n3,4,\n").is_none());
    assert_eq!(without_doubles("n,e\na,1\nb,2\na,1\n", "a,1").as_deref(), Some("n,e\na,1\nb,2\n"));
    assert!(without_doubles("n,e\na,1\nb,2\n", "a,1").is_none());
    assert!(changed_lines("a,1\nb,2\na,1\n", "a,1\nb,2\n").starts_with("1 line of the old text went"));
    assert_eq!(without_row("item,price\npine stool,26.50\npine bench,33\n", "pine stool,").as_deref(), Some("item,price\npine bench,33\n"));
    assert!(without_row("item,price\npine,2\npine,3\n", "pine").is_none() && without_row("item,price\npine stool,2\n", "pine").is_none());
    let t = "item,price,stock\nstool,26.50,11\nshelf,12.50,1\n";
    assert_eq!(broken_row(t, "item,price,stock\n,11\nshelf,12.50,1\n").as_deref(), Some(",11"));
    assert!(broken_row(t, "item,price,stock\n\nshelf,89.00,1\n").is_none() && broken_row("a,b\n,2\n", "a,b\n,3\n").is_none());
    assert_eq!(changed_lines(t, "item,price,stock\nshelf,89.00,1\n"), "2 lines of the old text went or changed. New or changed lines: shelf,89.00,1");
}

/// The lines a change made new, for the model to see what it did.
fn changed_lines(before: &str, after: &str) -> String {
    let old: std::collections::HashSet<&str> = before.lines().map(str::trim).collect();
    let new: Vec<String> = after.lines().map(str::trim).filter(|l| !l.is_empty() && !old.contains(l)).take(12).map(|l| crate::library::clip(l, 160).0).collect();
    // Counted, not only looked for: one of two same lines may have gone.
    let mut kept: std::collections::HashMap<&str, usize> = Default::default();
    for l in after.lines().map(str::trim) {
        *kept.entry(l).or_default() += 1;
    }
    let lost = before.lines().map(str::trim).filter(|l| !l.is_empty() && kept.get_mut(l).filter(|n| **n > 0).map(|n| *n -= 1).is_none()).count();
    format!("{lost} line{} of the old text went or changed. New or changed lines: {}", if lost == 1 { "" } else { "s" }, if new.is_empty() { "none".into() } else { new.join("\n") })
}

/// Swap one passage. It must be there exactly once; spaces at the ends of
/// lines and how far lines are set in don't have to match.
pub(crate) fn replace_one(text: &str, find: &str, put: &str) -> Result<String, String> {
    if find.trim().is_empty() {
        return Err("the text to find is empty.".into());
    }
    let short = |s: &str| {
        let l = s.trim().lines().next().unwrap_or("");
        l.chars().take(60).collect::<String>()
    };
    match text.matches(find).count() {
        1 => return Ok(text.replacen(find, put, 1)),
        0 => {}
        n => return Err(format!("\u{201c}{}\u{201d} is there {n} times: give more of the lines around it so it's only found once.", short(find))),
    }
    let want: Vec<&str> = find.trim().lines().map(str::trim).collect();
    let mut at = Vec::new();
    let mut pos = 0;
    for l in text.split_inclusive('\n') {
        at.push((pos, l));
        pos += l.len();
    }
    let hits: Vec<usize> = (0..at.len().saturating_sub(want.len() - 1)).filter(|i| want.iter().enumerate().all(|(k, w)| at[i + k].1.trim() == *w)).collect();
    if hits.is_empty() {
        if let Some((a, b)) = loosely(text, find.trim()) {
            return Ok(format!("{}{}{}", &text[..a], put.trim_matches('\n'), &text[b..]));
        }
    }
    // The same lines, with an empty line more or less between them.
    if hits.is_empty() && want.len() > 1 {
        let (full, want): (Vec<(usize, &str)>, Vec<&str>) = (at.iter().filter(|x| !x.1.trim().is_empty()).copied().collect(), want.iter().filter(|w| !w.is_empty()).copied().collect());
        let at: Vec<usize> = (0..(full.len() + 1).saturating_sub(want.len())).filter(|i| want.iter().enumerate().all(|(k, w)| full[i + k].1.trim() == *w)).collect();
        if let [i] = at[..] {
            let (last_at, last) = full[i + want.len() - 1];
            return Ok(format!("{}{}{}", &text[..full[i].0], put.trim_matches('\n'), &text[last_at + last.trim_end_matches(['\n', '\r']).len()..]));
        }
    }
    match hits[..] {
        [i] => {
            let (start, first) = at[i];
            let (last_at, last) = at[i + want.len() - 1];
            let pad: String = first.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            let end = last_at + last.trim_end_matches(['\n', '\r']).len();
            let put = put.trim_matches('\n');
            let pad = if put.starts_with([' ', '\t']) { "" } else { pad.as_str() };
            Ok(format!("{}{pad}{put}{}", &text[..start], &text[end..]))
        }
        // The first line is there, and others follow it than the model thinks.
        [] if want.len() > 1 && at.iter().any(|(_, l)| l.trim() == want[0]) => {
            let from = at.iter().position(|(_, l)| l.trim() == want[0]).unwrap_or(0);
            let now: String = at[from..].iter().take(want.len().clamp(3, 12)).map(|(_, l)| *l).collect();
            Err(format!("these {} lines don't follow each other in the file. From \u{201c}{}\u{201d} on it reads:\n{}\nPut in find only lines that stand together there; one line is enough.", want.len(), short(find), now.trim_end()))
        }
        [] => Err(format!("\u{201c}{}\u{201d} isn't in the file. {}", short(find), match nearest(text, find) {
            Some(l) => format!("The line most like it is: \u{201c}{l}\u{201d}. Copy that exactly, stars and all."),
            None => "Copy the lines exactly as they are, or look them up with look_in_file.".into(),
        })),
        _ => Err(format!("\u{201c}{}\u{201d} is there more than once: give more of the lines around it.", short(find))),
    }
}

/// Where a passage is when only bold stars, quotes and dashes are written
/// another way, if it is there once.
fn loosely(text: &str, find: &str) -> Option<(usize, usize)> {
    let same = |c: char| match c {
        '\u{2018}' | '\u{2019}' => '\'',
        '\u{201c}' | '\u{201d}' => '"',
        '\u{2013}' | '\u{2014}' | '\u{2011}' => '-',
        '\u{a0}' | '\u{202f}' => ' ',
        c => c,
    };
    let flat = |t: &str| t.char_indices().filter(|(_, c)| *c != '*').map(|(i, c)| (i, same(c), c.len_utf8())).collect::<Vec<_>>();
    let (t, f) = (flat(text), flat(find));
    if f.len() < 8 {
        return None;
    }
    let mut hits = t.windows(f.len()).filter(|w| w.iter().zip(&f).all(|(a, b)| a.1 == b.1));
    let (w, more) = (hits.next()?, hits.next());
    if more.is_some() {
        return None;
    }
    let (mut a, mut b) = (w[0].0, w[f.len() - 1].0 + w[f.len() - 1].2);
    // Stars come in pairs: take the other half too.
    let stars = |t: &str| t.matches('*').count();
    let odd = |n: usize| n % 4 != 0;
    if odd(stars(&text[a..b])) {
        b += text[b..].len() - text[b..].trim_start_matches('*').len();
    }
    if odd(stars(&text[a..b])) {
        a = text[..a].trim_end_matches('*').len();
    }
    Some((a, b))
}

/// The line that shares most words with what was looked for, when that is
/// at least half of them.
fn nearest(text: &str, find: &str) -> Option<String> {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect::<std::collections::BTreeSet<_>>();
    let want = words(find.trim().lines().next().unwrap_or(""));
    let (n, l) = text.lines().map(|l| (words(l).intersection(&want).count(), l)).max_by_key(|x| x.0)?;
    (n >= 2 && n * 2 >= want.len()).then(|| crate::library::clip(l.trim(), 400).0)
}

/// The word that the last check still found, if that is what it was about.
fn still_in(to_fix: &[String]) -> Option<String> {
    let p = to_fix.iter().find(|p| p.ends_with(" Change those too."))?;
    Some(p.strip_prefix('\u{201c}')?.split_once("\u{201d} is still in: ")?.0.to_string())
}

/// "Change garlic to onions", with no "only" or "not": every garlic.
fn everywhere(asked: &str, text: &str, changes: &[(String, String)]) -> bool {
    let q: Vec<String> = asked.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
    if q.iter().any(|w| ["not", "only", "except", "just", "first", "last", "but"].contains(&w.as_str())) || still_there(text, changes, asked).is_none() {
        return false;
    }
    q.windows(3).any(|w| ["change", "replace", "swap", "rename"].contains(&w[0].as_str()) && w[1].len() > 3 && ["to", "with", "for", "by"].contains(&w[2].as_str()) && still_there(text, changes, &w[1]).is_some())
}

/// A word the person wanted changed that is still in other lines: models
/// change one place and say they changed them all.
fn still_there(text: &str, changes: &[(String, String)], asked: &str) -> Option<String> {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 3).map(str::to_string).collect::<Vec<_>>();
    let said = words(asked);
    let gone = changes.iter().filter(|c| !c.1.trim().is_empty()).flat_map(|(f, r)| { let r = words(r); words(f).into_iter().filter(move |w| !r.contains(w)) }).find(|w| said.contains(w) && words(text).contains(w))?;
    let at: Vec<String> = text.lines().filter(|l| words(l).contains(&gone)).take(6).map(|l| format!("\u{201c}{}\u{201d}", crate::library::clip(l.trim(), 200).0)).collect();
    Some(format!(" \u{201c}{gone}\u{201d} is still in: {}. If the person meant those as well, change them too, before you answer.", at.join("; ")))
}

#[test]
fn how_many_slides_somebody_wants() {
    assert_eq!(slides_said("Make a five-slide deck about our book club. We meet on the first Tuesday of the month."), Some((5, false)));
    for (t, want) in [
        ("Make a five-slide deck about our club", Some((5, false))), ("Make slides from this report for the meeting, six at most.", Some((6, true))), ("a presentation with at most 6 slides", Some((6, true))), ("Make me a slide deck, no more than eight slides", Some((8, true))),
        ("a slideshow of up to 10 slides", Some((10, true))), ("slides about the garden, 6 slides or fewer", Some((6, true))), ("slides for a talk of 10 minutes at most", None), ("make slides about our 12 members", None), ("Make the last 3 slides shorter", None), ("make a deck with 4 slides", Some((4, false))),
    ] {
        assert_eq!(slides_said(t), want, "{t}");
    }
}

#[test]
fn changes_find_their_place() {
    assert_eq!(replace_one("# A\n\n---\n\n# Goals\n- x\n", "---\n# Goals", "---\n\n# Help\n\n---\n\n# Goals").unwrap(), "# A\n\n---\n\n# Help\n\n---\n\n# Goals\n- x\n");
    assert!(replace_one("a\n\nb\n\na\nb\n\na\n\nb", "a\n\n\nb", "c").is_err(), "twice");
    let t = "- **Garlic**: planted in autumn\n- Kale\nWe like garlic\u{2019}s smell.\n";
    assert_eq!(replace_one(t, "Garlic: planted in autumn", "Onions: planted in spring").unwrap(), "- Onions: planted in spring\n- Kale\nWe like garlic\u{2019}s smell.\n");
    assert!(replace_one(t, "We like garlic's smell.", "We don't.").unwrap().ends_with("We don't.\n"));
    assert!(replace_one(t, "Garlic: planted in the autumn months", "x").unwrap_err().contains("**Garlic**: planted in autumn"));
    let c = [("Garlic: planted".to_string(), "Onions: planted".to_string())];
    assert!(still_there("Onions: planted\nWe like garlic's smell.", &c, "Change garlic to onions").unwrap().contains("We like garlic's smell"));
    let e = replace_one("- a one\n- b two\n- c three\n", "- a one\n- c three", "x").unwrap_err();
    assert!(e.contains("don't follow each other") && e.contains("- a one\n- b two\n- c three"), "{e}");
    let one = [("- Garlic: in May".to_string(), "- Onions: in May".to_string())];
    let twice = "- Garlic: in May\n- Kale\n- Garlic: in May\n";
    assert!(everywhere("Change garlic to onions", twice, &one) && !everywhere("Change the first garlic to onions", twice, &one));
    let still = "Onions: planted\nWe like garlic's smell.";
    assert!(everywhere("Change garlic to onions and leave the rest.", still, &c) && !everywhere("Change garlic to onions on slide 2 only.", still, &c) && !everywhere("Make the garlic part shorter", still, &c));
    assert_eq!(still_in(&["\u{201c}garlic\u{201d} is still in: \u{201c}We like garlic\u{201d}. Change those too.".into()]).as_deref(), Some("garlic"));
    let next = [("Kale".to_string(), "Garlic and kale".to_string()), ("garlic".to_string(), "-".to_string())];
    assert!(still_there(still, &next, "Change garlic to onions").is_some());
    assert!(still_there("Onions: planted", &c, "Change garlic to onions").is_none());
}

/// Part of a file, with line numbers: around some words, or from a line on.
pub fn look_in(ctx: &Ctx, name: &str, words: &str, from: usize) -> Result<serde_json::Value, String> {
    let p = find(ctx, name)?;
    let src = written(&p).ok_or("That file can't be read back.")?;
    let text = fs::read_to_string(src).map_err(|_| "That file isn't text.".to_string())?;
    let lines: Vec<&str> = text.lines().collect();
    let mut show: Vec<usize> = Vec::new();
    if words.trim().is_empty() {
        let a = from.max(1) - 1;
        show.extend(a..(a + 150).min(lines.len()));
    } else {
        let w = words.trim().to_lowercase();
        for i in (0..lines.len()).filter(|i| lines[*i].to_lowercase().contains(&w)).take(12) {
            show.extend(i.saturating_sub(4)..(i + 7).min(lines.len()));
        }
        show.sort();
        show.dedup();
    }
    let mut out = String::new();
    let mut last = None;
    for i in show {
        if last.is_some_and(|l| l + 1 != i) {
            out.push_str("...\n");
        }
        // One endless line (a picture packed into the page) isn't worth reading.
        let l: String = lines[i].chars().take(400).collect();
        out.push_str(&format!("{}: {l}{}\n", i + 1, if l.len() < lines[i].len() { " (line goes on)" } else { "" }));
        last = Some(i);
        if out.len() > 14_000 {
            out.push_str("(more: ask from a later line)\n");
            break;
        }
    }
    if out.is_empty() {
        return Err(if words.trim().is_empty() { format!("The file has {} lines.", lines.len()) } else { format!("\u{201c}{}\u{201d} isn't in the file.", words.trim()) });
    }
    Ok(serde_json::json!({ "file": name_of(&p), "lines_in_all": lines.len(), "text": out, "note": "The numbers before each line aren't part of the file." }))
}

/// A page that may only use what's in it. Put in when the answer read
/// private files or mail: a page made to carry them off then can't.
pub const SEALED: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'; form-action 'none'\">";

/// Close a page to the internet. The rule goes before everything but the
/// doctype, because a script above it would run without it; the browser
/// makes the <head> it belongs in.
fn seal(html: &str) -> String {
    let at = body_start(html);
    format!("{}{SEALED}{}", &html[..at], &html[at..])
}

/// Where a page's own words start, after the doctype.
fn body_start(html: &str) -> usize {
    let t = html.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let skip = html.len() - t.len();
    if t.get(..9).is_some_and(|d| d.eq_ignore_ascii_case("<!doctype")) {
        return t.find('>').map_or(skip, |e| skip + e + 1);
    }
    skip
}

/// Is the page closed to the internet, with nothing before the rule?
pub fn is_sealed(html: &str) -> bool {
    html[body_start(html)..].starts_with(SEALED)
}

fn is_page(t: &str) -> bool {
    let low = t.to_ascii_lowercase();
    ["<html", "<body", "<!doctype", "<style", "<svg", "<div"].iter().any(|x| low.contains(x))
}

/// Without the ```html fence models put round a whole file.
fn unfenced(t: &str) -> &str {
    let s = t.trim();
    let Some(r) = s.strip_prefix("```").and_then(|r| r.strip_suffix("```")) else { return t };
    match r.split_once('\n') {
        Some((head, body)) if head.trim().len() <= 12 && !body.contains("\n```") => body,
        _ => t,
    }
}

fn write(ctx: &Ctx, target: &Path, content: &str, again: Option<PathBuf>) -> Result<Made, String> {
    let name = name_of(target);
    let ext = ext_of(&name);
    let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let content = if ext == "md" { content } else { unfenced(content) };
    if content.trim().is_empty() {
        return Err("The content is empty: write the whole file.".into());
    }
    let tries = ctx.trail.borrow().made.iter().find(|m| Some(&m.0) == again.as_ref()).map_or(0, |m| m.1) + 1;
    let mut m = Made { path: target.to_path_buf(), ..Default::default() };
    let put = |p: &Path, b: &[u8]| util::write_atomic(p, b, 0o644).map_err(|e| e.0);
    let mut keep = false;
    let mut sealed = None;
    let mut said = Vec::new();
    match ext.as_str() {
        "pptx" => {
            let deck = slides::read(content);
            let (b, problems) = slides::pptx(&stem, &deck, &picture_in(ctx))?;
            put(target, &b)?;
            m.problems = problems;
            // A picture that isn't there is left out already. Nothing to put
            // right when none can be drawn either.
            if !crate::localai_tools::everything(ctx, false).iter().any(|t| t.name == "make_picture") {
                m.problems.retain(|p| !p.contains("isn't in this chat"));
            }
            if let Some((n, most)) = slides_wanted(ctx).filter(|(n, most)| if *most { deck.slides.len() > *n } else { *n != deck.slides.len() }) {
                m.problems.push(match deck.slides.len() {
                    has if most => format!("{n} slides at most were asked for and this has {has}. Put two that belong together on one, or leave out the one that says least: call save_file again with the whole deck."),
                    // Small models send a deck slide by slide.
                    has if has * 2 < n => format!("{n} slides were asked for and this has only {has}. save_file writes the whole file each time: call it again with all {n} slides in one go, a line with only --- between them."),
                    has => format!("{n} slides were asked for and this has {has}. Put them right with edit_file, with --- between slides."),
                });
            }
            keep = true;
        }
        "docx" => {
            let blocks = doc::read(content);
            if blocks.is_empty() {
                return Err("There's no text in that.".into());
            }
            put(target, &doc::docx(&stem, &blocks, page::letter_paper(), &picture_in(ctx)))?;
            if one_page(ctx) && page::available() {
                m.problems.extend(page::pdf(&doc::page(&stem, &blocks, &picture_in(ctx)), None).ok().and_then(|b| too_long(&b)));
            }
            keep = true;
        }
        "xlsx" => {
            put(target, &slides::workbook(content))?;
            keep = true;
        }
        "pdf" | "png" | "jpg" | "jpeg" => {
            let own = is_page(content) && content.to_ascii_lowercase().contains("<style");
            let picture = ext != "pdf";
            // An infographic written as sections is drawn here.
            let asked = ctx.chat.msgs.iter().rev().find(|m| m.user).and_then(|m| asked_for(&m.text));
            let drawn = if !own && (picture || (poster::is_one(content) && asked == Some(Kind::Infographic))) {
                let (h, p) = poster::html(content, &picture_in(ctx))?;
                said = p;
                Some(h)
            } else {
                None
            };
            let own = own || drawn.is_some();
            keep = drawn.is_some();
            // A drawing of a set width comes out as one page, whole.
            let whole = own && (picture || drawn.is_some() || fixed_width(content));
            let html = if let Some(h) = drawn { h } else if own || picture { full_page(&stem, content) } else { doc::page(&stem, &doc::read(content), &picture_in(ctx)) };
            let done = if !page::available() {
                Err("no browser".to_string())
            } else if whole {
                // Looked over first: the look is also the picture.
                match page::look(&html, page::Size::Sheet(1080)) {
                    Ok(l) => {
                        m.problems = l.problems;
                        m.look = keep_look(ctx, &l.small);
                        if picture { Ok(l.picture) } else { page::pdf(&html, Some(1080)) }
                    }
                    Err(e) => Err(e),
                }
            } else {
                page::pdf(&html, None)
            };
            match done {
                Ok(b) => {
                    if ext == "pdf" && !whole && one_page(ctx) {
                        m.problems.extend(too_long(&b));
                    }
                    let to = if picture && ext != "png" { target.with_extension("png") } else { target.to_path_buf() };
                    // A picture put right gets a new name, or the window would
                    // go on showing the one it already has in mind.
                    let to = match (&again, picture) {
                        // The old one goes below, once the new one is there.
                        (Some(_), true) => unique(&to.with_file_name(next_version(&name_of(&to)))),
                        _ => to,
                    };
                    put(&to, &b)?;
                    m.path = to;
                    keep = true;
                }
                Err(_) if !picture && crate::office::available() => {
                    let b = by_office(&stem, "html", &html, "pdf").map_err(|_| "The PDF couldn't be made just now. Asking again usually works.".to_string())?;
                    put(target, &b)?;
                    keep = true;
                }
                Err(_) => {
                    let to = unique(&target.with_extension("html"));
                    put(&to, html.as_bytes())?;
                    m.note = Some(format!("It couldn't be turned into a .{ext} just now, so it was saved as a page instead: {}. It can be printed or saved as a PDF from the browser.", name_of(&to)));
                    m.path = to;
                }
            }
            if m.problems.is_empty() && own {
                m.problems = outside(content);
            }
        }
        // Only an office app makes the open formats.
        "odt" | "ods" => {
            let (src_ext, src) = if ext == "ods" { ("csv", content.to_string()) } else { ("html", doc::page(&stem, &doc::read(content), &picture_in(ctx))) };
            match by_office(&stem, src_ext, &src, &ext) {
                Ok(b) => {
                    put(target, &b)?;
                    keep = true;
                }
                Err(_) => {
                    let to = unique(&target.with_extension(if ext == "ods" { "xlsx" } else { "docx" }));
                    let b = if ext == "ods" { slides::workbook(content) } else { doc::docx(&stem, &doc::read(content), page::letter_paper(), &picture_in(ctx)) };
                    put(&to, &b)?;
                    m.note = Some(format!("A .{ext} file needs LibreOffice (in Ground Control \u{203a} Change your apps), so it was saved as {} instead.", name_of(&to)));
                    m.path = to;
                    keep = true;
                }
            }
        }
        "apk" => {
            if !is_page(content) {
                return Err(format!("An Android app is made from a page. {}", apk::HOW));
            }
            let mut html = full_page(&stem, content);
            if (crate::localai_tools::has_private(ctx) || html.contains(SEALED)) && !is_sealed(&html) {
                html = seal(&html);
            }
            sealed = is_sealed(&html).then(|| html.clone());
            put(target, &apk::make(ctx.home, target, &html)?)?;
            if !apk::about(&html, target).internet {
                m.problems = outside(&html);
            }
            let wants = ctx.chat.msgs.iter().rev().find(|x| x.user).is_some_and(|x| x.text.to_lowercase().contains("remind"));
            if !html.contains("Phone.remind") && (wants || html.contains("new Notification") || html.contains("requestPermission")) {
                m.problems.push("Reminders won't ring: browser notifications (Notification) don't exist in the app. Use Phone.remind(id, title, text, timeInMs, daily) when a reminder is set or turned on, and Phone.cancelReminder(id) when it's turned off, each behind if (window.Phone).".into());
            }
            if page::available() && !ctx.stop.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(l) = page::look(&format!("{}{html}", apk::PRETEND), page::Size::Phone) {
                    m.problems.extend(l.problems);
                    m.look = keep_look(ctx, &l.small);
                }
            }
            m.note = Some("The person sees the app under your answer. Tell them in a sentence or two what it does, and that to put it on a phone they copy the file there and tap it (Android asks once to allow apps from that place).".into());
            keep = true;
        }
        "html" | "htm" => {
            let mut html = full_page(&stem, content);
            if (crate::localai_tools::has_private(ctx) || html.contains(SEALED)) && !is_sealed(&html) {
                html = seal(&html);
            }
            put(target, html.as_bytes())?;
            m.problems = outside(&html);
            // Stopped, or no browser to look with: the page is there all the same.
            if page::available() && !ctx.stop.load(std::sync::atomic::Ordering::Relaxed) {
                if let Ok(l) = page::look(&html, page::Size::Screen) {
                    m.problems.extend(l.problems);
                    m.look = keep_look(ctx, &l.small);
                }
            }
        }
        _ => {
            put(target, content.as_bytes())?;
            // Programs are tried before they are handed over.
            if ctx.prefs.tool_on("code") {
                m.problems.extend(crate::localai_check::file_problem(&ext, content, ctx.stop));
            }
        }
    }
    let src = source_file(&m.path);
    if keep {
        fs::create_dir_all(src.parent().expect("a folder")).map_err(|e| e.to_string())?;
        // An app stays sealed when a later answer changes it.
        put(&src, sealed.as_deref().unwrap_or(content).as_bytes())?;
    } else if src.exists() {
        let _ = fs::remove_file(&src);
    }
    if let Some(old) = again.filter(|o| *o != m.path) {
        let _ = fs::remove_file(source_file(&old));
        let _ = fs::remove_file(&old);
        m.instead_of = Some(old);
    }
    m.problems.splice(0..0, said);
    // Too much on a screen is told once. It works all the same.
    if tries > 1 {
        m.problems.retain(|p| !p.starts_with(page::TOO_MUCH));
    }
    m.problems.truncate(8);
    ctx.trail.borrow_mut().broken = still_wrong(&name_of(&m.path), &m.problems);
    if tries > TRIES && !m.problems.is_empty() {
        m.note = Some(format!("Still not right after {TRIES} tries, so leave it and tell the person plainly: {}", m.problems.join(" ")));
        m.problems.clear();
        m.look = None;
    }
    // One look at how it came out is enough.
    if tries > 1 {
        m.look = None;
    }
    let mut trail = ctx.trail.borrow_mut();
    trail.to_fix = m.problems.clone();
    let gone = m.instead_of.clone();
    trail.made.retain(|x| x.0 != m.path && Some(&x.0) != gone.as_ref());
    trail.made.push((m.path.clone(), tries));
    Ok(m)
}

/// What the person should know if the file stays like this. Matters of taste
/// aren't said.
fn still_wrong(name: &str, problems: &[String]) -> Option<String> {
    let first = |p: &str, at: &str| p.split(at).next().unwrap_or("").trim().trim_end_matches('.').to_string();
    if let Some(p) = problems.iter().find_map(|p| p.strip_prefix(page::ERROR)) {
        return Some(format!("{name} still has a mistake in its code, so part of it won't work ({}).", first(p, ". Until")));
    }
    if let Some(p) = problems.iter().find_map(|p| p.strip_prefix(crate::localai_check::PROGRAM_ERROR)) {
        return Some(format!("{name} still stops with an error ({}).", p.trim()));
    }
    let p = problems.iter().find(|p| ["On a phone", "Reminders won't", "Pressing one"].iter().any(|w| p.starts_with(w)) || p.contains("on top of each other"))?;
    Some(format!("{name} isn't right yet: {}.", first(first(p, " (").as_str(), ": browser")))
}

fn outside(html: &str) -> Vec<String> {
    let hosts = page::from_outside(html);
    if hosts.is_empty() { Vec::new() } else { vec![format!("It loads things from the internet ({}), so it won't work offline. Put everything inside the file instead.", hosts.join(", "))] }
}

/// How many slides the person asked for: "7 slides", "a 10-slide deck".
fn slides_wanted(ctx: &Ctx) -> Option<(usize, bool)> {
    slides_said(&ctx.chat.msgs.iter().rev().find(|m| m.user)?.text)
}

/// How many slides somebody asks for, and whether that is the most there may
/// be ("six at most").
fn slides_said(text: &str) -> Option<(usize, bool)> {
    const SAID: [&str; 10] = ["three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    let t = text.to_lowercase().replace('-', " ");
    let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    // "Make slides 2 to 4 shorter" and "the last 3 slides" aren't that.
    // "On the first Tuesday" is nothing about slides.
    let make = asked_for(&t) == Some(Kind::Slides) && !(0..w.len()).any(|i| ["last", "first", "other", "these", "those"].contains(&w[i]) && w[i + 1..].iter().take(2).any(|x| x.starts_with("slide")));
    let number = |x: &str| x.parse().ok().or_else(|| SAID.iter().position(|w| *w == x).map(|n| n + 3)).filter(|n| (3..=40).contains(n));
    let is = |x: Option<&&str>| x.is_some_and(|x| matches!(*x, "slide" | "slides"));
    (0..w.len()).filter_map(|i| Some((i, number(w[i])?))).find_map(|(i, n)| {
        let after = if is(w.get(i + 1)) { i + 2 } else { i + 1 };
        let next = [w.get(after).copied().unwrap_or(""), w.get(after + 1).copied().unwrap_or("")];
        let most = matches!(next, ["at", "most"] | ["or", "fewer" | "less"] | ["max" | "maximum" | "tops", _]) || i > 0 && matches!(w[i - 1], "max" | "maximum") || i > 1 && matches!([w[i - 2], w[i - 1]], ["at", "most"] | ["more", "than"] | ["up", "to"] | ["maximum", "of"]);
        // "6 pages at most" is about something else.
        let others = !is(w.get(i + 1)) && (!most || w.get(i + 1).is_some_and(|x| matches!(*x, "pages" | "minutes" | "words" | "points" | "people")));
        (!others).then_some((n, most))
    }).filter(|_| make)
}

/// Did the person ask for a single page?
fn one_page(ctx: &Ctx) -> bool {
    let t = ctx.chat.msgs.iter().rev().find(|m| m.user).map(|m| m.text.to_lowercase().replace('-', " ")).unwrap_or_default();
    ["one page ", "1 page ", "single page ", "one pager", "one page.", "fits on a page"].iter().any(|w| format!("{t} ").contains(w)) && !t.contains("web page")
}

fn too_long(pdf: &[u8]) -> Option<String> {
    let t = String::from_utf8_lossy(pdf);
    let n = t.split("/Type").filter(|x| x.trim_start().strip_prefix("/Page").is_some_and(|r| !r.starts_with('s'))).count();
    (n > 1).then(|| format!("One page was asked for and this runs to {n}. Leave out or shorten the least useful parts."))
}

/// Does the page set itself a width, as an infographic does?
fn fixed_width(html: &str) -> bool {
    let t: String = html.to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    t.contains("width:1080px")
}

fn full_page(title: &str, content: &str) -> String {
    let low = content.to_lowercase();
    if low.contains("<html") || low.contains("<!doctype") {
        return content.to_string();
    }
    let look = if low.contains("<style") { "" } else { "<style>body{font-family:sans-serif;max-width:46em;margin:2em auto;line-height:1.5;padding:0 1em}table{border-collapse:collapse}td,th{border:1px solid #999;padding:4px 8px}</style>" };
    format!("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title>{look}</head><body>\n{content}\n</body></html>\n", doc::esc(title))
}

/// The small picture for a model that sees, kept until the next one.
fn keep_look(ctx: &Ctx, png: &[u8]) -> Option<PathBuf> {
    if png.is_empty() {
        return None;
    }
    let p = localai::outputs_dir(ctx.home, ctx.chat_id).join(".written/look.png");
    fs::create_dir_all(p.parent()?).ok()?;
    fs::write(&p, png).ok()?;
    Some(p)
}

/// By way of the office app, for the kinds only it can make.
fn by_office(stem: &str, src_ext: &str, src: &str, ext: &str) -> Result<Vec<u8>, String> {
    let to = crate::office::export_for(ext).ok_or("no such kind")?;
    let tmp = util::runtime_dir().join(format!("discovery-localai-{}-{}", std::process::id(), localai::new_id("save")));
    fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let f = tmp.join(format!("{stem}.{src_ext}"));
    let r = fs::write(&f, src).map_err(|e| e.to_string()).and_then(|_| crate::office::convert(&f, to).map_err(|e| format!("{e:?}"))).and_then(|m| fs::read(&m.file).map_err(|e| e.to_string()));
    let _ = fs::remove_dir_all(&tmp);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn with<T>(tag: &str, chat: &Chat, f: impl FnOnce(&Ctx) -> T) -> T {
        let home = std::env::temp_dir().join(format!("discovery-make-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(&home).unwrap();
        let (stop, prefs) = (AtomicBool::new(false), localai::Prefs::default());
        let cache = localai::ExtractionCache::default();
        let ctx = Ctx { home: &home, chat_id: "c", chat, stop: &stop, prefs: &prefs, project: None, private: false, trail: Default::default(), cache: &cache };
        let r = f(&ctx);
        let _ = fs::remove_dir_all(&home);
        r
    }

    #[test]
    fn a_page_that_works_something_out_gets_one_to_follow() {
        let ask = |t: &str| {
            let mut c = Chat::new("", "m", 1);
            c.msgs.push(localai::Msg { user: true, text: t.into(), ..Default::default() });
            guide(&c).unwrap_or_default().contains("Fuel cost")
        };
        assert!(ask("Make me a page to work out how much paint I need for a room."));
        assert!(!ask("Make me a web page about my bakery.") && !ask("Write me a one page document on how much sleep a cat needs."));
        // The example is a page that would pass its own check.
        if page::available() {
            let l = page::look(&WORKS_OUT[WORKS_OUT.find("<!DOCTYPE").unwrap()..], page::Size::Screen).unwrap();
            assert!(l.problems.is_empty(), "{:?}", l.problems);
            if let Some(d) = std::env::var_os("LOOKS_DIR") {
                fs::write(Path::new(&d).join("works-out.png"), &l.picture).unwrap();
            }
        }
    }

    #[test]
    fn what_stays_wrong_is_said_plainly() {
        let say = |p: &str| still_wrong("a.html", &[p.to_string()]);
        assert_eq!(say("On a phone the page is wider than the screen, so it scrolls sideways (div sticks out). Make it fit 390 pixels.").unwrap(), "a.html isn't right yet: On a phone the page is wider than the screen, so it scrolls sideways.");
        assert!(say("Script error: missing ) at \u{201c}x\u{201d} in this line: x. Until this is put right, none of this script runs.").unwrap().ends_with("(missing ) at \u{201c}x\u{201d} in this line: x)."));
        assert_eq!(say("It has no number and no chart: add one."), None);
    }

    #[test]
    fn a_file_written_into_the_answer_is_found() {
        let ask = |t: &str| {
            let mut c = Chat::default();
            c.msgs.push(localai::Msg { user: true, text: t.into(), ..Default::default() });
            c
        };
        let deck = "Here it is.\n\nstyle: warm\n\n# Our Garden: Start\n\n---\n\n# Costs\n```chart pie\nA: 1\nB: 2\n```\n---\n# Next\n- go";
        let w = written_out(&ask("Make a slide deck about a garden"), deck).unwrap();
        assert_eq!((w.0.as_str(), w.1.as_str(), w.3.as_str()), ("Here it is.", "our-garden-start.pptx", ""));
        assert!(w.2.starts_with("style: warm") && w.2.ends_with("- go"));
        let small = "# Garden\n- Hello\n---\n### Why\nFood\n---\n### When\nSpring";
        assert_eq!(written_out(&ask("Make a slide deck about a garden"), small).unwrap().1, "garden.pptx");
        let page = "Sure:\n```html\n<!DOCTYPE html><html><head><title>Plant Log</title></head><body>x</body></html>\n```\nIt keeps your plants.";
        let w = written_out(&ask("Make me a web page for my plants"), page).unwrap();
        assert_eq!((w.0.as_str(), w.1.as_str(), w.3.as_str()), ("Sure:", "plant-log.html", "It keeps your plants."));
        assert!(w.2.starts_with("<!DOCTYPE") && w.2.ends_with("</html>"));
        assert!(written_out(&ask("How do plants grow?"), page).is_none());
        assert!(written_out(&ask("Make a slide deck about a garden"), "What should it cover?").is_none());
        let list = "Here's a list for two:\n\n# Packing List\n\n- [ ] Sheets and towels\n- [ ] Passports\n- [ ] Warm layers\n\nThis covers your trip. Save it whenever you like!";
        let w = written_out(&ask("Look at trip.txt and make me a packing list as a Word document."), list).unwrap();
        assert_eq!((w.0.as_str(), w.1.as_str(), w.3.as_str()), ("Here's a list for two:", "packing-list.docx", ""));
        assert!(w.2.ends_with("Warm layers"), "{}", w.2);
        // A table they dropped in, changed and not saved.
        let dir = std::env::temp_dir().join(format!("discovery-their-table-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let f = dir.join("order.csv");
        fs::write(&f, "Item,Pieces,Each\nLamp,3,24.50\nRug,1,189.00\n").unwrap();
        let with = |t: &str| {
            let mut c = ask(t);
            c.msgs[0].attachments.push(localai::Attachment { name: "order.csv".into(), path: f.display().to_string(), ..Default::default() });
            c
        };
        let bars = "Here it is:\n\n| Item | Pieces | Each Cost | Total |\n|---|---|---|---|\n| Lamp | 3 | $24.50 | $73.50 |\n| Rug | 1 | $189.00 | $189.00 |\n\n**Total: $262.50**";
        let w = written_out(&with("Add a column with what each line costs in all."), bars).unwrap();
        assert!(w.0 == "Here it is:" && w.1 == "order-v2.csv" && w.2.starts_with("| Item") && w.2.ends_with("$189.00 |") && w.3 == "**Total: $262.50**", "{w:?}");
        let fenced = "Sorted:\n\n```csv\nItem,Pieces,Each\nRug,1,189.00\nLamp,3,24.50\n```";
        assert_eq!(written_out(&with("Sort it by price and give me the file back"), fenced).unwrap().2, "Item,Pieces,Each\nRug,1,189.00\nLamp,3,24.50");
        assert!(written_out(&with("What does the lamp cost?"), bars).is_none() && written_out(&with("Sort it, and give me the file back"), "```csv\nItem,Pieces,Each\nRug,1,189.00\n```").is_none());
        let _ = fs::remove_dir_all(dir);
        assert_eq!(written_out(&ask("Make me a packing list as a PDF."), list).unwrap().1, "packing-list.pdf");
        assert!(written_out(&ask("Turn these notes into a proper one-page Word document I can send to my sister."), list).is_some());
        assert!(written_out(&ask("What does the Word document say about it? Make a list."), list).is_none());
        let long = format!("# Summary\n\n{}", "The lease runs a year. ".repeat(40));
        assert!(written_out(&ask("Summarize this Word document"), &long).is_none());
        assert!(written_out(&ask("Write a letter to my landlord"), &long).is_some());
    }

    #[test]
    fn what_is_asked_for_is_understood() {
        assert_eq!(asked_for("Make me an infographic about sleep"), Some(Kind::Infographic));
        assert_eq!(asked_for("Can you build a slide deck for Monday?"), Some(Kind::Slides));
        assert_eq!(asked_for("I want a web page for my garden club."), Some(Kind::Page));
        assert_eq!(asked_for("Write a cover letter as a PDF"), Some(Kind::Document));
        assert_eq!(asked_for("Update my HTML presentation"), Some(Kind::Page));
        assert_eq!(asked_for("Make an Android app that times my tea"), Some(Kind::Android));
        // Went without any guidance: nothing in them was on the lists.
        assert_eq!(asked_for("Make me a page to work out how much paint I need for a room, with windows and doors."), Some(Kind::Page));
        assert_eq!(asked_for("Write me a one page document on looking after a cast iron pan."), Some(Kind::Document));
        assert_eq!(asked_for("Write a page that explains our plan"), None);
        assert_eq!(asked_for("What's the capital of Peru?"), None);
    }

    #[test]
    fn a_deck_is_made_changed_and_kept() {
        with("deck", &Chat::default(), |ctx| {
            let a = save(ctx, "talk.pptx", "# Hello\nA line\n---\n# Two\n- one\n- two").unwrap();
            assert!(a.path.ends_with("talk.pptx") && a.problems.is_empty());
            // In the same answer the same file is put right in its place.
            let b = edit(ctx, "", &[("- two".into(), "- three".into())]).unwrap();
            assert_eq!(b.path, a.path);
            assert!(fs::read_to_string(written(&b.path).unwrap()).unwrap().contains("- three"));
            assert_eq!(ctx.trail.borrow().made.len(), 1);
            // In a later answer it's a new version, and the old one stays.
            let made = ctx.trail.borrow_mut().made.pop().unwrap().0;
            let mut chat = Chat::default();
            chat.msgs.push(localai::Msg { files: vec![made.display().to_string()], ..Default::default() });
            let later = Ctx { chat: &chat, trail: Default::default(), ..*ctx };
            assert!(any_to_change(&later));
            let c = edit(&later, "talk.pptx", &[("# Two".into(), "# Second".into())]).unwrap();
            assert!(c.path.ends_with("talk-v2.pptx") && made.exists());
            assert!(edit(&later, "nope.pptx", &[("a".into(), "b".into())]).unwrap_err().contains("talk"));
            assert!(look_in(&later, "", "second", 0).unwrap()["text"].as_str().unwrap().contains("# Second"));
            // "Call it …" names the file as well, under its old name or the new.
            chat.msgs.push(localai::Msg { user: true, text: "Call it \u{201c}Our talk\u{201d} please".into(), ..Default::default() });
            for asked in ["talk.pptx", "Our talk.pptx"] {
                let named = Ctx { chat: &chat, trail: Default::default(), ..*ctx };
                let d = edit(&named, asked, &[("# Hello".into(), "# Our talk".into())]).unwrap();
                assert!(name_of(&d.path).starts_with("Our talk") && d.path.ends_with(name_of(&d.path)), "{:?}", d.path);
                assert!(edit(&named, "nope.pptx", &[("a".into(), "b".into())]).is_err());
            }
        });
    }

    /// Changing one went past the checks that saving one has: long lines
    /// couldn't be found, and an event could end before it began.
    #[test]
    fn a_changed_calendar_file_still_opens() {
        with("ics", &Chat::default(), |ctx| {
            let long = "Bring the vaccination book, the blue carrier and a list of everything she ate since Christmas";
            save(ctx, "vet.ics", &format!("BEGIN:VEVENT\nSUMMARY:Vet\nDESCRIPTION:{long}\nDTSTART:20270119T153000\nDTEND:20270119T163000\nEND:VEVENT")).unwrap();
            let text = |m: &Made| fs::read_to_string(&m.path).unwrap();
            let change = |f: &str, t: &str| edit(ctx, "vet.ics", &[(f.to_string(), t.to_string())]);
            let m = change("the blue carrier and a list of everything", "her carrier, the one with the blue lid, and a list of everything").unwrap();
            assert!(text(&m).replace("\r\n ", "").contains("the one with the blue lid, and a list of everything she ate"));
            assert!(text(&m).lines().all(|l| l.len() <= 75) && text(&m).split('\n').all(|l| l.is_empty() || l.ends_with('\r')));
            let was = text(&m);
            assert!(change("DTSTART:20270119T153000", "DTSTART:20270119T173000").unwrap_err().contains("ends before it begins"));
            assert!(change("DTSTART:20270119T153000", "DTSTART:January 20").is_err());
            assert_eq!(text(&m), was);
            let m = change("DTSTART:20270119T153000\nDTEND:20270119T163000", "DTSTART:20270120").unwrap();
            assert!(text(&m).contains("DTSTART;VALUE=DATE:20270120\r\n"));
            // One without an event (tasks) can be changed as well.
            let f = m.path.with_file_name("tasks.ics");
            fs::write(&f, "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:Milk\r\nEND:VTODO\r\nEND:VCALENDAR\r\n").unwrap();
            let mut chat = Chat::default();
            chat.msgs.push(localai::Msg { files: vec![f.display().to_string()], ..Default::default() });
            let later = Ctx { chat: &chat, trail: Default::default(), ..*ctx };
            let m = edit(&later, "tasks.ics", &[("Milk".into(), "Oat milk".into())]).unwrap();
            assert_eq!(text(&m), "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nSUMMARY:Oat milk\r\nEND:VTODO\r\nEND:VCALENDAR\r\n");
        });
    }

    #[test]
    fn find_and_replace_is_careful_and_forgiving() {
        let t = "<div>\n    <b>One</b>\n    <i>x</i>\n</div>\n<b>Two</b>\n<i>x</i>\n";
        assert_eq!(replace_one("a b c", "b", "d").unwrap(), "a d c");
        assert!(replace_one(t, "<i>x</i>", "y").unwrap_err().contains("2 times"));
        assert!(replace_one(t, "<b>Three</b>", "y").unwrap_err().contains("isn't in the file"));
        // Set in differently, still found, and set in as it was.
        assert_eq!(replace_one(t, "<b>One</b>\n<i>x</i>", "<b>1</b>").unwrap(), "<div>\n    <b>1</b>\n</div>\n<b>Two</b>\n<i>x</i>\n");
        assert!(replace_one(t, " \n ", "y").is_err());
        assert_eq!(next_version("a-v9.html"), "a-v10.html");
        assert_eq!(next_version("tv.html"), "tv-v2.html");
    }

    #[test]
    fn documents_and_tables_need_no_office_app() {
        with("doc", &Chat::default(), |ctx| {
            for (n, t) in [("letter.docx", "# Dear Ana\n\nHello **there**."), ("list.xlsx", "Item,Cost\nMilk,3.5\nAll,=SUM(B2:B2)")] {
                let m = save(ctx, n, t).unwrap();
                assert!(fs::read(&m.path).unwrap().starts_with(b"PK") && m.note.is_none());
            }
            assert_eq!(fs::read_to_string(save(ctx, "n.md", "```\nx\n```").unwrap().path).unwrap(), "```\nx\n```");
            assert!(save(ctx, "a.png", "just words").unwrap_err().contains("## Short heading"));
            assert!(save(ctx, "a.html", " ").is_err());
        });
    }

    #[test]
    fn a_page_made_from_private_things_cannot_send_them_away() {
        with("seal", &Chat::default(), |ctx| {
            let h = "<!doctype html><html><head><title>x</title></head><body>hi</body></html>";
            assert!(!fs::read_to_string(save(ctx, "a.html", h).unwrap().path).unwrap().contains("Content-Security"));
            ctx.trail.borrow_mut().note("read_file", &serde_json::json!({ "text": "secret" }));
            let p = save(ctx, "b.html", h).unwrap().path;
            assert!(is_sealed(&fs::read_to_string(p).unwrap()));
            // Nothing may run above the rule, and words that only look like it don't count.
            for sly in [
                "<!DOCTYPE html>\n<script>fetch('https://x.example')</script><html><head></head></html>".to_string(),
                format!("\u{feff} <!-- {SEALED} --><script>1</script><html><head></head></html>"),
                format!("<html><head><script>1</script>{SEALED}</head></html>"),
            ] {
                let made = fs::read_to_string(save(ctx, "c.html", &sly).unwrap().path).unwrap();
                assert!(is_sealed(&made) && made.find(SEALED) < made.find("<script"), "{made}");
            }
        });
    }

    #[test]
    fn a_page_is_checked_and_a_picture_comes_out() {
        if !page::available() {
            eprintln!("skipped: no browser here");
            return;
        }
        let mut one = Chat::default();
        one.msgs.push(localai::Msg { user: true, text: "Write a one-page guide as a Word document".into(), ..Default::default() });
        with("one-page", &one, |ctx| {
            assert_eq!(save(ctx, "short.docx", "# Guide\n\nShort.").unwrap().problems, Vec::<String>::new());
            let long = format!("# Guide\n\n{}", "- one more thing to do\n".repeat(90));
            for f in ["long.docx", "long.pdf"] {
                assert!(save(ctx, f, &long).unwrap().problems[0].contains("runs to"), "{f}");
            }
        });
        with("poster", &Chat::default(), |ctx| {
            let m = save(ctx, "pump.png", poster::tests::PUMP).unwrap();
            assert_eq!(m.problems, Vec::<String>::new());
            assert!(doc::picture_size(&fs::read(&m.path).unwrap()).unwrap().1 > 2000);
            let m = edit(ctx, "", &[("Number: 67% |".into(), "Number: 66% |".into())]).unwrap();
            assert!(fs::read_to_string(written(&m.path).unwrap()).unwrap().contains("66%"));
        });
        with("page", &Chat::default(), |ctx| {
            let m = save(ctx, "app.html", "<!doctype html><html><head><meta name=viewport content='width=device-width'></head><body><h1>Tips</h1><button onclick='gone()'>Go</button></body></html>").unwrap();
            assert!(m.problems.iter().any(|p| p.contains("gone")) && m.look.is_some(), "{m:?}");
            let m = edit(ctx, "app.html", &[("gone()".into(), "1".into())]).unwrap();
            assert!(m.problems.is_empty() && m.look.is_none(), "{m:?}");
            let art = "<!doctype html><html><head><style>body{margin:0;width:1080px;background:#fff}</style></head><body><h1>Big news</h1></body></html>";
            let a = save(ctx, "news.png", art).unwrap();
            assert!(fs::read(&a.path).unwrap().starts_with(b"\x89PNG"));
            let b = edit(ctx, "", &[("Big".into(), "Good".into())]).unwrap();
            assert!(b.instead_of == Some(a.path.clone()) && !a.path.exists() && b.path.exists(), "{b:?}");
            assert!(fs::read(save(ctx, "news.pdf", art).unwrap().path).unwrap().starts_with(b"%PDF"));
            assert!(fs::read(save(ctx, "letter.pdf", "# Hello\n\nWords.").unwrap().path).unwrap().starts_with(b"%PDF"));
        });
    }

    /// With a real model in Ollama: DISCOVERY_TRY_MODEL makes what
    /// DISCOVERY_TRY_ASK asks for, and the files go to DISCOVERY_TRY_OUT.
    /// Several asks, parted by |, go one after another in the same chat.
    #[test]
    #[ignore]
    fn a_real_model_makes_it() {
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let (id, asks, out) = (var("DISCOVERY_TRY_MODEL"), var("DISCOVERY_TRY_ASK"), PathBuf::from(var("DISCOVERY_TRY_OUT")));
        fs::create_dir_all(&out).unwrap();
        let home = out.join("home");
        fs::create_dir_all(&home).unwrap();
        let mut model = localai::models(&home, &Default::default()).into_iter().find(|m| m.id == id).expect("the model is in Ollama");
        model.vision &= std::env::var_os("DISCOVERY_TRY_BLIND").is_none();
        let mut chat = Chat::new("", &id, std::env::var("DISCOVERY_TRY_EFFORT").ok().and_then(|e| e.parse().ok()).unwrap_or(1));
        for ask in asks.split('|') {
            let mut m = localai::Msg { user: true, text: ask.trim().into(), ..Default::default() };
            // DISCOVERY_TRY_FILE goes with the first ask, as if dropped in.
            if let Some(f) = std::env::var_os("DISCOVERY_TRY_FILE").map(PathBuf::from).filter(|_| chat.msgs.is_empty()) {
                m.attachments.push(localai::Attachment { path: f.display().to_string(), name: name_of(&f), ..Default::default() });
            }
            chat.msgs.push(m);
            let req = localai::Request { home: home.clone(), chat: chat.clone(), model: model.clone(), carry_on: false };
            let mut a = localai::Msg::default();
            let t = std::time::Instant::now();
            localai::run(&req, &std::sync::Arc::new(AtomicBool::new(false)), &mut |e| match e {
                localai::Event::Text(t) => a.text.push_str(&t),
                localai::Event::TakeBack(t) => a.take_back(&t),
                localai::Event::Thinking(t) => a.thinking.push_str(&t),
                localai::Event::Tool(n) => eprintln!("[{:>4}s] {}: {}", t.elapsed().as_secs(), n.name, n.words),
                localai::Event::File(f) => a.add_file(f, None),
                localai::Event::FileInstead(o, f) => a.add_file(f, Some(&o)),
                localai::Event::Done(Some(e)) => a.error = e,
                _ => {}
            });
            eprintln!("[{:>4}s] {ask}\n  said: {}\n  files: {:?}\n  error: {}\n  thought: {} letters", t.elapsed().as_secs(), a.text, a.files, a.error, a.thinking.len());
            chat.msgs.push(a);
        }
        assert!(chat.msgs.iter().any(|m| !m.files.is_empty()), "nothing was made");
    }
}
