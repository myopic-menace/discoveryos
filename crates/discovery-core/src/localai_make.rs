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
use crate::localai_sums as sums;
use crate::localai_tools::{safe_name, unique, Ctx};
use crate::localai_word::Word;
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

/// What the person's message asks to have made, if anything.
pub fn asked_for(text: &str) -> Option<Kind> {
    let t = format!(" {} ", text.to_lowercase().replace(['.', ',', '?', '!', '\n', '"'], " "));
    let has = |w: &[&str]| w.iter().any(|w| t.contains(w));
    if has(&["android", " apk", "app for my phone", "app on my phone", "phone app", "mobile app"]) {
        Some(Kind::Android)
    } else if has(&["infographic", "info graphic", " poster", " flyer", " flier", "one-pager", "one pager"]) || crate::localai_sign::asked(text) {
        Some(Kind::Infographic)
    } else if has(&["slide", "powerpoint", "pptx", " deck", "presentation"]) && !has(&["html presentation", "presentation as html", ".html"]) {
        Some(Kind::Slides)
    } else if has(&["html", "web page", "webpage", "website", "web site", "landing page", "web app", " an app", " app that", " app for", "small app", "little app", "calculator", " tracker", " a game", "dashboard", "converter"]) || has(&[" a page to ", " a page that ", " a page where ", " a page for ", " a page with ", " a small page", " a little page", " a simple page"]) && !has(&[" write", " document", " pdf", " word "]) {
        Some(Kind::Page)
    } else if crate::localai_sign::certificate(text) || has(&["word document", "word doc", "word letter", "word file", "docx", " a document", "page document", "short document", "page letter", "page report", "page guide", "page summary", "page handout", " a handout", "a letter", " letter to ", "cover letter", "resume", " a report", "handbook", "a memo", "as a pdf", "a pdf", " flyer", "checklist i can print"]) {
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
    // Each slide told, and then written once more in a box of its own.
    let (mut once, mut held, mut boxed) = (String::new(), false, None::<Vec<&str>>);
    for l in text.lines() {
        let t = l.trim();
        match &mut boxed {
            Some(b) if t.starts_with("```") => {
                if !b.iter().any(|l| l.starts_with("# ")) {
                    once.push_str(&format!("```\n{}\n```\n", b.join("\n")));
                } else if !held {
                    once.extend(b.iter().filter(|l| !l.starts_with("# ") && !l.starts_with("style:")).map(|l| format!("{l}\n")));
                }
                boxed = None;
            }
            Some(b) => b.push(l),
            None if ["```markdown", "```md", "```"].contains(&t) => boxed = Some(vec![]),
            None => {
                held = title(l).is_none() && (held || !t.is_empty() && t != "---");
                once.push_str(&format!("{l}\n"));
            }
        }
    }
    let text = if boxed.is_none() { once.as_str() } else { text };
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
fn a_word_is_changed_everywhere_and_nothing_else() {
    let t = "# What we plant\n\nBeans, kale and garlic.\n- Garlic cloves\n- GARLIC! garlicky\n";
    for q in ["Change garlic to onions and leave everything else as it is.", "please replace garlic with onions", "Change \"garlic\" to \"onions\" everywhere, please."] {
        assert_eq!(asked_swap(t, q).as_deref(), Some("# What we plant\n\nBeans, kale and onions.\n- Onions cloves\n- ONIONS! garlicky\n"), "{q}");
    }
    assert!(asked_swap("Ask Leo.", "Change Leo to Mia Brandt").unwrap() == "Ask Mia Brandt.");
    for q in ["Change the garlic line to onions", "Change garlic to onions and add a slide", "Change beans to something nicer", "Change everything to blue", "Change garlic to 5 cloves", "Change Friday to Saturday", "Change garlic to onions only once", "Change garlic to leeks there", "Change leeks to onions", "change", "Change garlic to onions in the first slide"] {
        assert!(asked_swap(t, q).is_none(), "{q}");
    }
    assert_eq!(without_rules("# A\n\nup to 6 short bullets:\n- x\n\n### Heading: Beans\ny").as_deref(), Some("# A\n\n- x\n\n### Beans\ny"));
    assert!(without_rules("# A\n\n- up to 6 short people\n### Heading\n- Up to 4 lines of text each\n").is_none());
}

#[test]
fn a_new_column_gets_its_heading() {
    let t = "Item,Pieces,Each\nLamp,3,24.50\nRug,1,189.00\n";
    assert_eq!(headed(t, "Item,Pieces,Each\nLamp,3,24.50,73.50\nRug,1,189.00,189.00\n").as_deref(), Some("Item,Pieces,Each,Total\nLamp,3,24.50,73.50\nRug,1,189.00,189.00\n"));
    for no in ["Item,Pieces,Each\nLamp,3,24.50,73.50\nRug,1,189.00\n", "Item,Pieces,Each,All\nLamp,3,24.50,73.50\nRug,1,189.00,189.00\n", "Item,Pieces,Each\nLamp,3,24.50,x\nRug,1,189.00,y\n"] {
        assert!(headed(t, no).is_none(), "{no}");
    }
}

#[test]
fn headings_within_bars_are_parts() {
    let t = "style: warm\n\n# Garden 2026\n58 members\n\n---\n\n# Money\nIn and out\n\n## Income\n- Fees: $2,320\n\n### Total income: $3,465\n\n## Expenses\n- Water: $612\n\n---\n\n# Plans\n## For 2027\n- A rain barrel\n";
    assert_eq!(slides::read(t).slides.len(), 5);
    let u = parts_within(t).unwrap();
    assert!(slides::read(&u).slides.len() == 3 && u.contains("### Income\n- Fees: $2,320\n\n- **Total income: $3,465**\n\n### Expenses") && u.contains("# Plans\n## For 2027"), "{u}");
    assert!(one_slide_less(t)[0] == u && parts_within(&u).is_none());
    assert!(parts_within("# A\nx\n\n## B\ny\n\n## C\nz\n").is_none());
}

#[test]
fn a_sheet_has_one_total() {
    let t = "Item,Cost\nRent,1250\nPower,96\nTotal,1346\n";
    assert_eq!(at_the_end(t, "Gym,35\nTotal,1886", true), "Item,Cost\nRent,1250\nPower,96\nGym,35\nTotal,1346\n");
    assert_eq!(at_the_end(t, "Total,1400", true), "Item,Cost\nRent,1250\nPower,96\nTotal,1400\n");
    assert_eq!(at_the_end(t, "Gym,35", true), "Item,Cost\nRent,1250\nPower,96\nGym,35\nTotal,1346\n");
    assert!(at_the_end(t, "Total with tax,1480", true).ends_with("Total,1346\nTotal with tax,1480\n"));
}

#[test]
fn slides_told_in_words_become_a_deck() {
    let chat = Chat { msgs: vec![localai::Msg::ask("Make a three-slide deck about our book club.")], ..Default::default() };
    let told = "Here it is:\n\n**Slide 1: Welcome**  \n- Led by Priya  \n\n**Slide 2: When we meet**\n- First Tuesday\n\n### Slide 3 - The book\n- Middlemarch\n\nWould you like me to save this as a `.pptx` file?";
    let (before, name, body, after) = written_out(&chat, told).unwrap();
    assert_eq!((before.as_str(), name.as_str(), after.as_str()), ("Here it is:", "welcome.pptx", ""));
    let d = slides::read(&body);
    let deck = "# Garden\n58 members\n\n---\n\n# What Went Well\n- Shed\n\n---\n\n# What Didn't Go Right\n- Snails\n\n---\n\n# Quick Numbers\n58\n";
    let q = "Add a last slide that asks for volunteers, and take out the one about what didn't go well if there is one.";
    assert!(wrong_slide_out(deck, "# Quick Numbers", q).unwrap().contains("asked for \u{201c}What Didn't Go Right\u{201d}"));
    assert!(wrong_slide_out(deck, "# What Went Well", q).unwrap().contains("asked for \u{201c}What Didn't Go Right\u{201d}"));
    let gone = deck.replace("\n\n---\n\n# What Didn't Go Right\n- Snails", "");
    assert!(slide_not_added(q, deck, &gone).unwrap().contains("add a last slide that asks for volunteers,"));
    assert!(slide_not_added(q, deck, &format!("{gone}\n---\n\n# Join in\nHelp us")).is_none() && slide_not_added(q, deck, &deck.replace("- Shed", "- Shed, thanks to volunteers")).is_none());
    for q in ["Add the gate to the slide about the shed", "Take out the last slide", "Add a slide", "Add a date to every slide"] {
        assert!(slide_not_added(q, deck, &gone).is_none(), "{q}");
    }
    // The right one under another name, and none that is surely meant.
    let other = deck.replace("What Didn't Go Right", "Challenges & Lessons Learned");
    for f in ["# Challenges & Lessons Learned", "# Quick Numbers"] {
        assert!(wrong_slide_out(&other, f, q).is_none(), "{f}");
    }
    for (f, q) in [("# What Didn't Go Right", q), ("# Quick Numbers", "Take out the slide with the sums"), ("# Quick Numbers", "Remove slide 4"), ("", q)] {
        assert!(wrong_slide_out(deck, f, q).is_none(), "{f} {q}");
    }
    assert!(d.slides.len() == 3 && body.contains("# The book\n- Middlemarch") && !body.contains("Would you"), "{body}");
    assert!(spoken_slides("Slide 2 is too full.").is_none());
    // Told, and each written again in a box; and only in the boxes.
    let twice = "Here:\n\n### Slide 1: Garden plan\n* Beans early\n\n```markdown\nstyle: spring\n\n# Garden plan 2026\n\nSpring begins.\n```\n\n### Slide 2: Plants\n\n```markdown\n# Plants\n\n- Kale\n```\n\n### Slide 3: Who\n* Ana waters";
    let body = written_out(&chat, twice).unwrap().2;
    assert!(slides::read(&body).slides.len() == 3 && body.contains("* Beans early") && body.contains("- Kale") && !body.contains("Spring begins") && !body.contains("```"), "{body}");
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
        Kind::Infographic if crate::localai_sign::asked(&last.text) => crate::localai_sign::HOW,
        Kind::Infographic => poster::HOW,
        Kind::Slides => slides::HOW,
        Kind::Document if crate::localai_sign::certificate(&last.text) => crate::localai_sign::CERTIFICATE,
        Kind::Document => DOCUMENT,
        Kind::Android => apk::HOW,
    };
    let what = match k {
        Kind::Page => "a web page or small app",
        Kind::Infographic if crate::localai_sign::asked(&last.text) => "a sign or a flyer",
        Kind::Infographic => "an infographic",
        Kind::Slides => "a slide deck",
        Kind::Document => "a document",
        Kind::Android => "an Android app",
    };
    let calm = if matches!(k, Kind::Page | Kind::Android) { format!(" If it is something to use, not something to read: {} What is worked out changes while they type, without a button for it; a box starts with its usual value; a label is a name and its unit. No emoji.", page::CALM) } else { String::new() };
    // A small model wrote two pages and then needed minutes to shorten them.
    let calm = if k == Kind::Document && says_one_page(&last.text) && !crate::localai_sign::certificate(&last.text) { " It must fit on one page: at most 220 words in all, 3 or 4 sections, a line or two for each thing.".into() } else { calm };
    // Only this: with the way to write a whole page after it, a small model
    // mixed the two.
    let (how, calm) = if k == Kind::Page && asked_for(&last.text).is_some() && chat.msgs.iter().all(|m| m.files.is_empty()) && sums::asked_for(&last.text) { (sums::HOW.trim_end(), String::new()) } else { (how, calm) };
    Some(format!("\n\nIf this asks for {what}: {how}{calm} The content goes in save_file only, never in your answer: written there, the person gets no file. Once it's saved, answer in a sentence or two. To change a file you made, use edit_file with small find-and-replace changes instead of writing it all again."))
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

/// A Word document that wasn't made here, or was changed where it lay.
fn word(p: &Path) -> Option<Word> {
    (ext_of(&name_of(p)) == "docx" && !source_file(p).is_file() && fs::metadata(p).is_ok_and(|m| m.len() < 60_000_000)).then(|| fs::read(p).ok()).flatten().and_then(|b| Word::open(&b))
}

/// "costs.xlsx" for "costs-v3.xlsx": what it was called at first.
fn first_name(p: &Path) -> String {
    let n = name_of(p);
    let Some((stem, ext)) = n.rsplit_once('.') else { return n };
    match stem.rsplit_once("-v") {
        Some((s, d)) if !s.is_empty() && !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()) => format!("{s}.{ext}"),
        _ => n,
    }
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
    v.retain(|p| written(p).is_some() || word(p).is_some() || ext_of(&name_of(p)) == "xlsx" && p.is_file());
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
    let cards = if ext_of(&name) == "vcf" { Some(cards(&unfenced(content))?) } else { None };
    let content = event.as_deref().or(cards.as_deref()).unwrap_or(content);
    // "A spreadsheet" is one that opens as one, with sums that work.
    if ext_of(&name) == "csv" && ["spreadsheet", "excel"].iter().any(|w| asked.contains(w)) && !asked.contains("csv") {
        name = name_of(&Path::new(&name).with_extension("xlsx"));
    }
    if let Some(e) = their_kind(&asked, &ext_of(&name)) {
        name = name_of(&Path::new(&name).with_extension(e));
    }
    let columns = Some(unfenced(content)).filter(|_| matches!(ext_of(&name).as_str(), "csv" | "xlsx")).and_then(|t| as_commas(t).or_else(|| thousands(t)).or_else(|| one_cell(t)));
    let content = columns.as_deref().unwrap_or(content);
    let placed = Some(&name).filter(|n| matches!(ext_of(n).as_str(), "csv" | "xlsx")).and_then(|_| total_in_place(content));
    let content = placed.as_deref().unwrap_or(content);
    let total = with_total(&name, content, &asked);
    let content = total.as_deref().unwrap_or(content);
    let ruled = Some(content).filter(|_| ext_of(&name) == "pptx").and_then(without_rules);
    let content = ruled.as_deref().unwrap_or(content);
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let again = ctx.trail.borrow().made.iter().map(|m| m.0.clone()).find(|p| name_of(p) == name || first_name(p) == name && dir.join(&name).exists());
    // Saved anew in a later answer: costs-v2.xlsx, as a change is called.
    let mut free = dir.join(&name);
    while free.exists() {
        free = dir.join(next_version(&name_of(&free)));
    }
    let target = again.clone().unwrap_or(free);
    let old = again.as_ref().and_then(|p| written(p)).and_then(|p| fs::read_to_string(p).ok());
    let same = old.as_deref().is_some_and(|o| o.trim() == content.trim());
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
    let m = match gone.or_else(|| page_as_sheet(content).or_else(|| wider_rows(content)).or_else(|| on_one_line(content)).filter(|_| sheet)).or_else(|| no_total(&name, content, &asked)).or_else(|| wrong_total(content).or_else(|| counts_itself(content)).or_else(|| wrong_shares(&slides::read_csv(content), crate::localai_read::asks_for_shares(&asked))).filter(|_| sheet)).or_else(|| if sheet { wrong_bill(&slides::read_csv(content)) } else { wrong_bill_in(content).filter(|_| matches!(ext_of(&name).as_str(), "docx" | "pdf" | "md" | "odt")) }).or_else(|| crate::localai_days::weeks_missing(&asked, content, crate::localai_days::today()).filter(|_| sheet || matches!(ext_of(&name).as_str(), "docx" | "pdf" | "md" | "odt"))).or_else(|| other_address(&given(ctx), content)).filter(|_| m.problems.is_empty() && !tried_enough(ctx, &m.path)) {
        Some(what) => Made { problems: vec![what], ..m },
        None => m,
    };
    ctx.trail.borrow_mut().to_fix = m.problems.clone();
    Ok(match total.as_deref().and_then(|t| t.trim_end().lines().last()).filter(|_| m.now.is_empty()) {
        _ if same && m.problems.is_empty() => Made { now: "Nothing: this is what it was saved as a moment ago. It is done, so answer the person now.".into(), ..m },
        Some(l) => Made { now: format!("The app put the last row under it: {l}"), ..m },
        None => m,
    })
}

/// Contact cards as phones take them: the lines they insist on are put in
/// where the model left them out.
fn cards(text: &str) -> Result<String, String> {
    let (mut out, mut card): (String, Option<Vec<String>>) = (String::new(), None);
    for l in text.lines().map(|l| l.trim_end()).filter(|l| !l.trim().is_empty()) {
        let up = l.trim().to_uppercase();
        if up == "BEGIN:VCARD" {
            if card.is_some() {
                return Err("A contact card isn't closed: write END:VCARD under each one.".into());
            }
            card = Some(Vec::new());
        } else if up == "END:VCARD" {
            let Some(mut c) = card.take() else { continue };
            let is = |l: &String, w: &str| l.to_uppercase().strip_prefix(w).is_some_and(|r| r.starts_with([':', ';']));
            let value = |w: &str| c.iter().find(|l| is(l, w)).and_then(|l| l.split_once(':')).map(|x| x.1.trim().to_string()).filter(|v| !v.trim_matches([';', ' ']).is_empty());
            let Some(name) = value("FN").or_else(|| value("N").map(|n| { let p: Vec<&str> = n.split(';').map(str::trim).collect(); format!("{} {}", p.get(1).unwrap_or(&""), p[0]).trim().to_string() })).or_else(|| value("ORG")) else {
                return Err("Every contact card needs the person's name, as FN:Lena Park. Save the whole file again.".into());
            };
            let (has_n, has_fn) = (value("N").is_some(), value("FN").is_some());
            let version = c.iter().find(|l| is(l, "VERSION")).cloned().unwrap_or("VERSION:3.0".into());
            // Nothing behind the colon: "EMAIL:" shows an empty line.
            c.retain(|l| !is(l, "VERSION") && (l.starts_with([' ', '\t']) || l.split_once(':').is_none_or(|x| !x.1.trim_matches([';', ' ']).is_empty())));
            if !has_n {
                let (first, last) = name.rsplit_once(' ').unwrap_or((name.as_str(), ""));
                c.insert(0, format!("N:{last};{first};;;"));
            }
            if !has_fn {
                c.insert(0, format!("FN:{name}"));
            }
            out += &format!("BEGIN:VCARD\r\n{version}\r\n{}END:VCARD\r\n", c.iter().map(|l| format!("{l}\r\n")).collect::<String>());
        } else if let Some(c) = &mut card {
            c.push(l.to_string());
        }
    }
    if out.is_empty() || card.is_some() {
        return Err("That isn't a contacts file. Write one card for each person:\nBEGIN:VCARD\nVERSION:3.0\nFN:Lena Park\nTEL;TYPE=CELL:555-0102\nEMAIL:lena@example.com\nEND:VCARD".into());
    }
    Ok(out)
}

#[test]
fn contact_cards_open_on_a_phone() {
    let t = cards("BEGIN:VCARD\nFN:Lena Park\nTEL:555-0102\nEMAIL:\nEND:VCARD\nBEGIN:VCARD\nVERSION:4.0\nN:Aziz;Omar;;;\nEND:VCARD\n").unwrap();
    assert_eq!(t, "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Park;Lena;;;\r\nFN:Lena Park\r\nTEL:555-0102\r\nEND:VCARD\r\nBEGIN:VCARD\r\nVERSION:4.0\r\nFN:Omar Aziz\r\nN:Aziz;Omar;;;\r\nEND:VCARD\r\n");
    assert_eq!(cards(&t).unwrap(), t);
    for no in ["Lena, 555", "BEGIN:VCARD\nTEL:1\nEND:VCARD", "BEGIN:VCARD\nFN:A\n"] {
        assert!(cards(no).is_err(), "{no}");
    }
}

/// What the person wrote and dropped in, as text.
fn given(ctx: &Ctx) -> String {
    ctx.chat.msgs.iter().filter(|m| m.user).flat_map(|m| std::iter::once(m.text.clone()).chain(m.attachments.iter().filter(|a| !a.image).filter_map(|a| localai::file_text(Path::new(&a.path))))).collect::<Vec<_>>().join("\n")
}

/// Email addresses, each once and in small letters.
fn addresses(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| !(c.is_alphanumeric() || "@._+-%".contains(c))) {
        let w = w.trim_matches(['.', '-', '_']).to_lowercase();
        if w.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.contains('@')) && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// lena@example.com became lenapark@example.com on the way into the file. An
/// address nobody gave, at a place whose addresses they did give.
fn other_address(given: &str, content: &str) -> Option<String> {
    let theirs = addresses(given);
    let place = |a: &str| a.split_once('@').map(|x| x.1.to_string());
    let off: Vec<String> = addresses(content).into_iter().filter(|a| !theirs.contains(a) && theirs.iter().any(|t| place(t) == place(a))).collect();
    (!off.is_empty()).then(|| format!("The person never gave {}. What they gave: {}. Use edit_file to put each address as they gave it.", off.join(", "), theirs.iter().take(40).cloned().collect::<Vec<_>>().join(", ")))
}

#[test]
fn addresses_stay_as_they_were_given() {
    let g = "Name,Email\nLena Park,lena@example.com\nOmar,Omar@Example.com\n";
    assert!(other_address(g, "EMAIL:LENAPARK@EXAMPLE.COM\nEMAIL:omar@example.com").unwrap().contains("never gave lenapark@example.com. What they gave: lena@example.com, omar@example.com."));
    for fine in ["mailto:lena@example.com.", "write to info@city.gov", "no address", "@lena, 5 @ 3.50"] {
        assert!(other_address(g, fine).is_none(), "{fine}");
    }
}

/// "1,Ana,floors, dusting, kitchen" under Week, Who and Tasks: commas with a
/// space behind them belong to the words of a cell, when every row then has
/// as many cells as the heading.
fn one_cell(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.trim().lines().filter(|l| !l.trim().is_empty()).collect();
    let (head, body) = lines.split_first()?;
    let wide = head.split(',').count();
    if text.contains('"') || head.contains(", ") || wide < 2 || body.len() < 2 || body.iter().all(|l| l.split(',').count() <= wide) {
        return None;
    }
    let mut out = format!("{head}\n");
    for l in body {
        // The place of ", " is kept by a sign no table has.
        let cells: Vec<String> = l.replace(", ", "\u{1}").split(',').map(|c| c.replace('\u{1}', ", ")).collect();
        if cells.len() != wide {
            return None;
        }
        out += &cells.iter().map(|c| if c.contains(',') { format!("\"{c}\"") } else { c.clone() }).collect::<Vec<_>>().join(",");
        out.push('\n');
    }
    Some(out)
}

#[test]
fn commas_in_a_cell_dont_push_the_columns() {
    let t = "Week,Date,Who,Tasks\n1,2027-01-04,Ana,Floors, dusting, kitchen\n2,2027-01-11,Ben,Bathroom\n";
    assert_eq!(one_cell(t).unwrap(), "Week,Date,Who,Tasks\n1,2027-01-04,Ana,\"Floors, dusting, kitchen\"\n2,2027-01-11,Ben,Bathroom\n");
    for no in ["Name,Phone\nAziz,Omar,555\nPark,Lena,556\n", "Name, Phone\nA, 1, x\nB, 2, y\n", "Name,Phone\nA,1\nB,2\n", "A,B\n\"x, y\",1\nz, w,2\n", "A,B,C\n1, 2, 3, 4\n1,2,3\n"] {
        assert!(one_cell(no).is_none(), "{no}");
    }
}

/// A table typed with spaces or bars between its cells, as commas have it.
/// Models send one for a sheet now and then, and every row would land in
/// one cell. "$1,340.00" becomes a number that sums work on, with the sign
/// in the column's name.
fn as_commas(text: &str) -> Option<String> {
    if let Some(t) = named_amounts(text) {
        return Some(t);
    }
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
    // Lines above a table with bars ("Start: Monday") are no rows of it.
    let words = rows.iter().take_while(|r| r.len() == 1).count();
    if bars && words < 7 {
        rows.drain(..words);
    }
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

/// "- Rent: $1,340.00", line after line, sent as a sheet: the name in one
/// column and the amount in the other.
fn named_amounts(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let pair = |l: &str| -> Option<(String, String, Option<char>)> {
        let (n, v) = l.trim_start_matches(['-', '*', '\u{2022}', ' ']).split_once(':')?;
        let v = v.trim().trim_matches('*').trim();
        let sign = v.chars().next().filter(|c| matches!(c, '$' | '\u{20ac}' | '\u{a3}'));
        crate::localai_read::number(v)?;
        let n = n.trim().trim_matches('*').trim();
        (!n.is_empty() && !n.contains(',') && v.chars().all(|c| c.is_ascii_digit() || ".,-$\u{20ac}\u{a3}".contains(c))).then(|| (n.to_string(), v.trim_start_matches(['$', '\u{20ac}', '\u{a3}']).replace(',', ""), sign))
    };
    let from = usize::from(lines.first().is_some_and(|l| pair(l).is_none()));
    // A heading with commas is a table's own.
    if lines.len() < from + 2 || from == 1 && lines[0].contains(',') {
        return None;
    }
    let all: Vec<(String, String, Option<char>)> = lines[from..].iter().map(|l| pair(l)).collect::<Option<_>>()?;
    let sign = all[0].2.filter(|s| all.iter().all(|a| a.2 == Some(*s))).map(|s| format!(" ({s})")).unwrap_or_default();
    Some(format!("Item,Amount{sign}\n{}", all.iter().map(|a| format!("{},{}\n", a.0, a.1)).collect::<String>()))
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
    // "With my bills and the sum", "with a total", but not "a total for each".
    let each = [" each", " every", " per ", "column"].iter().any(|w| asked.contains(w));
    if !each && [" the sum", " a sum", "with a total", "with the total", "with total", "plus a total", "plus the total", "and total"].iter().any(|w| asked.contains(w)) && !["sum of", "total of", "sum up"].iter().any(|w| asked.contains(w)) {
        return true;
    }
    ["total at the", "total on the last", "total row", "and a total", "and the total", "grand total", "total in the last", "total below"].iter().any(|w| asked.contains(w))
}

/// "As a PDF", and it came as a Word document: the kind they named, when it
/// is only the one. A name with the other ending in their own words stays.
fn their_kind(asked: &str, ext: &str) -> Option<&'static str> {
    if !matches!(ext, "docx" | "pdf" | "odt" | "txt" | "md") {
        return None;
    }
    let has = |w: &[&str]| w.iter().any(|w| asked.contains(w));
    let pdf = has(&["as a pdf", "as pdf", "into a pdf", "to a pdf", "to pdf", "make a pdf", "make me a pdf", "create a pdf", "give me a pdf", "a pdf i can", "a pdf with", "pdf version"]);
    let word = has(&["as a word", "into a word", "to a word", "a word document", "a word file", "a word doc", "page word document", "as a docx", "word version"]);
    let (to_pdf, to_word) = (has(&["as a pdf", "as pdf", "into a pdf", "to a pdf", "to pdf"]), has(&["as a word", "into a word", "to a word", "as a docx"]));
    match (pdf, word) {
        _ if to_pdf != to_word => Some(if to_pdf { "pdf" } else { "docx" }),
        (true, false) if !has(&["word doc", "word file", ".docx"]) => Some("pdf"),
        (false, true) if !has(&[" pdf"]) => Some("docx"),
        _ => None,
    }
    .filter(|k| *k != ext && !(ext != "docx" && asked.contains(&format!(".{ext}"))))
}

/// A new row above the total of a sheet, or a new part below everything else.
fn at_the_end(text: &str, new: &str, sheet: bool) -> String {
    let (text, new) = (text.trim_end(), new.trim_matches('\n').trim_end());
    if !sheet {
        return format!("{text}\n\n{new}\n");
    }
    // The new row with a total of its own under it: one total stays, and it is
    // put right afterwards.
    let name = |l: &str| l.split(',').map(|c| c.trim().trim_end_matches(':').to_lowercase()).find(|c| !c.is_empty()).unwrap_or_default();
    if let (Some((above, last)), (rows, total)) = (text.rsplit_once('\n'), new.rsplit_once('\n').unwrap_or(("", new))) {
        if name(last) == name(total) && name(last).contains("total") {
            return if rows.trim().is_empty() { format!("{above}\n{total}\n") } else { format!("{above}\n{}\n{last}\n", rows.trim_end()) };
        }
    }
    match text.rsplit_once('\n') {
        Some((above, last)) if last.split(',').find(|c| !c.trim().is_empty()).is_some_and(|c| c.to_lowercase().contains("total")) && !new.to_lowercase().contains("total") => format!("{above}\n{new}\n{last}\n"),
        _ => format!("{text}\n{new}\n"),
    }
}

/// "Total,,1801" under two columns: the number belongs under the column it is
/// the sum of, and the row has as many cells as the others.
fn total_in_place(text: &str) -> Option<String> {
    let (above, line) = text.trim_end().rsplit_once('\n')?;
    let rows = slides::read_csv(text);
    let (last, body) = rows.split_last()?;
    let wide = body.first()?.len();
    let full: Vec<&Vec<String>> = body[1..].iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    let said: Vec<&str> = last.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect();
    if last.len() <= wide || line.contains(['"', '=']) || full.len() < 2 || full.iter().any(|r| r.len() != wide) || said.len() < 2 || !said[0].to_lowercase().split(' ').any(|w| w.trim_end_matches(':') == "total") {
        return None;
    }
    let sums: Vec<(usize, f64)> = (1..wide).filter_map(|c| Some((c, full.iter().map(|r| crate::localai_read::number(&r[c])).collect::<Option<Vec<f64>>>()?.iter().sum()))).collect();
    let mut row = vec![String::new(); wide];
    row[0] = said[0].to_string();
    for n in &said[1..] {
        let v = crate::localai_read::number(n)?;
        // The only column with numbers, or the one that adds up to this.
        let c = sums.iter().rev().find(|(c, s)| row[*c].is_empty() && (s - v).abs() < 0.011).or(sums.first().filter(|_| sums.len() == 1 && said.len() == 2))?.0;
        row[c] = n.to_string();
    }
    Some(format!("{above}\n{}\n", row.join(",")))
}

/// "Put the mug back and take the soap out", and the tea towel went with the
/// soap: a row that is gone and that they never named.
fn gone_too(asked: &str, before: &str, after: &str) -> Option<String> {
    let q = asked.to_lowercase();
    let said = |w: &str| q.split(|c: char| !c.is_alphanumeric()).any(|x| x.trim_end_matches('s') == w.trim_end_matches('s'));
    if !["take", "remove", "delete", "drop", "cross"].iter().any(|w| said(w)) {
        return None;
    }
    let first = |l: &str| l.split(',').next().unwrap_or("").trim().to_lowercase();
    let named = |l: &str| first(l).split(|c: char| !c.is_alphanumeric()).any(|w| w.chars().count() > 2 && said(w));
    let gone: Vec<&str> = before.lines().map(str::trim).filter(|l| !l.is_empty() && !first(l).is_empty() && !first(l).contains("total") && !after.lines().any(|a| first(a) == first(l))).collect();
    let others: Vec<&str> = gone.iter().filter(|l| !named(l)).copied().collect();
    (others.len() < gone.len() && !others.is_empty() && others.len() < 4).then(|| format!("\u{201c}{}\u{201d} went out as well, and they didn't ask for that. Put it back.", others.join("\u{201d}, \u{201c}")))
}

/// "And add the gym for 35", said to be done, and no gym in the sheet.
fn not_added(asked: &str, text: &str) -> Option<String> {
    let (q, text) = (asked.to_lowercase(), text.to_lowercase());
    let i = q.match_indices("add ").map(|m| m.0).find(|i| !q[..*i].ends_with(char::is_alphanumeric))?;
    let clause = q[i + 4..].split(['.', ';', '\n', '?', '!']).next()?;
    // "at $12.50": the point is within a number, so the words are enough.
    let w: Vec<&str> = clause.split_whitespace().take(9).collect();
    let at = w.iter().position(|x| x.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '$' | '\u{20ac}' | '\u{a3}')))?;
    if clause.contains('%') || at == 0 || w[..at].iter().any(|x| ["column", "columns", "each", "every", "up", "to", "all", "total", "percent", "rows", "lines"].contains(x)) {
        return None;
    }
    let names: Vec<&str> = w[..at].iter().map(|x| x.trim_matches(|c: char| !c.is_alphanumeric())).filter(|x| x.chars().count() > 2 && !["the", "for", "our", "new", "line", "row", "another", "with", "and", "also", "one", "some", "that", "costs", "cost", "about", "item"].contains(x)).collect();
    let stem = |x: &str| x.trim_end_matches('s').to_string();
    (!names.is_empty() && !names.iter().any(|x| text.contains(&stem(x)))).then(|| format!("They asked to add \u{201c}{}\u{201d}, and it isn't in the sheet. Put it in as a row of its own.", w[..=at].join(" ").trim_end_matches(',')))
}

