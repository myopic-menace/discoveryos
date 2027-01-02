//! A Word document that somebody dropped in, changed where it lies: only the
//! words that are to be others, so its fonts, pictures, tables, margins and
//! letterhead stay. Written anew from its text, a letter came back looking
//! like another letter.

use crate::localai_doc::zip;

/// What a file may unpack to at most.
const MOST: usize = 120_000_000;

// ---------------------------------------------------------------- unpacking

struct Bits<'a> {
    b: &'a [u8],
    at: usize,
    have: u32,
    n: u32,
}

impl Bits<'_> {
    fn take(&mut self, n: u32) -> Option<u32> {
        while self.n < n {
            self.have |= (*self.b.get(self.at)? as u32) << self.n;
            self.at += 1;
            self.n += 8;
        }
        let v = self.have & ((1u32 << n) - 1);
        self.have >>= n;
        self.n -= n;
        Some(v)
    }
}

/// How many codes there are of each length, and the letters in their order.
struct Codes {
    count: [u16; 16],
    letters: Vec<u16>,
}

impl Codes {
    fn new(lengths: &[u8]) -> Codes {
        let mut count = [0u16; 16];
        for l in lengths {
            count[*l as usize] += 1;
        }
        count[0] = 0;
        let mut letters: Vec<u16> = (0..lengths.len() as u16).filter(|i| lengths[*i as usize] > 0).collect();
        letters.sort_by_key(|i| (lengths[*i as usize], *i));
        Codes { count, letters }
    }

    fn read(&self, s: &mut Bits) -> Option<u16> {
        let (mut code, mut first, mut from) = (0i32, 0i32, 0i32);
        for l in 1..16 {
            code |= s.take(1)? as i32;
            let n = self.count[l] as i32;
            if code - n < first {
                return self.letters.get((from + code - first) as usize).copied();
            }
            from += n;
            first = (first + n) << 1;
            code <<= 1;
        }
        None
    }
}

/// What "deflate" packed (RFC 1951), or None when it is broken or too big.
fn inflate(b: &[u8], most: usize) -> Option<Vec<u8>> {
    const LEN: [(u16, u8); 29] = [(3, 0), (4, 0), (5, 0), (6, 0), (7, 0), (8, 0), (9, 0), (10, 0), (11, 1), (13, 1), (15, 1), (17, 1), (19, 2), (23, 2), (27, 2), (31, 2), (35, 3), (43, 3), (51, 3), (59, 3), (67, 4), (83, 4), (99, 4), (115, 4), (131, 5), (163, 5), (195, 5), (227, 5), (258, 0)];
    let mut s = Bits { b, at: 0, have: 0, n: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = s.take(1)? == 1;
        let (letters, far) = match s.take(2)? {
            0 => {
                (s.have, s.n) = (0, 0);
                let n = u16::from_le_bytes([*b.get(s.at)?, *b.get(s.at + 1)?]) as usize;
                let part = b.get(s.at + 4..s.at + 4 + n)?;
                if out.len() + n > most {
                    return None;
                }
                out.extend(part);
                s.at += 4 + n;
                if last {
                    return Some(out);
                }
                continue;
            }
            1 => (Codes::new(&std::array::from_fn::<u8, 288, _>(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 })), Codes::new(&[5; 30])),
            2 => {
                let (a, d, c) = (s.take(5)? as usize + 257, s.take(5)? as usize + 1, s.take(4)? as usize + 4);
                let mut l = [0u8; 19];
                for i in [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15].into_iter().take(c) {
                    l[i] = s.take(3)? as u8;
                }
                let how = Codes::new(&l);
                let mut all: Vec<u8> = Vec::new();
                while all.len() < a + d {
                    let (v, n) = match how.read(&mut s)? {
                        x @ 0..=15 => (x as u8, 1),
                        16 => (*all.last()?, s.take(2)? + 3),
                        17 => (0, s.take(3)? + 3),
                        _ => (0, s.take(7)? + 11),
                    };
                    all.extend(std::iter::repeat_n(v, n as usize));
                }
                if all.len() > a + d {
                    return None;
                }
                (Codes::new(&all[..a]), Codes::new(&all[a..]))
            }
            _ => return None,
        };
        loop {
            match letters.read(&mut s)? {
                x @ 0..=255 => out.push(x as u8),
                256 => break,
                x => {
                    let (from, more) = *LEN.get(x as usize - 257)?;
                    let n = from as usize + s.take(more as u32)? as usize;
                    let d = far.read(&mut s)? as u32;
                    if d > 29 {
                        return None;
                    }
                    let back = if d < 4 { d as usize + 1 } else {
                        let more = d / 2 - 1;
                        1 + (((2 + (d & 1)) << more) + s.take(more)?) as usize
                    };
                    let start = out.len().checked_sub(back)?;
                    for i in 0..n {
                        out.push(out[start + i]);
                    }
                }
            }
            if out.len() > most {
                return None;
            }
        }
        if last {
            return Some(out);
        }
    }
}

