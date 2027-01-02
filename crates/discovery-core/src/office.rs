//! Office documents for Local AI (5.97): reading a dropped Word, Excel or
//! PowerPoint file as text, and making one from what a model wrote, with the
//! office app that is on the computer.
//!
//! DiscoveryOS installs LibreOffice and Collabora Office from the app store
//! (Flatpak), which puts no `soffice` program where programs are looked for,
//! so until 5.97 no office file could be read or made on a computer set up
//! the usual way. Three more things kept it from working anywhere:
//! - while the office app was open, a second `soffice --convert-to` handed
//!   its work to the open window, which ignored it, and still said all went
//!   well: here each conversion gets a settings folder of its own;
//! - a page (HTML) opens in LibreOffice's web editor, which has no Word
//!   export unless the filter is named ("no export filter");
//! - slides have no plain text export at all: they go by way of a PDF.

use crate::util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// LibreOffice's name for comma-separated tables. After it: comma (44),
/// double quote (34), UTF-8 (76).
const CSV: &str = "Text - txt - csv (StarCalc)";

/// Longest one conversion may take before it is stopped.
const LIMIT: Duration = Duration::from_secs(120);

/// Why a conversion gave nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Why {
    /// There is no office app on this computer.
    NoApp,
    /// There is one, but it made no file.
    Failed,
}

/// An office app that can convert files without opening a window.
#[derive(Debug, Clone, PartialEq)]
enum App {
    /// A program on the computer itself ("soffice").
    Program(String),
    /// An app store (Flatpak) app, and the program inside it when that is
    /// not the one the app starts with.
    Flatpak(&'static str, Option<&'static str>),
}

/// The Flatpak office apps that can convert, in the order they are tried.
/// LibreOffice starts with its own `soffice`. Collabora Office's window is a
/// different program (coda-qt); the LibreOffice engine underneath it sits in
/// /app/collaboraoffice (its Flathub build's --with-lo-path).
const FLATPAKS: [(&str, Option<&str>); 2] = [("org.libreoffice.LibreOffice", None), ("com.collaboraoffice.Office", Some("/app/collaboraoffice/program/soffice"))];

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from).filter(|h| h.is_dir())
}

fn apps(root: &Path, home: Option<&Path>) -> Vec<App> {
    let mut v: Vec<App> = ["soffice", "libreoffice", "collabora-office"].into_iter().filter(|p| util::have(p)).take(1).map(|p| App::Program(p.to_string())).collect();
    // An app store app can only reach a folder it is given, and that folder
    // has to be in the home folder: without one there is nothing to hand it.
    if home.is_some() && util::have("flatpak") {
        v.extend(FLATPAKS.iter().filter(|(id, _)| util::flatpak_app_installed(root, home, id)).map(|(id, cmd)| App::Flatpak(id, *cmd)));
    }
    v
}

/// Is there an office app that could make or read a document?
pub fn available() -> bool {
    !apps(Path::new("/"), home().as_deref()).is_empty()
}

/// A path as a file:// address (LibreOffice wants its settings folder so).
pub(crate) fn file_url(p: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &b in p.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

/// A converted file, in a scratch folder that goes when this does.
pub struct Made {
    pub file: PathBuf,
    work: PathBuf,
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.work);
    }
}