/// "Add a last slide that asks for volunteers", told as done, and no such
/// slide in the deck.
fn slide_not_added(asked: &str, before: &str, after: &str) -> Option<String> {
    let q = asked.to_lowercase();
    let w: Vec<&str> = q.split_whitespace().collect();
    let bare = |x: &str| x.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let i = (0..w.len()).find(|i| ["add", "insert"].contains(&bare(w[*i]).as_str()) && (i + 1..i + 6).any(|j| w.get(j).is_some_and(|x| bare(x) == "slide")) && !(i + 1..i + 6).any(|j| w.get(j).is_some_and(|x| ["to", "on", "every", "each"].contains(x))))?;
    let s = (i + 1..w.len()).find(|j| bare(w[*j]) == "slide")?;
    let end = (s..w.len()).find(|j| *j > s && w[*j] == "and" || w[*j].ends_with([',', '.', '!', '?', ';'])).map_or(w.len(), |j| if w[j] == "and" { j } else { j + 1 });
    let about: Vec<String> = w[s + 1..end.max(s + 1)].iter().map(|x| bare(x)).filter(|x| x.len() > 4 && !["about", "where", "which", "there", "their", "shows", "please", "people"].contains(&x.as_str())).collect();
    let stem = |x: &str| x.trim_end_matches('s').to_string();
    let (was, is) = (before.to_lowercase(), after.to_lowercase());
    let titles: Vec<String> = slide_places(before).into_iter().map(|s| s.2).collect();
    let new_slide = slides::read(after).slides.len() > slides::read(before).slides.len() || slide_places(after).iter().any(|s| !titles.contains(&s.2) && !before.contains(s.2.as_str()));
    if new_slide || about.is_empty() || about.iter().any(|x| is.matches(&stem(x)).count() > was.matches(&stem(x)).count()) {
        return None;
    }
    Some(format!("They asked to add a slide, \u{201c}{}\u{201d}, and there is no new slide in the deck. Send a change with find empty and the whole new slide in replace, its title first, after a #.", w[i..end].join(" ")))
}