/// The files in a zip, in their order.
pub(crate) fn unzip(b: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let two = |i: usize| Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?) as usize);
    let four = |i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize);
    let end = b.len().checked_sub(22)? - b[b.len().saturating_sub(66_000)..].windows(4).rev().skip(18).position(|w| w == b"PK\x05\x06")?;
    let (n, mut at) = (two(end + 10)?, four(end + 16)?);
    let (mut out, mut room) = (Vec::new(), MOST);
    for _ in 0..n {
        // Locked with a password, or packed in a way we can't read.
        if b.get(at..at + 4)? != b"PK\x01\x02" || two(at + 8)? & 1 == 1 {
            return None;
        }
        let (how, packed, name, extra, note, head) = (two(at + 10)?, four(at + 20)?, two(at + 28)?, two(at + 30)?, two(at + 32)?, four(at + 42)?);
        let called = String::from_utf8(b.get(at + 46..at + 46 + name)?.to_vec()).ok()?;
        let from = head + 30 + two(head + 26)? + two(head + 28)?;
        let data = b.get(from..from.checked_add(packed)?)?;
        let data = match how {
            0 if data.len() <= room => data.to_vec(),
            8 => inflate(data, room)?,
            _ => return None,
        };
        room -= data.len();
        if !called.ends_with('/') {
            out.push((called, data));
        }
        at += 46 + name + extra + note;
    }
    Some(out)
}

// ---------------------------------------------------------------- reading

/// A bit of a paragraph's text: where its `<w:t>` begins and ends. A tab or a
/// line break has no words of its own.
#[derive(Debug, Clone)]
struct Piece {
    from: usize,
    to: usize,
    text: Vec<char>,
    fixed: bool,
}

#[derive(Debug, Clone, Default)]
struct Para {
    from: usize,
    to: usize,
    pieces: Vec<Piece>,
    /// In a table.
    cell: bool,
    /// The same box again, for old versions of Word.
    copy: bool,
}

impl Para {
    fn text(&self) -> String {
        self.pieces.iter().flat_map(|p| p.text.iter()).collect()
    }
}

pub(crate) fn unescape(s: &str) -> Option<String> {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let (name, after) = rest[i + 1..].split_once(';')?;
        out.push(match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            n => char::from_u32(if let Some(h) = n.strip_prefix("#x") { u32::from_str_radix(h, 16).ok()? } else { n.strip_prefix('#')?.parse().ok()? })?,
        });
        rest = after;
    }
    out.push_str(rest);
    Some(out)
}

pub(crate) fn escape(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).map(|c| match c { '&' => "&amp;".into(), '<' => "&lt;".into(), '>' => "&gt;".into(), c => c.to_string() }).collect()
}

/// The paragraphs of one part of the document, in their order.
fn paras(x: &str) -> Option<Vec<Para>> {
    let (mut out, mut open): (Vec<Para>, Vec<Para>) = (Vec::new(), Vec::new());
    let (mut cells, mut old, mut looks, mut at) = (0usize, 0usize, 0usize, 0usize);
    while let Some(i) = x[at..].find('<').map(|i| i + at) {
        if x[i..].starts_with("<!--") {
            at = x[i..].find("-->")? + i + 3;
            continue;
        }
        let end = x[i..].find('>')? + i + 1;
        let tag = &x[i + 1..end - 1];
        let empty = tag.ends_with('/');
        let name = tag.split(|c: char| c.is_whitespace() || c == '/' && !tag.starts_with('/')).next()?;
        at = end;
        match name {
            "w:tc" if !empty => cells += 1,
            "/w:tc" => cells = cells.checked_sub(1)?,
            "mc:Fallback" if !empty => old += 1,
            "/mc:Fallback" => old = old.checked_sub(1)?,
            "w:pPr" if !empty => looks += 1,
            "/w:pPr" => looks = looks.checked_sub(1)?,
            "w:p" if empty => out.push(Para { from: i, to: end, cell: cells > 0, copy: old > 0, ..Default::default() }),
            "w:p" => open.push(Para { from: i, cell: cells > 0, copy: old > 0, ..Default::default() }),
            "/w:p" => {
                let p = open.pop()?;
                out.push(Para { to: end, ..p });
            }
            "w:t" if !empty => {
                let to = x[end..].find("</w:t>")? + end;
                let text: Vec<char> = unescape(&x[end..to])?.chars().collect();
                at = to + 6;
                open.last_mut()?.pieces.push(Piece { from: i, to: at, text, fixed: false });
            }
            "w:tab" | "w:br" | "w:cr" if looks == 0 => {
                if let Some(p) = open.last_mut() {
                    p.pieces.push(Piece { from: i, to: end, text: vec![if name == "w:tab" { '\t' } else { '\n' }], fixed: true });
                }
            }
            _ => {}
        }
    }
    out.sort_by_key(|p| p.from);
    open.is_empty().then_some(out)
}