/// The scratch folder for one conversion: in the home folder's cache, which
/// an app store app can be given (it cannot see /run or /tmp of the
/// computer), else the account's private run folder.
fn scratch() -> std::io::Result<PathBuf> {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let base = match home() {
        Some(h) => h.join(".cache/discovery/office"),
        None => util::runtime_dir().join("discovery-office"),
    };
    let dir = base.join(format!("{}-{}-{}", std::process::id(), util::now_unix(), SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    fs::create_dir_all(dir.join("out"))?;
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
    Ok(dir)
}

/// Scratch folders a stopped program left behind (older than a day) go.
fn sweep_old(base: &Path) {
    let Ok(rd) = fs::read_dir(base) else { return };
    let day = std::time::SystemTime::now() - Duration::from_secs(86_400);
    for e in rd.flatten() {
        if e.metadata().and_then(|m| m.modified()).map(|t| t < day).unwrap_or(false) {
            let _ = fs::remove_dir_all(e.path());
        }
    }
}

fn command(app: &App, work: &Path, to: &str, input: &Path) -> Command {
    let mut c = match app {
        App::Program(p) => Command::new(p),
        App::Flatpak(id, inner) => {
            let mut c = Command::new("flatpak");
            // The scratch folder is all it needs, whatever the person lets
            // the app see otherwise (Settings › App permissions).
            c.arg("run").arg(format!("--filesystem={}", work.display()));
            if let Some(p) = inner {
                c.arg(format!("--command={p}"));
            }
            c.arg(id);
            c
        }
    };
    // Settings of its own: an office window that is open is left alone, and
    // cannot swallow the job.
    c.arg(format!("-env:UserInstallation={}", file_url(&work.join("profile"))));
    c.args(["--headless", "--norestore", "--nologo"]);
    // A table (CSV) is read as UTF-8, or letters beyond English come out wrong,
    // and with a point for decimals (1033), or 1.234 is 1234 on a German computer.
    if input.extension().is_some_and(|e| e == "csv") {
        c.arg(format!("--infilter={CSV}:44,34,76,1,,1033"));
    }
    c.args(["--convert-to", to, "--outdir"]).arg(work.join("out")).arg(input);
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    c
}

/// Run one conversion to its end, or stop it at the time limit.
fn finished(mut c: Command, limit: Duration) -> bool {
    let Ok(mut child) = c.spawn() else { return false };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) => return st.success(),
            Ok(None) if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(60)),
            Err(_) => return false,
        }
    }
}

/// Convert `src` with the office app. `to` is what LibreOffice's
/// --convert-to takes: an extension, or "extension:Filter Name".
pub fn convert(src: &Path, to: &str) -> Result<Made, Why> {
    convert_with(&apps(Path::new("/"), home().as_deref()), src, to, LIMIT)
}

fn convert_with(apps: &[App], src: &Path, to: &str, limit: Duration) -> Result<Made, Why> {
    if apps.is_empty() {
        return Err(Why::NoApp);
    }
    let work = scratch().map_err(|_| Why::Failed)?;
    if let Some(base) = work.parent() {
        sweep_old(base);
    }
    // Under a plain name: the result is then "in.EXT", whatever the file was called.
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric())).unwrap_or_else(|| "txt".into());
    let input = work.join(format!("in.{ext}"));
    let out_ext = to.split(':').next().unwrap_or(to);
    let want = work.join("out").join(format!("in.{out_ext}"));
    // With every sheet asked for, each becomes "in-NAME.csv".
    let first = |want: &Path| if want.exists() || out_ext != "csv" { want.to_path_buf() } else { sheet_files(&work.join("out")).into_iter().next().unwrap_or_else(|| want.to_path_buf()) };
    let mut made = None;
    if fs::copy(src, &input).is_ok() {
        for app in apps {
            let done = finished(command(app, &work, to, &input), limit);
            let want = first(&want);
            if done && fs::metadata(&want).map(|m| m.is_file() && (m.len() > 0 || out_ext == "csv")).unwrap_or(false) {
                made = Some(want);
                break;
            }
            let _ = fs::remove_file(&want);
        }
    }
    match made {
        Some(file) => Ok(Made { file, work }),
        None => {
            let _ = fs::remove_dir_all(&work);
            Err(Why::Failed)
        }
    }
}

/// What to ask the office app for, to get a file of this kind out of a page
/// (HTML) or a table (CSV). None for kinds it cannot make from those.
pub fn export_for(ext: &str) -> Option<&'static str> {
    Some(match ext {
        // A page opens in the web editor, which only exports to Word when
        // the filter is named.
        "docx" => "docx:MS Word 2007 XML",
        "odt" => "odt:writer8",
        "pdf" => "pdf:writer_web_pdf_Export",
        "xlsx" => "xlsx:Calc Office Open XML",
        "ods" => "ods:calc8",
        _ => return None,
    })
}