/// The sheet with the last row it was asked for and didn't get: the sum of
/// the column that is money or a total, not of prices for one piece. Told to
/// add it, a small model put it in the wrong cells three times and gave up.
fn with_total(name: &str, text: &str, asked: &str) -> Option<String> {
    if !wants_total_row(asked) {
        return None;
    }
    // A total row of its own making that is wrong, or has more cells than the
    // heading, goes: "Grand Total,,72,,,108.80" under four columns. Sent back,
    // it was mended five times and still wrong.
    let text = text.trim_end();
    let all = slides::read_csv(text);
    let last = all.last()?;
    let is_total = last.iter().find(|c| !c.trim().is_empty()).is_some_and(|c| { let c = c.trim().to_lowercase(); ["total", "grand total", "sum"].iter().any(|w| c == *w || c.starts_with(&format!("{w}:")) || c.starts_with(&format!("{w} "))) });
    let text = match text.rsplit_once('\n') {
        Some((above, _)) if is_total && !text.contains("=SUM(") && (last.len() != all[0].len() || wrong_total(text).is_some()) && wrong_total(above).is_none() => above.trim_end(),
        _ => text,
    };
    no_total(name, text, asked)?;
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
    if !matches!(ext_of(name).as_str(), "csv" | "xlsx") || !asked.split(|c: char| !c.is_alphanumeric()).any(|w| ["total", "totals", "sum"].contains(&w)) || ["total", "sum(", "altogether"].iter().any(|w| low.contains(w)) {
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

/// A whole plan as one endless row: "Week,Who,1,Ana,2,Ben".
fn on_one_line(text: &str) -> Option<String> {
    let rows = slides::read_csv(text);
    let full = rows.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).count();
    (full == 1 && rows[0].len() > 5).then(|| "All of it stands on one line, so it is a single row. Call save_file again with the heading on the first line and every row on a line of its own, each with as many cells as the heading.".into())
}

/// A page of headings and lists saved as a spreadsheet: all of it lands in
/// the first column, or breaks at every comma.
fn page_as_sheet(text: &str) -> Option<String> {
    let heads = text.lines().filter(|l| l.trim_start_matches('#').starts_with(' ') && l.starts_with('#')).count();
    (heads >= 2 && !text.lines().any(|l| l.trim_start().starts_with('|'))).then(|| "This is a page of text with headings and lists, not a spreadsheet. Call save_file again under the same name with only a table: the names of the columns on the first line, then one row on a line for each thing (each week, each person, each item), with commas between the cells. No headings with #, no lists, no text around it.".into())
}

#[test]
fn a_page_is_no_spreadsheet() {
    assert!(page_as_sheet("# Plan (4 weeks)\n\n**Turns:** Ana, Ben\n\n## Week 1: Monday, January 4\n**Cleaner:** Ana\n- Kitchen\n").is_some());
    for ok in ["Week,Who\n1,Ana\n2,Ben\n", "#,Who\n1,Ana\n", "# Plan\nWeek,Who\n1,Ana\n", "# A\n| a | b |\n|---|---|\n| 1 | 2 |\n## B\n"] {
        assert!(page_as_sheet(ok).is_none(), "{ok}");
    }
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

/// "$85/hr" is 85, "6 hours" is 6, "**$560.00**" is 560. None for two
/// numbers in one cell.
fn amount_in(cell: &str) -> Option<f64> {
    let c = cell.trim().trim_matches(['*', '_']).trim().trim_start_matches(['$', '\u{20ac}', '\u{a3}']).trim_start();
    let end = c.find(|x: char| !x.is_ascii_digit() && !matches!(x, '.' | ',')).unwrap_or(c.len());
    let (n, rest) = c.split_at(end);
    (!rest.contains('%') && !rest.chars().any(|x| x.is_ascii_digit())).then(|| crate::localai_read::number(n.trim_end_matches(['.', ',']))).flatten()
}

/// "Painting (5 hours @ $40/hour)": "5 hours" and "$40/hour".
fn so_many_at(cell: &str) -> Option<(String, String)> {
    let c = cell.to_lowercase();
    let (a, b) = ["@", " at ", " x ", " \u{d7} "].iter().find_map(|w| c.split_once(w))?;
    let (a, b) = (a.trim(), b.trim());
    let from = a.rfind(['(', ':', ',', ';']).map_or(0, |i| i + 1);
    let from = from + a[from..].find(|c: char| c.is_ascii_digit())?;
    let to = b.find([')', ';']).unwrap_or(b.len());
    (b.starts_with(['$', '\u{20ac}', '\u{a3}']) && a[from..].split_whitespace().count() <= 2).then(|| (a[from..].to_string(), b[..to].to_string()))
}

/// A column of shares that are in step with the amounts and don't make 100:
/// 48%, 16%, 12% and 4% of a total that was added up wrong.
fn wrong_shares(rows: &[Vec<String>], asked: bool) -> Option<String> {
    let body: Vec<&Vec<String>> = rows.get(1..)?.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty()) && !r.iter().any(|c| matches!(c.trim().trim_matches('*').to_lowercase().as_str(), "total" | "sum" | "grand total"))).collect();
    let n = |c: usize| body.iter().map(|r| crate::localai_read::number(r.get(c)?)).collect::<Option<Vec<f64>>>();
    let at = (1..rows[0].len()).find(|c| { let h = rows[0][*c].to_lowercase(); h.contains("share") || (h.contains('%') || h.contains("percent")) && (asked || ["of total", "of the total", "of everything", "of all", "of whole", "of the whole"].iter().any(|w| h.contains(w))) })?;
    let is = n(at).filter(|v| v.len() >= 3 && v.iter().all(|x| *x > 0.0))?;
    let said: f64 = is.iter().sum();
    // Each one rounded to a whole percent may be half a one off.
    let scale = if said <= 2.0 { 1.0 } else { 100.0 };
    let off = scale * (0.005 * is.len() as f64).max(0.02);
    if (said - scale).abs() <= off {
        return None;
    }
    // In step with one column, and not all the same: shares of it, and no
    // tax or grade that only has a % in its name.
    let of = (0..at).find_map(|c| n(c).filter(|v| v.iter().all(|x| *x > 0.0) && v.iter().any(|x| *x != v[0]) && { let (a, b): (f64, f64) = (v.iter().sum(), said); v.iter().zip(&is).all(|(x, p)| (x / a * b - p).abs() <= scale * 0.0101) }))?;
    let sum: f64 = of.iter().sum();
    let each: Vec<String> = body.iter().zip(&of).take(40).map(|(r, x)| format!("{} {}", r[0].trim(), crate::localai_tools::fmt_num((x / sum * scale * 1000.0).round() / 1000.0))).collect();
    Some(format!("The shares under \u{201c}{}\u{201d} add up to {}, not {}: the total is {}. The right ones: {}. Put them right, and where you say them.", rows[0][at].trim(), crate::localai_tools::fmt_num((said * 100.0).round() / 100.0), scale, crate::localai_tools::fmt_num((sum * 100.0).round() / 100.0), each.join("; ")))
}

#[test]
fn shares_make_a_hundred() {
    let rows = |t: &str| slides::read_csv(t);
    let w = wrong_shares(&rows("Category,Amount,% of Total\nRent,1200,48\nFood,400,16\nTravel,300,12\nOther,100,4\n"), false).unwrap();
    assert!(w.contains("add up to 80, not 100: the total is 2000") && w.contains("Rent 60; Food 20; Travel 15; Other 5"), "{w}");
    for ok in ["Category,Amount,% of Total\nRent,1200,60%\nFood,400,20%\nTravel,300,15%\nOther,100,5%\n", "A,N,Share\na,1,0.33\nb,1,0.33\nc,1,0.33\n", "Item,Price,Discount %\na,10,5\nb,20,10\nc,40,20\n", "Name,Points,Percent\na,40,80\nb,30,60\nc,45,90\n", "a,b\n1,2\n"] {
        // "Percent" alone may be of a test's points, unless shares were asked for.
        assert!(wrong_shares(&rows(ok), false).is_none(), "{ok}: {:?}", wrong_shares(&rows(ok), false));
    }
}

