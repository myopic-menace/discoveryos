//! Word documents and PDFs made by Local AI itself (build 5.137), with no
//! office app needed: what the model wrote (Markdown, or a simple page) is
//! read into headings, paragraphs, lists and tables, and written out as a
//! .docx with real styles, so its headings, lists and tables can be changed
//! in Word or LibreOffice like in any other document. The same pieces make
//! the tidy page a PDF is printed from.

use std::path::Path;

/// A stretch of text that looks one way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub under: bool,
    pub strike: bool,
    pub code: bool,
    pub link: String,
}

pub type Line = Vec<Run>;

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Heading(u8, Line),
    Para(Line),
    Centered(Line),
    /// One entry of a list: how deep, its number (or None for a dot).
    Item(u8, Option<u32>, Line),
    /// Rows of cells; the first row is the heading row.
    Table(Vec<Vec<Line>>),
    Quote(Line),
    Code(String),
    /// A picture's name, and what it shows.
    Picture(String, String),
    Rule,
    PageBreak,
}

pub fn plain(l: &[Run]) -> String {
    l.iter().map(|r| r.text.as_str()).collect::<String>().trim().to_string()
}

/// Read what the model wrote, whichever way it wrote it.
pub fn read(text: &str) -> Vec<Block> {
    let low = text.to_ascii_lowercase();
    if ["<p>", "<p ", "<h1", "<h2", "<table", "<ul", "<ol", "<html", "<body", "<div"].iter().any(|t| low.contains(t)) {
        from_html(text)
    } else {
        from_markdown(&crate::localai_math::plain(text))
    }
}

// ---------------------------------------------------------------- Markdown

/// **bold**, *italic*, `code`, ~~struck~~ and [links](address).
pub fn inline(s: &str) -> Line {
    fn walk(s: &str, st: &Run, out: &mut Line) {
        let mut buf = String::new();
        let flush = |buf: &mut String, out: &mut Line| {
            if !buf.is_empty() {
                out.push(Run { text: std::mem::take(buf), ..st.clone() });
            }
        };
        let mut i = 0;
        while i < s.len() {
            let r = &s[i..];
            if let Some(c) = r.strip_prefix('\\').and_then(|t| t.chars().next()).filter(|c| c.is_ascii_punctuation()) {
                buf.push(c);
                i += 2;
                continue;
            }
            if let Some(t) = r.strip_prefix('`') {
                if let Some(e) = t.find('`').filter(|e| *e > 0) {
                    flush(&mut buf, out);
                    out.push(Run { text: t[..e].into(), code: true, ..st.clone() });
                    i += e + 2;
                    continue;
                }
            }
            let mut hit = false;
            for mark in ["***", "**", "__", "~~", "*", "_"] {
                let Some(t) = r.strip_prefix(mark) else { continue };
                // "2 * 3", snake_case and a lone star are just letters.
                let word_before = s[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric());
                if t.starts_with(char::is_whitespace) || (mark.starts_with('_') && word_before) {
                    break;
                }
                let mut from = 0;
                let end = loop {
                    let Some(e) = t[from..].find(mark).map(|e| e + from) else { break None };
                    let after = t[e + mark.len()..].chars().next();
                    let single = mark.len() == 1;
                    if e > 0 && !t[..e].ends_with(char::is_whitespace) && !(single && after.is_some_and(|c| mark.starts_with(c))) && !(mark.starts_with('_') && after.is_some_and(|c| c.is_alphanumeric())) {
                        break Some(e);
                    }
                    from = e + mark.len() + if single && after.is_some_and(|c| mark.starts_with(c)) { 1 } else { 0 };
                    if from >= t.len() {
                        break None;
                    }
                };
                if let Some(e) = end {
                    flush(&mut buf, out);
                    let mut n = st.clone();
                    match mark {
                        "***" => (n.bold, n.italic) = (true, true),
                        "**" | "__" => n.bold = true,
                        "~~" => n.strike = true,
                        _ => n.italic = true,
                    }
                    walk(&t[..e], &n, out);
                    i += e + 2 * mark.len();
                    hit = true;
                }
                break;
            }
            if hit {
                continue;
            }
            if r.starts_with('[') {
                if let Some((a, b)) = r.find("](").and_then(|m| r[m + 2..].find(')').map(|e| (m, m + 2 + e))) {
                    if !r[1..a].contains('\n') {
                        flush(&mut buf, out);
                        let n = Run { link: r[a + 2..b].split_whitespace().next().unwrap_or("").to_string(), ..st.clone() };
                        walk(&r[1..a], &n, out);
                        i += b + 1;
                        continue;
                    }
                }
            }
            // Only its start: making the whole rest small for each letter took
            // minutes on a very long line (5.161).
            if r.as_bytes().get(..3).is_some_and(|b| b.eq_ignore_ascii_case(b"<br")) {
                if let Some(e) = r.find('>') {
                    buf.push('\n');
                    i += e + 1;
                    continue;
                }
            }
            let c = r.chars().next().unwrap_or(' ');
            buf.push(c);
            i += c.len_utf8();
        }
        flush(&mut buf, out);
    }
    let mut out = Vec::new();
    walk(s, &Run::default(), &mut out);
    out
}

/// The cells of a "| a | b |" row.
pub fn cells(row: &str) -> Vec<String> {
    let r = row.trim();
    let r = r.strip_prefix('|').unwrap_or(r);
    let r = r.strip_suffix('|').unwrap_or(r);
    let mut out = vec![String::new()];
    let mut esc = false;
    for c in r.chars() {
        match c {
            '\\' if !esc => esc = true,
            '|' if !esc => out.push(String::new()),
            _ => {
                let last = out.last_mut().expect("a cell");
                if esc && c != '|' {
                    last.push('\\');
                }
                last.push(c);
                esc = false;
            }
        }
    }
    out.into_iter().map(|c| c.trim().to_string()).collect()
}

/// A heading and a row with bars all around, and no line of dashes between:
/// small models leave it out, and the table came out as one line of text.
pub fn bare_table(t: &str, next: &str) -> bool {
    let bars = |l: &str| { let l = l.trim(); (l.len() > 4 && l.starts_with('|') && l.ends_with('|')).then(|| cells(l).len()) };
    bars(t).is_some_and(|n| n > 1 && bars(next) == Some(n))
}

pub fn is_divider(row: &str) -> bool {
    let t = row.trim();
    t.contains('-') && t.contains('|') && t.chars().all(|c| "|-: ".contains(c))
}