/// Letters that are the same to somebody who reads them.
fn same(c: char) -> char {
    match c {
        '\u{a0}' | '\u{202f}' | '\t' | '\n' => ' ',
        '\u{201c}' | '\u{201d}' | '\u{201e}' => '"',
        '\u{2018}' | '\u{2019}' => '\'',
        '\u{2011}' => '-',
        c => c,
    }
}

fn plain(s: &str) -> Vec<char> {
    s.trim().chars().map(same).collect()
}

/// A line as Markdown has it: what it is, and its words.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Is {
    Heading(usize),
    Item,
    Words,
}

fn line(l: &str) -> (Is, String) {
    let t = l.trim();
    let marks = t.chars().take_while(|c| *c == '#').count();
    let (is, t) = if marks > 0 && t[marks..].starts_with(' ') {
        (Is::Heading(marks), &t[marks..])
    } else if let Some(r) = ["- ", "* ", "\u{2022} "].iter().find_map(|m| t.strip_prefix(m)) {
        (Is::Item, r)
    } else {
        (Is::Words, t)
    };
    (is, t.trim().to_string())
}

fn bare(t: &str) -> String {
    t.replace("**", "").replace("__", "")
}

fn lines(t: &str) -> Vec<(Is, String)> {
    // A row of a table is a line for each of its cells.
    t.lines().filter(|l| !l.trim().is_empty() && !l.trim().chars().all(|c| "|-: ".contains(c))).flat_map(|l| {
        let l = l.trim();
        if l.starts_with('|') && l.ends_with('|') && l.len() > 2 { l.trim_matches('|').split('|').filter(|c| !c.trim().is_empty()).map(line).collect() } else { vec![line(l)] }
    }).collect()
}

// ---------------------------------------------------------------- changing

/// `new` in place of the letters from `a` to `b` of this paragraph, in the
/// look of the place where it begins.
fn put(x: &str, p: &Para, a: usize, b: usize, new: &str) -> Option<String> {
    // Only what differs, so a bold word beside it stays bold.
    let all: Vec<char> = p.pieces.iter().flat_map(|p| p.text.iter().copied()).collect();
    let new: Vec<char> = new.chars().collect();
    let (old, most) = (&all[a..b], (b - a).min(new.len()));
    let head = (0..most).take_while(|i| same(old[*i]) == same(new[*i])).count();
    let tail = (0..most - head).take_while(|i| same(old[old.len() - 1 - i]) == same(new[new.len() - 1 - i])).count();
    let (a, b, new) = (a + head, b - tail, &new[head..new.len() - tail]);
    if a == b && new.is_empty() {
        return Some(x.to_string());
    }
    let (mut at, mut put_in) = (0, false);
    let mut out: Vec<(usize, usize, String)> = Vec::new();
    for (i, q) in p.pieces.iter().enumerate() {
        let (from, to) = (at, at + q.text.len());
        at = to;
        let (s, e) = (a.clamp(from, to), b.clamp(from, to));
        // New words go where the old ones began, or at the end of what is
        // before them.
        let here = !put_in && !q.fixed && (a < to && a >= from || a == to && (a == b || p.pieces[i + 1..].iter().all(|n| n.fixed)));
        if s == e && !(here && !new.is_empty()) {
            continue;
        }
        if q.fixed {
            return None;
        }
        let mut t: String = q.text[..s - from].iter().collect();
        if here {
            put_in = true;
            t.extend(new);
        }
        t.extend(&q.text[e - from..]);
        out.push((q.from, q.to, format!("<w:t xml:space=\"preserve\">{}</w:t>", escape(&t))));
    }
    if !put_in && !new.is_empty() {
        return None;
    }
    let mut x = x.to_string();
    for (from, to, t) in out.into_iter().rev() {
        x.replace_range(from..to, &t);
    }
    Some(x)
}

/// A part of this paragraph between two tags, the tags with it.
fn between<'a>(x: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = x.find(open)?;
    Some(&x[a..x[a..].find(close)? + a + close.len()])
}

fn looks(x: &str, p: &Para) -> String {
    let all = &x[p.from..p.to];
    let all = all.find("<w:r>").or(all.find("<w:r ")).map_or(all, |i| &all[..i]);
    let mut l = between(all, "<w:pPr>", "</w:pPr>").unwrap_or("").to_string();
    // The end of a chapter and a new page belong to the old one.
    for (a, b) in [("<w:sectPr", "</w:sectPr>"), ("<w:pageBreakBefore", ">"), ("<w:rPr>", "</w:rPr>")] {
        if let Some(t) = between(&l, a, b).map(str::to_string) {
            l = l.replacen(&t, "", 1);
        }
    }
    l
}

fn style(x: &str, p: &Para) -> String {
    between(&looks(x, p), "<w:pStyle w:val=\"", "\"/>").unwrap_or("").trim_start_matches("<w:pStyle w:val=\"").trim_end_matches("\"/>").to_lowercase()
}

fn heading(x: &str, p: &Para) -> Option<usize> {
    let s = style(x, p);
    if s == "title" {
        return Some(1);
    }
    let named = ["heading", "berschrift", "titre", "ttulo", "titolo", "kop", "rubrik", "overskrift"].iter().any(|w| s.contains(w));
    named.then(|| s.chars().rev().find_map(|c| c.to_digit(10)).unwrap_or(1) as usize)
}