/// An invoice's lines and what stands under them: 6 hours at $85 were $560,
/// and the tax and the total went by that. The right numbers are told at
/// once. None for a table that isn't plainly one.
fn wrong_bill(rows: &[Vec<String>]) -> Option<String> {
    let bare = |c: &str| c.trim().trim_matches(['*', '_', ':', ' ']).to_lowercase();
    let head: Vec<Vec<String>> = rows.first()?.iter().map(|h| bare(h).split(|c: char| !c.is_alphanumeric()).map(str::to_string).collect()).collect();
    let col = |w: &[&str], not: &[usize]| (0..head.len()).find(|c| !not.contains(c) && head[*c].iter().any(|x| w.contains(&x.as_str())));
    // Without columns for them: "Painting (5 hours @ $40/hour)".
    let price = col(&["price", "rate", "each"], &[]);
    let pieces = col(&["quantity", "qty", "hours", "units", "pieces"], &[price.unwrap_or(usize::MAX)]);
    if price.is_some() != pieces.is_some() {
        return None;
    }
    let line = (0..head.len()).rev().find(|c| ![price, pieces].contains(&Some(*c)) && (*c > 0) && head[*c].iter().any(|x| ["total", "amount", "sum", "subtotal", "cost"].contains(&x.as_str())))?;
    // A discount or a tax on each line, a price for a dozen or for 100.
    if head.iter().flatten().any(|x| ["discount", "disc", "tax", "vat", "fee"].contains(&x.as_str())) || price.is_some_and(|p| head[p].iter().any(|x| x == "dozen" || x.chars().any(|c| c.is_ascii_digit()))) {
        return None;
    }
    let show = |n: f64| format!("{n:.2}");
    let cents = |n: f64| (n * 100.0).round() / 100.0;
    let (mut sum, mut lines, mut off) = (0.0, 0, Vec::new());
    let mut under = rows.len();
    for (i, r) in rows.iter().enumerate().skip(1).filter(|(_, r)| r.iter().any(|c| !c.trim().is_empty())) {
        let name = r.iter().map(|c| bare(c)).find(|c| !c.is_empty())?;
        if ["subtotal", "sub total", "sub-total", "total", "tax", "sales tax", "vat", "grand total", "net", "amount due"].iter().any(|w| name.starts_with(w)) {
            under = i;
            break;
        }
        let t = amount_in(r.get(line)?)?;
        let both = match (pieces, price) {
            // "Paint, 1, -, $75": a line with no price for a piece.
            (Some(_), Some(p)) if r.get(p)?.trim().trim_matches(['-', '\u{2013}', '\u{2014}']).is_empty() => {
                sum += t;
                lines += 1;
                continue;
            }
            (Some(q), Some(p)) => (r.get(q)?.to_lowercase(), r.get(p)?.to_lowercase()),
            _ => match r.iter().take(line).find_map(|c| so_many_at(c)) {
                Some(b) => b,
                None => {
                    sum += t;
                    lines += 1;
                    continue;
                }
            },
        };
        // 30 minutes at $60 an hour, 24 at $5 a dozen.
        if ["min", "day", "week", "month", "dozen"].iter().any(|u| both.0.contains(u) != both.1.contains(u) && (both.0.contains(u) || !both.1.contains("each"))) {
            return None;
        }
        let (q, p) = (amount_in(&both.0)?, amount_in(&both.1)?);
        let right = cents(q * p);
        if (right - t).abs() > 0.011 {
            off.push(format!("\u{201c}{}\u{201d} is {} x {} = {}, not {}", r.iter().find(|c| !c.trim().is_empty())?.trim().trim_matches('*'), crate::localai_tools::fmt_num(q), crate::localai_tools::fmt_num(p), show(right), show(t)));
        }
        sum += right;
        lines += 1;
    }
    if lines == 0 {
        return None;
    }
    let (sub, mut all) = (cents(sum), cents(sum));
    for r in &rows[under..] {
        let Some(name) = r.iter().map(|c| bare(c)).find(|c| !c.is_empty()) else { continue };
        let Some(said) = r.iter().skip(1).rev().find(|c| !c.trim().is_empty()).and_then(|c| amount_in(c)) else { break };
        let right = if name.contains("incl") {
            break;
        } else if name.contains("tax") && !name.starts_with("total") || name.starts_with("vat") {
            let Some(pc) = r.iter().flat_map(|c| c.split(|x: char| x.is_whitespace() || matches!(x, '(' | ')' | '*' | ':'))).find_map(|w| w.strip_suffix('%')?.parse::<f64>().ok()) else { break };
            let t = cents(sub * pc / 100.0);
            all = cents(all + t);
            t
        } else if ["subtotal", "sub total", "sub-total", "net"].iter().any(|w| name.starts_with(w)) {
            sub
        } else if ["total", "grand total", "amount due"].iter().any(|w| name.starts_with(w)) {
            all
        } else {
            // A discount, a deposit: what it does to the rest isn't known.
            break;
        };
        if (right - said).abs() > 0.011 {
            off.push(format!("\u{201c}{}\u{201d} is {}, not {}", r.iter().find(|c| !c.trim().is_empty())?.trim().trim_matches('*'), show(right), show(said)));
        }
    }
    (!off.is_empty()).then(|| format!("The sums in the table are wrong: {}. Put each of these right in the file, and where the text says them.", off.join("; ")))
}

/// The same for the tables of a document in Markdown.
fn wrong_bill_in(text: &str) -> Option<String> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for l in text.lines().chain([""]) {
        match l.trim().strip_prefix('|') {
            Some(r) => {
                let cells: Vec<String> = r.strip_suffix('|').unwrap_or(r).split('|').map(|c| c.trim().to_string()).collect();
                if !cells.iter().all(|c| c.chars().all(|c| "-: ".contains(c)) && !c.is_empty()) {
                    rows.push(cells);
                }
            }
            None if rows.is_empty() => {}
            None => match wrong_bill(&rows) {
                Some(w) => return Some(w),
                None => rows.clear(),
            },
        }
    }
    None
}