/// "- x", "* x", "1. x": how far in, its number, the words.
pub fn item(line: &str) -> Option<(usize, Option<u32>, &str)> {
    let t = line.trim_start();
    let pad = line.len() - t.len() + 3 * line[..line.len() - t.len()].matches('\t').count();
    for m in ["- ", "* ", "+ ", "\u{2022} "] {
        if let Some(r) = t.strip_prefix(m) {
            return Some((pad, None, r.trim()));
        }
    }
    let d = t.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&d) {
        if let Some(r) = t[d..].strip_prefix(". ").or(t[d..].strip_prefix(") ")) {
            return Some((pad, t[..d].parse().ok(), r.trim()));
        }
    }
    None
}

pub fn picture_line(t: &str) -> Option<(String, String)> {
    let r = t.trim().strip_prefix("![")?;
    let m = r.find("](")?;
    let e = r[m + 2..].find(')')? + m + 2;
    r[e + 1..].trim().is_empty().then(|| (r[m + 2..e].trim().to_string(), r[..m].trim().to_string()))
}

fn from_markdown(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<Block> = Vec::new();
    let mut para = String::new();
    let flush = |para: &mut String, out: &mut Vec<Block>| {
        if !para.trim().is_empty() {
            out.push(Block::Para(inline(para.trim())));
        }
        para.clear();
    };
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let t = l.trim();
        i += 1;
        if t.starts_with("```") {
            flush(&mut para, &mut out);
            let from = i;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                i += 1;
            }
            out.push(Block::Code(lines[from..i].join("\n")));
            i += 1;
            continue;
        }
        if t.is_empty() {
            flush(&mut para, &mut out);
            continue;
        }
        let hashes = t.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            flush(&mut para, &mut out);
            out.push(Block::Heading(hashes as u8, inline(t[hashes..].trim().trim_end_matches('#').trim())));
            continue;
        }
        if t.len() >= 3 && (t.bytes().all(|b| b == b'-') || t.bytes().all(|b| b == b'*') || t.bytes().all(|b| b == b'_')) {
            flush(&mut para, &mut out);
            out.push(Block::Rule);
            continue;
        }
        if matches!(t.to_ascii_lowercase().as_str(), "\\pagebreak" | "\\newpage" | "<!-- pagebreak -->" | "[page break]") {
            flush(&mut para, &mut out);
            out.push(Block::PageBreak);
            continue;
        }
        if let Some((name, alt)) = picture_line(t) {
            flush(&mut para, &mut out);
            out.push(Block::Picture(name, alt));
            continue;
        }
        if t.contains('|') && i < lines.len() && (is_divider(lines[i]) || bare_table(t, lines[i])) {
            flush(&mut para, &mut out);
            let mut rows = vec![cells(t)];
            i += usize::from(is_divider(lines[i]));
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(cells(lines[i]));
                i += 1;
            }
            out.push(table(rows.into_iter().map(|r| r.iter().map(|c| inline(c)).collect()).collect()));
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            flush(&mut para, &mut out);
            let mut q = q.trim().to_string();
            while i < lines.len() && lines[i].trim().starts_with('>') {
                q.push(' ');
                q.push_str(lines[i].trim().trim_start_matches('>').trim());
                i += 1;
            }
            out.push(Block::Quote(inline(q.trim())));
            continue;
        }
        if let Some((pad, n, words)) = item(l) {
            flush(&mut para, &mut out);
            let words = words.strip_prefix("[ ] ").map(|w| format!("\u{2610} {w}")).or(words.strip_prefix("[x] ").map(|w| format!("\u{2611} {w}"))).unwrap_or(words.to_string());
            out.push(Block::Item((pad / 2).min(3) as u8, n, inline(&words)));
            continue;
        }
        // A line that carries on the list entry above it.
        if l.starts_with("  ") && para.is_empty() {
            if let Some(Block::Item(_, _, last)) = out.last_mut() {
                last.push(Run { text: " ".into(), ..Default::default() });
                last.extend(inline(t));
                continue;
            }
        }
        if !para.is_empty() {
            para.push(' ');
        }
        para.push_str(t);
        // Two spaces at the end: a new line in the same paragraph.
        if l.ends_with("  ") {
            para.push_str("<br>");
        }
    }
    flush(&mut para, &mut out);
    out
}

/// Every row as long as the longest, and never none.
fn table(mut rows: Vec<Vec<Line>>) -> Block {
    rows.retain(|r| !r.is_empty());
    let n = rows.iter().map(Vec::len).max().unwrap_or(1).min(20);
    for r in &mut rows {
        r.resize(n, Vec::new());
    }
    Block::Table(rows)
}

// ---------------------------------------------------------------- a simple page

