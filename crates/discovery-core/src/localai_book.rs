//! The book maker (build 5.162): a PDF becomes an EPUB that reads well on a
//! phone, with the PDF's own first page as its cover.
//!
//! 1. poppler (it comes with the printing system) tells which words stand
//!    where, and draws every page small. What is drawn and isn't words is
//!    found on that drawing: photos, charts, tables, also letters that the
//!    PDF doesn't name.
//! 2. Pages that are only a photo (a scan) are read by tesseract, when it is
//!    there, else they stay pictures.
//! 3. localai_book_flow.rs makes text of it, and the parts that must look as
//!    printed are cut out of the pages.
//!
//! No model is asked, so nothing is made up and what a PDF says can't tell
//! anybody what to do. The PDF is only ever read.

use crate::localai::{self, run_converter, Chat, DocScratch, ExtractError};
use crate::localai_book_flow::{self as flow, Doc, Entry, Frag, Link, Page, Pic, Toc, BOLD, ITALIC, MATH, MONO};
use crate::localai_doc::{esc, zip};
use crate::localai_drop::{Fail, Kind, Made, Work};
use crate::localai_tools::{self as tools, Ctx, Outcome};
use crate::util;
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

type Res<T> = Result<T, String>;

/// The job for the drop folder.
pub const DROP: Kind = Kind { id: "book", name: "PDFs into EPUBs", about: "A book for your e-reader app, with the PDF's own cover", fits, needs, run: dropped };

fn is_pdf(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

fn fits(p: &Path) -> u8 {
    if is_pdf(p) && p.is_file() { 80 } else { 0 }
}

fn needs(_: &Path) -> Option<String> {
    (!["pdfinfo", "pdftohtml", "pdftoppm"].iter().all(|c| util::have(c))).then(|| "The PDF tools are missing. In a terminal: sudo pacman -S poppler".into())
}

fn dropped(w: &mut Work) -> Result<Made, Fail> {
    let to = w.place(".epub");
    let (file, stop) = (w.file, w.stop);
    let b = make(file, &to, stop, &mut |s| w.say(s))?;
    Ok(Made { words: b.words(), ..Default::default() })
}

/// What came of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Book {
    pub file: PathBuf,
    pub pages: usize,
    pub chapters: usize,
    pub pictures: usize,
    /// Pages whose words were read from a photo of them.
    pub read: usize,
    /// Pages that stayed a picture, though they may well hold words.
    pub unread: usize,
}

impl Book {
    /// "EPUB made: 300 pages, 12 chapters".
    pub fn words(&self) -> String {
        let n = |k: usize, one: &str| format!("{k} {one}{}", if k == 1 { "" } else { "s" });
        let mut s = format!("EPUB with its cover, from {}", n(self.pages, "page"));
        if self.chapters > 1 {
            s.push_str(&format!(", {} in its contents", n(self.chapters, "entry").replace("entrys", "entries")));
        }
        s.push('.');
        if self.read > 0 {
            s.push_str(&format!(" {} scanned, so some letters may be wrong.", if self.read == 1 { "1 page was".into() } else { format!("{} pages were", self.read) }));
        }
        if self.unread > 0 {
            s.push_str(&format!(" {} scanned and stayed pictures.", if self.unread == 1 { "1 page is".into() } else { format!("{} pages are", self.unread) }));
            if !localai::ocr_ready() {
                s.push_str(" To get their words, type \u{201c}sudo discovery ai scans\u{201d} in a terminal once, then make the book again.");
            }
        }
        s
    }
}

const STOPPED: &str = "Stopped.";
/// The largest file one of the programs may write.
const LARGEST: usize = 1 << 30;
/// Drawn at this many dots per inch to find what isn't words.
const SMALL: f32 = 50.0;
const SCAN_DPI: f32 = 250.0;
/// The longest side of a picture in the book.
const SIDE: f32 = 1600.0;
/// Words on a page that make it one to be read, in letters.
const FEW: usize = 260;

fn why(e: ExtractError) -> String {
    match e {
        ExtractError::Cancelled => STOPPED.into(),
        ExtractError::Timeout => "This PDF took far too long to read.".into(),
        ExtractError::TooLarge => "This PDF is too large.".into(),
        _ => "This PDF is damaged and can't be read.".into(),
    }
}

/// Run one of poppler's programs. What it writes is in the scratch folder.
fn tool(cmd: &mut Command, stop: &AtomicBool, secs: u64) -> Res<bool> {
    cmd.stderr(Stdio::null());
    run_converter(cmd, stop, Duration::from_secs(secs), LARGEST).map(|s| s.success()).map_err(why)
}