#[test]
fn an_invoice_adds_up() {
    let t = "# Invoice 41\n\n| Description | Rate/Price | Quantity | Total |\n|---|---|---|---|\n| Cabling | $85/hr | 6 hours | $560.00 |\n| Wall Plates | $12.50/each | 4 units | $50.00 |\n| **Subtotal** | | | **$610.00** |\n| Sales Tax (8%) | | | $48.80 |\n| **Total Due** | | | **$658.80** |\n\nThanks.\n";
    let w = wrong_bill_in(t).unwrap();
    for x in ["\u{201c}Cabling\u{201d} is 6 x 85 = 510.00, not 560.00", "\u{201c}Subtotal\u{201d} is 560.00, not 610.00", "\u{201c}Sales Tax (8%)\u{201d} is 44.80, not 48.80", "\u{201c}Total Due\u{201d} is 604.80, not 658.80"] {
        assert!(w.contains(x), "{x}: {w}");
    }
    let right = t.replace("$560.00 |", "$510.00 |").replace("$610.00", "$560.00").replace("$48.80", "$44.80").replace("$658.80", "$604.80");
    assert!(wrong_bill_in(&right).is_none(), "{:?}", wrong_bill_in(&right));
    // The hours changed in the words, and the sums left as they were.
    let bill = "| Description | Amount |\n|---|---|\n| Painting services (7 hours @ $40/hour) | $200 |\n| Paint materials | $75 |\n| **Total** | **$275** |\n";
    let w = wrong_bill_in(bill).unwrap();
    assert!(w.contains("is 7 x 40 = 280.00, not 200.00") && w.contains("\u{201c}Total\u{201d} is 355.00, not 275.00"), "{w}");
    for ok in [bill.replace("7 hours", "5 hours"), bill.replace("$200", "$280").replace("$275", "$355"), bill.replace("(7 hours @ $40/hour)", "on 2 days, 7 to 9"), bill.replace("7 hours @ $40/hour", "90 minutes at $40/hour")] {
        assert!(wrong_bill_in(&ok).is_none(), "{:?}\n{ok}", wrong_bill_in(&ok));
    }
    let bill = "| Description | Quantity | Rate | Amount |\n|---|---|---|---|\n| Painting | 7 hours | $40/hour | $200 |\n| Paint | 1 | - | $75 |\n| **Subtotal** | | | **$275** |\n";
    let w = wrong_bill_in(bill).unwrap();
    assert!(w.contains("280.00, not 200.00") && w.contains("is 355.00, not 275.00"), "{w}");
    assert!(wrong_bill_in(&bill.replace("7 hours", "5 hours")).is_none());
    // What isn't plainly one: a discount ends it, and so does a word for a number.
    for ok in [
        right.replace("| Sales Tax (8%) | | | $44.80 |", "| Discount | | | $20.00 |").replace("$604.80", "$540.00"),
        t.replace("6 hours", "about a day"),
        t.replace("6 hours", "4-6 hours"),
        t.replace("6 hours", "360 minutes"),
        t.replace("$12.50/each", "$12.50/dozen"),
        t.replace("| Quantity |", "| Quantity | Discount |"),
        "| Item | Price | Total |\n|---|---|---|\n| A | 5 | 9 |\n".to_string(),
        "| Hotel | Price a night | Hours open | Total rooms |\n|---|---|---|---|\n| A | $90 | 24 | see page |\n".to_string(),
    ] {
        assert!(wrong_bill_in(&ok).is_none(), "{:?}\n{ok}", wrong_bill_in(&ok));
    }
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
    if let Some(w) = word(&from) {
        return edit_word(ctx, &from, w, changes, &asked, called);
    }
    let mut text = match written(&from) {
        Some(src) => fs::read_to_string(&src).map_err(|_| "That file isn't text, so it can't be changed this way.".to_string())?,
        // Theirs, as it was read for the question. Of several sheets, one
        // alone can't be changed.
        None => their_sheet(ctx, &from).filter(|t| !t.starts_with(crate::office::SHEET)).ok_or("That file can't be changed this way.")?,
    };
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
    // Once an answer: a swap done twice is undone again.
    let first = !ctx.trail.borrow().made.iter().any(|m| m.0 == from);
    let in_order = if ext_of(&name_of(&from)) == "pptx" { asked_order(&text, &asked).filter(|_| first).or_else(|| other_order(&text, changes)) } else { None };
    let in_order = in_order.or_else(|| asked_swap(&text, &asked).filter(|_| first && matches!(ext_of(&name_of(&from)).as_str(), "pptx" | "docx" | "pdf" | "md" | "txt")));
    let changes = if let Some(t) = in_order { text = t; &[] } else { changes };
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
        if let Some(t) = Some(&text).filter(|_| ext_of(&name_of(&from)) == "pptx").and_then(|t| whole_slide(t, f, r, &asked)) {
            if let Some(e) = wrong_slide_out(&old, f, &asked).filter(|_| r.trim().is_empty()) {
                return Err(e);
            }
            text = t;
            continue;
        }
        // Nothing to find, and a row or a line to put in: at the end, and
        // above the total when there is one.
        if f.trim().is_empty() && !r.trim().is_empty() && matches!(ext_of(&name_of(&from)).as_str(), "csv" | "xlsx" | "docx" | "md" | "txt") {
            text = at_the_end(&text, r, sheet);
            continue;
        }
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
        // Made already: a small model changed it back to find the old words.
        if !sheet && r.trim().chars().count() > 12 && !text.contains(f.trim()) && text.contains(r.trim()) && nearest(&text, f).is_some_and(|l| l.contains(r.trim()) || r.contains(l.as_str())) {
            return Err(format!("{} says \u{201c}{}\u{201d} already, so that change is made. Nothing more was changed. Tell the person that it is done.", name_of(&from), r.trim().chars().take(160).collect::<String>()));
        }
        // "Change garlic to onions", and the line is there twice: both.
        if text.matches(f.as_str()).count() > 1 && everywhere(&asked, &text, &[(f.clone(), r.clone())]) {
            text = text.replace(f.as_str(), r);
            continue;
        }
        text = replace_one(&text, f, r).map_err(|e| format!("Change {} of {}: {e} Nothing was changed{}.", n + 1, changes.len(), if changes.len() > 1 { ", by the other changes neither: send all of them again" } else { "" })).map_err(|e| {
            // Short enough to be shown whole: no looking it up first, and no
            // guessing at it from the document it was made from.
            if e.contains("look_in_file") && old.chars().count() < 3_000 { format!("{} {} now reads:\n{old}", e.replace(", or look them up with look_in_file", ""), name_of(&from)) } else { e }
        })?;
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
        // "Mug, 16.00" among rows without a space there.
        if !before.contains(", ") && !before.contains('"') {
            text = text.lines().map(|l| format!("{}\n", if l.contains('"') { l.to_string() } else { l.replace(", ", ",") })).collect();
        }
        let twice = ["again", "another", "copy", "duplicate", "twice", "repeat"].iter().any(|w| asked.to_lowercase().contains(w));
        if let Some(t) = put_in_twice(&before, &text).filter(|_| !twice) {
            text = t;
        }
        if let Some(t) = total_in_place(&text) {
            text = t;
        }
        if let Some(t) = headed(&before, &text) {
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
    // Slides in another order: no line of them changed.
    let told = match changed_lines(&before, &text) {
        _ if text != before && ext_of(&name_of(&from)) == "pptx" && asked_order(&before, &asked).is_some_and(|t| t == text) => format!("The slides now come in this order: {}.", slide_places(&text).iter().map(|s| s.2.clone()).collect::<Vec<_>>().join("; ")),
        t => t,
    };
    let now = format!("{told}{}", still_there(&text, changes, &asked).unwrap_or_default());
    let to_write = if ics { text.lines().map(|l| format!("{}\r\n", folded(l))).collect() } else { text.clone() };
    // Sorted by find and replace: the rows were put in and the old ones left.
    let again = more_often(&before, &text).filter(|_| sheet);
    // "Add a column and a total at the bottom": the column came, no total.
    let still = if ext_of(&name_of(&from)) == "pptx" {
        // Taken out by one change and another put in by the next: counted
        // from the deck as it was before this answer.
        let deck = ctx.chat.msgs.iter().rev().flat_map(|m| m.files.iter().rev()).next().filter(|f| !first && ext_of(f) == "pptx").and_then(|f| written(Path::new(f))).and_then(|f| fs::read_to_string(f).ok());
        slide_left_in(&asked, slides::read(deck.as_deref().unwrap_or(&before)).slides.len(), slides::read(&text).slides.len())
    } else { None };
    let missing = if ext_of(&name_of(&from)) == "pptx" { slide_not_added(&asked, &before, &text) } else { None };
    let lost = if sheet { gone_too(&asked, &before, &text).or_else(|| not_added(&asked, &text)) } else { dropped_by(&asked, &before, &text) };
    // An invoice that added up, or was sent back for it.
    let bill = if matches!(ext_of(&name_of(&from)).as_str(), "docx" | "pdf" | "md" | "odt") { wrong_bill_in(&text).filter(|_| !first || wrong_bill_in(&before).is_none()) } else { None };
    let bare = no_total(&name_of(&from), &text, &asked.to_lowercase()).map(|w| format!("{w} Use edit_file: find the last row, and replace it with itself and the new row under it."));
    // Cells that no longer stand under their headings, or a total that was
    // right and isn't any more.
    let off = wider_rows(&text).filter(|_| wider_rows(&before).is_none() || !first).or_else(|| wrong_total(&text).filter(|_| wrong_total(&before).is_none())).or_else(|| counts_itself(&text).filter(|_| counts_itself(&before).is_none())).or_else(|| wrong_shares(&slides::read_csv(&text), crate::localai_read::asks_for_shares(&asked)).filter(|_| !first || wrong_shares(&slides::read_csv(&before), true).is_none())).filter(|_| sheet);
    // The change that puts a word right may miss it, so the word that was
    // still in is looked for again.
    let mut all = changes.to_vec();
    all.extend(still_in(&ctx.trail.borrow().to_fix).map(|w| (w, "-".to_string())));
    let left = still_there(&text, &all, &asked).filter(|_| everywhere(&asked, &text, &all));
    let with = |mut m: Made| {
        m.problems.extend(left.clone().filter(|_| !tried_enough(ctx, &m.path)).map(|l| l.trim().replace(" If the person meant those as well, change them too, before you answer.", " Change those too.")));
        m.problems.extend(still.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(missing.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(lost.clone().filter(|_| !tried_enough(ctx, &m.path)));
        m.problems.extend(bill.clone().filter(|_| !tried_enough(ctx, &m.path)));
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

/// A Word document of theirs, changed where it lies: it keeps its look.
fn edit_word(ctx: &Ctx, from: &Path, mut w: Word, changes: &[(String, String)], asked: &str, called: Option<String>) -> Result<Made, String> {
    if changes.is_empty() {
        return Err("Say what to change: a list of find and replace.".into());
    }
    let before = w.text();
    for (n, (f, r)) in changes.iter().enumerate() {
        // A line break written as a backslash and an n.
        let (f, r) = if f.contains("\\n") || r.contains("\\n") { (f.replace("\\n", "\n"), r.replace("\\n", "\n")) } else { (f.clone(), r.clone()) };
        let now = w.text();
        let every = everywhere(asked, &now, &[(f.clone(), r.clone())]);
        w.change(&f, &r, every).map_err(|e| {
            let done = r.trim().chars().count() > 12 && now.contains(r.trim());
            let like = nearest(&now, &f).filter(|_| e.contains("isn't in the file")).map(|l| format!(" The line most like it is: \u{201c}{l}\u{201d}.")).unwrap_or_default();
            let all = if e.contains("isn't in the file") && before.chars().count() < 3_000 { format!(" {} reads:\n{before}", name_of(from)) } else { String::new() };
            if done { format!("{} says that already, so that change is made. Nothing more was changed. Tell the person that it is done.", name_of(from)) } else { format!("Change {} of {}: {e}{like} Nothing was changed{}.", n + 1, changes.len(), if changes.len() > 1 { ", by the other changes neither: send all of them again" } else { "" }) + &all }
        })?;
    }
    let text = w.text();
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let tries = ctx.trail.borrow().made.iter().find(|m| m.0 == from).map(|m| m.1);
    let mut to = match (tries, called) {
        (Some(_), _) => from.to_path_buf(),
        (_, Some(c)) => unique(&dir.join(safe_name(&format!("{c}.docx")))),
        _ => dir.join(next_version(&name_of(from))),
    };
    while tries.is_none() && to.exists() {
        to = dir.join(next_version(&name_of(&to)));
    }
    util::write_atomic(&to, &w.bytes(), 0o644).map_err(|e| e.0)?;
    let mut problems: Vec<String> = still_there(&text, changes, asked).map(|l| l.trim().replace(" If the person meant those as well, change them too, before you answer.", " Change those too.")).into_iter().chain(dropped_by(asked, &before, &text)).collect();
    if tries.unwrap_or(0) >= TRIES {
        problems.clear();
    }
    let mut trail = ctx.trail.borrow_mut();
    trail.to_fix = problems.clone();
    trail.broken = still_wrong(&name_of(&to), &problems);
    trail.made.retain(|x| x.0 != to);
    trail.made.push((to.clone(), tries.unwrap_or(0) + 1));
    Ok(Made { path: to, now: changed_lines(&before, &text), problems, ..Default::default() })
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
    (out && is > most && was > 1).then(|| format!("They asked to take a slide out, and the deck had {was} slides before and has {is} now, so it is still in there. To take it out, put only the slide's title in find and leave replace empty: the whole slide goes."))
}

/// The slide that is about to go isn't the one they named: with both asked
/// at once, a small model took out the last one.
fn wrong_slide_out(text: &str, find: &str, asked: &str) -> Option<String> {
    let words = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && !["the", "and", "for", "of", "to", "in", "on", "our", "we", "is", "one", "last", "slide"].contains(w)).map(str::to_string).collect::<Vec<_>>();
    let said = words(asked);
    // "What didn't go well" isn't "What Went Well", however many words they
    // share, and it may well be "Challenges".
    let bad = |w: &[String]| w.iter().any(|w| ["not", "didn", "don", "doesn", "wasn", "isn", "wrong", "bad", "poorly", "problem", "problems", "trouble", "troubles", "challenge", "challenges", "difficulties", "setbacks", "struggles"].contains(&w.as_str()));
    let named = |t: &str| { let w = words(t); if bad(&w) != bad(&said) { return (0, w.len()); } (w.iter().filter(|w| said.contains(w)).count(), w.len()) };
    let first = find.trim().trim_matches('-').trim().lines().next()?.trim_start_matches('#').trim();
    if slide_left_in(asked, 2, 3).is_none() || named(first).0 > 0 || bad(&said) && bad(&words(first)) || asked.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let meant = slide_places(text).into_iter().map(|s| s.2).filter(|t| { let (n, of) = named(t); n > 1 && n * 2 > of }).max_by_key(|t| named(t).0)?;
    Some(format!("That would take out \u{201c}{first}\u{201d}, and they asked for \u{201c}{meant}\u{201d} to go. Nothing was changed: send all the changes again, with \u{201c}{meant}\u{201d} in find and replace empty."))
}

/// Where each slide of a deck's text begins and ends, with its title.
fn slide_places(text: &str) -> Vec<(usize, usize, String)> {
    let mut all: Vec<(usize, usize, String)> = Vec::new();
    let (mut pos, mut open, mut fence) = (0, None::<(usize, String)>, false);
    for l in text.split_inclusive('\n') {
        let t = l.trim();
        fence ^= t.starts_with("```");
        let title = t.strip_prefix("## ").or(t.strip_prefix("# ")).filter(|_| !fence).map(|t| t.trim().trim_matches('*').to_string());
        if !fence && t.len() >= 3 && t.bytes().all(|b| b == b'-') {
            all.extend(open.take().map(|(a, n)| (a, pos, n)));
        } else if let Some(n) = title {
            match &open {
                Some((_, had)) if had.is_empty() => open = open.take().map(|(a, _)| (a, n)),
                // "## Under the title" right below "# Title" is the same slide.
                Some((a, _)) if t.starts_with("## ") && text[*a..pos].trim().lines().count() == 1 => {}
                _ => {
                    all.extend(open.take().map(|(a, n)| (a, pos, n)));
                    open = Some((pos, n));
                }
            }
        } else if open.is_none() && !t.is_empty() && !(all.is_empty() && t.to_lowercase().starts_with("style:")) {
            open = Some((pos, String::new()));
        }
        pos += l.len();
    }
    all.extend(open.map(|(a, n)| (a, pos, n)));
    all
}

/// A deck with bars between its slides, and headings within them: "##" there
/// is a part of its slide, where it otherwise begins one of its own. Six
/// slides counted as nine were sent back three times over.
fn parts_within(text: &str) -> Option<String> {
    let mut slides: Vec<Vec<&str>> = vec![vec![]];
    let mut fence = false;
    for l in text.lines() {
        fence ^= l.trim_start().starts_with("```");
        if !fence && l.trim().len() > 2 && l.trim().bytes().all(|b| b == b'-') { slides.push(vec![]) } else { slides.last_mut()?.push(l) }
    }
    if slides.len() < 3 {
        return None;
    }
    let mut any = false;
    let out: Vec<String> = slides.iter().map(|s| {
        let of = |w: &str| s.iter().filter(|l| l.trim_start().starts_with(w)).count();
        let under = |i: usize| s[..i].iter().rev().find(|l| !l.trim().is_empty()).is_some_and(|l| l.starts_with("# "));
        let parts: Vec<usize> = (0..s.len()).filter(|i| s[*i].trim_start().starts_with("## ") && !under(*i)).collect();
        if of("# ") != 1 || of("```") > 0 || parts.is_empty() || parts.len() > 4 {
            return s.join("\n");
        }
        any = true;
        s.iter().enumerate().map(|(i, l)| {
            let t = l.trim_start();
            if parts.contains(&i) { format!("#{t}") } else if let Some(r) = t.strip_prefix("### ") { format!("- **{}**", r.trim().trim_matches('*')) } else { l.to_string() }
        }).collect::<Vec<_>>().join("\n")
    }).collect();
    any.then(|| out.iter().map(|s| s.trim_matches('\n')).collect::<Vec<_>>().join("\n\n---\n\n") + "\n")
}

/// The deck with one slide less, the best ways first: without a last "Any
/// questions?", else with two short slides beside each other on one.
fn one_slide_less(text: &str) -> Vec<String> {
    let all = slide_places(text);
    let bars = |t: &str| t.trim().trim_matches('-').trim().to_string();
    let put = |from: usize, to: usize, new: &str| {
        let parts = [bars(&text[..from]), new.to_string(), bars(&text[to..])];
        // The style line isn't a slide.
        let style = slide_places(&parts[0]).is_empty();
        let rest = parts[1..].iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join("\n\n---\n\n");
        format!("{}{}{rest}\n", parts[0], if parts[0].is_empty() || rest.is_empty() { "" } else if style { "\n\n" } else { "\n\n---\n\n" })
    };
    let mut out: Vec<String> = parts_within(text).into_iter().collect();
    if let Some((a, b, name)) = all.last().filter(|_| all.len() > 2) {
        let n = name.to_lowercase();
        if ["question", "thank", "the end", "q&a"].iter().any(|w| n.contains(w)) && text[*a..*b].len() < name.len() + 120 {
            out.push(put(*a, *b, ""));
        }
    }
    // What is on it, as bullets; none when it holds more than words.
    let body = |(a, b, _): &(usize, usize, String)| -> Option<(Vec<String>, String)> {
        let t = bars(&text[*a..*b]);
        if t.contains("```") || t.contains("![") || t.lines().any(|l| ["|", ">", "###"].iter().any(|w| l.trim_start().starts_with(w))) {
            return None;
        }
        let (notes, lines): (Vec<&str>, Vec<&str>) = t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).partition(|l| l.to_lowercase().starts_with("notes:"));
        let lines: Vec<String> = lines.iter().map(|l| format!("- {}", l.trim_start_matches(['-', '*', '\u{2022}']).trim_start_matches(' '))).map(|l| if l.matches("**").count() % 2 == 1 { l.replacen("- ", "- **", 1) } else { l }).collect();
        Some((lines, notes.iter().map(|n| n[6..].trim()).collect::<Vec<_>>().join(" ")))
    };
    let mut pairs: Vec<(usize, String)> = Vec::new();
    for w in all[all.len().min(1)..].windows(2) {
        let (Some(a), Some(b)) = (body(&w[0]), body(&w[1])) else { continue };
        let (x, y) = (w[0].2.trim(), w[1].2.trim());
        if x.is_empty() || y.is_empty() || a.0.is_empty() || b.0.is_empty() || a.0.len().max(b.0.len()) > 6 {
            continue;
        }
        let notes = [a.1, b.1].iter().filter(|n| !n.is_empty()).cloned().collect::<Vec<_>>().join(" ");
        let new = format!("# {x}, {y}\n\n### {x}\n{}\n\n### {y}\n{}{}", a.0.join("\n"), b.0.join("\n"), if notes.is_empty() { String::new() } else { format!("\n\nNotes: {notes}") });
        pairs.push((new.len(), put(w[0].0, w[1].1, &new)));
    }
    pairs.sort_by_key(|p| p.0);
    out.extend(pairs.into_iter().map(|p| p.1));
    out
}

/// "Change garlic to onions and leave everything else as it is": that word
/// wherever it stands, and nothing else. A small model wrote new lines about
/// onions, with the garlic still in them.
fn asked_swap(text: &str, asked: &str) -> Option<String> {
    let low = asked.to_lowercase();
    if low.len() != asked.len() {
        return None;
    }
    let mut end = low.trim_end().trim_end_matches(['.', '!']).len();
    for tail in ["leave everything else as it is", "leave everything else as is", "leave the rest as it is", "leave the rest", "leave everything else", "keep everything else the same", "keep the rest the same", "keep the rest", "keep everything else", "everywhere", "please", "and", ","].repeat(2) {
        if let Some(t) = low[..end].strip_suffix(tail) {
            end = t.trim_end().trim_end_matches(['.', ',', ';']).len();
        }
    }
    let w: Vec<&str> = asked[..end].split_whitespace().collect();
    let w = if w.first().is_some_and(|p| p.eq_ignore_ascii_case("please")) { &w[1..] } else { &w[..] };
    let [verb, from, to, new @ ..] = w else { return None };
    let from = from.trim_matches(['"', '\u{201c}', '\u{201d}', '\'']);
    let new = new.join(" ");
    let new = new.trim_matches(['"', '\u{201c}', '\u{201d}', '\'']);
    let dates = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday", "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december", "today", "tomorrow"];
    // "Change everything to blue" and "change titles to capitals" are other
    // things, and a date brings its weekday along.
    let about = ["everything", "it", "this", "that", "them", "all", "title", "titles", "heading", "headings", "text", "slide", "slides", "table", "tables", "bullets", "list", "color", "colors", "style", "font", "date", "dates", "time", "price", "name", "names"];
    let same_kind = ["capitals", "bold", "uppercase", "lowercase", "italics", "bullets", "numbers", "words", "past", "english", "german", "spanish", "french", "something", "better", "shorter"];
    let f = from.to_lowercase();
    let n = new.to_lowercase();
    if !["change", "replace", "swap"].iter().any(|v| verb.eq_ignore_ascii_case(v)) || !["to", "with", "for", "by", "into"].contains(&to.to_lowercase().as_str()) || f.chars().count() < 3 || !f.chars().all(char::is_alphabetic) || new.is_empty() || n.split(' ').count() > 3 || !n.chars().all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '\'')) || about.contains(&f.as_str()) || dates.contains(&f.as_str()) || n.split(' ').any(|w| same_kind.contains(&w) || dates.contains(&w) || ["a", "an", "and", "but", "the", "all", "every", "there", "here", "only", "on", "in", "at", "once", "again", "too", "now", "instead", "first", "second", "last", "above", "below", "under", "if", "where", "when"].contains(&w)) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let (mut hits, mut word) = (0, String::new());
    for c in text.chars().chain(['\n']) {
        if c.is_alphanumeric() {
            word.push(c);
            continue;
        }
        if !word.is_empty() && word.to_lowercase() == f {
            hits += 1;
            if word.len() > 1 && word.chars().all(char::is_uppercase) {
                out.push_str(&new.to_uppercase());
            } else if word.starts_with(char::is_uppercase) {
                let mut c = new.chars();
                out.extend(c.next().into_iter().flat_map(char::to_uppercase));
                out.push_str(c.as_str());
            } else {
                out.push_str(new);
            }
        } else {
            out.push_str(&word);
        }
        word.clear();
        out.push(c);
    }
    out.pop();
    (hits > 0).then_some(out)
}

/// What the instructions say about a slide, copied onto it: "up to 6 short
/// bullets:" above them, and "### Heading: Beans".
fn without_rules(deck: &str) -> Option<String> {
    let mut code = false;
    let kept: Vec<String> = deck.lines().filter_map(|l| {
        let t = l.trim();
        code ^= t.starts_with("```");
        let plain = t.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase().replace('`', "");
        let words: Vec<&str> = plain.split_whitespace().collect();
        if !code && matches!(words[..], ["up", "to", "4" | "5" | "6" | "7", "short", ..] | ["up", "to", "4" | "5" | "6" | "7", "bullets" | "lines"]) && words.len() < 6 && ["bullets", "lines"].iter().any(|x| plain.ends_with(x)) {
            return None;
        }
        Some(match t.strip_prefix("### Heading:").filter(|r| !code && !r.trim().is_empty()) {
            Some(r) => format!("### {}", r.trim()),
            None => l.to_string(),
        })
    }).collect();
    let out = kept.join("\n");
    (out.trim_end() != deck.trim_end()).then_some(out)
}

/// The slides in this order, each whole.
fn ordered(text: &str, order: &[usize]) -> String {
    let all = slide_places(text);
    let bars = |t: &str| t.trim().trim_matches('-').trim().to_string();
    let style = bars(&text[..all[0].0]);
    let slides: Vec<String> = order.iter().map(|i| bars(&text[all[*i].0..all[*i].1])).collect();
    format!("{style}{}{}\n", if style.is_empty() { "" } else { "\n\n" }, slides.join("\n\n---\n\n"))
}

/// "Put the music before the food", "move slide 2 to the end", "swap the
/// food and the music" and nothing else: the app does it, however the model
/// went about it. A small one lost half a slide on the way.
fn asked_order(text: &str, asked: &str) -> Option<String> {
    let q = asked.to_lowercase().replace("in front of", "before").replace("ahead of", "before").replace("switch", "swap");
    let q = q.trim().trim_end_matches(['.', '!', '?']);
    let q = ["please ", "can you ", "could you ", "now "].iter().fold(q, |q, p| q.strip_prefix(p).unwrap_or(q));
    let q = ["please", "instead"].iter().fold(q, |q, p| q.strip_suffix(p).map_or(q, |q| q.trim_end_matches([' ', ','])));
    if q.lines().count() != 1 || q.split_whitespace().count() > 16 || q.contains([',', '.', ';', ':']) {
        return None;
    }
    let all = slide_places(text);
    let which = |t: &str| -> Option<usize> {
        let w: Vec<&str> = t.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !["the", "slide", "slides", "one", "about", "on", "with", "number", "a", "my", "our"].contains(w)).collect();
        if let [n] = w[..] {
            let n = if n == "last" { all.len().checked_sub(1) } else { ["first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth"].iter().position(|x| *x == n).or_else(|| n.parse::<usize>().ok()?.checked_sub(1)) };
            if let Some(n) = n {
                return (n < all.len()).then_some(n);
            }
        }
        // The one slide whose title says it, or else the one with it at all.
        let only = |said: &dyn Fn(usize) -> String| {
            let hit: Vec<usize> = (0..all.len()).filter(|i| {
                let s = said(*i).to_lowercase();
                let s: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).collect();
                w.iter().all(|w| s.contains(w))
            }).collect();
            (hit.len() == 1).then(|| hit[0])
        };
        if w.is_empty() { None } else { only(&|i| all[i].2.clone()).or_else(|| only(&|i| text[all[i].0..all[i].1].to_string())) }
    };
    let mut order: Vec<usize> = (0..all.len()).collect();
    if let Some((a, b)) = q.strip_prefix("swap ").and_then(|r| r.split_once(" and ").or_else(|| r.split_once(" with "))) {
        order.swap(which(a)?, which(b)?);
    } else {
        let r = q.strip_prefix("put ").or_else(|| q.strip_prefix("move "))?;
        let (a, to) = if let Some(a) = [" to the end", " at the end", " last"].iter().find_map(|e| r.strip_suffix(e)) {
            (which(a)?, None)
        } else if let Some((a, b)) = r.split_once(" before ") {
            (which(a)?, Some((which(b)?, 0)))
        } else {
            let (a, b) = r.split_once(" after ")?;
            (which(a)?, Some((which(b)?, 1)))
        };
        if to.is_some_and(|t| t.0 == a) {
            return None;
        }
        order.retain(|i| *i != a);
        let n = to.map_or(order.len(), |(b, n)| order.iter().position(|i| *i == b).unwrap_or(0) + n);
        order.insert(n, a);
    }
    (!order.iter().enumerate().all(|(i, n)| i == *n)).then(|| ordered(text, &order))
}