fn item(x: &str, p: &Para) -> bool {
    looks(x, p).contains("<w:numPr") || style(x, p).contains("list")
}

/// A new paragraph that looks like one that is there.
fn like(x: &str, p: Option<&Para>, words: &str, bold: bool, dot: bool) -> String {
    let (look, run) = match p {
        Some(p) => {
            let first = p.pieces.iter().find(|q| !q.fixed).map_or(p.to, |q| q.from);
            let run = x[p.from..first].rfind("<w:r>").or(x[p.from..first].rfind("<w:r ")).and_then(|i| between(&x[p.from + i..first], "<w:rPr>", "</w:rPr>")).unwrap_or("").to_string();
            // Blue and underlined, for a line that leads nowhere.
            let link = run.contains("yperlink") || x[p.from..first].rfind("<w:hyperlink").is_some_and(|i| !x[p.from + i..first].contains("</w:hyperlink>"));
            (looks(x, p), if link { String::new() } else { run })
        }
        None => Default::default(),
    };
    let strong = |r: &str| {
        if r.contains("<w:b/>") || r.contains("<w:b ") {
            return r.to_string();
        }
        let inner = r.trim_start_matches("<w:rPr>").trim_end_matches("</w:rPr>");
        // Word wants them in this order: style, font, bold.
        let at = ["<w:rStyle", "<w:rFonts"].iter().filter_map(|w| inner.find(w)).max().and_then(|i| inner[i..].find('>').map(|e| i + e + 1)).unwrap_or(0);
        format!("<w:rPr>{}<w:b/>{}</w:rPr>", &inner[..at], &inner[at..])
    };
    let words = if dot { format!("\u{2022} {words}") } else { words.to_string() };
    let runs: String = words.split("**").enumerate().filter(|(_, t)| !t.is_empty()).map(|(i, t)| format!("<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>", if bold || i % 2 == 1 { strong(&run) } else { run.clone() }, escape(t))).collect();
    format!("<w:p>{look}{runs}</w:p>")
}

/// A new line for the document, in the look its kind has there.
fn fresh(x: &str, all: &[Para], near: Option<usize>, is: Is, words: &str) -> String {
    // The nearest before this place, else the first after it.
    let pick = |good: &dyn Fn(&Para) -> bool| {
        let n = near.map_or(all.len(), |n| n + 1);
        let ok = |p: &&Para| !p.copy && !p.cell && !p.text().trim().is_empty() && good(p);
        all[..n].iter().rev().find(ok).or_else(|| all[n..].iter().find(ok))
    };
    let simple = || pick(&|p| heading(x, p).is_none() && !item(x, p)).or_else(|| pick(&|p| heading(x, p).is_none()));
    match is {
        Is::Heading(n) => match pick(&|p| heading(x, p) == Some(n)).or_else(|| pick(&|p| heading(x, p).is_some())) {
            Some(p) => like(x, Some(p), &bare(words), false, false),
            None => like(x, simple(), &bare(words), true, false),
        },
        Is::Item => match pick(&|p| item(x, p)) {
            Some(p) => like(x, Some(p), words, false, false),
            None => like(x, simple(), words, false, true),
        },
        Is::Words => match near.map(|n| &all[n]).filter(|p| heading(x, p).is_none() && !p.cell && !p.text().trim().is_empty()) {
            Some(p) => like(x, Some(p), words, false, false),
            None => like(x, simple(), words, false, false),
        },
    }
}

#[derive(Debug, PartialEq)]
enum No {
    /// Not in this part of the document.
    NotThere,
    /// It can't be done this way, and why.
    Cant(String),
}

fn cant<T>(s: &str) -> Result<T, No> {
    Err(No::Cant(s.to_string()))
}