fn from_html(text: &str) -> Vec<Block> {
    #[derive(Default)]
    struct S {
        out: Vec<Block>,
        line: Line,
        look: Run,
        heading: u8,
        lists: Vec<Option<u32>>,
        in_item: bool,
        quote: bool,
        centered: bool,
        rows: Option<Vec<Vec<Line>>>,
        cell: Option<Line>,
        pre: Option<String>,
    }
    impl S {
        fn words(&mut self, t: &str) {
            if let Some(p) = &mut self.pre {
                p.push_str(t);
                return;
            }
            let into = self.cell.as_mut().unwrap_or(&mut self.line);
            let mut one = String::new();
            let mut gap = into.last().is_none_or(|r| r.text.ends_with([' ', '\n']));
            for c in t.chars() {
                if c.is_whitespace() && c != '\u{a0}' {
                    if !gap {
                        one.push(' ');
                    }
                    gap = true;
                } else {
                    one.push(c);
                    gap = false;
                }
            }
            if !one.is_empty() {
                into.push(Run { text: one, ..self.look.clone() });
            }
        }
        fn end(&mut self) {
            if self.cell.is_some() {
                return;
            }
            let mut l = std::mem::take(&mut self.line);
            if let Some(r) = l.last_mut() {
                r.text = r.text.trim_end().into();
            }
            if plain(&l).is_empty() {
                return;
            }
            self.out.push(if self.heading > 0 {
                Block::Heading(self.heading, l)
            } else if self.in_item {
                let depth = self.lists.len().saturating_sub(1).min(3) as u8;
                let n = self.lists.last_mut().and_then(|n| n.as_mut()).map(|n| {
                    *n += 1;
                    *n
                });
                self.in_item = false;
                Block::Item(depth, n, l)
            } else if self.quote {
                Block::Quote(l)
            } else if self.centered {
                Block::Centered(l)
            } else {
                Block::Para(l)
            });
        }
    }
    let mut s = S::default();
    let mut rest = text;
    if let Some(i) = text.to_ascii_lowercase().find("<body") {
        rest = &text[i..];
    }
    while !rest.is_empty() {
        let Some(i) = rest.find('<') else {
            s.words(&unescape(rest));
            break;
        };
        if i > 0 {
            s.words(&unescape(&rest[..i]));
        }
        rest = &rest[i..];
        if let Some(c) = rest.strip_prefix("<!--") {
            rest = c.find("-->").map(|e| &c[e + 3..]).unwrap_or("");
            continue;
        }
        let letter = rest[1..].chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '/' || c == '!');
        let Some(e) = rest.find('>').filter(|_| letter) else {
            s.words("<");
            rest = &rest[1..];
            continue;
        };
        let tag = &rest[1..e];
        rest = &rest[e + 1..];
        let close = tag.starts_with('/');
        let name: String = tag.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
        let attr = |k: &str| {
            let low = tag.to_ascii_lowercase();
            let at = low.find(&format!("{k}="))? + k.len() + 1;
            let v = &tag[at..];
            let q = v.chars().next()?;
            Some(if q == '"' || q == '\'' { v[1..].split(q).next().unwrap_or("").to_string() } else { v.split_whitespace().next().unwrap_or("").to_string() })
        };
        let style = attr("style").unwrap_or_default().to_ascii_lowercase().replace(' ', "");
        match name.as_str() {
            "script" | "style" | "head" | "title" | "svg" if !close => {
                // What's inside isn't words.
                let end = format!("</{name}");
                rest = rest.to_ascii_lowercase().find(&end).map(|i| &rest[i..]).and_then(|r| r.find('>').map(|i| &r[i + 1..])).unwrap_or("");
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                s.end();
                s.heading = if close { 0 } else { name.as_bytes()[1] - b'0' };
            }
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" => {
                if !(s.in_item && plain(&s.line).is_empty()) {
                    s.end();
                }
                if !close && style.contains("page-break-before:always") {
                    s.out.push(Block::PageBreak);
                }
                s.centered = !close && (style.contains("text-align:center") || attr("align").as_deref() == Some("center"));
                if close && style.is_empty() && s.cell.is_some() {
                    s.words(" ");
                }
            }
            "center" => {
                s.end();
                s.centered = !close;
            }
            "blockquote" => {
                s.end();
                s.quote = !close;
            }
            "ul" | "ol" => {
                s.end();
                if close {
                    s.lists.pop();
                } else {
                    s.lists.push((name == "ol").then_some(0));
                }
                s.in_item = false;
            }
            "li" => {
                s.end();
                s.in_item = !close;
            }
            "br" => {
                let r = Run { text: "\n".into(), ..Default::default() };
                match (&mut s.pre, &mut s.cell) {
                    (Some(p), _) => p.push('\n'),
                    (_, Some(c)) => c.push(r),
                    _ => s.line.push(r),
                }
            }
            "hr" => {
                s.end();
                s.out.push(if style.contains("page-break") { Block::PageBreak } else { Block::Rule });
            }
            "b" | "strong" => s.look.bold = !close,
            "i" | "em" => s.look.italic = !close,
            "u" => s.look.under = !close,
            "s" | "del" => s.look.strike = !close,
            "code" => s.look.code = !close,
            "a" => s.look.link = if close { String::new() } else { attr("href").unwrap_or_default() },
            "pre" => {
                if close {
                    if let Some(p) = s.pre.take() {
                        s.out.push(Block::Code(p.trim_matches('\n').into()));
                    }
                } else {
                    s.end();
                    s.pre = Some(String::new());
                }
            }
            "img" => {
                s.end();
                s.out.push(Block::Picture(attr("src").unwrap_or_default(), attr("alt").unwrap_or_default()));
            }
            "table" => {
                if close {
                    if let Some(rows) = s.rows.take().filter(|r| r.iter().any(|r| !r.is_empty())) {
                        s.out.push(table(rows));
                    }
                } else {
                    s.end();
                    s.rows = Some(Vec::new());
                }
            }
            "tr" if !close => {
                if let Some(r) = &mut s.rows {
                    r.push(Vec::new());
                }
            }
            "td" | "th" => {
                if close {
                    if let (Some(c), Some(r)) = (s.cell.take(), s.rows.as_mut().and_then(|r| r.last_mut())) {
                        r.push(c);
                    }
                } else if s.rows.is_some() {
                    s.cell = Some(Vec::new());
                }
            }
            _ => {}
        }
    }
    s.end();
    s.out
}

// ---------------------------------------------------------------- the page a PDF is printed from

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // Not allowed in XML at all.
            c if ((c as u32) < 0x20 && !matches!(c, '\n' | '\t')) || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => o.push(c),
        }
    }
    o
}

/// &amp; &#8217; &mdash; and the like, back to letters.
fn unescape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        o.push_str(&rest[..i]);
        rest = &rest[i..];
        let known = rest[1..].find(';').filter(|e| *e > 0 && *e <= 8).and_then(|e| {
            let n = &rest[1..e + 1];
            let c = match n {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "mdash" => '\u{2014}',
                "ndash" => '\u{2013}',
                "hellip" => '\u{2026}',
                "bull" => '\u{2022}',
                "middot" => '\u{b7}',
                "rsquo" => '\u{2019}',
                "lsquo" => '\u{2018}',
                "rdquo" => '\u{201d}',
                "ldquo" => '\u{201c}',
                "deg" => '\u{b0}',
                "times" => '\u{d7}',
                "copy" => '\u{a9}',
                "euro" => '\u{20ac}',
                "pound" => '\u{a3}',
                "eacute" => '\u{e9}',
                "rarr" => '\u{2192}',
                "check" => '\u{2713}',
                _ => char::from_u32(match n.strip_prefix("#x").or(n.strip_prefix("#X")) {
                    Some(h) => u32::from_str_radix(h, 16).ok()?,
                    None => n.strip_prefix('#')?.parse().ok()?,
                })?,
            };
            Some((c, e + 2))
        });
        match known {
            Some((c, n)) => {
                o.push(c);
                rest = &rest[n..];
            }
            None => {
                o.push('&');
                rest = &rest[1..];
            }
        }
    }
    o + rest
}

const SHEET: &str = "body{font-family:'Noto Sans','Liberation Sans',sans-serif;font-size:11pt;line-height:1.5;color:#1d2430;margin:0}h1{font-size:23pt;line-height:1.2;margin:0 0 14pt;color:#17324d}h2{font-size:15pt;margin:20pt 0 6pt;color:#17324d}h3{font-size:12pt;margin:14pt 0 4pt;color:#17324d}h1,h2,h3,h4{break-after:avoid}p{margin:0 0 8pt}ul,ol{margin:0 0 8pt;padding-left:20pt}li{margin:0 0 3pt}table{border-collapse:collapse;width:100%;margin:6pt 0 12pt;font-size:10pt}th{text-align:left;background:#eaf0f6;color:#17324d}td,th{border-bottom:1px solid #c9d3de;padding:5pt 7pt;vertical-align:top}tr{break-inside:avoid}blockquote{margin:8pt 0;padding:2pt 0 2pt 12pt;border-left:3px solid #7f9dbb;color:#42536a}pre{background:#f3f5f8;padding:8pt;font-size:9pt;white-space:pre-wrap}code{font-family:'Noto Sans Mono','Liberation Mono',monospace}hr{border:0;border-top:1px solid #c9d3de;margin:14pt 0}img{max-width:100%}a{color:#1f5f99}.c{text-align:center}.b{break-before:page}";