/// "Put the music before the food": the titles changed places, and what was
/// under them stayed. The slides themselves change places.
fn other_order(text: &str, changes: &[(String, String)]) -> Option<String> {
    let all = slide_places(text);
    let words = |t: &str| t.trim().trim_start_matches('#').to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(str::to_string).collect::<Vec<_>>();
    // The slide with this title, or the one its words are nearest to.
    let which = |t: &str| -> Option<usize> {
        if t.trim().is_empty() || t.trim().lines().count() != 1 {
            return None;
        }
        let w = words(t);
        let of = |i: usize| { let s = words(&all[i].2); let n = s.iter().filter(|x| w.contains(x)).count(); (n * 2 > s.len().max(w.len()) && n > 0).then_some(n) };
        (0..all.len()).find(|i| words(&all[*i].2) == w && !w.is_empty()).or_else(|| (0..all.len()).filter(|i| of(*i).is_some()).max_by_key(|i| of(*i)))
    };
    if changes.len() < 2 || !changes.iter().all(|(f, _)| all.iter().any(|s| words(&s.2) == words(f) && f.trim().lines().count() == 1)) {
        return None;
    }
    let pairs: Vec<(usize, usize)> = changes.iter().map(|(f, r)| Some((which(f)?, which(r)?))).collect::<Option<_>>()?;
    let (mut from, mut to): (Vec<usize>, Vec<usize>) = pairs.iter().copied().unzip();
    from.sort();
    to.sort();
    let before = from.len();
    from.dedup();
    if from.len() != before || from != to || pairs.iter().all(|(a, b)| a == b) {
        return None;
    }
    Some(ordered(text, &(0..all.len()).map(|i| pairs.iter().find(|p| p.0 == i).map_or(i, |p| p.1)).collect::<Vec<_>>()))
}

/// A whole slide taken out by its title, or put in at the end with nothing to
/// find. Copying a slide word for word to take it out, a small model left
/// half of it on the slide before.
fn whole_slide(text: &str, find: &str, put: &str, asked: &str) -> Option<String> {
    if find.trim().is_empty() {
        let new = put.trim().trim_matches('-').trim();
        let first = put.lines().map(str::trim).find(|l| l.trim_matches('-') != "").unwrap_or("");
        // Its title without the sign for one.
        let new = if !first.is_empty() && first.chars().count() < 80 && !first.starts_with(['#', '-', '*', '|', '>', '`', '!', '\u{2022}']) && new.lines().count() > 1 { format!("# {new}") } else { new.to_string() };
        return new.starts_with('#').then(|| format!("{}\n\n---\n\n{new}\n", text.trim_end().trim_end_matches("\n---").trim_end()));
    }
    let q = asked.to_lowercase();
    if !put.trim().is_empty() || !["slide", "deck", "presentation"].iter().any(|w| q.contains(w)) {
        return None;
    }
    let bare = |t: &str| t.trim().trim_start_matches('#').trim().trim_matches('*').to_lowercase();
    let first = find.trim().trim_matches('-').trim().lines().next()?;
    // More than the title is a slide only when it was meant to go as one.
    if find.trim().trim_matches('-').trim().lines().count() > 1 && !(first.starts_with('#') && slide_left_in(asked, 2, 3).is_some()) {
        return None;
    }
    let all = slide_places(text);
    let mine: Vec<&(usize, usize, String)> = all.iter().filter(|s| !s.2.is_empty() && bare(&s.2) == bare(first)).collect();
    let [(a, b, _)] = mine[..] else { return None };
    if all.len() < 2 {
        return None;
    }
    let (before, after) = (text[..*a].trim_end(), text[*b..].trim_start().trim_start_matches('-').trim_start());
    let before = before.strip_suffix("---").unwrap_or(before).trim_end();
    // Nothing or only the style before it: what follows is the first now.
    let bar = if after.is_empty() { "" } else if slide_places(before).is_empty() { "\n\n" } else { "\n\n---\n\n" };
    Some(format!("{before}{bar}{after}").trim_start().trim_end().to_string() + "\n")
}

/// The document just dropped with a question that changes it, and how: a small
/// model searched for it, laid out plans and read it again, 13 steps for a date.
pub fn dropped_there(m: &localai::Msg) -> Option<String> {
    let [a] = m.attachments.as_slice() else { return None };
    let q = m.text.to_lowercase();
    if a.image || !matches!(ext_of(&a.name).as_str(), "docx" | "odt" | "txt" | "md") || q.len() > 800 || q.contains("translat") || q.trim_end().ends_with('?') || !(crate::localai_tools::asks_for_change(&q) || ["moved", "moves", "changed", "is now", "wrong"].iter().any(|w| q.contains(w))) {
        return None;
    }
    Some(format!("(From the app, not the person: if they want {0} itself changed, call edit_file now with name \"{0}\" and changes like [{{\"find\": \"the old words, copied exactly\", \"replace\": \"the new words\"}}]. To add something at the end leave find empty. It needs no plan and no search, and they get the changed file under your answer.)", a.name))
}

/// The newest sheet of this chat as it is, for a question that changes it. A
/// small model guessed at its rows four times over before it looked.
pub fn sheet_there(chat: &localai::Chat, asked: &str) -> Option<String> {
    let w: Vec<String> = asked.to_lowercase().split(|c: char| !c.is_alphanumeric()).map(str::to_string).collect();
    if !w.iter().any(|w| ["add", "change", "remove", "delete", "take", "put", "replace", "forgot", "goes", "went", "update", "fix", "correct", "insert", "drop", "swap", "instead"].contains(&w.as_str())) || asked.len() > 1_000 {
        return None;
    }
    // Only right after it was made or changed: later the talk may be of something else.
    let f = chat.msgs.iter().rev().find(|m| !m.user)?.files.last().filter(|f| matches!(ext_of(f).as_str(), "xlsx" | "csv"))?;
    let text = fs::read_to_string(written(Path::new(f))?).ok().filter(|t| t.len() < 1_500 && t.lines().count() > 1)?;
    Some(format!("(From the app, not the person: {} reads now:\n{}\nIf they want it changed, call edit_file. For a new row leave find empty and put the row in replace: it goes in above the total, and the app puts a total right by itself.)", name_of(Path::new(f)), text.trim_end()))
}