/// One change in one part of the document.
fn one(x: &str, find: &str, new: &str, every: bool) -> Result<String, No> {
    let all = paras(x).ok_or_else(|| No::Cant("The document is built in a way that can't be changed here.".into()))?;
    let words = |t: &str| t.chars().any(|c| !c.is_whitespace());
    if !words(find) {
        // At the end, before the last page's own settings.
        let Some(end) = x.rfind("</w:body>") else { return Err(No::NotThere) };
        let after = all.iter().filter(|p| !p.copy).map(|p| p.to).max().unwrap_or(0);
        let end = x[after..end].rfind("<w:sectPr").map_or(end, |i| after + i);
        let add: String = lines(new).iter().map(|(is, t)| fresh(x, &all, None, *is, t)).collect();
        return Ok(format!("{}{add}{}", &x[..end], &x[end..]));
    }
    // Words within one line.
    let (f, r) = (find.trim_matches('\n'), new.trim_matches('\n'));
    if !f.contains('\n') && !r.contains('\n') && !(f.trim().starts_with('|') && f.trim().ends_with('|')) {
        let (fl, rl) = (line(f), line(r));
        // As it is written, and without the marks that aren't in the document.
        for (f, r) in [(f.to_string(), r.to_string()), (bare(&fl.1), bare(&rl.1))] {
            // A space at its ends is the person's own, unless nothing has it.
            for (f, r) in [(f.as_str(), r.as_str()), (f.trim(), r.trim())] {
                let want: Vec<char> = f.chars().map(same).collect();
                let hits: Vec<(usize, usize)> = all.iter().enumerate().flat_map(|(i, p)| {
                    let t: Vec<char> = p.pieces.iter().flat_map(|p| p.text.iter().map(|c| same(*c))).collect();
                    let (mut v, mut at) = (Vec::new(), 0);
                    while at + want.len() <= t.len() {
                        if t[at..at + want.len()] == want[..] {
                            v.push((i, at));
                            at += want.len();
                        } else {
                            at += 1;
                        }
                    }
                    v
                }).collect();
                let real = hits.iter().filter(|h| !all[h.0].copy).count();
                if hits.is_empty() {
                    continue;
                }
                if real > 1 && !every {
                    return cant(&format!("\u{201c}{}\u{201d} is there more than once: give more of the words around it.", f.trim()));
                }
                let mut x = x.to_string();
                for (i, at) in hits.iter().rev() {
                    let p = &all[*i];
                    let whole = p.text().trim().chars().count() == f.trim().chars().count();
                    let only_words = !["<w:sectPr", "<w:drawing", "<w:pict", "<w:object"].iter().any(|w| x[p.from..p.to].contains(w));
                    // Later changes in the same paragraph come first, so
                    // `all` still fits what is before them.
                    if whole && !words(r) && !p.cell && only_words && all.iter().filter(|p| !p.cell).count() > 1 {
                        x.replace_range(p.from..p.to, "");
                        continue;
                    }
                    let Some(t) = put(&x, p, *at, at + want.len(), r) else { return cant("There is a line break or a tab in the middle of that: change the words before and after it one by one.") };
                    x = t;
                }
                return Ok(x);
            }
        }
        return Err(No::NotThere);
    }
    // Whole lines: what stays at the top and the bottom stays as it is.
    let (f, r) = (lines(f), lines(r));
    let full: Vec<usize> = (0..all.len()).filter(|i| !all[*i].copy && words(&all[*i].text())).collect();
    let is = |i: usize, t: &str| { let p = plain(&all[i].text()); p == plain(t) || p == plain(&bare(t)) };
    let at: Vec<usize> = (0..(full.len() + 1).saturating_sub(f.len())).filter(|k| f.iter().enumerate().all(|(j, l)| is(full[k + j], &l.1))).collect();
    let k = match at[..] {
        [] => return if f.len() > 1 && full.iter().any(|i| is(*i, &f[0].1)) { cant("These lines don't stand together like that. Change them one by one.") } else { Err(No::NotThere) },
        [k] => k,
        _ => return cant("These lines are there more than once: give one more line around them."),
    };
    let alike = |a: &(Is, String), b: &(Is, String)| plain(&bare(&a.1)) == plain(&bare(&b.1));
    let head = f.iter().zip(&r).take_while(|(a, b)| alike(a, b)).count();
    let tail = f[head..].iter().rev().zip(r[head..].iter().rev()).take_while(|(a, b)| alike(a, b)).count();
    let (old, new) = (&f[head..f.len() - tail], &r[head..r.len() - tail]);
    let both = old.len().min(new.len());
    let mine: Vec<usize> = (0..old.len()).map(|j| full[k + head + j]).collect();
    if old.len() != new.len() && mine.iter().chain(full.get(k + (head + both).max(1) - 1)).any(|i| all[*i].cell) {
        return cant("A row of a table in a Word document can't be added or taken out this way.");
    }
    let mut x = x.to_string();
    // From the end, so that what is before stays where it was.
    for i in mine[both..].iter().rev() {
        x.replace_range(all[*i].from..all[*i].to, "");
    }
    if new.len() > both {
        // After the last line that is kept or changed, else before the first.
        let near = if head + both > 0 { Some(full[k + head + both - 1]) } else { None };
        let add: String = new[both..].iter().map(|(is, t)| fresh(&x, &all, near.or(Some(full[k])), *is, t)).collect();
        x.insert_str(near.map_or(all[full[k]].from, |n| all[n].to), &add);
    }
    for (i, n) in mine[..both].iter().zip(&new[..both]).rev() {
        let len = all[*i].pieces.iter().map(|p| p.text.len()).sum();
        let Some(t) = put(&x, &all[*i], 0, len, &bare(&n.1)) else { return cant("There is a line break or a tab in the middle of that line: change only the words before or after it.") };
        x = t;
    }
    Ok(x)
}

/// Words side by side in one look.
struct Group {
    pieces: Vec<Piece>,
    look: String,
    /// Another look than most of the stretch.
    other: bool,
}

impl Group {
    fn text(&self) -> String {
        self.pieces.iter().flat_map(|p| p.text.iter()).collect()
    }
}