pub fn spans(l: &[Run]) -> String {
    let mut o = String::new();
    for r in l {
        let mut t = esc(&r.text).replace('\n', "<br>");
        for (on, tag) in [(r.code, "code"), (r.bold, "b"), (r.italic, "i"), (r.under, "u"), (r.strike, "s")] {
            if on {
                t = format!("<{tag}>{t}</{tag}>");
            }
        }
        if !r.link.is_empty() {
            t = format!("<a href=\"{}\">{t}</a>", esc(&r.link));
        }
        o.push_str(&t);
    }
    o
}

/// A certificate as one is hung on a wall: lying down, a frame, the name
/// large in the middle, lines to sign on at the bottom. As a document it was
/// a headline with a few lines of text at the top of a white page. None for
/// one that is longer, or has lists and tables.
pub fn certificate(title: &str, blocks: &[Block], letter: bool) -> Option<String> {
    let text = |l: &Line| plain(l).trim().to_string();
    let blank = |t: &str| t.contains("__") || t.ends_with("....");
    let (mut top, mut mid, mut sign) = (String::new(), String::new(), Vec::new());
    let (mut named, mut size) = (false, 0);
    for b in blocks {
        match b {
            Block::Heading(1, l) if top.is_empty() => top = format!("<h1>{}</h1>", spans(l)),
            Block::Para(l) | Block::Centered(l) | Block::Heading(_, l) | Block::Quote(l) => {
                let t = text(l);
                if t.is_empty() {
                    continue;
                }
                let bare = t.trim_end_matches([':', ' ']).to_lowercase();
                if blank(&t) || ["signature", "signed", "signed by", "date", "instructor", "teacher", "coach"].contains(&bare.as_str()) {
                    // "Signature: ________   Date: ________"
                    sign.extend(t.replace("....", "__").split("__").map(|x| x.trim_matches(|c: char| "_.:|".contains(c) || c.is_whitespace()).to_string()).filter(|x| x.chars().any(char::is_alphabetic) && x.len() < 60));
                    continue;
                }
                // "Signed by Coach Dan Reyes", or the name under the line.
                let signer = ["signed by", "signature:", "signed:", "signature of"].iter().find(|w| t.to_lowercase().starts_with(**w)).map(|w| t[w.len()..].trim_matches([':', ' ']).to_string());
                if let Some(who) = signer.or_else(|| (!sign.is_empty() && t.chars().count() < 50 && !t.ends_with('.')).then(|| t.clone())).filter(|w| !w.is_empty()) {
                    match sign.iter_mut().find(|s| s.to_lowercase().starts_with("sign")) {
                        Some(s) => *s = who,
                        None => sign.insert(0, who),
                    }
                    continue;
                }
                size += t.len();
                let name = !named && t.len() < 50 && (matches!(b, Block::Heading(..)) && !mid.is_empty() || l.iter().all(|r| r.bold || r.text.trim().is_empty()));
                named |= name;
                mid += &format!("<p{}>{}</p>", if name { " class=\"n\"" } else { "" }, spans(l));
            }
            Block::Rule => {}
            _ => return None,
        }
    }
    if top.is_empty() || mid.is_empty() || size > 700 || sign.len() > 3 {
        return None;
    }
    let (w, h) = if letter { (27.94, 21.59) } else { (29.7, 21.0) };
    let lines: String = sign.iter().map(|s| format!("<div>{}</div>", esc(s))).collect();
    Some(format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title><style>*{{box-sizing:border-box;margin:0}}body{{width:{w}cm;height:{:.2}cm;padding:1cm;font-family:Georgia,'Noto Serif','Liberation Serif','DejaVu Serif',serif;color:#22303d;overflow:hidden}}main{{width:100%;height:100%;border:3px solid #a8853f;outline:1px solid #a8853f;outline-offset:-10px;padding:1.6cm 2.6cm;display:flex;flex-direction:column;align-items:center;justify-content:center;text-align:center;gap:.5cm}}h1{{font-size:38pt;font-weight:400;letter-spacing:.5pt;line-height:1.15;color:#1b3a57;margin-bottom:.4cm}}p{{font-size:15pt;line-height:1.5;max-width:19cm;text-wrap:balance}}p strong,p b{{font-weight:600}}.n,.n strong,.n b{{font-size:32pt;line-height:1.25;font-weight:400;font-style:italic}}.n{{padding:0 1.2cm .15cm;border-bottom:1px solid #a8853f}}footer{{display:flex;gap:3cm;margin-top:1.5cm}}footer div{{width:6.5cm;border-top:1px solid #22303d;padding-top:.15cm;font-size:11pt}}</style></head><body><main>{top}{mid}{}</main></body></html>", esc(title), h - 0.05, if lines.is_empty() { String::new() } else { format!("<footer>{lines}</footer>") }))
}

/// The blocks as a finished page. `picture` finds a picture by its name.
pub fn page(title: &str, blocks: &[Block], picture: &dyn Fn(&str) -> Option<std::path::PathBuf>) -> String {
    let mut o = format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title><style>{SHEET}</style></head><body>", esc(title));
    let mut open: Vec<&str> = Vec::new();
    for b in blocks {
        if let Block::Item(d, n, l) = b {
            let want = if n.is_some() { "ol" } else { "ul" };
            while open.len() > *d as usize + 1 || (open.len() == *d as usize + 1 && open.last() != Some(&want)) {
                o.push_str(&format!("</{}>", open.pop().expect("an open list")));
            }
            while open.len() < *d as usize + 1 {
                o.push_str(&match n {
                    Some(n) if *n > 1 => format!("<ol start=\"{n}\">"),
                    _ => format!("<{want}>"),
                });
                open.push(want);
            }
            o.push_str(&format!("<li>{}</li>", spans(l)));
            continue;
        }
        while let Some(t) = open.pop() {
            o.push_str(&format!("</{t}>"));
        }
        match b {
            Block::Heading(n, l) => o.push_str(&format!("<h{n}>{}</h{n}>", spans(l))),
            Block::Para(l) => o.push_str(&format!("<p>{}</p>", spans(l))),
            Block::Centered(l) => o.push_str(&format!("<p class=\"c\">{}</p>", spans(l))),
            Block::Quote(l) => o.push_str(&format!("<blockquote>{}</blockquote>", spans(l))),
            Block::Code(t) => o.push_str(&format!("<pre>{}</pre>", esc(t))),
            Block::Rule => o.push_str("<hr>"),
            Block::PageBreak => o.push_str("<div class=\"b\"></div>"),
            Block::Table(rows) => {
                o.push_str("<table>");
                for (i, r) in rows.iter().enumerate() {
                    let t = if i == 0 { "th" } else { "td" };
                    o.push_str("<tr>");
                    r.iter().for_each(|c| o.push_str(&format!("<{t}>{}</{t}>", spans(c))));
                    o.push_str("</tr>");
                }
                o.push_str("</table>");
            }
            Block::Picture(name, alt) => {
                if let Some((bytes, kind)) = picture(name).and_then(|p| load_picture(&p)) {
                    o.push_str(&format!("<p><img alt=\"{}\" src=\"data:image/{kind};base64,{}\"></p>", esc(alt), crate::localai::base64_pub(&bytes)));
                }
            }
            Block::Item(..) => {}
        }
    }
    while let Some(t) = open.pop() {
        o.push_str(&format!("</{t}>"));
    }
    o.push_str("</body></html>");
    o
}

/// A PNG or JPEG's bytes and kind ("png", "jpeg"), up to 30 MB.
pub fn load_picture(p: &Path) -> Option<(Vec<u8>, &'static str)> {
    if std::fs::metadata(p).ok()?.len() > 30 << 20 {
        return None;
    }
    let b = std::fs::read(p).ok()?;
    let kind = if b.starts_with(b"\x89PNG") { "png" } else if b.starts_with(&[0xff, 0xd8]) { "jpeg" } else { return None };
    Some((b, kind))
}

/// How big a PNG or JPEG is, in dots.
pub fn picture_size(b: &[u8]) -> Option<(u32, u32)> {
    if b.starts_with(b"\x89PNG") {
        return Some((u32::from_be_bytes(b.get(16..20)?.try_into().ok()?), u32::from_be_bytes(b.get(20..24)?.try_into().ok()?)));
    }
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xff {
            i += 1;
            continue;
        }
        let m = b[i + 1];
        if (0xc0..=0xcf).contains(&m) && ![0xc4, 0xc8, 0xcc].contains(&m) {
            return Some((u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32, u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32));
        }
        if m == 0xff || (0xd0..=0xd9).contains(&m) {
            i += if m == 0xff { 1 } else { 2 };
            continue;
        }
        i += 2 + u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
    }
    None
}

// ---------------------------------------------------------------- zip

pub fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| std::array::from_fn(|i| (0..8).fold(i as u32, |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 })));
    !data.iter().fold(!0u32, |c, b| t[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8))
}