/// The same work on many things, a few at a time, leaving the computer quick.
fn each<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync, mut done: impl FnMut(usize)) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8);
    let next = AtomicUsize::new(0);
    let (tx, rx) = std::sync::mpsc::channel();
    let mut out: Vec<Option<R>> = all.iter().map(|_| None).collect();
    std::thread::scope(|s| {
        for _ in 0..threads {
            let (tx, next, work) = (tx.clone(), &next, &work);
            s.spawn(move || {
                while let Some(i) = Some(next.fetch_add(1, Ordering::Relaxed)).filter(|i| *i < all.len()) {
                    if tx.send((i, work(&all[i]))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(tx);
        for (n, (i, r)) in rx.iter().enumerate() {
            out[i] = Some(r);
            done(n + 1);
        }
    });
    out.into_iter().flatten().collect()
}

// ---------------------------------------------------------------- what the PDF says

struct Info {
    pages: usize,
    title: String,
    author: String,
    /// For each page, the part that is shown, from its top left corner.
    shown: Vec<[f32; 4]>,
}

fn info(pdf: &Path, dir: &Path, stop: &AtomicBool) -> Res<Info> {
    let (out, err) = (dir.join("info.txt"), dir.join("info.err"));
    let file = |p: &Path| fs::File::create(p).map_err(|e| e.to_string());
    let mut cmd = Command::new("pdfinfo");
    cmd.args(["-enc", "UTF-8", "-box", "-f", "1", "-l", "1000000"]).arg(pdf).stdout(file(&out)?).stderr(file(&err)?);
    let ok = run_converter(&mut cmd, stop, Duration::from_secs(120), LARGEST).map_err(why)?.success();
    let said = fs::read(&err).map(|b| String::from_utf8_lossy(&b).to_lowercase()).unwrap_or_default();
    if said.contains("password") {
        return Err("This PDF opens only with a password. Save a copy without it, and use that.".into());
    }
    if !ok {
        return Err(why(ExtractError::Failed));
    }
    let text = fs::read(&out).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let mut i = Info { pages: 0, title: String::new(), author: String::new(), shown: Vec::new() };
    let mut rot: Vec<i32> = Vec::new();
    let mut boxes: Vec<[[f32; 4]; 2]> = Vec::new();
    for l in text.lines() {
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        match k {
            "Title" => i.title = v.into(),
            "Author" => i.author = v.into(),
            "Pages" => i.pages = v.parse().unwrap_or(0),
            "Encrypted" if v.contains("copy:no") => return Err("Whoever made this PDF locked it against copying its words, so no book can be made of it.".into()),
            _ if k.starts_with("Page ") => {
                let w: Vec<&str> = k.split_whitespace().collect();
                let (Some(n), Some(what)) = (w.get(1).and_then(|n| n.parse::<usize>().ok()).filter(|n| (1..100_000).contains(n)), w.get(2)) else { continue };
                if boxes.len() < n {
                    boxes.resize(n, Default::default());
                    rot.resize(n, 0);
                }
                let r: Vec<f32> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                match (*what, r.as_slice()) {
                    ("rot", [d, ..]) => rot[n - 1] = *d as i32,
                    ("MediaBox", [a, b, c, d]) => boxes[n - 1][0] = [*a, *b, *c, *d],
                    ("CropBox", [a, b, c, d]) => boxes[n - 1][1] = [*a, *b, *c, *d],
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if i.pages == 0 {
        return Err("This PDF has no pages.".into());
    }
    i.shown = boxes.iter().zip(rot).map(|([m, c], r)| {
        let (l, t, rr, b) = ((c[0] - m[0]).max(0.0), (m[3] - c[3]).max(0.0), (m[2] - c[2]).max(0.0), (c[1] - m[1]).max(0.0));
        let (w, h) = (m[2] - m[0], m[3] - m[1]);
        // What is left out at the left, top, right and bottom, once the page is turned.
        match r.rem_euclid(360) {
            90 => [b, l, h - t, w - rr],
            180 => [rr, b, w - l, h - t],
            270 => [t, rr, h - b, w - l],
            _ => [l, t, w - rr, h - b],
        }
    }).collect();
    Ok(i)
}

fn unxml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(k) = rest.find('&') {
        out.push_str(&rest[..k]);
        rest = &rest[k..];
        let end = rest.char_indices().take(12).find(|c| c.1 == ';').map(|c| c.0);
        let c = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => n.strip_prefix('#').and_then(|n| n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())).and_then(char::from_u32),
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn attr<'a>(tag: &'a str, name: &str) -> &'a str {
    let at = tag.match_indices(name).map(|m| m.0).find(|&k| k > 0 && tag.as_bytes()[k - 1].is_ascii_whitespace() && tag[k + name.len()..].starts_with("=\""));
    at.map_or("", |k| tag[k + name.len() + 2..].split('"').next().unwrap_or(""))
}

fn num(tag: &str, name: &str) -> f32 {
    attr(tag, name).parse::<f32>().ok().filter(|x| x.is_finite()).unwrap_or(0.0)
}

/// A web address with only the signs that may stand in one.
fn address(s: &str) -> String {
    let mut out = String::new();
    let mut hash = false;
    for (i, b) in s.trim().bytes().enumerate() {
        let hex = |k: usize| s.trim().as_bytes().get(i + k).is_some_and(u8::is_ascii_hexdigit);
        let good = match b {
            b'%' => hex(1) && hex(2),
            b'#' => !std::mem::replace(&mut hash, true),
            _ => b.is_ascii_alphanumeric() || b"-._~:/?@!$&'()*+,;=".contains(&b) || matches!(b, b'[' | b']') && i < 12,
        };
        if good { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

/// How much larger poppler is asked to count than points: font sizes come in
/// whole numbers.
const ZOOM: f32 = 3.0;

/// What `pdftohtml -xml` wrote. Read by hand: its tags don't always close in order.
fn read_xml(text: &str, doc: &mut Doc) {
    // The size and the style of each font, by its number.
    let mut fonts: std::collections::HashMap<&str, (f32, u8)> = Default::default();
    let mut links: std::collections::HashMap<&str, u32> = Default::default();
    let mut page: Option<usize> = None;
    let mut deep = 0usize;
    let mut now: Option<(Frag, f32)> = None;
    // Pieces of the text being read, each with how many letters stand before it.
    let mut parts: Vec<(usize, Frag)> = Vec::new();
    let (mut style, mut link, mut seen) = (0u8, 0u32, 0usize);
    let mut entry: Option<Entry> = None;
    let mut rest = text;
    while let Some(k) = rest.find('<') {
        if k > 0 {
            let t = unxml(&rest[..k]);
            if let Some((f, _)) = &now {
                let n = t.chars().count();
                parts.push((seen, Frag { text: t, style: f.style | style, link, ..f.clone() }));
                seen += n;
            } else if let Some(e) = &mut entry {
                e.title.push_str(&t);
            }
        }
        let Some(e) = rest[k..].find('>') else { break };
        let tag = &rest[k + 1..k + e];
        rest = &rest[k + e + 1..];
        match tag.split([' ', '\t', '\n', '/']).next().unwrap_or("") {
            "page" => {
                let n = num(tag, "number") as usize;
                page = n.checked_sub(1).filter(|n| *n < 100_000);
                if let Some(n) = page {
                    if doc.pages.len() <= n {
                        doc.pages.resize(n + 1, Page::default());
                    }
                    (doc.pages[n].w, doc.pages[n].h) = (num(tag, "width") / ZOOM, num(tag, "height") / ZOOM);
                }
            }
            "fontspec" => {
                let f = attr(tag, "family");
                let has = |w: &[&str]| w.iter().any(|w| f.contains(w));
                let st = if has(&["Courier", "Mono", "Consolas", "Menlo", "CMTT", "Typewriter"]) { MONO } else { 0 } | if has(&["CMEX", "CMSY", "CMMI", "MSBM", "MSAM", "Math"]) { MATH } else { 0 };
                fonts.insert(attr(tag, "id"), (num(tag, "size") / ZOOM, st));
            }
            "text" => {
                let (size, st) = fonts.get(attr(tag, "font")).copied().unwrap_or((10.0, 0));
                let (top, left, wide, high) = (num(tag, "top") / ZOOM, num(tag, "left") / ZOOM, num(tag, "width") / ZOOM, num(tag, "height") / ZOOM);
                // A font that is drawn enlarged says a size of 1: the height tells.
                let size = if size < high * 0.5 || size > high * 1.6 { high * 0.85 } else { size };
                now = Some((Frag { x0: left, x1: left + wide, y: top + high * 0.79, size, style: st, ..Default::default() }, wide));
                (style, link, seen) = (0, 0, 0);
            }
            "b" => style |= BOLD,
            "i" => style |= ITALIC,
            "a" => {
                let h = attr(tag, "href");
                let next = links.len() as u32 + 1;
                link = *links.entry(h).or_insert_with(|| {
                    let web = unxml(h);
                    let low = web.to_lowercase();
                    let l = if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("mailto:") { Link::Web(address(&web)) } else { Link::Page(h.rsplit('#').next().and_then(|p| p.parse::<usize>().ok()).unwrap_or(1).max(1) - 1) };
                    doc.links.push(l);
                    next
                });
            }
            "outline" => deep += 1,
            "item" => entry = Some(Entry { title: String::new(), depth: deep.saturating_sub(1), page: (num(tag, "page") as usize).max(1) - 1 }),
            "" if tag.starts_with('/') => match &tag[1..] {
                "b" => style &= !BOLD,
                "i" => style &= !ITALIC,
                "a" => link = 0,
                "outline" => deep = deep.saturating_sub(1),
                "item" => {
                    if let Some(mut e) = entry.take() {
                        e.title = e.title.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !e.title.is_empty() {
                            doc.outline.push(e);
                        }
                    }
                }
                "text" => {
                    if let (Some((f, wide)), Some(p)) = (now.take(), page) {
                        // Spaces at the end aren't part of the line.
                        let all: String = parts.iter().map(|p| p.1.text.as_str()).collect();
                        let bare = all.trim_end().chars().count();
                        let tail = seen - bare;
                        let wide = if bare > 0 { (wide - tail as f32 * f.size * 0.25).max(wide * 0.3) } else { wide };
                        for (at, mut g) in parts.drain(..) {
                            let n = g.text.chars().count();
                            let x = |k: usize| f.x0 + wide * k.min(bare) as f32 / bare.max(1) as f32;
                            (g.x0, g.x1) = (x(at), x(at + n));
                            doc.pages[p].frags.push(g);
                        }
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
}

fn words_of(pdf: &Path, dir: &Path, hidden: bool, stop: &AtomicBool) -> Res<Doc> {
    let to = dir.join(if hidden { "hidden" } else { "words" });
    let mut cmd = Command::new("pdftohtml");
    cmd.args(["-xml", "-i", "-q", "-noroundcoord", "-enc", "UTF-8", "-zoom", &ZOOM.to_string()]);
    if hidden {
        cmd.arg("-hidden");
    }
    let ok = tool(cmd.arg(pdf).arg(&to).stdout(Stdio::null()), stop, 1800)?;
    let file = to.with_extension("xml");
    let text = fs::read(&file).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let _ = fs::remove_file(&file);
    let mut doc = Doc::default();
    read_xml(&text, &mut doc);
    if !ok && doc.pages.is_empty() {
        return Err(why(ExtractError::Failed));
    }
    Ok(doc)
}

/// Letters that a person would call letters: a font can lie about what its signs are.
fn readable(p: &Page) -> bool {
    let (mut all, mut lost, mut odd) = (0, 0, 0);
    for c in p.frags.iter().flat_map(|f| f.text.chars()).filter(|c| !c.is_whitespace()) {
        all += 1;
        lost += matches!(c as u32, 0xfffd | 0xe000..=0xf8ff | 0..=31 | 127..=159) as usize;
        odd += matches!(c as u32, 0xa1..=0xff) as usize;
    }
    lost * 8 <= all && odd * 5 <= all * 2
}

/// Points of a list are often a sign of a special font, which comes as a
/// number that means nothing elsewhere.
fn points(p: &mut Page) {
    let odd = |c: char| matches!(c as u32, 128..=159 | 0xe000..=0xf8ff);
    for i in 0..p.frags.len() {
        let t = p.frags[i].text.trim();
        let c = t.chars().next().unwrap_or(' ');
        let o = c == 'o' && p.frags[i].style & MONO != 0;
        if t.chars().count() != 1 || !odd(c) && !o {
            continue;
        }
        let f = &p.frags[i];
        let level = |g: &&Frag| (g.y - f.y).abs() < f.size.max(g.size) * 0.4 && !g.text.trim().is_empty();
        let near = |g: &Frag| g.x0 >= f.x1 - 0.5 && g.x0 - f.x1 < f.size.max(g.size) * 4.0;
        let first = !p.frags.iter().filter(level).any(|g| g.x0 < f.x0 - 0.5 && f.x0 - g.x1 < f.size * 2.0);
        let next = p.frags.iter().filter(level).filter(|g| near(g)).min_by(|a, b| a.x0.total_cmp(&b.x0)).map(|g| (g.x0, g.y, g.size));
        let Some((x, y, size)) = next.filter(|_| first) else { continue };
        let sign = if o { '\u{25e6}' } else if matches!(c as u32, 0xf0fc | 0xf0fe) { '\u{2713}' } else { '\u{2022}' };
        let f = &mut p.frags[i];
        (f.text, f.style, f.x1, f.y, f.size) = (format!("{sign} "), 0, x - 0.1, y, size);
    }
    for f in p.frags.iter_mut().filter(|f| f.text.contains(odd)) {
        f.text = f.text.replace('\u{f0b7}', "\u{2022}").replace(|c| matches!(c as u32, 128..=159), "");
    }
}

fn from_right(c: char) -> bool {
    matches!(c as u32, 0x590..=0x65f | 0x66e..=0x6ef | 0x6fa..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc)
}

/// A page in Arabic or Hebrew comes as it looks, its letters from left to
/// right. In the mirror it is read like any other: columns, first lines and
/// letters from the start. Words and numbers of other scripts turn back.
fn mirror(p: &mut Page) {
    let (mut right, mut all) = (0, 0);
    for c in p.frags.iter().flat_map(|f| f.text.chars()).filter(|c| c.is_alphabetic()) {
        all += 1;
        right += from_right(c) as usize;
    }
    if right * 2 <= all {
        return;
    }
    p.mirrored = true;
    let w = p.w;
    p.shown = [w - p.shown[2], p.shown[1], w - p.shown[0], p.shown[3]];
    for f in &mut p.frags {
        (f.x0, f.x1) = (w - f.x1, w - f.x0);
        let mut c: Vec<char> = f.text.chars().rev().map(|c| match c { '(' => ')', ')' => '(', '[' => ']', ']' => '[', '\u{ab}' => '\u{bb}', '\u{bb}' => '\u{ab}', c => c }).collect();
        let other = |c: char| c.is_alphanumeric() && !from_right(c);
        let mut i = 0;
        while i < c.len() {
            if !other(c[i]) {
                i += 1;
                continue;
            }
            // Up to the last such letter before the next one of this script.
            let end = c[i..].iter().position(|c| from_right(*c)).map_or(c.len(), |k| i + k);
            let end = c[i..end].iter().rposition(|c| other(*c)).map_or(i + 1, |k| i + k + 1);
            c[i..end].reverse();
            i = end;
        }
        f.text = c.into_iter().collect();
    }
}

fn letters(p: &Page) -> usize {
    p.frags.iter().map(|f| f.text.chars().filter(|c| !c.is_whitespace()).count()).sum()
}

// ---------------------------------------------------------------- what is drawn on a page

struct Raster {
    w: usize,
    h: usize,
    /// 1 for gray, 3 for color.
    deep: usize,
    dots: Vec<u8>,
}

/// A picture as pdftoppm writes it (P5 or P6).
fn pnm(b: Vec<u8>) -> Option<Raster> {
    let deep = match b.get(..2)? {
        b"P5" => 1,
        b"P6" => 3,
        _ => return None,
    };
    let (mut at, mut n) = (2, [0usize; 3]);
    for v in &mut n {
        while b.get(at)?.is_ascii_whitespace() {
            at += 1;
        }
        while let Some(d) = b.get(at).filter(|c| c.is_ascii_digit()) {
            *v = v.checked_mul(10)?.checked_add((d - b'0') as usize)?;
            at += 1;
        }
    }
    let size = n[0].checked_mul(n[1])?.checked_mul(deep)?;
    let dots = b.get(at + 1..(at + 1).checked_add(size)?)?.to_vec();
    (n[2] == 255 && size > 0).then_some(Raster { w: n[0], h: n[1], deep, dots })
}

/// The number at the end of "page-012.pgm".
fn number_of(p: &Path) -> Option<usize> {
    p.file_stem()?.to_str()?.rsplit('-').next()?.parse().ok()
}

/// Draw some pages; `f` gets each page's place and its picture.
fn draw(pdf: &Path, dir: &Path, pages: std::ops::Range<usize>, args: &[String], stop: &AtomicBool, mut f: impl FnMut(usize, Raster)) -> Res<()> {
    // No two of these share a name: a page is asked for many times.
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = dir.join(format!("draw{}", N.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir(&d).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("pdftoppm");
    cmd.args(args).args(["-q", "-f", &(pages.start + 1).to_string(), "-l", &pages.end.to_string()]).arg(pdf).arg(d.join("p")).stdout(Stdio::null());
    // A page that can't be drawn is left out, however that ends.
    let r = tool(&mut cmd, stop, 60 + 20 * pages.len() as u64);
    for e in fs::read_dir(&d).into_iter().flatten().flatten() {
        if let (Some(n), Some(r)) = (number_of(&e.path()), fs::read(e.path()).ok().and_then(pnm)) {
            if n > 0 {
                f(n - 1, r);
            }
        }
        let _ = fs::remove_file(e.path());
    }
    let _ = fs::remove_dir_all(&d);
    match r {
        Err(e) if e == STOPPED => Err(e),
        _ => Ok(()),
    }
}

/// What is on the drawing of a page besides its words: the boxes of what
/// hangs together, the line above the notes, and whether there is anything.
struct Drawn {
    pics: Vec<Pic>,
    above: f32,
    ink: bool,
    /// The signs before the points of a list, where they are drawn and not written.
    points: Vec<Frag>,
}

fn drawn(p: &Page, r: &Raster, scan: bool) -> Drawn {
    let (w, h) = (r.w, r.h);
    let (sx, sy) = (w as f32 / p.w.max(1.0), h as f32 / p.h.max(1.0));
    let mut many = [0usize; 32];
    r.dots.iter().for_each(|d| many[*d as usize / 8] += 1);
    let paper = (0..32).max_by_key(|&i| many[i]).unwrap_or(31) as i32 * 8 + 4;
    let far = if scan { 70 } else { 26 };
    let mut on: Vec<bool> = r.dots.iter().map(|d| (*d as i32 - paper).abs() > far).collect();
    let clear = |on: &mut [bool], x0: f32, y0: f32, x1: f32, y1: f32| {
        let (a, b) = ((x0 * sx).max(0.0) as usize, ((x1 * sx).ceil().max(0.0) as usize).min(w));
        for y in (y0 * sy).max(0.0) as usize..((y1 * sy).ceil().max(0.0) as usize).min(h) {
            if a < b {
                on[y * w + a..y * w + b].fill(false);
            }
        }
    };
    let [x0, y0, x1, y1] = p.shown;
    for (a, b, c, d) in [(0.0, 0.0, p.w, y0), (0.0, y1, p.w, p.h + 2.0), (0.0, 0.0, x0, p.h), (x1, 0.0, p.w + 2.0, p.h)] {
        if c - a > 0.5 && d - b > 0.5 {
            clear(&mut on, a, b, c, d);
        }
    }
    let ink = on.iter().filter(|x| **x).count() * 600 > w * h;
    for f in p.frags.iter().filter(|f| !f.text.trim().is_empty()) {
        clear(&mut on, f.x0 - 1.5, f.y - f.size * 1.02, f.x1 + 1.5, f.y + f.size * 0.33);
    }
    // What touches, or nearly, is one drawing.
    const NEAR: isize = 3;
    let mut boxes: Vec<[usize; 5]> = Vec::new();
    let mut stack = Vec::new();
    for i in 0..on.len() {
        if !std::mem::take(&mut on[i]) {
            continue;
        }
        let mut b = [i % w, i / w, i % w, i / w, 0];
        stack.push(i);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y), b[4] + 1];
            for dy in -NEAR..=NEAR {
                for dx in -NEAR..=NEAR {
                    let (u, v) = (x as isize + dx, y as isize + dy);
                    if u >= 0 && v >= 0 && u < w as isize && v < h as isize && std::mem::take(&mut on[v as usize * w + u as usize]) {
                        stack.push(v as usize * w + u as usize);
                    }
                }
            }
        }
        boxes.push(b);
    }
    let mut above = 0.0f32;
    let mut out: Vec<Pic> = Vec::new();
    let mut points = Vec::new();
    for b in boxes {
        let q = Pic { x0: b[0] as f32 / sx, y0: b[1] as f32 / sy, x1: (b[2] + 1) as f32 / sx, y1: (b[3] + 1) as f32 / sy, ..Default::default() };
        let (bw, bh) = (q.x1 - q.x0, q.y1 - q.y0);
        if bh < 5.0 && bw > 40.0 && bw < p.w * 0.45 && q.y0 > p.h * 0.3 {
            above = above.max(q.y0);
        }
        if !scan && bw <= 20.0 && bh <= 20.0 && (bw - bh).abs() < 2.5 && b[4] * 2 > (b[2] - b[0] + 1) * (b[3] - b[1] + 1) {
            points.extend(point(p, &q));
        }
        // Lines, ornaments, dirt on a scan and the dark edge around it are no pictures.
        let least = if scan { 60.0 } else { 9.0 };
        let edge = scan && (q.x0 < x0 + 4.0 || q.x1 > x1 - 4.0 || q.y0 < y0 + 4.0 || q.y1 > y1 - 4.0);
        if bw.min(bh) >= least && bw.max(bh) >= 20.0 && !edge {
            out.push(q);
        }
    }
    // Parts of one drawing that lie in each other.
    // Words that were cleared away may have cut a table on a scan in two, side by side.
    let grid = |p: &Pic, q: &Pic| scan && (p.y0 - q.y0).abs() < 7.0 && (p.y1 - q.y1).abs() < 7.0 && p.x0 <= q.x1 + 50.0 && q.x0 <= p.x1 + 50.0;
    let mut again = out.len() < 400;
    while std::mem::take(&mut again) {
        for a in 0..out.len() {
            for b in (a + 1..out.len()).rev() {
                let (p, q) = (out[a], out[b]);
                if grid(&p, &q) || p.x0 <= q.x1 + 4.0 && q.x0 <= p.x1 + 4.0 && p.y0 <= q.y1 + 4.0 && q.y0 <= p.y1 + 4.0 {
                    out[a] = Pic { x0: p.x0.min(q.x0), y0: p.y0.min(q.y0), x1: p.x1.max(q.x1), y1: p.y1.max(q.y1), ..p };
                    out.swap_remove(b);
                    again = true;
                }
            }
        }
    }
    if out.len() >= 400 {
        // A page strewn with bits (a map, a pattern): one picture.
        out = vec![Pic { x0, y0, x1, y1, ..Default::default() }];
    }
    Drawn { pics: out, above, ink, points }
}

/// A dot just before the first word of a line, at the height of its small letters.
fn point(p: &Page, q: &Pic) -> Option<Frag> {
    let mid = (q.y0 + q.y1) / 2.0;
    let level = |f: &&Frag| !f.text.trim().is_empty() && (f.y - f.size * 0.32 - mid).abs() < f.size * 0.28 && q.y1 - q.y0 < f.size * 0.4 + 3.0;
    let f = p.frags.iter().filter(level).filter(|f| f.x0 > q.x1 && f.x0 - q.x1 < f.size * 2.2).min_by(|a, b| a.x0.total_cmp(&b.x0))?;
    let free = !p.frags.iter().filter(level).any(|o| o.x1 > q.x0 - f.size * 2.0 && o.x0 < q.x0);
    // Up to the word, as one piece with it.
    free.then(|| Frag { x0: q.x0, x1: f.x0 - 0.1, y: f.y, size: f.size, text: "\u{2022} ".into(), ..Default::default() })
}

/// The page is a picture with a few words on it: a cover, a comic, a slide.
fn pictured(p: &Page) -> bool {
    let size = ((p.shown[2] - p.shown[0]) * (p.shown[3] - p.shown[1])).max(1.0);
    let art: f32 = p.pics.iter().map(|q| (q.x1 - q.x0) * (q.y1 - q.y0)).sum::<f32>() / size;
    let n = letters(p);
    art > 0.45 && n < FEW || art > 0.8 && n < 700
}

// ---------------------------------------------------------------- scans

/// The languages tesseract knows here, English first.
fn languages() -> String {
    let out = Command::new("tesseract").arg("--list-langs").stdin(Stdio::null()).stderr(Stdio::null()).output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let mut l: Vec<&str> = out.lines().skip(1).map(str::trim).filter(|l| !l.is_empty() && *l != "osd" && !l.contains('/')).collect();
    l.sort_by_key(|l| *l != "eng");
    l.truncate(4);
    if l.is_empty() { "eng".into() } else { l.join("+") }
}

/// What tesseract read (its table of words), in points.
fn read_tsv(t: &str, dpi: f32) -> Vec<Frag> {
    struct Row {
        par: (u32, u32),
        /// Of each its left, right, top and bottom.
        words: Vec<([f32; 4], String)>,
    }
    let mut rows: Vec<Row> = Vec::new();
    for l in t.lines().skip(1) {
        let c: Vec<&str> = l.split('\t').collect();
        if c.len() < 11 {
            continue;
        }
        let n = |i: usize| c[i].parse::<f32>().unwrap_or(0.0) * 72.0 / dpi;
        match c[0] {
            "4" => rows.push(Row { par: (c[2].parse().unwrap_or(0), c[3].parse().unwrap_or(0)), words: Vec::new() }),
            "5" => {
                let sure = c[10].parse::<f32>().unwrap_or(0.0);
                let word = c.get(11).map_or("", |w| w.trim());
                if let Some(r) = rows.last_mut().filter(|_| sure > 25.0 && word.chars().any(|c| !"|_~\u{2014}\u{a6}".contains(c))) {
                    r.words.push(([n(6), n(6) + n(8), n(7), n(7) + n(9)], word.into()));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    let mid = |mut v: Vec<f32>, k: f32| {
        v.sort_by(f32::total_cmp);
        v.get(((v.len().max(1) - 1) as f32 * k) as usize).copied()
    };
    for r in &mut rows {
        // A large first letter over several lines is a piece of its own.
        let usual = mid(r.words.iter().map(|w| w.0[3] - w.0[2]).collect(), 0.5).unwrap_or(0.0);
        if r.words.len() > 3 && r.words[0].1.chars().count() == 1 && r.words[0].0[3] - r.words[0].0[2] > usual * 1.9 {
            let ([x0, x1, y0, y1], text) = r.words.remove(0);
            out.push(Frag { x0, x1, y: y1, size: (y1 - y0) * 1.4, text, ..Default::default() });
        }
    }
    let tail = |w: &str| w.contains(['g', 'j', 'p', 'q', 'y', ',', ';', 'Q', '(', ')', '[', ']']);
    let tall = |w: &str| w.chars().any(|c| c.is_uppercase() || c.is_ascii_digit() || "bdfhklt".contains(c));
    // From the top of a tall letter to the bottom of one with a tail is about nine tenths of the size, without either seven.
    let sizes = |r: &Row| r.words.iter().filter(|w| tall(&w.1)).map(|w| (w.0[3] - w.0[2]) / if tail(&w.1) { 0.93 } else { 0.72 }).collect::<Vec<f32>>();
    for r in rows.iter().filter(|r| !r.words.is_empty()) {
        // The height of a line hangs on which letters it has: all of its paragraph tell the letters' size.
        let all: Vec<f32> = rows.iter().filter(|o| o.par == r.par).flat_map(&sizes).collect();
        let high = r.words.iter().map(|w| w.0[3] - w.0[2]).fold(0.0, f32::max);
        let size = mid(all, 0.5).unwrap_or(high * 1.1).clamp(4.0, 200.0);
        let y = mid(r.words.iter().map(|w| if tail(&w.1) { w.0[3] - size * 0.21 } else { w.0[3] }).collect(), 0.5).unwrap_or(0.0);
        for (i, ([x0, x1, ..], w)) in r.words.iter().enumerate() {
            // Up to the next word, so that a line is one piece.
            let (text, x1) = match r.words.get(i + 1) {
                Some(n) if n.0[0] - x1 < size * 1.5 => (format!("{w} "), n.0[0]),
                _ => (w.clone(), *x1),
            };
            out.push(Frag { x0: *x0, x1, y, size, text, ..Default::default() });
        }
    }
    out
}

/// Letters read off a photo come in many heights: those near the usual one are it.
fn same_sizes(pages: &mut [Page], read: &[usize]) {
    let mut v: Vec<f32> = read.iter().flat_map(|&p| &pages[p].frags).flat_map(|f| std::iter::repeat_n(f.size, f.text.len())).collect();
    if v.is_empty() {
        return;
    }
    v.sort_by(f32::total_cmp);
    let body = v[v.len() / 2];
    for &p in read {
        for f in &mut pages[p].frags {
            let k = f.size / body;
            f.size = if (0.78..1.3).contains(&k) { body } else { (f.size * 0.5).round() * 2.0 };
        }
    }
}

fn read_scan(pdf: &Path, dir: &Path, page: usize, langs: &str, stop: &AtomicBool) -> Res<Vec<Frag>> {
    let name = dir.join(format!("scan{page}"));
    let one = (page + 1).to_string();
    let mut cmd = Command::new("pdftoppm");
    cmd.args(["-r", &SCAN_DPI.to_string(), "-gray", "-singlefile", "-q", "-f", &one, "-l", &one]).arg(pdf).arg(&name).stdout(Stdio::null());
    tool(&mut cmd, stop, 120)?;
    let img = name.with_extension("pgm");
    let mut cmd = Command::new("nice");
    cmd.args(["-n", "10", "tesseract"]).arg(&img).arg(&name).args(["-l", langs, "--dpi", &SCAN_DPI.to_string(), "--psm", "3", "tsv"]).env("OMP_THREAD_LIMIT", "1").stdout(Stdio::null());
    let ok = tool(&mut cmd, stop, 180);
    let tsv = name.with_extension("tsv");
    let text = fs::read(&tsv).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let _ = fs::remove_file(&img);
    let _ = fs::remove_file(&tsv);
    match ok {
        Err(e) if e == STOPPED => Err(e),
        // One page that can't be read stays a picture.
        _ => Ok(read_tsv(&text, SCAN_DPI)),
    }
}

// ---------------------------------------------------------------- pictures

/// Drawings with few colors as PNG (sharp and small), photos as JPEG.
fn encode(r: &Raster) -> Option<(&'static str, Vec<u8>)> {
    use image::ImageEncoder;
    let gray = r.deep == 1 || r.dots.chunks_exact(3).all(|c| c[0].abs_diff(c[1]) < 3 && c[1].abs_diff(c[2]) < 3);
    let one: Vec<u8>;
    let (dots, kind) = if gray && r.deep == 3 {
        one = r.dots.iter().step_by(3).copied().collect();
        (&one, image::ColorType::L8)
    } else {
        (&r.dots, if gray { image::ColorType::L8 } else { image::ColorType::Rgb8 })
    };
    let step = if gray { 1 } else { 3 };
    // Most of a drawing is paper or a few plain colors.
    let mut many: std::collections::HashMap<&[u8], usize> = Default::default();
    let every = (dots.len() / step / 40_000).max(1);
    let mut n = 0;
    for c in dots.chunks_exact(step).step_by(every) {
        *many.entry(c).or_default() += 1;
        n += 1;
    }
    let mut top: Vec<usize> = many.into_values().collect();
    top.sort_unstable_by(|a, b| b.cmp(a));
    let plain = top.iter().take(6).sum::<usize>() * 10 > n * 7;
    let mut out = Vec::new();
    let (w, h) = (r.w as u32, r.h as u32);
    if plain {
        image::codecs::png::PngEncoder::new_with_quality(&mut out, image::codecs::png::CompressionType::Best, image::codecs::png::FilterType::Adaptive).write_image(dots, w, h, kind).ok()?;
        Some(("png", out))
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 86).write_image(dots, w, h, kind).ok()?;
        Some(("jpg", out))
    }
}

fn cut_out(pdf: &Path, dir: &Path, q: &Pic, stop: &AtomicBool) -> Res<Option<(&'static str, Vec<u8>)>> {
    let (w, h) = (q.x1 - q.x0, q.y1 - q.y0);
    if w < 2.0 || h < 2.0 {
        return Ok(None);
    }
    let dpi = (SIDE / w.max(h) * 72.0).min(200.0);
    let at = |x: f32| ((x * dpi / 72.0).round() as i64).to_string();
    let args = ["-r", &dpi.to_string(), "-x", &at(q.x0), "-y", &at(q.y0), "-W", &at(w), "-H", &at(h)].map(String::from);
    let mut out = None;
    draw(pdf, dir, q.page..q.page + 1, &args, stop, |_, r| out = encode(&r))?;
    Ok(out)
}

/// The first page as it is printed, always a JPEG: some libraries show no other covers.
fn cover(pdf: &Path, dir: &Path, page: usize, stop: &AtomicBool) -> Res<Option<Vec<u8>>> {
    use image::ImageEncoder;
    let mut out = None;
    draw(pdf, dir, page..page + 1, &["-cropbox", "-scale-to", "1800"].map(String::from), stop, |_, r| {
        let mut b = Vec::new();
        let kind = if r.deep == 1 { image::ColorType::L8 } else { image::ColorType::Rgb8 };
        if image::codecs::jpeg::JpegEncoder::new_with_quality(&mut b, 90).write_image(&r.dots, r.w as u32, r.h as u32, kind).is_ok() {
            out = Some(b);
        }
    })?;
    Ok(out)
}

// ---------------------------------------------------------------- the book's own words about itself

/// A PDF's title is often what some program left there.
fn title(said: &str, file: &Path) -> String {
    let s = said.strip_prefix("Microsoft Word - ").or(said.strip_prefix("Microsoft PowerPoint - ")).unwrap_or(said).trim();
    let low = s.to_lowercase();
    let left = low.is_empty()
        || low.starts_with("untitled")
        || low.contains("://")
        || low.starts_with("about:")
        || matches!(low.as_str(), "title" | "document" | "layout 1" | "slide 1" | "powerpoint presentation" | "print" | "scan" | "cover")
        || [".doc", ".docx", ".indd", ".qxd", ".qxp", ".pdf", ".tex", ".dvi", ".pmd", ".p65", ".fm", ".rtf", ".odt", ".txt", ".ps", ".html", ".htm", ".tif", ".jpg"].iter().any(|e| low.ends_with(e))
        || !low.chars().any(char::is_alphabetic)
        || said.contains('\u{fffd}');
    if !left {
        return s.to_string();
    }
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let t = if stem.contains(' ') { stem.into_owned() } else { stem.replace(['_', '.'], " ") };
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() { "Book".into() } else { t }
}

fn author(said: &str) -> Option<&str> {
    let low = said.trim().to_lowercase();
    let left = low.is_empty() || said.contains('\u{fffd}') || low.contains("://") || matches!(low.as_str(), "unknown" | "author" | "user" | "admin" | "administrator" | "owner" | "anonymous" | "default" | "pc" | "windows user" | "root");
    (!left).then_some(said.trim())
}

/// The language, by its most common words: readers cut words and read aloud by it.
fn language(sections: &[String]) -> &'static str {
    const KNOWN: [(&str, &str); 8] = [
        ("en", " the and of to in is that it was for with as his her you not "),
        ("de", " der die und das ist nicht ein eine ich zu den mit sich auf von dem "),
        ("fr", " le la les et des est une que dans pour pas qui vous sur du au "),
        ("es", " el la los que de y en un una por con las se del para no "),
        ("it", " il di che la e un non per una sono della con del le gli si "),
        ("nl", " de het een en van ik dat niet is op te zijn met voor er aan "),
        ("pt", " o que de e do da em um para com uma os no se na n\u{e3}o "),
        ("sv", " och att det som en p\u{e5} \u{e4}r av f\u{f6}r med den till inte har jag om "),
    ];
    let mut n = [0usize; KNOWN.len()];
    let (mut han, mut kana, mut hangul, mut cyr, mut greek, mut hebrew, mut arabic, mut all) = (0, 0, 0, 0, 0, 0, 0, 0);
    // The middle tells more than a title page.
    let from = sections.len() / 2;
    for s in sections[from..].iter().chain(&sections[..from]).take(3) {
        let mut tag = false;
        let text: String = s.chars().filter_map(|c| { if c == '<' { tag = true; } let r = (!tag).then_some(c); if c == '>' { tag = false; return Some(' '); } r }).take(60_000).collect();
        for c in text.chars().filter(|c| c.is_alphabetic()) {
            all += 1;
            match c as u32 {
                0x4e00..=0x9fff => han += 1,
                0x3040..=0x30ff => kana += 1,
                0xac00..=0xd7af => hangul += 1,
                0x400..=0x4ff => cyr += 1,
                0x370..=0x3ff => greek += 1,
                0x590..=0x5ff => hebrew += 1,
                0x600..=0x6ff => arabic += 1,
                _ => {}
            }
        }
        for w in text.to_lowercase().split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty() && w.len() < 8) {
            for (i, (_, k)) in KNOWN.iter().enumerate() {
                n[i] += k.contains(&format!(" {w} ")) as usize;
            }
        }
    }
    for (k, l) in [(kana * 5, "ja"), (han, "zh"), (hangul, "ko"), (cyr, "ru"), (greek, "el"), (hebrew, "he"), (arabic, "ar")] {
        if k * 2 > all.max(1) {
            return l;
        }
    }
    let best = (0..n.len()).max_by_key(|&i| (n[i], KNOWN.len() - i)).unwrap_or(0);
    if n[best] < 5 { "en" } else { KNOWN[best].0 }
}

/// 2026-12-30T00:18:47Z
fn utc(secs: i64) -> String {
    let (d, s) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    format!("{:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", yoe + era * 400 + (month <= 2) as i64, s / 3600, s / 60 % 60, s % 60)
}

// ---------------------------------------------------------------- the EPUB

const CSS: &str = "body { line-height: 1.45; overflow-wrap: break-word; }
p { margin: 0 0 0.7em; }
body.steps p { margin: 0; text-indent: 1.3em; }
body.steps p.on, body.steps h1 + p, body.steps h2 + p, body.steps h3 + p, body.steps h4 + p, body.steps div + p { text-indent: 0; }
h1, h2, h3, h4 { line-height: 1.25; margin: 1.4em 0 0.6em; text-align: left; hyphens: none; -webkit-hyphens: none; page-break-after: avoid; break-after: avoid; }
h1 { font-size: 1.6em; } h2 { font-size: 1.35em; } h3 { font-size: 1.15em; } h4 { font-size: 1em; }
h1.mid, h2.mid, h3.mid, h4.mid, p.mid, body.steps p.mid { text-align: center; text-indent: 0; }
p.mid, p.in, p.lines, p.li, body.steps p.mid, body.steps p.in, body.steps p.lines { margin: 0.7em 0; }
p.in, body.steps p.in { margin-left: 1.5em; margin-right: 1.5em; text-indent: 0; }
p.lines, body.steps p.lines { text-indent: 0; text-align: left; }
p.li, body.steps p.li { margin: 0.3em 0 0.3em 1.3em; text-indent: -1.3em; }
p.li.in, body.steps p.li.in { margin-left: 2.8em; }
p.toc, body.steps p.toc { margin: 0.25em 0 0.25em 1.3em; text-indent: -1.3em; text-align: left; }
p.toc.in, body.steps p.toc.in { margin-left: 2.8em; }
p.small, p.note, body.steps p.note { font-size: 0.85em; text-indent: 0; margin: 0.4em 0; }
pre { font-size: 0.8em; white-space: pre-wrap; margin: 0.8em 0; }
sup, sub { font-size: 0.7em; line-height: 0; }
hr { border: 0; border-top: 1px solid; width: 25%; margin: 1.5em 0 0.8em; opacity: 0.5; }
div.pic { text-align: center; margin: 1em 0; text-indent: 0; page-break-inside: avoid; break-inside: avoid; }
div.pic img { max-width: 100%; max-height: 96vh; height: auto; }
body.cover { margin: 0; padding: 0; text-align: center; }
body.cover img { max-width: 100%; max-height: 100vh; }
";

struct Parts<'a> {
    title: &'a str,
    author: Option<&'a str>,
    lang: &'a str,
    rtl: bool,
    cover: Option<Vec<u8>>,
    /// The cover has a page of its own at the front.
    cover_page: bool,
    sections: Vec<String>,
    steps: bool,
    toc: Vec<Toc>,
    pics: Vec<(String, Vec<u8>)>,
    id: String,
    now: i64,
}

/// The contents as nested lists, however the depths jump.
fn nested(toc: &[Toc], open: &str, close: &str, item: &dyn Fn(usize, &Toc) -> (String, &'static str)) -> String {
    let mut out = String::new();
    // The depths of the lists that are open now.
    let mut deep: Vec<usize> = Vec::new();
    let mut ends: Vec<&str> = Vec::new();
    for (i, t) in toc.iter().enumerate() {
        if deep.last().is_none_or(|d| t.depth > *d) {
            out.push_str(open);
            deep.push(t.depth);
        } else {
            out.push_str(ends.pop().unwrap_or(""));
            while deep.len() > 1 && t.depth < *deep.last().unwrap() && t.depth <= deep[deep.len() - 2] {
                deep.pop();
                out.push_str(close);
                out.push_str(ends.pop().unwrap_or(""));
            }
        }
        let (s, end) = item(i, t);
        out.push_str(&s);
        ends.push(end);
    }
    for _ in 0..deep.len() {
        out.push_str(ends.pop().unwrap_or(""));
        out.push_str(close);
    }
    out
}

fn epub(p: Parts) -> Vec<(String, Vec<u8>)> {
    let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
    let (lang, name) = (p.lang, esc(p.title));
    let dir = if p.rtl { " dir=\"rtl\"" } else { "" };
    let page = |title: &str, class: &str, body: &str| format!("{head}<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\"{dir}>\n<head><title>{title}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/></head>\n<body{class}>\n{body}</body>\n</html>\n").into_bytes();
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("mimetype".into(), b"application/epub+zip".to_vec()),
        ("META-INF/container.xml".into(), format!("{head}<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles></container>\n").into_bytes()),
    ];
    let (mut list, mut spine) = (String::new(), String::new());
    if p.cover.is_some() {
        list.push_str("<item id=\"cover-image\" href=\"cover.jpg\" media-type=\"image/jpeg\" properties=\"cover-image\"/>\n");
    }
    let cover_page = p.cover_page && p.cover.is_some();
    if cover_page {
        list.push_str("<item id=\"cover\" href=\"cover.xhtml\" media-type=\"application/xhtml+xml\"/>\n");
        spine.push_str("<itemref idref=\"cover\"/>\n");
    }
    for i in 0..p.sections.len() {
        list.push_str(&format!("<item id=\"part{}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>\n", i + 1, flow::file(i)));
        spine.push_str(&format!("<itemref idref=\"part{}\"/>\n", i + 1));
    }
    for (i, (n, _)) in p.pics.iter().enumerate() {
        list.push_str(&format!("<item id=\"pic{}\" href=\"{n}\" media-type=\"image/{}\"/>\n", i + 1, if n.ends_with("png") { "png" } else { "jpeg" }));
    }
    let first = if cover_page { "cover.xhtml".into() } else { flow::file(0) };
    let whole = [Toc { title: p.title.into(), depth: 0, sec: 0, id: String::new() }];
    let toc: &[Toc] = if p.toc.is_empty() { &whole } else { &p.toc };
    let to = |t: &Toc| if t.id.is_empty() { first.clone() } else { format!("{}#{}", flow::file(t.sec), t.id) };
    let nav = nested(toc, "<ol>\n", "</ol>\n", &|_, t| (format!("<li><a href=\"{}\">{}</a>", to(t), esc(&t.title)), "</li>\n"));
    // Two entries that lead to one place have one place in the order.
    let mut seen: std::collections::HashMap<String, usize> = Default::default();
    let nth: Vec<usize> = toc.iter().map(|t| { let k = seen.len() + 1; *seen.entry(to(t)).or_insert(k) }).collect();
    let ncx = nested(toc, "", "", &|i, t| (format!("<navPoint id=\"n{}\" playOrder=\"{}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>", i + 1, nth[i], esc(&t.title), to(t)), "</navPoint>\n"));
    let deep = toc.iter().map(|t| t.depth).max().unwrap_or(0) + 1;
    let by = p.author.map(|a| format!("<dc:creator>{}</dc:creator>\n", esc(a))).unwrap_or_default();
    let meta = if p.cover.is_some() { "<meta name=\"cover\" content=\"cover-image\"/>\n" } else { "" };
    let ways = if p.rtl { " page-progression-direction=\"rtl\"" } else { "" };
    let opf = format!("{head}<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"id\" xml:lang=\"{lang}\">\n<metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:identifier id=\"id\">urn:uuid:{}</dc:identifier>\n<dc:title>{name}</dc:title>\n<dc:language>{lang}</dc:language>\n{by}<meta property=\"dcterms:modified\">{}</meta>\n{meta}</metadata>\n<manifest>\n<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n<item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n{list}</manifest>\n<spine toc=\"ncx\"{ways}>\n{spine}</spine>\n</package>\n", p.id, utc(p.now));
    files.push(("OEBPS/content.opf".into(), opf.into_bytes()));
    files.push(("OEBPS/nav.xhtml".into(), page(&name, "", &format!("<nav epub:type=\"toc\" id=\"toc\"><h1>{name}</h1>\n{nav}</nav>\n"))));
    files.push(("OEBPS/toc.ncx".into(), format!("{head}<ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\"><head><meta name=\"dtb:uid\" content=\"urn:uuid:{}\"/><meta name=\"dtb:depth\" content=\"{deep}\"/><meta name=\"dtb:totalPageCount\" content=\"0\"/><meta name=\"dtb:maxPageNumber\" content=\"0\"/></head><docTitle><text>{name}</text></docTitle><navMap>\n{ncx}</navMap></ncx>\n", p.id).into_bytes()));
    files.push(("OEBPS/style.css".into(), CSS.as_bytes().to_vec()));
    if cover_page {
        files.push(("OEBPS/cover.xhtml".into(), page(&name, " class=\"cover\" epub:type=\"cover\"", "<div><img src=\"cover.jpg\" alt=\"Cover\"/></div>\n")));
    }
    if let Some(c) = p.cover {
        files.push(("OEBPS/cover.jpg".into(), c));
    }
    let class = if p.steps { " class=\"steps\"" } else { "" };
    files.extend(p.sections.iter().enumerate().map(|(i, s)| (format!("OEBPS/{}", flow::file(i)), page(&name, class, s))));
    files.extend(p.pics.into_iter().map(|(n, b)| (format!("OEBPS/{n}"), b)));
    files
}

/// Always the same for the same book, so that a reader keeps the place in
/// one that is made again.
fn uuid(words: &str, sections: &[String]) -> String {
    let mut h = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58du128;
    for b in words.bytes().chain(sections.iter().flat_map(|s| s.bytes())) {
        h = (h ^ b as u128).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
    }
    let h = format!("{h:032x}");
    format!("{}-{}-8{}-8{}-{}", &h[..8], &h[8..12], &h[13..16], &h[17..20], &h[20..])
}

/// Turn a PDF into an EPUB at `to`, which must not be there yet. `say` hears
/// how far it is.
pub fn make(pdf: &Path, to: &Path, stop: &AtomicBool, say: &mut dyn FnMut(&str)) -> Res<Book> {
    if let Some(n) = needs(Path::new("")) {
        return Err(n);
    }
    // A whole path, so that no name can pass for an option.
    let pdf = &fs::canonicalize(pdf).map_err(|_| "The PDF can't be opened.".to_string())?;
    let mut start = [0u8; 1024];
    let n = fs::File::open(pdf).and_then(|mut f| std::io::Read::read(&mut f, &mut start)).map_err(|e| format!("The PDF can't be opened ({e})."))?;
    if !start[..n].windows(5).any(|w| w == b"%PDF-") {
        return Err("This file isn't really a PDF, or it is damaged.".into());
    }
    let scratch = DocScratch::new().map_err(|_| "There is no room in memory to work in.".to_string())?;
    let dir = &scratch.0;
    say("Reading the PDF");
    let info = info(pdf, dir, stop)?;
    let mut doc = words_of(pdf, dir, false, stop)?;
    doc.pages.resize(info.pages, Page::default());
    for (i, p) in doc.pages.iter_mut().enumerate() {
        let whole = [0.0, 0.0, p.w, p.h];
        p.shown = info.shown.get(i).copied().filter(|s| p.w > 0.0 && s[2] - s[0] > 20.0 && s[3] - s[1] > 20.0 && s[2] <= p.w + 2.0 && s[3] <= p.h + 2.0).unwrap_or(whole);
        let [x0, y0, x1, y1] = p.shown;
        // What is printed outside, for the printer.
        p.frags.retain(|f| f.x1 > x0 && f.x0 < x1 && f.y > y0 && f.y - f.size * 0.5 < y1);
        points(p);
        if !readable(p) {
            p.frags.clear();
        }
    }
    if doc.pages.iter().any(|p| letters(p) < 8) {
        // Words laid over a scan by a reading machine aren't seen on the page, but they are its words.
        let under = words_of(pdf, dir, true, stop)?;
        let links = doc.links.len() as u32;
        doc.links.extend(under.links);
        for (p, u) in doc.pages.iter_mut().zip(under.pages) {
            if letters(p) < 8 && letters(&u) > 60 && readable(&u) {
                p.frags = u.frags;
                p.frags.iter_mut().filter(|f| f.link > 0).for_each(|f| f.link += links);
            }
        }
    }

    // What is drawn on each page.
    let total = info.pages;
    let runs: Vec<std::ops::Range<usize>> = (0..total).step_by(12).map(|a| a..(a + 12).min(total)).collect();
    let small = ["-r".to_string(), SMALL.to_string(), "-gray".into()];
    let found = each(&runs, |r| {
        let mut out = Vec::new();
        draw(pdf, dir, r.clone(), &small, stop, |n, img| {
            if let Some(p) = doc.pages.get(n) {
                out.push((n, drawn(p, &img, false)));
            }
        })?;
        Res::Ok(out)
    }, |n| say(&format!("Looking at page {} of {total}", (n * 12).min(total))));
    let mut blank = vec![true; total];
    for r in found {
        for (n, d) in r? {
            blank[n] = !d.ink;
            let p = &mut doc.pages[n];
            (p.pics, p.above) = (d.pics, d.above);
            p.frags.extend(d.points);
        }
    }

    // Pages without words: scans, and pages that are only a picture.
    let scans: Vec<usize> = (0..total).filter(|&i| !blank[i] && letters(&doc.pages[i]) < 8).collect();
    let mut read: Vec<usize> = Vec::new();
    if !scans.is_empty() && localai::ocr_ready() {
        let langs = languages();
        let many = scans.len();
        say(&format!("Reading {many} scanned page{}", if many == 1 { "" } else { "s" }));
        let texts = each(&scans, |&i| read_scan(pdf, dir, i, &langs, stop), |n| say(&format!("Reading scanned page {n} of {many}")));
        for (&i, t) in scans.iter().zip(texts) {
            let t = t?;
            // Fewer are stray letters in a photo; what is on the front is the cover.
            if t.iter().filter(|f| f.text.chars().filter(|c| c.is_alphabetic()).count() >= 3).count() >= if i == 0 { 80 } else { 12 } {
                doc.pages[i].frags = t;
                read.push(i);
            }
        }
        same_sizes(&mut doc.pages, &read);
        let found = each(&read, |&i| {
            let mut out = None;
            draw(pdf, dir, i..i + 1, &small, stop, |_, img| out = Some(drawn(&doc.pages[i], &img, true)))?;
            Res::Ok(out)
        }, |_| {});
        for (&i, d) in read.iter().zip(found) {
            doc.pages[i].pics = d?.map(|d| d.pics).unwrap_or_default();
        }
    }
    for p in &mut doc.pages {
        mirror(p);
        if p.mirrored {
            let w = p.w;
            p.pics.iter_mut().for_each(|q| (q.x0, q.x1) = (w - q.x1, w - q.x0));
        }
    }
    let mut unread = 0;
    for i in 0..total {
        let p = &doc.pages[i];
        let wordless = !blank[i] && letters(p) < 8;
        // A blank page with no words has nothing to show.
        let whole = p.w > 0.0 && (wordless || !read.contains(&i) && pictured(p));
        // Once tesseract has looked, a page without words is a picture.
        unread += (wordless && i > 0 && !localai::ocr_ready()) as usize;
        doc.pages[i].whole = whole;
    }
    let front = (0..total.min(5)).find(|&i| !blank[i]).ok_or("This PDF has only empty pages.")?;
    let on_front = doc.pages[front].whole;

    say("Putting the text together");
    let mut f = flow::flow(&doc, on_front.then_some(front));
    if f.sections.is_empty() {
        // One page, and that is a picture.
        f = flow::flow(&doc, None);
    }
    if stop.load(Ordering::Relaxed) {
        return Err(STOPPED.into());
    }
    for q in &mut f.pics {
        let p = &doc.pages[q.page];
        if p.mirrored {
            (q.x0, q.x1) = (p.w - q.x1, p.w - q.x0);
        }
    }
    let many = f.pics.len();
    let cut = each(&f.pics, |q| cut_out(pdf, dir, q, stop), |n| say(&format!("Keeping picture {n} of {many}")));
    let mut names: Vec<Option<String>> = Vec::new();
    let mut pics: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, c) in cut.into_iter().enumerate() {
        names.push(c?.map(|(end, b)| {
            let n = format!("pic{:03}.{end}", i + 1);
            pics.push((n.clone(), b));
            n
        }));
    }
    if pics.iter().map(|p| p.1.len()).sum::<usize>() > 3 << 30 {
        return Err("The pictures in this PDF are too large for one book.".into());
    }
    for s in &mut f.sections {
        if s.contains('\u{1}') {
            *s = s.split('\u{1}').enumerate().map(|(i, t)| if i % 2 == 0 { t } else { t.parse().ok().and_then(|n: usize| names.get(n)?.as_deref()).unwrap_or("") }).collect();
            // One that couldn't be drawn is left out rather than shown broken.
            while let Some(a) = s.find("<img src=\"\"") {
                let e = s[a..].find("/>").map_or(s.len(), |e| a + e + 2);
                s.replace_range(a..e, "");
            }
        }
    }
    let cover = cover(pdf, dir, front, stop)?;
    let name = title(&info.title, pdf);
    let lang = language(&f.sections);
    let book = Book { file: to.into(), pages: total, chapters: f.toc.len(), pictures: pics.len(), read: read.len(), unread };
    let id = uuid(&name, &f.sections);
    let files = epub(Parts { title: &name, author: author(&info.author), lang, rtl: matches!(lang, "he" | "ar"), cover, cover_page: on_front, sections: f.sections, steps: f.indented, toc: f.toc, pics, id, now: util::now_unix() });
    if stop.load(Ordering::Relaxed) {
        return Err(STOPPED.into());
    }
    util::write_atomic(to, &zip(&files, false), 0o644).map_err(|e| format!("The book couldn't be saved ({e})."))?;
    Ok(book)
}

// ---------------------------------------------------------------- in a chat

/// Goes with a message that asks for one.
pub const HOW: &str = "\n\nTo turn a PDF into an EPUB, call make_book; never write the book yourself or save it with save_file. It keeps the PDF's cover, words and pictures, and the PDF stays as it is. Once it's made, answer in a sentence or two.";

fn has_pdf(ctx: &Chat) -> bool {
    ctx.msgs.iter().flat_map(|m| &m.attachments).any(|a| is_pdf(Path::new(&a.path)))
}

/// Does the newest message ask for a book out of a PDF?
pub fn wanted(chat: &Chat) -> bool {
    let Some(last) = chat.msgs.iter().rev().find(|m| m.user) else { return false };
    let t = last.text.to_lowercase();
    ["epub", "ebook", "e-book", "e-reader", "ereader", "kindle", "kobo", "into a book", "as a book"].iter().any(|w| t.contains(w)) && (t.contains("pdf") || has_pdf(chat)) && needs(Path::new("")).is_none()
}

/// The tool costs a model attention, so it is there only where there is a use for it.
pub fn offered(ctx: &Ctx) -> bool {
    (has_pdf(ctx.chat) || wanted(ctx.chat) || ctx.project.is_some_and(|p| localai::project_files(ctx.home, &p.id).iter().any(|p| is_pdf(p)))) && needs(Path::new("")).is_none()
}

/// "make_book": the PDFs of this chat, or one in a shared folder.
pub fn book_tool(ctx: &Ctx, asked: &str, say: &mut dyn FnMut(&str)) -> Outcome {
    let no = |why: &str, words: &str| Outcome { result: json!({ "error": why }), words: words.into(), file: None };
    let name_of = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // Newest first, each once.
    let mut here: Vec<PathBuf> = Vec::new();
    for a in ctx.chat.msgs.iter().rev().flat_map(|m| &m.attachments) {
        let p = PathBuf::from(&a.path);
        if is_pdf(&p) && !here.contains(&p) {
            here.push(p);
        }
    }
    if let Some(pr) = ctx.project {
        here.extend(localai::project_files(ctx.home, &pr.id).into_iter().filter(|p| is_pdf(p)));
    }
    let want = asked.rsplit('/').next().unwrap_or("").trim().to_lowercase();
    let made: Vec<String> = ctx.trail.borrow().made.iter().map(|m| name_of(&m.0).to_lowercase()).chain(ctx.chat.msgs.iter().flat_map(|m| &m.files).map(|f| name_of(Path::new(f)).to_lowercase())).collect();
    let done = |p: &Path| made.iter().any(|m| m.strip_suffix(".epub") == Some(&p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()));
    let pick = if want.is_empty() { here.iter().find(|p| !done(p)).or(here.first()) } else { here.iter().find(|p| name_of(p).to_lowercase() == want).or_else(|| here.iter().find(|p| name_of(p).to_lowercase().contains(want.trim_end_matches(".pdf")))) };
    let pdf = match pick {
        Some(p) => p.clone(),
        None if asked.contains('/') || here.is_empty() && !want.is_empty() => {
            // One in a folder they share, held to the same rules as reading it.
            if !ctx.prefs.tool_on("files") {
                return no("Reading the person's folders is switched off. They can add the PDF to this chat with the + button.", "Couldn't open the PDF");
            }
            let ai = crate::ai::Settings::for_user(ctx.home);
            let g = crate::ai::Guard::new(&ai, ctx.home);
            let found = if ai.files { g.existing(asked, ctx.home).ok() } else { None };
            // A name that was guessed: the person hears "I can't find it"
            // while it is right there.
            let like: Vec<PathBuf> = if ai.files && found.is_none() { crate::localai_actions::meant_by(ctx.home, &g, Path::new(asked), false).into_iter().filter(|p| is_pdf(p)).collect() } else { Vec::new() };
            match found.filter(|p| is_pdf(p)).or_else(|| crate::localai_actions::same_but_written_otherwise(&like, Path::new(asked))) {
                Some(p) => p,
                None if !like.is_empty() => return no(&format!("There is no PDF at that place, but these have a name like it: {}. Call make_book again with the full path of the one the person means.", like.iter().take(8).map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")), "Looked for the PDF"),
                None => return no("There is no PDF at that place in the folders the person shares. They can add it to this chat with the + button.", "Couldn't find the PDF"),
            }
        }
        None if here.is_empty() => return no("There is no PDF in this chat. Ask the person to add it with the + button, or, for one in a shared folder, find it with search_files and give its full path.", "No PDF here yet"),
        None => return no(&format!("No PDF by that name. In this chat: {}.", here.iter().map(|p| name_of(p)).collect::<Vec<_>>().join(", ")), "Couldn't find the PDF"),
    };
    let name = name_of(&pdf);
    let dir = localai::outputs_dir(ctx.home, ctx.chat_id);
    if let Err(e) = fs::create_dir_all(&dir) {
        return no(&e.to_string(), "Couldn't make the book");
    }
    let to = tools::unique(&dir.join(tools::safe_name(&format!("{}.epub", pdf.file_stem().unwrap_or_default().to_string_lossy()))));
    match make(&pdf, &to, ctx.stop, say) {
        Ok(b) => {
            ctx.trail.borrow_mut().made.push((to.clone(), 1));
            let left: Vec<String> = here.iter().filter(|p| **p != pdf && !done(p)).map(|p| name_of(p)).collect();
            let mut v = json!({ "saved": true, "file": name_of(&to), "about": b.words(), "note": "The person sees the book under your answer with Open and Download buttons. Say in a sentence or two what it is, with what `about` says." });
            if !left.is_empty() {
                v["other_pdfs_here"] = json!(left);
                v["next"] = json!("If the person asked for all of them, call make_book again for the next one.");
            }
            Outcome { result: v, words: format!("Made a book of {name}"), file: Some(to.display().to_string()) }
        }
        Err(e) if e == STOPPED => no("The person stopped this.", "Stopped"),
        Err(e) => no(&e, &format!("Couldn't make a book of {name}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small PDF, each page a list of (x, y from the bottom, size, words).
    fn pdf(pages: &[Vec<(f32, f32, f32, String)>]) -> Vec<u8> {
        let mut obj: Vec<String> = vec!["<< /Type /Catalog /Pages 2 0 R >>".into(), String::new(), "<< /Type /Font /Subtype /Type1 /BaseFont /Times-Roman >>".into(), "<< /Title (The Glass Orchard) /Author (Mara Ellison) >>".into()];
        let mut kids = String::new();
        for p in pages {
            let draw: String = p.iter().map(|(x, y, s, t)| format!("BT /F1 {s} Tf {x} {y} Td ({}) Tj ET\n", t.replace('(', "\\(").replace(')', "\\)"))).collect();
            obj.push(format!("<< /Length {} >>\nstream\n{draw}endstream", draw.len()));
            obj.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 600] /Contents {} 0 R /Resources << /Font << /F1 3 0 R >> >> >>", obj.len()));
            kids.push_str(&format!("{} 0 R ", obj.len()));
        }
        obj[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {} >>", pages.len());
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut at = Vec::new();
        for (i, o) in obj.iter().enumerate() {
            at.push(out.len());
            out.extend(format!("{} 0 obj\n{o}\nendobj\n", i + 1).bytes());
        }
        let x = out.len();
        out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", obj.len() + 1).bytes());
        at.iter().for_each(|a| out.extend(format!("{a:010} 00000 n \n").bytes()));
        out.extend(format!("trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{x}\n%%EOF\n", obj.len() + 1).bytes());
        out
    }

    fn story() -> Vec<u8> {
        let page = |n: usize| {
            let mut v = vec![(60.0, 520.0, 20.0, format!("Chapter {n}"))];
            v.extend((0..20).map(|i| (60.0, 480.0 - i as f32 * 14.0, 11.0, format!("Line {i} of part {n} tells what the wind did to the old trees"))));
            v
        };
        pdf(&[vec![(80.0, 400.0, 30.0, "The Glass Orchard".into())], page(1), page(2), page(3)])
    }

    fn folder(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-book-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// The parts of a stored zip: their names, in order, and what is in them.
    fn parts(b: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut out = Vec::new();
        let mut at = 0;
        while b[at..].starts_with(b"PK\x03\x04") {
            let n = |k: usize, l: usize| (0..l).fold(0usize, |v, i| v | (b[at + k + i] as usize) << (8 * i));
            assert_eq!(n(8, 2), 0, "stored as it is");
            let (name, extra, size) = (n(26, 2), n(28, 2), n(18, 4));
            let from = at + 30 + name + extra;
            out.push((String::from_utf8_lossy(&b[at + 30..at + 30 + name]).into_owned(), b[from..from + size].to_vec()));
            at = from + size;
        }
        out
    }

    #[test]
    fn a_pdf_becomes_a_book_with_its_own_cover_and_stays_as_it_is() {
        if needs(Path::new("")).is_some() {
            return;
        }
        let d = folder("make");
        // A name that would mean something to a shell or as an option.
        let (from, to) = (d.join("-r 5;$(x) & 'q'.pdf"), d.join("book.epub"));
        fs::write(&from, story()).unwrap();
        let mut said = Vec::new();
        let b = make(&from, &to, &AtomicBool::new(false), &mut |s| said.push(s.to_string())).unwrap();
        assert_eq!(fs::read(&from).unwrap(), story());
        assert_eq!((b.pages, b.chapters, b.read, b.unread), (4, 4, 0, 0), "{b:?}");
        assert!(!said.is_empty());
        let p = parts(&fs::read(&to).unwrap());
        assert_eq!((p[0].0.as_str(), p[0].1.as_slice()), ("mimetype", b"application/epub+zip".as_slice()));
        let get = |n: &str| p.iter().find(|x| x.0 == n).map(|x| x.1.clone()).unwrap_or_else(|| panic!("no {n}"));
        let text = |n: &str| String::from_utf8(get(n)).unwrap();
        let opf = text("OEBPS/content.opf");
        assert!(opf.contains("<dc:title>The Glass Orchard</dc:title>") && opf.contains("<dc:creator>Mara Ellison</dc:creator>"), "{opf}");
        assert!(opf.contains("properties=\"cover-image\"") && opf.contains("<meta name=\"cover\" content=\"cover-image\"/>"), "{opf}");
        assert!(get("OEBPS/cover.jpg").starts_with(&[0xff, 0xd8]));
        let nav = text("OEBPS/nav.xhtml");
        assert!(nav.contains("Chapter 1") && nav.contains("Chapter 3"), "{nav}");
        let all: String = p.iter().filter(|x| x.0.contains("/part")).map(|x| String::from_utf8_lossy(&x.1).into_owned()).collect();
        assert!(all.contains("Line 0 of part 1") && all.contains("Line 19 of part 3"), "{all}");
        // Nothing half done is left beside it.
        assert_eq!(fs::read_dir(&d).unwrap().count(), 2);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn what_is_no_pdf_or_was_stopped_leaves_no_book() {
        if needs(Path::new("")).is_some() {
            return;
        }
        let d = folder("bad");
        let to = d.join("book.epub");
        let good = story();
        for (n, bytes) in [("empty.pdf", Vec::new()), ("text.pdf", b"hello".to_vec()), ("junk.pdf", [b"%PDF-1.4\n".as_slice(), &[7u8; 3000]].concat()), ("half.pdf", good[..300].to_vec())] {
            fs::write(d.join(n), bytes).unwrap();
            let e = make(&d.join(n), &to, &AtomicBool::new(false), &mut |_| {}).unwrap_err();
            assert!(e.ends_with('.') && !to.exists(), "{n}: {e}");
        }
        fs::write(d.join("good.pdf"), good).unwrap();
        assert_eq!(make(&d.join("good.pdf"), &to, &AtomicBool::new(true), &mut |_| {}).unwrap_err(), STOPPED);
        assert!(!to.exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_tool_takes_the_pdf_of_the_chat_and_names_only_the_file() {
        if needs(Path::new("")).is_some() {
            return;
        }
        let home = folder("tool");
        let pdf = home.join("Orchard.pdf");
        fs::write(&pdf, story()).unwrap();
        let mut m = localai::Msg::ask("Make an epub of this");
        m.attachments.push(localai::Attachment { path: pdf.display().to_string(), name: "Orchard.pdf".into(), ..Default::default() });
        let chat = Chat { msgs: vec![m], ..Default::default() };
        let (stop, prefs, cache) = (AtomicBool::new(false), localai::Prefs::default(), localai::ExtractionCache::default());
        let ctx = |chat| Ctx { home: &home, chat_id: "c", chat, stop: &stop, prefs: &prefs, project: None, private: false, trail: Default::default(), cache: &cache };
        assert!(wanted(&chat) && offered(&ctx(&chat)));
        let c = ctx(&chat);
        let o = book_tool(&c, "", &mut |_| {});
        assert_eq!(o.result["file"], "Orchard.epub", "{}", o.result);
        assert!(o.file.as_ref().is_some_and(|f| Path::new(f).is_file()));
        // What the PDF says never reaches the model from here.
        assert!(!o.result.to_string().contains("wind"));
        assert!(book_tool(&c, "Other.pdf", &mut |_| {}).result["error"].as_str().unwrap().contains("Orchard.pdf"));
        // A folder that isn't shared stays shut.
        assert!(book_tool(&c, &pdf.with_file_name("no.pdf").display().to_string(), &mut |_| {}).file.is_none());
        let none = Chat { msgs: vec![localai::Msg::ask("What is an e-book?")], ..Default::default() };
        assert!(!wanted(&none) && !offered(&ctx(&none)));
        let ask = Chat { msgs: vec![localai::Msg::ask("Turn the PDF in my Books folder into an e-book")], ..Default::default() };
        assert!(wanted(&ask) && book_tool(&ctx(&ask), "", &mut |_| {}).result["error"].is_string());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn popplers_words_are_read_with_their_places_links_and_contents() {
        let mut d = Doc::default();
        read_xml("<page number=\"1\" position=\"absolute\" top=\"0\" left=\"0\" height=\"1800\" width=\"1200\">\n<fontspec id=\"0\" size=\"30\" family=\"AAAAAA+Georgia\" color=\"#000000\"/>\n<text top=\"300\" left=\"150\" width=\"600\" height=\"33\" font=\"0\">Tom &amp; <i>Ann</i> <a href=\"https://a.example/x y\">here</a></text>\n<text top=\"340\" left=\"150\" width=\"60\" height=\"33\" font=\"0\"><a href=\"x.html#7\">p. 7</a></text>\n</page>\n<outline>\n<item page=\"3\">Beginnings</item>\n<outline>\n<item page=\"4\">More</item>\n</outline>\n</outline>", &mut d);
        let f = &d.pages[0].frags;
        assert_eq!((d.pages[0].w, d.pages[0].h), (400.0, 600.0));
        assert_eq!(f.iter().map(|f| f.text.as_str()).collect::<String>(), "Tom & Ann herep. 7");
        assert!(f[0].size == 10.0 && f[0].x0 == 50.0 && f.iter().any(|f| f.text == "Ann" && f.style == ITALIC));
        assert!(matches!(&d.links[0], Link::Web(u) if u == "https://a.example/x%20y") && matches!(d.links[1], Link::Page(6)));
        assert_eq!(d.outline.iter().map(|e| (e.title.as_str(), e.depth, e.page)).collect::<Vec<_>>(), [("Beginnings", 0, 2), ("More", 1, 3)]);
    }

    #[test]
    fn web_addresses_hold_only_what_they_may() {
        assert_eq!(address("https://a.b/\u{e9} \"x\"?q=1#p#q"), "https://a.b/%C3%A9%20%22x%22?q=1#p%23q");
        assert_eq!(address("https://a.b/100%/%20"), "https://a.b/100%25/%20");
    }

    #[test]
    fn a_line_of_a_scan_has_one_height_whatever_its_letters() {
        let row = |l: u32, x: u32, y: u32, w: u32, h: u32, t: &str| format!("5\t1\t1\t1\t{l}\t1\t{x}\t{y}\t{w}\t{h}\t96\t{t}\n");
        let line = |l: u32| format!("4\t1\t1\t1\t{l}\t0\t0\t0\t0\t0\t-1\t\n");
        let t = format!("level\n{}{}{}{}{}{}{}{}", line(1), row(1, 100, 100, 90, 25, "Hold"), row(1, 200, 107, 60, 18, "|"), row(1, 200, 100, 90, 32, "fast"), row(1, 300, 107, 60, 18, "now"), line(2), row(2, 100, 150, 90, 25, "Then"), row(2, 200, 150, 60, 32, "jump"));
        let f = read_tsv(&t, 250.0);
        assert_eq!(f.iter().map(|f| f.text.as_str()).collect::<String>(), "Hold fast nowThen jump");
        assert!(f.iter().all(|x| (x.size - f[0].size).abs() < 0.01) && (f[0].y - 125.0 * 72.0 / 250.0).abs() < 1.0, "{f:?}");
    }

    #[test]
    fn signs_of_special_fonts_are_points_and_arabic_reads_from_its_start() {
        let at = |x: f32, text: &str| Frag { x0: x, x1: x + 5.0 * text.chars().count() as f32, y: 100.0, size: 10.0, text: text.into(), ..Default::default() };
        let mut p = Page { w: 400.0, h: 600.0, frags: vec![at(50.0, "\u{f0a7}"), at(70.0, "First")], shown: [0.0, 0.0, 400.0, 600.0], ..Default::default() };
        points(&mut p);
        assert_eq!(p.frags[0].text, "\u{2022} ");
        // As it looks from the left: "12 ملس".
        let mut p = Page { w: 400.0, frags: vec![at(300.0, "ملس 12")], shown: [0.0, 0.0, 400.0, 600.0], ..p };
        mirror(&mut p);
        assert_eq!(p.frags[0].text, "12 سلم");
        assert!(p.mirrored && p.frags[0].x0 == 70.0);
    }
}