/// What a paragraph says between its tabs and line breaks.
fn stretches(x: &str, p: &Para) -> Vec<Vec<Group>> {
    let look = |q: &Piece| {
        let before = &x[p.from..q.from];
        let run = before.rfind("<w:r>").max(before.rfind("<w:r "));
        let l = run.and_then(|i| between(&before[i..], "<w:rPr>", "</w:rPr>")).unwrap_or("");
        // Only what somebody made stand out: the size or the font of a word
        // changes all over the place in some documents.
        ["<w:b/>", "<w:b ", "<w:i/>", "<w:i ", "<w:u ", "<w:strike", "<w:highlight", "<w:color ", "<w:shd ", "<w:rStyle ", "<w:vertAlign "].iter().filter_map(|o| between(l, o, ">")).filter(|t| !t.contains("\"0\"") && !t.contains("\"auto\"") && !t.contains("\"none\"")).collect::<String>()
    };
    p.pieces.split(|q| q.fixed).filter(|s| !s.is_empty()).map(|s| {
        let mut out: Vec<Group> = Vec::new();
        for q in s {
            let l = look(q);
            // A space alone goes with what is before it.
            match out.last_mut().filter(|g| g.look == l || q.text.iter().all(|c| c.is_whitespace())) {
                Some(g) => g.pieces.push(q.clone()),
                None => out.push(Group { pieces: vec![q.clone()], look: l, other: false }),
            }
        }
        let size = |l: &str| out.iter().filter(|g| g.look == l).map(|g| g.text().len()).sum::<usize>();
        let most = out.iter().map(|g| g.look.clone()).max_by_key(|l| size(l)).unwrap_or_default();
        out.iter_mut().for_each(|g| g.other = g.look != most);
        out
    }).collect()
}

fn marked(s: &[Group]) -> String {
    s.iter().map(|g| {
        let t = g.text();
        let bare = t.trim();
        if !g.other || bare.is_empty() {
            return t;
        }
        let from = t.find(bare).unwrap_or(0);
        format!("{}**{bare}**{}", &t[..from], &t[from + bare.len()..])
    }).collect()
}

/// New words for each group, by the ** around them. Where these don't fit,
/// everything goes into the look that most of it had.
fn shared_out(s: &[Group], t: &str) -> Vec<String> {
    let mut out = vec![String::new(); s.len()];
    let others: Vec<usize> = (0..s.len()).filter(|i| s[*i].other && !s[*i].text().trim().is_empty()).collect();
    let parts: Vec<&str> = t.split("**").collect();
    let fits = parts.len() == others.len() * 2 + 1 && parts.iter().enumerate().all(|(i, w)| {
        if i % 2 == 1 {
            return true;
        }
        // Between two marked ones: there must be a place for plain words.
        let (from, to) = (if i == 0 { 0 } else { others[i / 2 - 1] + 1 }, others.get(i / 2).copied().unwrap_or(s.len()));
        w.trim().is_empty() || from < to
    });
    if !fits {
        let most = (0..s.len()).filter(|i| !s[*i].other).max_by_key(|i| s[*i].text().len()).unwrap_or(0);
        out[most] = t.replace("**", "");
        return out;
    }
    for (i, w) in parts.iter().enumerate() {
        if i % 2 == 1 {
            out[others[i / 2]] += w;
        } else {
            let (from, to) = (if i == 0 { 0 } else { others[i / 2 - 1] + 1 }, others.get(i / 2).copied().unwrap_or(s.len()));
            // A space between two looks without a place goes to the one before.
            let at = if from < to { from } else { from.saturating_sub(1) };
            out[at] += w;
        }
    }
    out
}

/// A Word document opened to be changed.
pub struct Word {
    files: Vec<(String, Vec<u8>)>,
}

impl Word {
    pub fn open(b: &[u8]) -> Option<Word> {
        let files = unzip(b)?;
        let w = Word { files };
        // One that is read and comes out as nothing isn't touched.
        w.parts().next().filter(|(n, _)| *n == "word/document.xml").and_then(|(_, x)| paras(x))?;
        Some(w)
    }

    /// The document itself first, then what stands at the top and the bottom
    /// of its pages.
    fn parts(&self) -> impl Iterator<Item = (&str, &str)> {
        let is = |n: &str| n == "word/document.xml";
        let rest = |n: &str| n.ends_with(".xml") && ["word/header", "word/footer", "word/footnotes", "word/endnotes"].iter().any(|w| n.starts_with(w));
        let text = |f: &'_ (String, Vec<u8>)| -> bool { std::str::from_utf8(&f.1).is_ok() };
        self.files.iter().filter(move |f| is(&f.0) && text(f)).chain(self.files.iter().filter(move |f| rest(&f.0) && text(f))).map(|f| (f.0.as_str(), std::str::from_utf8(&f.1).unwrap_or("")))
    }