/// Files packed as an office document or an Android app is: a zip, its
/// contents kept as they are (they are small). `align`: every file starts at
/// a multiple of 4 bytes, as Android wants.
pub fn zip(files: &[(String, Vec<u8>)], align: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut list = Vec::new();
    for (name, data) in files {
        let at = out.len() as u32;
        let pad = if align { (4 - (out.len() + 30 + name.len()) % 4) % 4 } else { 0 };
        let mut head = Vec::new();
        head.extend(20u16.to_le_bytes());
        head.extend(0x0800u16.to_le_bytes()); // names are UTF-8
        head.extend(0u16.to_le_bytes());
        head.extend(0u16.to_le_bytes());
        head.extend(0x5c21u16.to_le_bytes()); // 2026-01-01: the same contents give the same file
        head.extend(crc32(data).to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((data.len() as u32).to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        out.extend(0x0403_4b50u32.to_le_bytes());
        out.extend(&head);
        out.extend((pad as u16).to_le_bytes());
        out.extend(name.as_bytes());
        out.extend(std::iter::repeat_n(0u8, pad));
        out.extend(data);
        list.extend(0x0201_4b50u32.to_le_bytes());
        list.extend(20u16.to_le_bytes());
        list.extend(&head);
        list.extend([0u8; 12]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    out.extend(&list);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

// ---------------------------------------------------------------- Word

pub const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
pub const R_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
pub const PKG: &str = "http://schemas.openxmlformats.org/package/2006";

/// Links and pictures the document points to.
struct Rels {
    xml: String,
    n: usize,
    media: Vec<(String, Vec<u8>)>,
}

impl Rels {
    fn add(&mut self, kind: &str, target: &str, outside: bool) -> String {
        self.n += 1;
        let id = format!("rId{}", self.n);
        self.xml.push_str(&format!("<Relationship Id=\"{id}\" Type=\"{R_NS}/{kind}\" Target=\"{}\"{}/>", esc(target), if outside { " TargetMode=\"External\"" } else { "" }));
        id
    }
}

fn runs(l: &[Run], rels: &mut Rels, all_bold: bool) -> String {
    let mut o = String::new();
    for r in l {
        let mut p = String::new();
        let web = ["http://", "https://", "mailto:"].iter().any(|s| r.link.starts_with(s));
        if web {
            p.push_str("<w:rStyle w:val=\"Hyperlink\"/>");
        }
        if r.code {
            p.push_str("<w:rFonts w:ascii=\"Consolas\" w:hAnsi=\"Consolas\" w:cs=\"Consolas\"/>");
        }
        for (on, t) in [(r.bold || all_bold, "<w:b/>"), (r.italic, "<w:i/>"), (r.strike, "<w:strike/>")] {
            if on {
                p.push_str(t);
            }
        }
        if r.under {
            p.push_str("<w:u w:val=\"single\"/>");
        }
        let p = if p.is_empty() { p } else { format!("<w:rPr>{p}</w:rPr>") };
        let words: Vec<String> = r.text.split('\n').map(|t| format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(t))).collect();
        let run = format!("<w:r>{p}{}</w:r>", words.join("<w:br/>"));
        if web {
            let id = rels.add("hyperlink", &r.link, true);
            o.push_str(&format!("<w:hyperlink r:id=\"{id}\">{run}</w:hyperlink>"));
        } else {
            o.push_str(&run);
        }
    }
    o
}

fn p(style: &str, more: &str, inside: &str) -> String {
    let s = if style.is_empty() { String::new() } else { format!("<w:pStyle w:val=\"{style}\"/>") };
    let pr = if s.is_empty() && more.is_empty() { String::new() } else { format!("<w:pPr>{s}{more}</w:pPr>") };
    format!("<w:p>{pr}{inside}</w:p>")
}

/// A Word document out of the blocks.
pub fn docx(title: &str, blocks: &[Block], letter: bool, picture: &dyn Fn(&str) -> Option<std::path::PathBuf>) -> Vec<u8> {
    // Twentieths of a point: the paper, 1 inch around, and what's left for text.
    let (pw, ph) = if letter { (12_240, 15_840) } else { (11_906, 16_838) };
    let text_w = pw - 2 * 1_440;
    let mut rels = Rels { xml: String::new(), n: 0, media: Vec::new() };
    for (k, t) in [("styles", "styles.xml"), ("numbering", "numbering.xml"), ("settings", "settings.xml")] {
        rels.add(k, t, false);
    }
    let mut body = String::new();
    // Each numbered list starts again at its own first number.
    let mut nums: Vec<(u8, u32)> = Vec::new();
    let mut open: [Option<usize>; 4] = [None; 4];
    let mut first_h1 = true;
    let levels = blocks.iter().filter_map(|b| if let Block::Heading(n, _) = b { Some(*n) } else { None }).collect::<Vec<_>>();
    // One H1 at the top is the title; more than one, and they're chapters.
    let titled = levels.iter().filter(|n| **n == 1).count() == 1;
    for b in blocks {
        if !matches!(b, Block::Item(..)) {
            open = [None; 4];
        }
        match b {
            Block::Heading(n, l) => {
                let style = if titled && *n == 1 && std::mem::take(&mut first_h1) { "Title".to_string() } else { format!("Heading{}", if titled { n.saturating_sub(1) } else { *n }.clamp(1, 4)) };
                body.push_str(&p(&style, "", &runs(l, &mut rels, false)));
            }
            Block::Para(l) => body.push_str(&p("", "", &runs(l, &mut rels, false))),
            Block::Centered(l) => body.push_str(&p("", "<w:jc w:val=\"center\"/>", &runs(l, &mut rels, false))),
            Block::Quote(l) => body.push_str(&p("Quote", "", &runs(l, &mut rels, false))),
            Block::Code(t) => {
                let line = Run { text: t.clone(), code: true, ..Default::default() };
                body.push_str(&p("Code", "", &runs(&[line], &mut rels, false)));
            }
            Block::Rule => body.push_str(&p("", "<w:pBdr><w:bottom w:val=\"single\" w:sz=\"6\" w:space=\"1\" w:color=\"C9D3DE\"/></w:pBdr>", "")),
            Block::PageBreak => body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>"),
            Block::Item(d, n, l) => {
                let d = (*d).min(3);
                open[d as usize + 1..].iter_mut().for_each(|o| *o = None);
                let id = match n {
                    None => 1,
                    Some(n) => {
                        let i = *open[d as usize].get_or_insert_with(|| {
                            nums.push((d, *n));
                            nums.len() - 1
                        });
                        i + 2
                    }
                };
                body.push_str(&p("ListParagraph", &format!("<w:numPr><w:ilvl w:val=\"{d}\"/><w:numId w:val=\"{id}\"/></w:numPr>"), &runs(l, &mut rels, false)));
            }
            Block::Table(rows) => {
                let n = rows.first().map_or(1, Vec::len).max(1);
                // Columns as wide as their words ask for, within reason.
                let want: Vec<usize> = (0..n).map(|c| rows.iter().map(|r| plain(&r[c]).chars().count()).max().unwrap_or(1).clamp(6, 40)).collect();
                let sum: usize = want.iter().sum();
                let w: Vec<usize> = want.iter().map(|x| x * text_w / sum).collect();
                body.push_str(&format!("<w:tbl><w:tblPr><w:tblStyle w:val=\"Tidy\"/><w:tblW w:w=\"{text_w}\" w:type=\"dxa\"/><w:tblLayout w:type=\"fixed\"/><w:tblLook w:val=\"0420\" w:firstRow=\"1\" w:noHBand=\"0\" w:noVBand=\"1\"/></w:tblPr><w:tblGrid>{}</w:tblGrid>", w.iter().map(|w| format!("<w:gridCol w:w=\"{w}\"/>")).collect::<String>()));
                for (i, r) in rows.iter().enumerate() {
                    body.push_str(if i == 0 { "<w:tr><w:trPr><w:cantSplit/><w:tblHeader/></w:trPr>" } else { "<w:tr><w:trPr><w:cantSplit/></w:trPr>" });
                    for (c, w) in r.iter().zip(&w) {
                        body.push_str(&format!("<w:tc><w:tcPr><w:tcW w:w=\"{w}\" w:type=\"dxa\"/></w:tcPr>{}</w:tc>", p("TableText", "", &runs(c, &mut rels, i == 0))));
                    }
                    body.push_str("</w:tr>");
                }
                body.push_str("</w:tbl>");
                body.push_str(&p("", "<w:spacing w:after=\"60\"/>", ""));
            }
            Block::Picture(name, alt) => {
                let Some((bytes, kind)) = picture(name).and_then(|p| load_picture(&p)) else { continue };
                let (iw, ih) = picture_size(&bytes).unwrap_or((800, 600));
                // As wide as the text at most, and never taller than most of a page.
                let max_w = text_w as f64 * 635.0;
                let max_h = 7.0 * 914_400.0;
                let k = (max_w / (iw.max(1) as f64 * 9525.0)).min(max_h / (ih.max(1) as f64 * 9525.0)).min(1.0);
                let (cx, cy) = ((iw as f64 * 9525.0 * k) as u64, (ih as f64 * 9525.0 * k) as u64);
                let i = rels.media.len() + 1;
                let file = format!("media/image{i}.{kind}");
                let id = rels.add("image", &file, false);
                rels.media.push((format!("word/{file}"), bytes));
                body.push_str(&p("", "<w:jc w:val=\"center\"/>", &format!("<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{i}\" name=\"Picture {i}\" descr=\"{0}\"/><a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"{i}\" name=\"Picture {i}\" descr=\"{0}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>", esc(alt))));
            }
        }
    }
    // Page numbers once it's more than about two pages; a letter has none.
    let words: usize = blocks.iter().map(|b| match b {
        Block::Heading(_, l) | Block::Para(l) | Block::Centered(l) | Block::Quote(l) | Block::Item(_, _, l) => plain(l).split_whitespace().count(),
        Block::Table(r) => r.len() * 12,
        Block::PageBreak => 300,
        _ => 0,
    }).sum();
    let mut foot = String::new();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    if words > 900 {
        let id = rels.add("footer", "footer1.xml", false);
        foot = format!("<w:footerReference w:type=\"default\" r:id=\"{id}\"/>");
        parts.push(("word/footer1.xml".into(), format!("{XML}<w:ftr xmlns:w=\"{W_NS}\"><w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr><w:r><w:fldChar w:fldCharType=\"begin\"/></w:r><w:r><w:instrText xml:space=\"preserve\"> PAGE </w:instrText></w:r><w:r><w:fldChar w:fldCharType=\"separate\"/></w:r><w:r><w:t>1</w:t></w:r><w:r><w:fldChar w:fldCharType=\"end\"/></w:r></w:p></w:ftr>").into_bytes()));
    }
    let doc = format!("{XML}<w:document xmlns:w=\"{W_NS}\" xmlns:r=\"{R_NS}\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\"><w:body>{body}<w:sectPr>{foot}<w:pgSz w:w=\"{pw}\" w:h=\"{ph}\"/><w:pgMar w:top=\"1440\" w:right=\"1440\" w:bottom=\"1440\" w:left=\"1440\" w:header=\"720\" w:footer=\"720\" w:gutter=\"0\"/></w:sectPr></w:body></w:document>");
    let kinds: Vec<&str> = vec!["png", "jpeg"];
    let types = format!(
        "{XML}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/>{}<Override PartName=\"/word/document.xml\" ContentType=\"{W_CT}.document.main+xml\"/><Override PartName=\"/word/styles.xml\" ContentType=\"{W_CT}.styles+xml\"/><Override PartName=\"/word/numbering.xml\" ContentType=\"{W_CT}.numbering+xml\"/><Override PartName=\"/word/settings.xml\" ContentType=\"{W_CT}.settings+xml\"/>{}<Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/></Types>",
        kinds.iter().map(|k| format!("<Default Extension=\"{k}\" ContentType=\"image/{k}\"/>")).collect::<String>(),
        if foot.is_empty() { String::new() } else { format!("<Override PartName=\"/word/footer1.xml\" ContentType=\"{W_CT}.footer+xml\"/>") }
    );
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), types.into_bytes()),
        ("_rels/.rels".into(), root_rels("word/document.xml").into_bytes()),
        ("docProps/core.xml".into(), core_props(title).into_bytes()),
        ("word/document.xml".into(), doc.into_bytes()),
        ("word/_rels/document.xml.rels".into(), format!("{XML}<Relationships xmlns=\"{PKG}/relationships\">{}</Relationships>", rels.xml).into_bytes()),
        ("word/styles.xml".into(), styles().into_bytes()),
        ("word/numbering.xml".into(), numbering(&nums).into_bytes()),
        ("word/settings.xml".into(), format!("{XML}<w:settings xmlns:w=\"{W_NS}\"><w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>").into_bytes()),
    ];
    files.extend(parts);
    files.extend(rels.media);
    zip(&files, false)
}

const W_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const W_CT: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml";

pub fn root_rels(main: &str) -> String {
    format!("{XML}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R_NS}/officeDocument\" Target=\"{main}\"/><Relationship Id=\"rId2\" Type=\"{PKG}/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/></Relationships>")
}

pub fn core_props(title: &str) -> String {
    format!("{XML}<cp:coreProperties xmlns:cp=\"{PKG}/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>", esc(title))
}

fn numbering(nums: &[(u8, u32)]) -> String {
    let lvl = |i: usize, fmt: &str, text: &str| format!("<w:lvl w:ilvl=\"{i}\"><w:start w:val=\"1\"/><w:numFmt w:val=\"{fmt}\"/><w:lvlText w:val=\"{text}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"360\"/></w:pPr></w:lvl>", 720 + 360 * i);
    let dots: String = ["\u{2022}", "\u{25e6}", "\u{2022}", "\u{25e6}"].iter().enumerate().map(|(i, d)| lvl(i, "bullet", d)).collect();
    let figs: String = ["decimal", "lowerLetter", "lowerRoman", "decimal"].iter().enumerate().map(|(i, f)| lvl(i, f, &format!("%{}.", i + 1))).collect();
    let mut o = format!("{XML}<w:numbering xmlns:w=\"{W_NS}\"><w:abstractNum w:abstractNumId=\"0\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{dots}</w:abstractNum><w:abstractNum w:abstractNumId=\"1\"><w:multiLevelType w:val=\"hybridMultilevel\"/>{figs}</w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"0\"/></w:num>");
    for (i, (d, start)) in nums.iter().enumerate() {
        o.push_str(&format!("<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"1\"/><w:lvlOverride w:ilvl=\"{d}\"><w:startOverride w:val=\"{start}\"/></w:lvlOverride></w:num>", i + 2));
    }
    o + "</w:numbering>"
}

fn styles() -> String {
    let head = |id: &str, name: &str, size: u32, before: u32, after: u32, level: Option<u8>| {
        format!("<w:style w:type=\"paragraph\" w:styleId=\"{id}\"><w:name w:val=\"{name}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before=\"{before}\" w:after=\"{after}\" w:line=\"240\" w:lineRule=\"auto\"/>{}</w:pPr><w:rPr><w:b/><w:color w:val=\"17324D\"/><w:sz w:val=\"{size}\"/></w:rPr></w:style>", level.map(|l| format!("<w:outlineLvl w:val=\"{l}\"/>")).unwrap_or_default())
    };
    format!(
        "{XML}<w:styles xmlns:w=\"{W_NS}\"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Calibri\" w:hAnsi=\"Calibri\" w:eastAsia=\"Calibri\" w:cs=\"Calibri\"/><w:sz w:val=\"22\"/><w:lang w:val=\"en-US\"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after=\"140\" w:line=\"276\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
         <w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>\
         {}{}{}{}{}\
         <w:style w:type=\"paragraph\" w:styleId=\"ListParagraph\"><w:name w:val=\"List Paragraph\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:spacing w:after=\"60\"/></w:pPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"TableText\"><w:name w:val=\"Table Text\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:spacing w:before=\"50\" w:after=\"50\" w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/><w:pPr><w:pBdr><w:left w:val=\"single\" w:sz=\"18\" w:space=\"10\" w:color=\"7F9DBB\"/></w:pBdr><w:ind w:left=\"360\"/></w:pPr><w:rPr><w:i/><w:color w:val=\"42536A\"/></w:rPr></w:style>\
         <w:style w:type=\"paragraph\" w:styleId=\"Code\"><w:name w:val=\"Code\"/><w:basedOn w:val=\"Normal\"/><w:pPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"F3F5F8\"/><w:spacing w:line=\"240\" w:lineRule=\"auto\"/></w:pPr><w:rPr><w:sz w:val=\"19\"/></w:rPr></w:style>\
         <w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/><w:rPr><w:color w:val=\"1F5F99\"/><w:u w:val=\"single\"/></w:rPr></w:style>\
         <w:style w:type=\"table\" w:default=\"1\" w:styleId=\"TableNormal\"><w:name w:val=\"Normal Table\"/><w:tblPr><w:tblInd w:w=\"0\" w:type=\"dxa\"/><w:tblCellMar><w:left w:w=\"108\" w:type=\"dxa\"/><w:right w:w=\"108\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr></w:style>\
         <w:style w:type=\"table\" w:styleId=\"Tidy\"><w:name w:val=\"Tidy\"/><w:basedOn w:val=\"TableNormal\"/><w:tblPr><w:tblBorders><w:top w:val=\"single\" w:sz=\"4\" w:color=\"C9D3DE\"/><w:bottom w:val=\"single\" w:sz=\"4\" w:color=\"C9D3DE\"/><w:insideH w:val=\"single\" w:sz=\"4\" w:color=\"C9D3DE\"/></w:tblBorders></w:tblPr><w:tblStylePr w:type=\"firstRow\"><w:rPr><w:color w:val=\"17324D\"/></w:rPr><w:tcPr><w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"EAF0F6\"/></w:tcPr></w:tblStylePr></w:style></w:styles>",
        head("Title", "Title", 46, 0, 240, None),
        head("Heading1", "heading 1", 31, 380, 100, Some(0)),
        head("Heading2", "heading 2", 26, 260, 80, Some(1)),
        head("Heading3", "heading 3", 23, 220, 60, Some(2)),
        head("Heading4", "heading 4", 22, 200, 60, Some(3)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const MD: &str = "# Garden plan\n\nA short *note* with **bold _both_** and [a link](https://example.org), 2 * 3 * 4, snake_case_name.\n\n## Steps\n\n1. Dig\n2. Plant\n   - tulips & co\n   - <roses>\n3. Water\n\n| Plant | Height |\n|---|---:|\n| Tulip | 40 cm |\n| Rose \\| red | 1 m |\n\n> Slow is fine.\n\n```\nlet a = 1;\n```\n\n- [ ] buy soil\n";

    #[test]
    fn markdown_is_read() {
        let b = read(MD);
        assert_eq!(b[0], Block::Heading(1, inline("Garden plan")));
        let Block::Para(l) = &b[1] else { panic!("{b:?}") };
        assert_eq!(plain(l), "A short note with bold both and a link, 2 * 3 * 4, snake_case_name.");
        assert!(l.iter().any(|r| r.bold && r.italic && r.text == "both") && l.iter().any(|r| r.link == "https://example.org"));
        assert!(b.contains(&Block::Item(1, None, inline("tulips & co"))));
        assert!(b.contains(&Block::Item(0, Some(3), inline("Water"))));
        let t = b.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).unwrap();
        assert_eq!(plain(&t[2][0]), "Rose | red");
        assert!(b.contains(&Block::Code("let a = 1;".into())));
    }

    #[test]
    fn a_certificate_has_a_name_and_a_place_to_sign() {
        let t = "# Certificate of Completion\n\nThis certifies that\n\n**Mila Novak**\n\nhas finished the swimming course on January 9, 2027.\n\nSignature: ____________   Date: __________\n";
        let h = certificate("c", &read(t), crate::localai_page::letter_paper()).unwrap();
        assert!(h.contains("<p class=\"n\">") && h.contains("<footer><div>Signature</div><div>Date</div></footer>") && !h.contains("___"), "{h}");
        assert!(certificate("c", &read(&format!("{t}\n- one\n")), true).is_none() && certificate("c", &read("# A\n"), true).is_none());
        for who in ["Signature: ____ Date: ____\n\nCoach Dan Reyes", "Date: ____\n\nSigned by Coach Dan Reyes", "**Signature:** Coach Dan Reyes\n\nDate: ____"] {
            let h = certificate("c", &read(&t.replace("Signature: ____________   Date: __________", who)), true).unwrap();
            assert!(h.contains("<footer><div>Coach Dan Reyes</div><div>Date</div></footer>"), "{who}: {h}");
        }
        if crate::localai_page::available() {
            let b = crate::localai_page::pdf_lying(&h).unwrap();
            assert!(String::from_utf8_lossy(&b).matches("/MediaBox").count() == 1);
            if let Ok(d) = std::env::var("KEEP_CERT") { std::fs::write(d, b).unwrap(); }
        }
    }

    #[test]
    fn a_table_without_its_dashes_is_one() {
        let b = read("## Costs\n| What | Price |\n| Laundry | $4 |\n| Parking | $12 |\nQuestions: 555-0144");
        assert!(matches!(&b[1], Block::Table(t) if t.len() == 3 && plain(&t[2][1]) == "$12"), "{b:?}");
        assert!(matches!(&b[2], Block::Para(_)));
        assert!(!read("| a |\n| b |\n").iter().any(|b| matches!(b, Block::Table(_))));
    }

    #[test]
    fn a_simple_page_reads_the_same() {
        let b = read("<html><head><title>x</title><style>p{color:red}</style></head><body><h1>Garden  plan</h1><p>A <b>bold</b>\n word &amp; more<br>next</p><ol><li>Dig<ul><li>deep</li></ul></li><li><p>Plant</p></li></ol><table><tr><th>A</th><th>B</th></tr><tr><td>1</td></tr></table><p style='text-align: center'>mid</p>5 < 6</body></html>");
        assert_eq!(b[0], Block::Heading(1, vec![Run { text: "Garden plan".into(), ..Default::default() }]));
        let Block::Para(l) = &b[1] else { panic!("{b:?}") };
        assert_eq!(plain(l), "A bold word & more\nnext");
        let items: Vec<(u8, Option<u32>, String)> = b.iter().filter_map(|b| if let Block::Item(d, n, l) = b { Some((*d, *n, plain(l))) } else { None }).collect();
        assert_eq!(items, vec![(0, Some(1), "Dig".into()), (1, None, "deep".into()), (0, Some(2), "Plant".into())]);
        assert!(b.iter().any(|b| matches!(b, Block::Table(t) if t[1].len() == 2)));
        assert!(b.iter().any(|b| matches!(b, Block::Centered(_))));
        assert!(b.iter().any(|b| matches!(b, Block::Para(l) if plain(l) == "5 < 6")));
    }

    #[test]
    fn odd_text_never_stops_it() {
        for t in ["", "**", "* ", "[", "[a](", "|", "|-|", "```", "<", "<p", "**é**ü*", "_", "\\", "1.", "\u{1}<b>\u{0}", "> ", "![x](y", "***a**", "é*ü*é", "<table><td>x", "~~", "a\\|b", "**a", "`"] {
            let b = read(t);
            page("t", &b, &|_| None);
            docx("t", &b, true, &|_| None);
        }
    }

    #[test]
    fn a_very_long_line_is_read_in_a_moment() {
        let line = "Words that go on # and on, ".repeat(20_000);
        let start = std::time::Instant::now();
        assert_eq!(plain(&inline(&format!("{line}<BR>end"))).lines().count(), 2);
        assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
    }

    #[test]
    fn a_word_document_opens_and_reads_back() {
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
        let d = std::env::temp_dir().join(format!("discovery-doc-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("plan.docx");
        std::fs::write(&f, docx("Garden plan", &read(MD), true, &|_| None)).unwrap();
        if crate::util::have("unzip") {
            assert!(std::process::Command::new("unzip").arg("-tq").arg(&f).status().unwrap().success());
        }
        if crate::office::available() {
            let t = crate::office::text(&f).expect("the office app reads it");
            for w in ["Garden plan", "tulips & co", "<roses>", "Rose / red", "3. Water", "Slow is fine."] {
                assert!(t.contains(w), "{w} in {t}");
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