/// The slides of the newest deck of this chat, for a question that takes one
/// out or puts one in, and how that is done.
pub fn slides_there(chat: &localai::Chat, asked: &str) -> Option<String> {
    let q = asked.to_lowercase();
    let w: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |x: &[&str]| w.iter().any(|w| x.contains(w));
    if !has(&["slide", "slides"]) || !has(&["add", "insert", "remove", "delete", "drop", "take", "put", "cut", "leave", "one"]) {
        return None;
    }
    let f = chat.msgs.iter().rev().flat_map(|m| m.files.iter().rev()).next().filter(|f| ext_of(f) == "pptx")?;
    let text = fs::read_to_string(written(Path::new(f))?).ok()?;
    let all: Vec<String> = slide_places(&text).iter().enumerate().map(|(i, s)| format!("{}. \u{201c}{}\u{201d}", i + 1, s.2)).collect();
    (all.len() > 1).then(|| format!("(From the app, not the person: {} has these slides: {}. edit_file changes it. To take a slide out, put only its title in find and leave replace empty. To add one at the end, leave find empty and put the new slide in replace, its title first, after a #. The other slides stay as they are.)", name_of(Path::new(f)), all.join(", ")))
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

/// A number put behind every row, and the first line left as it was: a small
/// model tried it twice and gave the file back unchanged.
fn headed(before: &str, after: &str) -> Option<String> {
    let (a, b) = (slides::read_csv(before), slides::read_csv(after));
    let wide = a.first()?.len();
    let (head, rows) = (b.first()?, b.get(1..)?);
    if wide < 2 || rows.len() < 2 || a.iter().any(|r| r.len() != wide) || head.len() != wide || b.len() < a.len() || rows.iter().any(|r| r.len() != wide + 1) || rows.iter().any(|r| crate::localai_read::number(&r[wide]).is_none()) {
        return None;
    }
    let (first, rest) = after.trim_start().split_once('\n')?;
    let name = if head.iter().any(|h| h.trim().eq_ignore_ascii_case("total")) { "Sum" } else { "Total" };
    Some(format!("{},{name}\n{rest}", first.trim_end()))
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
fn a_slide_goes_by_its_title() {
    let d = "style: clean\n\n# Our year\n\nA good one.\n\n---\n\n# What went well\n\n- The shed\n\n---\n\n# What didn't\n\n- Snails\n\n---\n\n# Next year\n\n- A barrel\n";
    let q = "Add a last slide that asks for volunteers, and take out the one about what didn't go well.";
    let out = "style: clean\n\n# Our year\n\nA good one.\n\n---\n\n# What went well\n\n- The shed\n\n---\n\n# Next year\n\n- A barrel\n";
    for f in ["What didn't", "# What didn't", "# What didn't\n\n- Snails are the thing", "---\n\n# What didn't\n\n- Snails\n\n---"] {
        assert_eq!(whole_slide(d, f, "", q).as_deref(), Some(out), "{f}");
    }
    let more = whole_slide(out, "", "# Volunteers\n\n- For the compost", q).unwrap();
    assert_eq!(slides::read(&more).slides.len(), 4);
    assert_eq!(slides::read(&whole_slide(&more, "Volunteers", "", q).unwrap()).slides.len(), 3);
    assert_eq!(slides::read(&whole_slide(out, "", "---\n\nVolunteers\n- For the compost", q).unwrap()).slides.last().unwrap().title.iter().map(|x| x.text.as_str()).collect::<String>(), "Volunteers");
    assert!(whole_slide(out, "", "- For the compost\n- And the gate", q).is_none());
    assert!(whole_slide(d, "Our year", "", q).unwrap().starts_with("style: clean\n\n# What went well"));
    assert!(whole_slide(d, "- Snails", "", q).is_none() && whole_slide(d, "What didn't", "What we learned", q).is_none() && whole_slide(d, "", "", q).is_none());
    // Without bars between them.
    assert_eq!(whole_slide("# A\n\nx\n\n# B\n\ny\n\n# C\n\nz\n", "B", "", q).map(|t| slides::read(&t).slides.len()), Some(2));
    assert_eq!(slide_places(d).len(), 4);
}

#[test]
fn half_a_row_is_noticed() {
    assert_eq!(with_total("b.xlsx", "Bill,Total\nRent,1340\nCar,210.5\n", "make a spreadsheet w my bills: rent 1340 car 210.50 n the sum").unwrap().lines().last(), Some("Total,1550.5"));
    assert_eq!(as_commas("Bill Summary:\n- Rent: $1,340.00\n- Internet: $55.99\n- **Total:** $1,395.99\n").unwrap(), "Item,Amount ($)\nRent,1340.00\nInternet,55.99\nTotal,1395.99\n");
    assert!(named_amounts("Time,What\n9:00,Tea\n10:30,Lunch\n").is_none() && named_amounts("Open: 9\nNote: call first\n").is_none());
    assert!(on_one_line("Week,Who,1,Ana,2,Ben,3,Cleo").is_some() && on_one_line("Week,Who\n1,Ana\n").is_none() && on_one_line("Name,Phone,Mail").is_none());
    assert_eq!(as_commas("# Plan\n**Start:** Monday\nWho: Ana\n\n| Week | Who |\n|---|---|\n| 1 | Ana |\n| 2 | Ben |\n").unwrap(), "Week,Who\n1,Ana\n2,Ben\n");
    {
        let t = "Product,Price\nSoap,4.50\nTea towel,12.00\nMug,16.00\n";
        let q = "Put the mug back and take the soap out.";
        assert!(gone_too(q, t, "Product,Price\nMug,16.00\n").unwrap().contains("Tea towel,12.00"));
        assert!(gone_too(q, t, "Product,Price\nTea towel,12.00\nMug,16.00\n").is_none());
        assert!(gone_too("Take everyone out who paid", t, "Product,Price\nMug,16.00\n").is_none());
    }
    assert_eq!(at_the_end("Item,Amount\nRent,1250\nTotal,1250\n", "\nGym,35", true), "Item,Amount\nRent,1250\nGym,35\nTotal,1250\n");
    assert_eq!(at_the_end("Item,Amount\nRent,1250\n", "Total,1250", true), "Item,Amount\nRent,1250\nTotal,1250\n");
    assert_eq!(at_the_end("# Rules\n\nOne.\n", "Two.", false), "# Rules\n\nOne.\n\nTwo.\n");
    for (q, e, want) in [("make an invoice as a pdf for harbor dental", "docx", Some("pdf")), ("make an invoice as a pdf", "pdf", None), ("write it as a word document", "pdf", Some("docx")), ("turn this pdf into a word document", "pdf", Some("docx")),
        ("turn this word document into a pdf", "docx", Some("pdf")), ("summarize this pdf in a document", "docx", None), ("a deck as a pdf", "pptx", None), ("make a pdf version", "md", Some("pdf"))] {
        assert_eq!(their_kind(q, e), want, "{q}");
    }
    let t = "Cost,Amount\nRent,1180\nPower,96\nTotal,,1276\n";
    assert_eq!(total_in_place(t).unwrap(), "Cost,Amount\nRent,1180\nPower,96\nTotal,1276\n");
    assert_eq!(total_in_place("Item,Pieces,Each,Sum\na,2,3,6\nb,1,4,4\nTotal,,,,3,10\n").unwrap().lines().last(), Some("Total,3,,10"));
    assert!(total_in_place("Cost,Amount\nRent,1180\nPower,96\nTotal,1276\n").is_none());
    let q = "Rent goes up to 1,250, and add the gym for 35.";
    assert!(not_added(q, t).unwrap().contains("the gym for 35") && not_added(q, "Cost,Amount\nGym,35\n").is_none());
    for q in ["add 5 to each", "Add a column with 5% tax", "add up the 3 rows", "Please add a total"] {
        assert!(not_added(q, t).is_none(), "{q}");
    }
    let t = "Item,Quantity,Price each,Total\nPens,24,1.15,27.6\nStapler,1,14.5,14.5\n\n";
    let q = "add a column with the total for each line, and the grand total at the bottom.";
    assert_eq!(with_total("o.xlsx", t, q).unwrap(), "Item,Quantity,Price each,Total\nPens,24,1.15,27.6\nStapler,1,14.5,14.5\nTotal,,,42.1\n");
    for bad in ["Grand Total,,72,,,108.80", "Grand Total,,72,23.5,42.1", ",,Total,,,42.1", "Total:,,,99"] {
        assert_eq!(with_total("o.xlsx", &t.replace("\n\n", &format!("\n{bad}\n")), q).unwrap().lines().last(), Some("Total,,,42.1"), "{bad}");
    }
    assert!(with_total("o.xlsx", &t.replace("\n\n", "\nTotal,25,,42.1\n"), q).is_none());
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
    let text = match word(&p) {
        Some(w) => w.text(),
        None => match written(&p) {
            Some(src) => fs::read_to_string(src).map_err(|_| "That file isn't text.".to_string())?,
            None => their_sheet(ctx, &p).ok_or("That file can't be read back.")?,
        },
    };
    let lines: Vec<&str> = text.lines().collect();
    let mut show: Vec<usize> = Vec::new();
    if words.trim().is_empty() {
        let a = from.max(1) - 1;
        show.extend(a..(a + 150).min(lines.len()));
    } else {
        let w = words.trim().to_lowercase();
        // Several lines at once: any of them, for a line never has them all.
        let any: Vec<&str> = if w.contains('\n') { w.lines().map(str::trim).filter(|l| l.chars().count() > 2).collect() } else { vec![&w] };
        for i in (0..lines.len()).filter(|i| { let l = lines[*i].to_lowercase(); any.iter().any(|w| l.contains(w)) }).take(12) {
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

/// What stands in an Excel file that they dropped in.
fn their_sheet(ctx: &Ctx, p: &Path) -> Option<String> {
    ctx.cache.managed(ctx.home, &localai::attachments_dir(ctx.home, ctx.chat_id), p, ctx.stop).ok().map(|t| t.to_string())
}

/// A table of this chat by its name, or one in their shared folders by its
/// path, as text.
pub fn table_text(ctx: &Ctx, name: &str) -> Result<(PathBuf, String), String> {
    let table = |p: &Path| crate::localai_read::is_table(&name_of(p)) || matches!(ext_of(&name_of(p)).as_str(), "json" | "pdf");
    let pdf = ctx.chat.msgs.iter().rev().flat_map(|m| &m.attachments).map(|a| PathBuf::from(&a.path)).find(|p| ext_of(&name_of(p)) == "pdf" && name_of(p).eq_ignore_ascii_case(name.trim()));
    let here = if name.trim().is_empty() { files(ctx).into_iter().find(|p| table(p)).ok_or_else(|| "Say which file, by its name.".to_string()) } else { find(ctx, name) };
    let p = match here {
        _ if pdf.is_some() => pdf.unwrap_or_default(),
        Ok(p) => p,
        Err(e) if name.contains('/') || name.starts_with('~') => {
            let text = ctx.cache.shared(ctx.home, name, ctx.stop).map_err(|x| format!("{e} And in their folders: {}", x.words()))?;
            return Ok((PathBuf::from(name), text.to_string()));
        }
        Err(e) => return Err(format!("{e} For one in their folders give the whole path, as search_files says it.")),
    };
    if !table(&p) {
        return Err(format!("{} isn't a table: this is for .csv, .xlsx and .json files.", name_of(&p)));
    }
    let text = match written(&p).filter(|_| !ctx.chat.msgs.iter().any(|m| m.attachments.iter().any(|a| Path::new(&a.path) == p))) {
        Some(w) => fs::read_to_string(w).map_err(|e| e.to_string())?,
        None => their_sheet(ctx, &p).ok_or_else(|| format!("{} can't be read.", name_of(&p)))?,
    };
    if ext_of(&name_of(&p)) == "pdf" {
        let rows = crate::localai_tables::pdf_rows(&text).ok_or_else(|| format!("The app can't be sure of the columns in {}: read it and make the file with save_file.", name_of(&p)))?;
        return Ok((p, rows));
    }
    if ext_of(&name_of(&p)) == "json" {
        let rows = crate::localai_tables::json_rows(&text).ok_or_else(|| format!("{} isn't a list of things with the same parts, so it makes no table.", name_of(&p)))?;
        return Ok((p, rows));
    }
    Ok((p, text))
}

/// A file of this chat, or one in their shared folders by its path, byte for
/// byte. `is` says which names will do; without a name the newest of them.
pub fn file_bytes(ctx: &Ctx, name: &str, is: &dyn Fn(&str) -> bool) -> Result<(PathBuf, Vec<u8>), String> {
    let dropped = ctx.chat.msgs.iter().rev().flat_map(|m| m.files.iter().map(PathBuf::from).chain(m.attachments.iter().map(|a| PathBuf::from(&a.path))).collect::<Vec<_>>());
    let p = match files(ctx).into_iter().chain(dropped).filter(|p| is(&name_of(p))).find(|p| name.trim().is_empty() || name_of(p).eq_ignore_ascii_case(name.rsplit('/').next().unwrap_or("").trim())) {
        Some(p) => p,
        None if name.contains('/') || name.starts_with('~') => crate::ai::Guard::new(&crate::ai::Settings::for_user(ctx.home), ctx.home).existing(name, ctx.home)?,
        None => return Err(format!("There is no file called {name} in this chat.")),
    };
    if !is(&name_of(&p)) || fs::metadata(&p).map_or(true, |m| !m.is_file() || m.len() > 300_000_000) {
        return Err(format!("{} can't be used for this.", name_of(&p)));
    }
    let b = fs::read(&p).map_err(|e| e.to_string())?;
    Ok((p, b))
}

/// A changed copy the app made itself, under the same name with a number.
pub fn save_bytes(ctx: &Ctx, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = safe_name(name);
    let taken = |p: &Path| p.exists() || ctx.chat.msgs.iter().any(|m| m.attachments.iter().any(|a| a.name == name_of(p)));
    let mut free = dir.join(&name);
    while taken(&free) {
        free = dir.join(next_version(&name_of(&free)));
    }
    util::write_atomic(&free, bytes, 0o644).map_err(|e| e.0)?;
    ctx.trail.borrow_mut().made.push((free.clone(), 1));
    Ok(free)
}

/// A table the app itself worked out, saved as it is.
pub fn save_table(ctx: &Ctx, name: &str, rows: &str) -> Result<Made, String> {
    let name = safe_name(name);
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let again = ctx.trail.borrow().made.iter().map(|m| m.0.clone()).find(|p| name_of(p) == name);
    let mut free = dir.join(&name);
    while free.exists() {
        free = dir.join(next_version(&name_of(&free)));
    }
    let m = write(ctx, &again.clone().unwrap_or(free), rows, again)?;
    ctx.trail.borrow_mut().to_fix = Vec::new();
    Ok(Made { problems: Vec::new(), ..m })
}

/// The Excel file they dropped in, or what was made of it a moment ago, with
/// these rows: its colors, widths and formulas stay. None: a sheet of its own.
fn their_look(ctx: &Ctx, content: &str) -> Option<Vec<u8>> {
    let is = |p: &Path| ext_of(&name_of(p)) == "xlsx" && fs::metadata(p).is_ok_and(|m| m.len() < 20_000_000);
    let dropped: Vec<PathBuf> = ctx.chat.msgs.iter().rev().flat_map(|m| m.attachments.iter()).map(|a| PathBuf::from(&a.path)).filter(|p| is(p)).collect();
    if dropped.is_empty() || content.trim_start().starts_with(crate::office::SHEET) {
        return None;
    }
    let after = slides::sheet_rows(content);
    let mut made: Vec<PathBuf> = ctx.trail.borrow().made.iter().rev().map(|m| m.0.clone()).collect();
    made.extend(ctx.chat.msgs.iter().rev().flat_map(|m| m.files.iter().rev()).map(PathBuf::from));
    made.into_iter().filter(|p| is(p) && source_file(p).is_file()).chain(dropped).take(6).find_map(|p| {
        let text = match source_file(&p) {
            s if s.is_file() => fs::read_to_string(s).ok()?,
            _ => their_sheet(ctx, &p)?,
        };
        let before = slides::sheet_rows(&text);
        // The nearest to it; when that can't be changed, neither can the rest.
        crate::localai_cells::a_copy(&before, &after).then(|| fs::read(&p).ok().and_then(|b| crate::localai_cells::changed(&b, &before, &after)))
    })?
}

fn write(ctx: &Ctx, target: &Path, content: &str, again: Option<PathBuf>) -> Result<Made, String> {
    let name = name_of(target);
    let ext = ext_of(&name);
    let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let mut content = if ext == "md" { content } else { unfenced(content) };
    let mut joined;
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
            let mut deck = slides::read(content);
            let (mut b, mut problems) = slides::pptx(&stem, &deck, &picture_in(ctx))?;
            // "Six at most", and a small model sent seven five times over.
            let most = slides_wanted(ctx).filter(|(n, most)| *most && *n > 1).map_or(usize::MAX, |x| x.0);
            while deck.slides.len() > most {
                let Some((text, d, f)) = one_slide_less(content).into_iter().find_map(|t| {
                    let d = slides::read(&t);
                    let f = slides::pptx(&stem, &d, &picture_in(ctx)).ok()?;
                    (d.slides.len() < deck.slides.len() && f.1.len() <= problems.len()).then_some((t, d, f))
                }) else { break };
                joined = text;
                content = &joined;
                (deck, (b, problems)) = (d, f);
                m.now = format!("The app joined short slides, so there are {} now: {}", deck.slides.len(), slide_places(content).iter().map(|s| s.2.as_str()).collect::<Vec<_>>().join("; "));
            }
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
                    has if has < n => format!("{n} slides were asked for and this has {has}. Call edit_file with {} change{}, each with find empty and one whole new slide in replace: its title first, after a #, then what is on it, from what they told you.", n - has, if n - has == 1 { "" } else { "s" }),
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
            put(target, &their_look(ctx, content).unwrap_or_else(|| slides::workbook(content)))?;
            keep = true;
        }
        "pdf" | "png" | "jpg" | "jpeg" => {
            let own = is_page(content) && content.to_ascii_lowercase().contains("<style");
            let picture = ext != "pdf";
            // An infographic written as sections is drawn here.
            let asked = ctx.chat.msgs.iter().rev().find(|m| m.user).and_then(|m| asked_for(&m.text));
            // A sign is a few large words, on a sheet as they have it.
            let paper = if page::letter_paper() { (816, 1056) } else { (794, 1123) };
            let sign = Some(()).filter(|_| !own && ctx.chat.msgs.iter().rev().filter(|m| m.user).take(3).any(|m| crate::localai_sign::asked(&m.text))).and_then(|_| crate::localai_sign::html(&stem, content, paper.0, paper.1));
            let wide = if sign.is_some() { paper.0 } else { 1080 };
            let drawn = if sign.is_some() { sign } else if !own && (picture || (poster::is_one(content) && asked == Some(Kind::Infographic))) {
                let (h, p) = poster::html(content, &picture_in(ctx))?;
                said = p;
                Some(h)
            } else {
                None
            };
            let own = own || drawn.is_some();
            keep = drawn.is_some();
            // A drawing of a set width comes out as one page, whole.
            let hung = Some(()).filter(|_| !own && !picture && ctx.chat.msgs.iter().rev().filter(|m| m.user).take(3).any(|m| { let t = m.text.to_lowercase(); ["certificate", "diploma"].iter().any(|w| t.contains(w)) })).and_then(|_| doc::certificate(&stem, &doc::read(content), page::letter_paper()));
            let whole = own && (picture || drawn.is_some() || fixed_width(content));
            let html = if let Some(h) = drawn { h } else if own || picture { full_page(&stem, content) } else { doc::page(&stem, &doc::read(content), &picture_in(ctx)) };
            let done = if !page::available() {
                Err("no browser".to_string())
            } else if whole {
                // Looked over first: the look is also the picture.
                match page::look(&html, page::Size::Sheet(wide)) {
                    Ok(l) => {
                        m.problems = l.problems;
                        m.look = keep_look(ctx, &l.small);
                        if picture { Ok(l.picture) } else { page::pdf(&html, Some(wide)) }
                    }
                    Err(e) => Err(e),
                }
            } else if let Some(h) = &hung {
                page::pdf_lying(h)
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
            let mut html = sums::page(content).unwrap_or_else(|| full_page(&stem, content));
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
    ctx.chat.msgs.iter().rev().find(|m| m.user).is_some_and(|m| says_one_page(&m.text))
}

fn says_one_page(t: &str) -> bool {
    let t = t.to_lowercase().replace('-', " ");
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
        assert!(says_one_page("Write me a one-page document on looking after a cast iron pan.") && !says_one_page("Write me a document on pans") && !says_one_page("Make a one page web page"));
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

    /// A letter with its own look, changed twice: the look and the second
    /// change stay, and theirs isn't touched.
    #[test]
    fn one_slide_out_and_one_in_take_two_changes() {
        let first = Chat { msgs: vec![localai::Msg::ask("Make a three-slide deck")], ..Default::default() };
        with("out-and-in", &first, |ctx| {
            let m = save(ctx, "garden.pptx", "# Garden\n58 members\n\n---\n\n# Shed\n- Done\n\n---\n\n# Snails\n- All the lettuce\n").unwrap();
            let mut chat = first.clone();
            chat.msgs.push(localai::Msg { files: vec![m.path.display().to_string()], user: false, text: "Made.".into(), ..Default::default() });
            chat.msgs.push(localai::Msg::ask("Add a last slide that asks for volunteers, and take out the one about the snails."));
            let ctx = Ctx { chat: &chat, trail: Default::default(), ..*ctx };
            let change = |f: &str, t: &str| edit(&ctx, "garden.pptx", &[(f.to_string(), t.to_string())]).unwrap();
            let m = change("# Snails", "");
            assert!(m.problems.iter().any(|p| p.contains("there is no new slide")), "{:?}", m.problems);
            let m = change("", "# Volunteers\n- For the compost");
            assert!(m.problems.is_empty(), "{:?}", m.problems);
        });
    }

    #[test]
    fn slides_swapped_stay_swapped() {
        let first = Chat { msgs: vec![localai::Msg::ask("Make a three-slide deck")], ..Default::default() };
        with("pptx", &first, |ctx| {
            let m = save(ctx, "party.pptx", "# Party\nJune 12\n\n---\n\n# Food\n- A dish each\n\n---\n\n# Music\n- Leo's band\n").unwrap();
            for (ask, titles) in [("Swap the food and the music.", "# Party # Music # Food"), ("Change Leo to Leo Brandt", "Leo Brandt's band"), ("Move slide 1 to the end", "# Food # Music # Party")] {
                let mut chat = first.clone();
                chat.msgs.push(localai::Msg { files: vec![m.path.display().to_string()], user: false, text: "Made.".into(), ..Default::default() });
                chat.msgs.push(localai::Msg::ask(ask));
                let ctx = Ctx { chat: &chat, trail: Default::default(), ..*ctx };
                // What the model sends is beside the point, and it may send more.
                let change = |f: &str, t: &str| edit(&ctx, "party.pptx", &[(f.to_string(), t.to_string())]);
                change("# Food", "# Music").unwrap();
                let m = change("- A dish each", "- One dish each").unwrap();
                let t = fs::read_to_string(written(&m.path).unwrap()).unwrap();
                let found = t.lines().filter(|l| l.starts_with("# ")).collect::<Vec<_>>().join(" ");
                assert!((found == titles || t.contains(titles)) && t.contains("One dish") && !t.contains("Brandt Brandt"), "{ask}: {t}");
            }
        });
    }

    #[test]
    fn a_dropped_word_file_is_changed_where_it_lies() {
        with("docx", &Chat::default(), |ctx| {
            let doc = "<w:document><w:body><w:p><w:r><w:rPr><w:color w:val=\"AA0000\"/></w:rPr><w:t>The swap is on March 6.</w:t></w:r></w:p><w:p><w:r><w:t>Bert books the hall.</w:t></w:r></w:p><w:sectPr/></w:body></w:document>";
            let f = ctx.home.join("minutes.docx");
            let theirs = doc::zip(&[("word/document.xml".into(), doc.as_bytes().to_vec()), ("word/media/logo.png".into(), vec![1, 2, 3])], false);
            fs::write(&f, &theirs).unwrap();
            let mut chat = Chat::default();
            chat.msgs.push(localai::Msg { attachments: vec![localai::Attachment { path: f.display().to_string(), name: "minutes.docx".into(), ..Default::default() }], ..localai::Msg::ask("The swap moved to March 13, fix it") });
            let ctx = Ctx { chat: &chat, trail: Default::default(), ..*ctx };
            let change = |f: &str, t: &str| edit(&ctx, "minutes.docx", &[(f.to_string(), t.to_string())]);
            assert!(change("The swap is on March 7", "March 13").unwrap_err().contains("The swap is on March 6."));
            let m = change("March 6", "March 13").unwrap();
            assert_eq!(name_of(&m.path), "minutes-v2.docx");
            let m = change("Bert books", "Carla books").unwrap();
            let w = Word::open(&fs::read(&m.path).unwrap()).unwrap();
            assert_eq!(w.text(), "The swap is on March 13.\nCarla books the hall.\n");
            let b = fs::read(&m.path).unwrap();
            let has = |w: &[u8]| b.windows(w.len()).any(|x| x == w);
            assert!(has(b"<w:color w:val=\"AA0000\"/>") && has(b"word/media/logo.png") && fs::read(&f).unwrap() == theirs);
            assert!(change("The swap is on March 6", "The swap is on March 13").unwrap_err().contains("already"));
            assert!(look_in(&ctx, "minutes.docx", "", 1).unwrap()["text"].as_str().unwrap().contains("March"));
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
    fn slides_change_places_whole() {
        let deck = "style: warm\n\n# Street party\nJune 12\n\n---\n\n# Potluck Food\n- A dish each\n\n---\n\n# Live Music by Leo's Band\n- From 5 PM\n\n---\n\n# Clean-up\nSunday\n";
        let c = |x: &[(&str, &str)]| x.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect::<Vec<_>>();
        let t = other_order(deck, &c(&[("# Potluck Food", "# Music by Leo's Band"), ("# Live Music by Leo's Band", "# Potluck Food")])).unwrap();
        assert_eq!(t, "style: warm\n\n# Street party\nJune 12\n\n---\n\n# Live Music by Leo's Band\n- From 5 PM\n\n---\n\n# Potluck Food\n- A dish each\n\n---\n\n# Clean-up\nSunday\n");
        let order = |q: &str| asked_order(deck, q).map(|t| slide_places(&t).iter().map(|s| s.2.split(' ').next().unwrap().to_string()).collect::<Vec<_>>().join(" "));
        for (q, o) in [
            ("Put the music before the food.", "Street Live Potluck Clean-up"),
            ("Can you move slide 2 to the end?", "Street Live Clean-up Potluck"),
            ("swap the food and the music please", "Street Live Potluck Clean-up"),
            ("Move the clean-up after the first slide", "Street Clean-up Potluck Live"),
            ("put the last slide in front of the slide about the dish", "Street Clean-up Potluck Live"),
        ] {
            assert_eq!(order(q).as_deref(), Some(o), "{q}");
        }
        for q in ["Put the food before the music", "Put the budget before the food", "Put a picture before the title", "Move the party to June 19", "Put the music before the food, and make it blue", "swap Leo and Mia"] {
            assert!(order(q).is_none(), "{q}");
        }
        // New names, one change alone, and words that aren't titles.
        for x in [c(&[("# Potluck Food", "# Snacks"), ("# Clean-up", "# The day after")]), c(&[("# Potluck Food", "# Clean-up")]), c(&[("- A dish each", "- From 5 PM"), ("- From 5 PM", "- A dish each")]), c(&[("# Potluck Food", "# Clean-up"), ("# Live Music by Leo's Band", "# Potluck Food")])] {
            assert!(other_order(deck, &x).is_none(), "{x:?}");
        }
    }

    #[test]
    fn a_deck_can_lose_a_slide() {
        let deck = "style: warm\n\n# Our year\nWelcome\n\n---\n\n# Members\n- 58 now\n- nine waiting\n\n---\n\n# Money\n| In | Out |\n|---|---|\n| 3 | 2 |\n\n---\n\n# Snails\nThey ate the lettuce.\n\n---\n\n# Plans\n- A rain barrel\nNotes: say when\n\n---\n\n# Questions?\nAsk away\n";
        let all = one_slide_less(deck);
        assert_eq!(all.len(), 3, "{all:#?}");
        assert!(!all[0].contains("Questions") && all[0].starts_with("style: warm\n\n# Our year") && all[0].ends_with("Notes: say when\n"), "{}", all[0]);
        let snails = all.iter().find(|t| t.contains("# Snails, Plans\n\n### Snails\n- They ate the lettuce.\n\n### Plans\n- A rain barrel\n\nNotes: say when\n\n---\n\n# Questions?")).expect("the two short ones");
        assert!(all.iter().all(|t| slide_places(t).len() == 5 && slides::read(t).slides.len() == 5), "{snails}");
        // The table and the first slide stay as they are.
        assert!(all.iter().all(|t| t.contains("# Our year\nWelcome\n\n---") && t.contains("# Money\n| In | Out |")));
    }

    #[test]
    fn a_dropped_document_says_how_it_is_changed() {
        let a = |n: &str| localai::Attachment { name: n.into(), ..Default::default() };
        let m = |t: &str, f: &[&str]| localai::Msg { attachments: f.iter().map(|n| a(n)).collect(), ..localai::Msg::ask(t) };
        let fix = "The seed swap moved to March 13. Fix it in the file.";
        assert!(dropped_there(&m(fix, &["minutes.docx"])).unwrap().contains("name \"minutes.docx\""));
        for (t, f) in [(fix, &["a.docx", "b.docx"][..]), (fix, &[]), (fix, &["scan.png"]), ("Who moved the chairs?", &["minutes.docx"]), ("Sum this up.", &["minutes.docx"])] {
            assert!(dropped_there(&m(t, f)).is_none(), "{t} {f:?}");
        }
    }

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