    /// Its words, a line for each paragraph.
    pub fn text(&self) -> String {
        self.parts().filter_map(|(_, x)| Some((x, paras(x)?))).flat_map(|(x, all)| {
            all.iter().filter(|p| !p.copy).map(|p| (p.text(), if p.cell { String::new() } else { heading(x, p).map(|n| format!("{} ", "#".repeat(n))).unwrap_or(if item(x, p) { "- ".into() } else { String::new() }) })).filter(|t| !t.0.trim().is_empty()).map(|(t, m)| format!("{m}{}\n", t.trim())).collect::<Vec<_>>()
        }).collect()
    }

    /// `new` for `find`, once or wherever it stands. Err says what to do.
    pub fn change(&mut self, find: &str, new: &str, every: bool) -> Result<(), String> {
        let names: Vec<String> = self.parts().map(|p| p.0.to_string()).collect();
        let mut done = false;
        for n in names {
            let Some(f) = self.files.iter_mut().find(|f| f.0 == n) else { continue };
            match one(std::str::from_utf8(&f.1).unwrap_or(""), find, new, every) {
                Ok(x) => {
                    // What can't be read again isn't handed over.
                    if paras(&x).is_none() {
                        return Err("That would break the document.".into());
                    }
                    f.1 = x.into_bytes();
                    done = true;
                    if !every {
                        return Ok(());
                    }
                }
                Err(No::NotThere) => {}
                Err(No::Cant(e)) => return Err(e),
            }
        }
        if done { Ok(()) } else { Err(format!("\u{201c}{}\u{201d} isn't in the file. Copy the words exactly as they are.", find.trim().chars().take(60).collect::<String>())) }
    }

    /// Every stretch of words, for a translation: between two tabs or line
    /// breaks, with ** around what looks unlike the rest of it.
    pub fn units(&self) -> Vec<String> {
        self.parts().filter_map(|(_, x)| Some(paras(x)?.iter().flat_map(|p| stretches(x, p)).map(|s| marked(&s)).collect::<Vec<_>>())).flatten().collect()
    }

    /// The same stretches with other words, each in the look it had.
    pub fn fill(&mut self, new: &[String]) -> Result<(), String> {
        let names: Vec<String> = self.parts().map(|p| p.0.to_string()).collect();
        let mut new = new.iter();
        for n in names {
            let Some(f) = self.files.iter_mut().find(|f| f.0 == n) else { continue };
            let Some((x, all)) = std::str::from_utf8(&f.1).ok().and_then(|x| Some((x.to_string(), paras(x)?))) else { continue };
            let mut puts: Vec<(usize, usize, String)> = Vec::new();
            for s in all.iter().flat_map(|p| stretches(&x, p)) {
                let t = new.next().ok_or("The translation is too short.")?;
                if *t == marked(&s) {
                    continue;
                }
                for (g, words) in s.iter().zip(shared_out(&s, t)) {
                    for (i, q) in g.pieces.iter().enumerate() {
                        puts.push((q.from, q.to, format!("<w:t xml:space=\"preserve\">{}</w:t>", if i == 0 { escape(&words) } else { String::new() })));
                    }
                }
            }
            // A box in a paragraph has paragraphs of its own.
            puts.sort_by_key(|p| std::cmp::Reverse(p.0));
            let mut y = x;
            for (from, to, t) in puts {
                y.replace_range(from..to, &t);
            }
            if paras(&y).is_none() {
                return Err("That would break the document.".into());
            }
            f.1 = y.into_bytes();
        }
        Ok(())
    }