/// The text of an office file, or None when it cannot be read (no office
/// app, a locked or damaged file).
pub fn text(src: &Path) -> Option<String> {
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // Without the mark LibreOffice puts at the start of UTF-8 text.
    let read = |m: Made| fs::read(&m.file).ok().map(|b| String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').to_string());
    match ext.as_str() {
        "xlsx" | "xls" | "ods" => convert(src, &format!("csv:{CSV}:44,34,76,1,,0,false,true,false,false,false,-1")).ok().and_then(|m| sheets(&m)),
        // Slides have no text export: by way of a PDF.
        "pptx" | "ppt" | "odp" => {
            if !util::have("pdftotext") {
                return None;
            }
            let m = convert(src, "pdf").ok()?;
            let o = Command::new("pdftotext").args(["-layout", "-q"]).arg(&m.file).arg("-").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
            o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
        }
        // By way of a page, which still has its tables and headings: as plain
        // text every cell comes on a line of its own, and an empty one leaves
        // nothing behind, so what stood under "Paid out" can't be told.
        _ => convert(src, "html:HTML (StarWriter)").ok().and_then(read).map(|h| page_text(&h)).filter(|t| !t.trim().is_empty()).or_else(|| convert(src, "txt:Text (encoded):UTF8").ok().and_then(read)),
    }
    .filter(|t| !t.trim().is_empty())
}

/// The sheets of a converted workbook, in the order they were written.
fn sheet_files(out: &Path) -> Vec<PathBuf> {
    let mut v: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(out).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "csv")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

/// The line over each sheet of a workbook that has several.
pub const SHEET: &str = "Sheet: ";

/// A workbook as text: its one sheet with something on it, or all of them
/// under their names.
fn sheets(m: &Made) -> Option<String> {
    let all: Vec<(String, String)> = sheet_files(m.file.parent()?).iter().filter_map(|f| {
        let t = String::from_utf8_lossy(&fs::read(f).ok()?).trim_start_matches('\u{feff}').to_string();
        let name = f.file_stem()?.to_string_lossy().trim_start_matches("in-").to_string();
        t.chars().any(|c| c.is_alphanumeric()).then_some((name, t))
    }).collect();
    Some(match &all[..] {
        [] => return None,
        [one] => one.1.clone(),
        more => more.iter().map(|(n, t)| format!("{SHEET}{n}\n{}\n", t.trim_end())).collect::<Vec<_>>().join("\n"),
    })
}

/// A cell with more than this in it is there for the looks of the page, not
/// for a table: what is in it is read as it stands.
const CELL: usize = 400;

/// The words of a page the office app wrote: headings with #, lists with -,
/// and each row of a table on a line of its own, "| a | b |".
fn page_text(html: &str) -> String {
    let at = html.to_ascii_lowercase().find("<body").unwrap_or(0);
    let mut rest = &html[at..];
    let mut out: Vec<String> = vec![String::new()];
    // For each table that is open: its rows so far.
    let mut tables: Vec<Vec<Vec<String>>> = Vec::new();
    // Where the text goes: the page, or the cell of the innermost table.
    fn put<'a>(out: &'a mut Vec<String>, tables: &'a mut [Vec<Vec<String>>]) -> &'a mut String {
        match tables.last_mut().and_then(|t| t.last_mut()).and_then(|r| r.last_mut()) {
            Some(c) => c,
            None => out.last_mut().expect("never empty"),
        }
    }
    // Numbered lists that are open: how far each has come (None: dots).
    let mut lists: Vec<Option<usize>> = Vec::new();
    // For each of them: over how many columns and rows each cell goes.
    let mut spans: Vec<Spans> = Vec::new();
    while !rest.is_empty() {
        let lt = rest.find('<').unwrap_or(rest.len());
        let words = crate::library::decode(&rest[..lt]);
        let to = put(&mut out, &mut tables);
        for (n, w) in words.split(|c: char| c.is_ascii_whitespace()).enumerate() {
            if n > 0 && !to.is_empty() && !to.ends_with([' ', '\n']) {
                to.push(' ');
            }
            to.push_str(w);
        }
        rest = &rest[lt..];
        let Some(gt) = rest.find('>') else { break };
        let tag = rest[1..gt].to_ascii_lowercase();
        rest = &rest[gt + 1..];
        let closing = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        match (name.as_str(), closing) {
            ("style" | "script", false) => {
                let end = rest.to_ascii_lowercase().find(&format!("</{name}")).unwrap_or(rest.len());
                rest = &rest[end..];
            }
            ("table", false) => {
                tables.push(Vec::new());
                spans.push(Vec::new());
            }
            ("tr", false) => {
                if let (Some(t), Some(s)) = (tables.last_mut(), spans.last_mut()) {
                    t.push(Vec::new());
                    s.push(Vec::new());
                }
            }
            ("td" | "th", false) => {
                if let (Some(r), Some(s)) = (tables.last_mut().and_then(|t| t.last_mut()), spans.last_mut().and_then(|s| s.last_mut())) {
                    let over = |w: &str| tag.split(w).nth(1).and_then(|n| n.trim_start_matches('"').split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok()).unwrap_or(1);
                    r.push(String::new());
                    s.push((over("colspan=").clamp(1, 50), over("rowspan=").clamp(1, 1000)));
                }
            }
            ("table", true) => {
                if let Some(t) = tables.pop() {
                    let text = rows_text(&t, &spans.pop().unwrap_or_default());
                    let to = put(&mut out, &mut tables);
                    to.push('\n');
                    to.push_str(&text);
                    to.push('\n');
                }
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                let n = name[1..].parse().unwrap_or(2);
                let to = put(&mut out, &mut tables);
                to.push_str(&format!("\n\n{} ", "#".repeat(n)));
            }
            ("ol", false) => {
                // A list that goes on after something in between keeps counting.
                let from = tag.split("start=\"").nth(1).and_then(|n| n.split('"').next()?.parse::<usize>().ok()).unwrap_or(1);
                lists.push(Some(from.clamp(1, 1_000_000) - 1));
            }
            ("ul", false) => lists.push(None),
            ("ol" | "ul", true) => {
                lists.pop();
            }
            ("li", false) => {
                let deep = lists.len().saturating_sub(1);
                let mark = match lists.last_mut() {
                    Some(Some(n)) => {
                        *n += 1;
                        format!("{n}. ")
                    }
                    _ => "- ".into(),
                };
                let to = put(&mut out, &mut tables);
                let gone = to.trim_end_matches([' ', '\n']).len();
                to.truncate(gone);
                to.push_str(&format!("\n{}{mark}", "  ".repeat(deep)));
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "p" | "div", true) | ("br" | "hr", _) => put(&mut out, &mut tables).push('\n'),
            _ => {}
        }
    }
    // A table that never closed.
    while let Some(t) = tables.pop() {
        let text = rows_text(&t, &spans.pop().unwrap_or_default());
        put(&mut out, &mut tables).push_str(&format!("\n{text}\n"));
    }
    let mut text = String::new();
    let mut empty = 1;
    for l in out.concat().lines() {
        let l = l.trim_end();
        let bare = l.trim();
        if bare.is_empty() || bare.chars().all(|c| c == '#') || bare == "-" {
            empty += 1;
            if empty == 1 {
                text.push('\n');
            }
            continue;
        }
        empty = 0;
        text.push_str(l);
        text.push('\n');
    }
    text.trim().to_string()
}

/// Over how many columns and rows each cell of a table goes, row by row.
type Spans = Vec<Vec<(usize, usize)>>;

fn rows_text(cells: &[Vec<String>], spans: &Spans) -> String {
    // One that goes over several columns or rows leaves the others in their
    // places; further down its words are there again, a number isn't (it
    // would count twice).
    let mut down: std::collections::BTreeMap<usize, (usize, String)> = Default::default();
    let mut rows: Vec<Vec<(String, bool)>> = Vec::new();
    for (r, row) in cells.iter().enumerate() {
        let mut out: Vec<(String, bool)> = Vec::new();
        let mut above = std::mem::take(&mut down);
        let mut fill = |out: &mut Vec<(String, bool)>, down: &mut std::collections::BTreeMap<usize, (usize, String)>| {
            while let Some((n, t)) = above.remove(&out.len()) {
                if n > 1 {
                    down.insert(out.len(), (n - 1, t.clone()));
                }
                out.push((t, true));
            }
        };
        for (c, text) in row.iter().enumerate() {
            fill(&mut out, &mut down);
            let (wide, high) = spans.get(r).and_then(|s| s.get(c)).copied().unwrap_or((1, 1));
            for i in 0..wide {
                if high > 1 {
                    let again = if i == 0 && crate::localai_read::number(text).is_none() { text.clone() } else { String::new() };
                    down.insert(out.len(), (high - 1, again));
                }
                out.push(if i == 0 { (text.clone(), false) } else { (String::new(), true) });
            }
        }
        fill(&mut out, &mut down);
        // Beside a gap in the row: still there for the rows below.
        down.extend(above.into_iter().filter(|(_, x)| x.0 > 1).map(|(c, x)| (c, (x.0 - 1, x.1))));
        rows.push(out);
    }
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    let lay = wide < 2 || cells.iter().flatten().any(|c| c.len() > CELL);
    rows.iter().filter(|r| r.iter().any(|c| !c.1 && !c.0.trim().is_empty())).map(|r| {
        if lay {
            r.iter().filter(|c| !c.1).map(|c| c.0.trim()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join("\n")
        } else {
            format!("| {} |", r.iter().map(|c| c.0.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/")).collect::<Vec<_>>().join(" | "))
        }
    }).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_keeps_its_tables_and_lists() {
        let t = page_text("<html><head><style>p { x }</style></head><body lang=\"en\"><h1 class=\"w\" align=\"left\">\nYear   report</h1>\n<p>Costs of\n<b>all</b> kinds, a<br/>\nbreak &amp; more.</p><p><br/></p><p><br/></p><ol>\n\t<li><p>First</p></li>\n\t<li><p>Second</p>\n\t<ul><li><p>inner</p></li></ul></ol>\n<table><col/><tr><th><p>\n Item</p></th><th><p>In</p></th><th><p>Out</p></th></tr><tr><td><p>Water | tap</p></td><td><p><br/></p></td><td><p>$612</p>\n<p>paid</p></td></tr><tr><td colspan=\"2\"><p>Both</p></td><td><p>9</p></td></tr></table>\n<h2>Notes</h2><p>end</p></body></html>");
        assert_eq!(t, "# Year report\nCosts of all kinds, a\nbreak & more.\n1. First\n2. Second\n  - inner\n\n| Item | In | Out |\n| Water / tap |  | $612 paid |\n| Both |  | 9 |\n\n## Notes\nend");
        // A letter laid out with a table is read as a letter.
        let long = "word ".repeat(100);
        assert_eq!(page_text(&format!("<body><table><tr><td><p>Ana</p><p>12 Elm St</p></td><td><p>{long}</p></td></tr></table></body>")), format!("Ana\n12 Elm St\n{}", long.trim()));
        assert_eq!(page_text("<body><table><tr><td>a<table><tr><td>1</td><td>2</td></tr></table></td><td>b"), "| a / 1 / 2 / | b |");
        // A cell over two rows: the next row's values stay under their heads.
        assert_eq!(page_text("<body><table><tr><td>Day</td><td>Time</td><td>Who</td></tr><tr><td rowspan=\"2\">Mon</td><td>9</td><td>Ana</td></tr><tr><td>10</td><td>Ben</td></tr><tr><td>Tue</td><td rowspan=2 colspan=\"2\">free</td></tr><tr><td>Wed</td></tr></table></body>"), "| Day | Time | Who |\n| Mon | 9 | Ana |\n| Mon | 10 | Ben |\n| Tue | free |  |\n| Wed | free |  |");
        assert_eq!(page_text("plain < words"), "plain");
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-office-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// A stand-in office program: writes the file a real one would, unless
    /// told to pretend an office window is open (says "fine", makes nothing).
    fn stand_in(dir: &Path, name: &str, body: &str) -> App {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join(name);
        fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        App::Program(p.display().to_string())
    }

    const WRITES: &str = r#"out=""; to=""; last=""
while [ $# -gt 0 ]; do
  case "$1" in --outdir) out="$2"; shift ;; --convert-to) to="${2%%:*}"; shift ;; -env:UserInstallation=file://*) : ;; -env:*) exit 9 ;; esac
  last="$1"; shift
done
printf 'made from %s' "$(cat "$last")" > "$out/in.$to""#;

    #[test]
    fn a_document_is_converted_in_a_folder_of_its_own_that_goes_after() {
        let d = tmp("ok");
        let src = d.join("Résumé (final).docx");
        fs::write(&src, "words").unwrap();
        let app = stand_in(&d, "soffice", WRITES);
        let made = convert_with(&[app], &src, "txt:Text (encoded):UTF8", LIMIT).unwrap();
        assert_eq!(fs::read_to_string(&made.file).unwrap(), "made from words");
        let work = made.work.clone();
        assert!(work.join("in.docx").exists(), "the copy handed to the office app");
        drop(made);
        assert!(!work.exists(), "the scratch folder goes with the result");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn an_office_app_that_says_fine_but_makes_nothing_is_a_failure_and_the_next_is_tried() {
        let d = tmp("silent");
        let src = d.join("notes.odt");
        fs::write(&src, "x").unwrap();
        let silent = stand_in(&d, "open-window", "exit 0");
        assert_eq!(convert_with(&[silent.clone()], &src, "txt", LIMIT).err(), Some(Why::Failed));
        let good = stand_in(&d, "soffice", WRITES);
        assert!(convert_with(&[silent, good], &src, "txt", LIMIT).is_ok());
        assert_eq!(convert_with(&[], &src, "txt", LIMIT).err(), Some(Why::NoApp));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_conversion_that_hangs_is_stopped() {
        let d = tmp("hang");
        let src = d.join("a.docx");
        fs::write(&src, "x").unwrap();
        let hangs = stand_in(&d, "soffice", "exec sleep 30");
        let t = Instant::now();
        assert_eq!(convert_with(&[hangs], &src, "txt", Duration::from_millis(300)).err(), Some(Why::Failed));
        assert!(t.elapsed() < Duration::from_secs(10));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn app_store_office_apps_are_given_only_the_scratch_folder() {
        let work = Path::new("/home/a b/.cache/discovery/office/1");
        let c = command(&App::Flatpak("org.libreoffice.LibreOffice", None), work, "pdf", &work.join("in.html"));
        let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(c.get_program(), "flatpak");
        assert_eq!(&args[..3], ["run", "--filesystem=/home/a b/.cache/discovery/office/1", "org.libreoffice.LibreOffice"]);
        assert!(args.contains(&"-env:UserInstallation=file:///home/a%20b/.cache/discovery/office/1/profile".to_string()), "{args:?}");
        let c = command(&App::Flatpak("com.collaboraoffice.Office", Some("/app/collaboraoffice/program/soffice")), work, "pdf", &work.join("in.html"));
        let args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        assert_eq!(&args[2..4], ["--command=/app/collaboraoffice/program/soffice", "com.collaboraoffice.Office"]);
    }

    #[test]
    fn office_apps_from_the_app_store_are_found() {
        let root = tmp("root");
        let home = tmp("home");
        fs::create_dir_all(home.join(".local/share/flatpak/app/org.libreoffice.LibreOffice/current")).unwrap();
        fs::create_dir_all(root.join("var/lib/flatpak/app/com.collaboraoffice.Office/current")).unwrap();
        let found = apps(&root, Some(&home));
        if util::have("flatpak") {
            assert!(found.contains(&App::Flatpak("org.libreoffice.LibreOffice", None)));
            assert!(found.iter().any(|a| matches!(a, App::Flatpak("com.collaboraoffice.Office", Some(_)))));
        }
        assert!(!apps(&root, None).iter().any(|a| matches!(a, App::Flatpak(..))), "no home folder to share: no app store app");
        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&home);
    }

    /// With a real LibreOffice here: a page becomes a Word file (it did not
    /// before the filter was named), and Word, Excel and PowerPoint files
    /// are read back as text.
    #[test]
    fn with_a_real_office_app_documents_are_made_and_read() {
        let Some(office) = ["soffice", "libreoffice"].into_iter().find(|p| util::have(p)) else { return };
        let apps = [App::Program(office.to_string())];
        let d = tmp("real");
        let page = d.join("Letter.html");
        fs::write(&page, "<html><body><h1>Dear Zoë</h1><p>Thank you for the café.</p></body></html>").unwrap();
        for ext in ["docx", "odt", "pdf"] {
            let m = convert_with(&apps, &page, export_for(ext).unwrap(), LIMIT).unwrap_or_else(|_| panic!("{ext} was not made"));
            assert!(fs::metadata(&m.file).unwrap().len() > 500, "{ext}");
            if ext == "docx" {
                let back = d.join("Letter.docx");
                fs::copy(&m.file, &back).unwrap();
                let t = convert_with(&apps, &back, "txt:Text (encoded):UTF8", LIMIT).unwrap();
                let t = fs::read_to_string(&t.file).unwrap();
                assert!(t.contains("Dear Zoë") && t.contains("café"), "{t}");
            }
        }
        let table = d.join("sums.csv");
        fs::write(&table, "item,price\ncafé,3\ncar,1.234\n").unwrap();
        let x = convert_with(&apps, &table, export_for("xlsx").unwrap(), LIMIT).expect("xlsx was not made");
        let sheet = d.join("sums.xlsx");
        fs::copy(&x.file, &sheet).unwrap();
        let t = convert_with(&apps, &sheet, &format!("csv:{CSV}:44,34,76"), LIMIT).unwrap();
        let t = fs::read_to_string(&t.file).unwrap();
        assert!(t.contains("café,3"));
        // A decimal point stays one, whatever language the computer is set to.
        assert!(t.contains("car,1.234") || t.contains("car,\"1,234\""), "{t}");
        // The whole way, as Local AI reads a dropped file (needs HOME, as in a session).
        if home().is_some() {
            assert!(text(&sheet).is_some_and(|t| t.starts_with("item,price")));
            assert!(text(&d.join("Letter.docx")).is_some_and(|t| t.trim_start_matches("# ").starts_with("Dear Zoë")));
        }
        let _ = fs::remove_dir_all(&d);
    }
}