    pub fn bytes(&self) -> Vec<u8> {
        zip(&self.files, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"<?xml version="1.0"?><w:document><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/><w:tabs><w:tab w:val="left"/></w:tabs></w:pPr><w:r><w:rPr><w:color w:val="FF0000"/></w:rPr><w:t>Garden club</w:t></w:r></w:p><w:p><w:pPr><w:jc w:val="both"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Lora"/></w:rPr><w:t xml:space="preserve">The swap is on </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:t>March 6</w:t></w:r><w:r><w:t>, in the hall &amp; yard.</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr/></w:pPr><w:r><w:t>Rakes</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr/></w:pPr><w:r><w:t>Seeds</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>Rent</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>900</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p><w:r><w:t>Bye.</w:t></w:r></w:p><w:sectPr><w:pgSz/></w:sectPr></w:body></w:document>"#;

    fn word(x: &str) -> Word {
        Word::open(&zip(&[("[Content_Types].xml".into(), b"<Types/>".to_vec()), ("word/document.xml".into(), x.as_bytes().to_vec()), ("word/footer1.xml".into(), b"<w:ftr><w:p><w:r><w:t>Page 1, 2026</w:t></w:r></w:p></w:ftr>".to_vec())], false)).unwrap()
    }

    fn xml(w: &Word) -> String {
        String::from_utf8(w.files[1].1.clone()).unwrap()
    }

    #[test]
    fn a_translation_keeps_the_look() {
        let mut w = word(DOC);
        let u = w.units();
        assert_eq!(u[1], "The swap is on **March 6**, in the hall & yard.");
        assert_eq!(u.len(), 8);
        w.fill(&u).unwrap();
        assert_eq!(xml(&w), DOC);
        let mut t = u.clone();
        t[0] = "Club de jard\u{ed}n".into();
        t[1] = "El **6 de marzo** es el trueque, en la sala & el patio.".into();
        w.fill(&t).unwrap();
        assert_eq!(w.units(), t);
        assert!(xml(&w).contains("<w:b/></w:rPr><w:t xml:space=\"preserve\">6 de marzo</w:t>"), "{}", xml(&w));
        // The marks got lost: the words are all there, none of them bold.
        t[1] = "El trueque es el 6 de marzo.".into();
        w.fill(&t).unwrap();
        assert_eq!(w.text().lines().nth(1), Some("El trueque es el 6 de marzo."));
    }

    #[test]
    fn only_the_words_change() {
        let mut w = word(DOC);
        assert_eq!(w.text(), "# Garden club\nThe swap is on March 6, in the hall & yard.\n- Rakes\n- Seeds\nRent\n900\nBye.\nPage 1, 2026\n");
        // Over three pieces, each in its own look: only the 6 is another.
        w.change("The swap is on March 6, in", "The swap is on March 13, in", false).unwrap();
        assert_eq!(xml(&w), DOC.replace("<w:t>March 6<", "<w:t xml:space=\"preserve\">March 13<"));
        w.change("hall & yard.", "hall, < 50 people.", false).unwrap();
        assert!(xml(&w).contains(", in the hall, &lt; 50 people.</w:t>"), "{}", xml(&w));
        // A heading and an item as the model has them, and a cell.
        w.change("# Garden club", "# Garden group", false).unwrap();
        w.change("- Rakes", "- Two rakes", false).unwrap();
        w.change("| Rent | 900 |", "| Rent | 950 |", false).unwrap();
        w.change("2026", "2027", false).unwrap();
        assert_eq!(w.text(), "# Garden group\nThe swap is on March 13, in the hall, < 50 people.\n- Two rakes\n- Seeds\nRent\n950\nBye.\nPage 1, 2027\n");
        let again = Word::open(&w.bytes()).unwrap();
        assert_eq!(again.text(), w.text());
    }

    #[test]
    fn lines_come_and_go_in_the_look_that_is_there() {
        let mut w = word(DOC);
        w.change("- Rakes\n- Seeds", "- Rakes\n- Twine\n- Seeds", false).unwrap();
        w.change("Seeds", "", false).unwrap();
        w.change("", "## Next time\nBring **tea** & cups\n- Mugs", false).unwrap();
        assert_eq!(w.text(), "# Garden club\nThe swap is on March 6, in the hall & yard.\n- Rakes\n- Twine\nRent\n900\nBye.\n# Next time\nBring tea & cups\n- Mugs\nPage 1, 2026\n");
        let x = xml(&w);
        assert!(x.contains(r#"<w:p><w:pPr><w:pStyle w:val="ListParagraph"/><w:numPr/></w:pPr><w:r><w:t xml:space="preserve">Twine</w:t></w:r></w:p>"#), "{x}");
        assert!(x.contains(r#"<w:r><w:rPr><w:b/></w:rPr><w:t xml:space="preserve">tea</w:t></w:r>"#) && x.ends_with("</w:p><w:sectPr><w:pgSz/></w:sectPr></w:body></w:document>"), "{x}");
        // "Bye." and a line under it.
        w.change("Bye.", "Bye.\nAna", false).unwrap();
        assert!(w.text().contains("Bye.\nAna\n# Next time"));
    }

    #[test]
    fn what_cannot_be_done_is_said() {
        let mut w = word(&DOC.replace("Bye.", "See you in March").replace("Seeds", "March seeds"));
        let was = xml(&w);
        assert!(w.change("April", "May", false).unwrap_err().contains("isn't in the file"));
        assert!(w.change("March", "May", false).unwrap_err().contains("more than once"));
        assert!(w.change("| Rent | 900 |", "| Rent | 900 |\n| Gym | 35 |", false).unwrap_err().contains("row"));
        assert!(w.change("Rakes\nSee you in March", "x", false).unwrap_err().contains("don't stand together"));
        assert_eq!(xml(&w), was);
        w.change("March", "May", true).unwrap();
        assert_eq!(w.text().matches("May").count(), 3);
        assert!(Word::open(b"not a zip").is_none() && Word::open(&[]).is_none() && Word::open(&vec![b'P'; 70_000]).is_none());
    }

    #[test]
    fn packed_files_are_unpacked() {
        // "hello hello hello hello\n", as zlib packs it, and one kept whole.
        let packed = [0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8, 0x40, 0x27, 0xb9, 0x00];
        assert_eq!(inflate(&packed, 100).as_deref(), Some(&b"hello hello hello hello\n"[..]));
        assert!(inflate(&packed, 10).is_none() && inflate(&packed[..5], 100).is_none() && inflate(&[7], 100).is_none());
        assert_eq!(inflate(&[1, 2, 0, 0xfd, 0xff, b'o', b'k'], 100).as_deref(), Some(&b"ok"[..]));
    }
}
