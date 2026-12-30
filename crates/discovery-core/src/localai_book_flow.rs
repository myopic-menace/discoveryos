//! A PDF's words as text that flows (localai_book.rs makes the EPUB of it).
//! A PDF only says where on the paper each piece of text is printed, so
//! columns, paragraphs, headings, lists and notes are worked out from the
//! places, sizes and fonts. What doesn't come out as plain sentences
//! (tables, formulas, drawings) stays a picture of that part of the page:
//! exactly as printed is better than nearly right. The rules are those of
//! Folio's "Read as text" (PdfFlow.java there), which were tuned on real books.

use crate::localai_doc::esc;
use std::collections::{BTreeMap, HashMap, HashSet};

pub const BOLD: u8 = 1;
pub const ITALIC: u8 = 2;
const SUP: u8 = 4;
const SUB: u8 = 8;
pub const MONO: u8 = 16;
/// Letters of a font made for formulas.
pub const MATH: u8 = 32;

/// A piece of text in one style, in points from the page's top left corner.
#[derive(Clone, Debug, Default)]
pub struct Frag {
    pub x0: f32,
    pub x1: f32,
    /// Where the letters stand.
    pub y: f32,
    pub size: f32,
    pub text: String,
    pub style: u8,
    /// 0 for none, else its place in `Doc::links` plus one.
    pub link: u32,
}

/// Something drawn on a page: where it is, and what it was taken for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pic {
    pub page: usize,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub table: bool,
    /// Its part of the width of the text around it.
    pub of: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    pub frags: Vec<Frag>,
    pub pics: Vec<Pic>,
    /// The part of the page that is shown (a file for the printer has marks outside it).
    pub shown: [f32; 4],
    /// Shown as one picture: a cover, a comic, a page whose letters can't be read.
    pub whole: bool,
    /// How far down the short line above the notes is; 0 for none.
    pub above: f32,
    /// Everything on it is turned from left to right, for a script that runs the other way.
    pub mirrored: bool,
}

#[derive(Clone, Debug)]
pub enum Link {
    Web(String),
    Page(usize),
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub title: String,
    pub depth: usize,
    pub page: usize,
}

#[derive(Default)]
pub struct Doc {
    pub pages: Vec<Page>,
    pub links: Vec<Link>,
    pub outline: Vec<Entry>,
}

/// A line of the book's contents: where it leads.
#[derive(Clone, Debug, PartialEq)]
pub struct Toc {
    pub title: String,
    pub depth: usize,
    pub sec: usize,
    pub id: String,
}

#[derive(Default)]
pub struct Flow {
    /// The body of each file of the book. Pictures are written as `pic(n)`.
    pub sections: Vec<String>,
    pub toc: Vec<Toc>,
    pub pics: Vec<Pic>,
    /// Paragraphs begin with a step in, as in a novel.
    pub indented: bool,
}

/// What stands in a section for the n-th picture until its file has a name.
pub fn pic(n: usize) -> String {
    format!("\u{1}{n}\u{1}")
}

// ---------------------------------------------------------------- the pieces of a page

/// A row of text without a wide space in it, or a picture.
#[derive(Clone, Default)]
struct Seg {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    y: f32,
    size: f32,
    chars: usize,
    frags: Vec<Frag>,
    pic: Option<Pic>,
}

#[derive(Clone, Default)]
struct Line {
    page: usize,
    x0: f32,
    x1: f32,
    y0: f32,
    y1: f32,
    y: f32,
    size: f32,
    text: Vec<char>,
    xs: Vec<f32>,
    style: Vec<u8>,
    link: Vec<u32>,
    bold: bool,
    italic: bool,
    mono: bool,
    math: bool,
    /// A line of a contents page: a name, dots or a wide space, a page number.
    entry: bool,
    /// How many parts with wide spaces between: a row of a table has several.
    parts: usize,
    cells: Vec<[f32; 2]>,
    /// The edges of the column it stands in.
    left: f32,
    right: f32,
    gone: bool,
}

impl Line {
    fn string(&self) -> String {
        self.text.iter().collect()
    }
    fn last(&self) -> char {
        *self.text.last().unwrap_or(&' ')
    }
    fn first(&self) -> char {
        *self.text.first().unwrap_or(&' ')
    }
}

enum Item {
    L(Line),
    P(Pic),
}

impl Item {
    fn line(&self) -> Option<&Line> {
        match self {
            Item::L(l) => Some(l),
            Item::P(_) => None,
        }
    }
    fn y0(&self) -> f32 {
        match self {
            Item::L(l) => l.y0,
            // A picture on the height of a line comes after it.
            Item::P(p) => p.y0 + 2.0,
        }
    }
}

/// Lines under each other that belong together: a column.
#[derive(Default)]
struct Region {
    left: f32,
    right: f32,
    /// The lines end under each other but don't begin so.
    right_set: bool,
    items: Vec<Item>,
}

impl Region {
    fn lines(&self) -> impl Iterator<Item = &Line> {
        self.items.iter().filter_map(|i| i.line())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    P,
    Head,
    List,
    Code,
    Pic,
    Note,
    Lines,
}

struct Block {
    kind: Kind,
    level: usize,
    lines: Vec<Line>,
    pic: Option<Pic>,
    left: f32,
    right: f32,
    size: f32,
    step_in: bool,
    center: bool,
    inset: bool,
    note: String,
    sec: usize,
    ids: Vec<String>,
}

impl Block {
    fn new(kind: Kind) -> Block {
        Block { kind, level: 0, lines: Vec::new(), pic: None, left: 0.0, right: 0.0, size: 0.0, step_in: false, center: false, inset: false, note: String::new(), sec: 0, ids: Vec::new() }
    }
    fn page(&self) -> usize {
        self.lines.first().map(|l| l.page).or(self.pic.map(|p| p.page)).unwrap_or(0)
    }
    fn last_page(&self) -> usize {
        self.lines.last().map(|l| l.page).or(self.pic.map(|p| p.page)).unwrap_or(0)
    }
    fn text(&self) -> String {
        self.lines.iter().map(|l| l.string()).collect::<Vec<_>>().join(" ")
    }
    fn len(&self) -> usize {
        self.lines.iter().map(|l| l.text.len() + 1).sum()
    }
}

// ---------------------------------------------------------------- small readers

const DOTS: &str = "\u{2022}\u{2023}\u{25aa}\u{25e6}\u{25cf}\u{25a0}\u{25a1}\u{25c6}\u{2756}\u{27a2}\u{2713}\u{2751}\u{25fb}\u{2013}\u{2014}*\u{b7}\u{25cb}-";
const SIGNS: &str = "*\u{2020}\u{2021}\u{a7}\u{b6}\u{2016}";
const ENDS: &str = ".!?:\u{201d}\u{2019}\"')";

fn digits(s: &str, most: usize) -> bool {
    !s.is_empty() && s.len() <= most && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_roman(s: &str, most: usize) -> bool {
    !s.is_empty() && s.len() <= most && s.chars().all(|c| "ivxlc".contains(c))
}

fn roman(s: &str) -> i64 {
    let (mut v, mut was) = (0, 0);
    for c in s.chars().rev() {
        let x = match c.to_ascii_lowercase() {
            'i' => 1,
            'v' => 5,
            'x' => 10,
            'l' => 50,
            'c' => 100,
            _ => return 0,
        };
        if x < was {
            v -= x;
        } else {
            v += x;
            was = x;
        }
    }
    v
}

fn to_roman(mut n: i64) -> String {
    let mut s = String::new();
    for (v, r) in [(100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// A page number, in either kind of numbers.
fn page_no(s: &str) -> bool {
    digits(s, 4) || is_roman(s, 7)
}

/// The sign or number a point of a list begins with: "•", "3.", "(b)", "[12]".
fn label(s: &str) -> bool {
    let mut c = s.chars();
    if let (Some(a), None) = (c.next(), c.next()) {
        if DOTS.contains(a) {
            return true;
        }
    }
    if let Some(i) = s.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
        return !i.is_empty() && i.len() <= 8 && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '+');
    }
    let t = s.strip_prefix('(').unwrap_or(s);
    let Some(t) = t.strip_suffix(['.', ')']) else { return false };
    digits(t, 3) || (t.len() == 1 && t.chars().all(|c| c.is_ascii_alphabetic())) || (!t.is_empty() && t.len() <= 5 && t.chars().all(|c| "ivxIVX".contains(c)))
}

/// Where the words begin behind the sign or number of a list, if there is one.
fn bullet(t: &[char]) -> Option<usize> {
    let k = t.iter().take(12).position(|c| *c == ' ')?;
    (k + 1 < t.len() && label(&t[..k].iter().collect::<String>())).then_some(k + 1)
}

/// Lower case, with # for every number: the same for all pages of a book.
fn key(s: &str) -> String {
    let mut out = String::new();
    for w in s.to_lowercase().split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        let bare = w.trim_matches(|c: char| !c.is_alphanumeric());
        if is_roman(bare, 7) {
            out.push_str(&w.replace(bare, "#"));
            continue;
        }
        let mut was = false;
        for c in w.chars() {
            if c.is_ascii_digit() {
                if !was {
                    out.push('#');
                }
                was = true;
            } else {
                out.push(c);
                was = false;
            }
        }
    }
    out
}

fn numbers_in(s: &str) -> Vec<i64> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter_map(|t| if digits(t, 6) { t.parse().ok() } else if is_roman(t, 7) { Some(roman(t)) } else { None }).collect()
}

/// "Day 12", "Recipe 4: Pie": the usual words for a numbered part.
fn numbered_part(s: &str) -> bool {
    const WORDS: &str = " chapter part book day week month lesson unit recipe exercise section step letter poem psalm song story question problem session scene act canto sonnet kapitel teil tag woche lektion rezept \u{fc}bung brief chapitre partie jour semaine le\u{e7}on recette exercice lettre cap\u{ed}tulo parte d\u{ed}a semana lecci\u{f3}n receta carta capitolo giorno settimana lezione ricetta hoofdstuk deel ";
    let s = s.to_lowercase();
    let mut w = s.split(' ');
    let (Some(a), Some(b)) = (w.next(), w.next()) else { return false };
    !a.is_empty() && WORDS.contains(&format!(" {a} ")) && page_no(b.trim_end_matches(['.', ':', '-', '\u{2013}', '\u{2014}']))
}

/// "Chapter Three", "XIV.", "Prologue": a heading by its words alone.
fn named_head(s: &str) -> bool {
    let l = s.trim().to_lowercase();
    if l.chars().count() > 80 {
        return false;
    }
    let bare = l.trim_end_matches('.');
    if matches!(bare, "prologue" | "epilogue" | "preface" | "introduction" | "foreword" | "afterword" | "conclusion" | "appendix" | "acknowledgments" | "acknowledgements" | "contents" | "table of contents" | "bibliography" | "glossary" | "index") {
        return true;
    }
    if s.trim().trim_end_matches('.').chars().all(|c| "IVXLC".contains(c)) && !bare.is_empty() && bare.len() <= 7 {
        return true;
    }
    let mut w = l.split_whitespace();
    let (a, b) = (w.next().unwrap_or(""), w.next().unwrap_or("").trim_end_matches(['.', ':', '-', '\u{2013}', '\u{2014}']));
    const N: &str = " one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty the ";
    matches!(a, "chapter" | "book" | "part" | "section") && !b.is_empty() && (page_no(b) || N.contains(&format!(" {} ", b.split('-').next().unwrap_or(""))))
}

fn letters(s: &str) -> usize {
    s.chars().filter(|c| c.is_alphabetic()).count()
}

fn shouted(s: &str) -> bool {
    s.chars().any(|c| c.is_uppercase()) && !s.chars().any(|c| c.is_lowercase())
}

/// Letters of scripts that are written without spaces.
fn cjk(c: char) -> bool {
    matches!(c as u32, 0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffee)
}

/// The most common of some values, each with its weight, rounded to `1 / per`.
fn most(v: impl Iterator<Item = (f32, usize)>, per: f32) -> (f32, usize) {
    let mut n: BTreeMap<i32, usize> = BTreeMap::new();
    for (x, k) in v {
        *n.entry((x * per).round() as i32).or_default() += k;
    }
    let mut best = (0, 0);
    for (k, c) in n {
        if c > best.1 {
            best = (k, c);
        }
    }
    (best.0 as f32 / per, best.1)
}

// ---------------------------------------------------------------- 1. a page into columns and lines

/// Pieces of text into rows without a wide space.
fn segments(frags: &[Frag]) -> Vec<Seg> {
    let mut f: Vec<&Frag> = frags.iter().filter(|f| !f.text.trim().is_empty()).collect();
    f.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut out: Vec<Seg> = Vec::new();
    let mut i = 0;
    while i < f.len() {
        let mut k = i + 1;
        while k < f.len() && f[k].y - f[k - 1].y < 0.9 && f[k].y - f[i].y < (f[i].size * 0.2).max(1.0) {
            k += 1;
        }
        let mut row = f[i..k].to_vec();
        row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut on: Option<Seg> = None;
        for c in row {
            // Printed twice, a hair apart, to look bold or to give a shadow.
            if on.as_ref().and_then(|s| s.frags.last()).is_some_and(|l| l.text.trim() == c.text.trim() && (l.x0 - c.x0).abs() < c.size * 0.2) {
                continue;
            }
            if let Some(s) = &mut on {
                let (gap, big, less) = (c.x0 - s.x1, c.size.max(s.size), c.size.min(s.size));
                if gap <= big * 0.95 && !(big > less * 1.9 && gap > big * 0.2) {
                    s.x1 = s.x1.max(c.x1);
                    s.size = big;
                    s.chars += c.text.trim().chars().count();
                    s.frags.push(c.clone());
                    continue;
                }
                out.extend(on.take());
            }
            on = Some(Seg { x0: c.x0, x1: c.x1, y: c.y, size: c.size, chars: c.text.trim().chars().count(), frags: vec![c.clone()], ..Default::default() });
        }
        out.extend(on);
        i = k;
    }
    for s in &mut out {
        s.y0 = s.y - s.size * 0.74;
        s.y1 = s.y + s.size * 0.21;
    }
    out
}

fn usual(s: &[Seg], l: &[usize]) -> f32 {
    most(l.iter().map(|&i| (s[i].size, s[i].chars)), 2.0).0
}

fn main_of(s: &[Seg], row: &[usize]) -> usize {
    let w = |i: usize| s[i].chars as f32 * s[i].size;
    row.iter().copied().fold(row[0], |b, i| if w(i) > w(b) { i } else { b })
}

/// What stands on one line.
fn rows(s: &[Seg], l: &[usize]) -> Vec<Vec<usize>> {
    let mut l = l.to_vec();
    l.sort_by(|&a, &b| s[a].y.total_cmp(&s[b].y));
    let mut out: Vec<Vec<usize>> = Vec::new();
    // The large letters make the rows, then the small ones (raised numbers) join them.
    let mut small = Vec::new();
    let us = usual(s, &l);
    for &i in &l {
        if s[i].size < us * 0.8 {
            small.push(i);
            continue;
        }
        match out.last_mut() {
            Some(r) if s[i].y - s[r[0]].y < s[i].size.min(s[r[0]].size) * 0.4 => r.push(i),
            _ => out.push(vec![i]),
        }
    }
    // A few raised letters may be as large as other text here, but not as the line they stand on.
    let raised = |r: &[usize]| {
        r.iter().all(|&i| {
            let a = &s[i];
            a.chars <= 6 && l.iter().any(|&k| {
                let b = &s[k];
                !r.contains(&k) && b.size >= us * 0.8 && a.size < b.size * 0.86 && b.chars > 1 && a.y > b.y - b.size * 0.62 && a.y < b.y + b.size * 0.35 && a.x0 < b.x1 + b.size * 0.5 && a.x1 > b.x0 - b.size * 0.5
            })
        })
    };
    let (up, mut out): (Vec<_>, Vec<_>) = out.into_iter().partition(|r| r.iter().map(|&i| s[i].chars).sum::<usize>() <= 12 && raised(r));
    small.extend(up.into_iter().flatten());
    let big = out.len();
    for i in small {
        let a = &s[i];
        let mut best = None;
        let mut near = f32::MAX;
        for (k, r) in out.iter().enumerate() {
            let touching = r.iter().map(|&q| &s[q]).rfind(|o| a.x0 < o.x1 + o.size * 0.8 && a.x1 > o.x0 - o.size * 0.8);
            let b = touching.unwrap_or(&s[r[0]]);
            let d = a.y - b.y;
            let fits = if k >= big { d.abs() < a.size * 0.4 } else { d < b.size * 0.35 && d > -b.size * 0.62 && touching.is_some() };
            if fits && d.abs() < near {
                near = d.abs();
                best = Some(k);
            }
        }
        match best {
            Some(k) => out[k].push(i),
            None => out.push(vec![i]),
        }
    }
    for r in &mut out {
        r.sort_by(|&a, &b| s[a].x0.total_cmp(&s[b].x0));
    }
    out.sort_by(|a, b| s[main_of(s, a)].y.total_cmp(&s[main_of(s, b)].y));
    out
}

/// Adds a stretch to a list of stretches that don't touch.
fn with(t: &[[f32; 2]], mut a: f32, mut b: f32) -> Vec<[f32; 2]> {
    let mut r = Vec::with_capacity(t.len() + 1);
    let mut put = false;
    for x in t {
        if x[1] < a {
            r.push(*x);
        } else if x[0] > b {
            if !put {
                r.push([a, b]);
                put = true;
            }
            r.push(*x);
        } else {
            a = a.min(x[0]);
            b = b.max(x[1]);
        }
    }
    if !put {
        r.push([a, b]);
    }
    r
}

fn with_all(mut t: Vec<[f32; 2]>, s: &[Seg], l: &[usize]) -> Vec<[f32; 2]> {
    for &i in l {
        t = with(&t, s[i].x0, s[i].x1);
    }
    t
}

fn gaps(t: &[[f32; 2]], least: f32) -> Vec<[f32; 2]> {
    t.windows(2).filter(|w| w[1][0] - w[0][1] >= least).map(|w| [w[0][1], w[1][0]]).collect()
}

/// Cuts a page into parts in the order they are read. Rows that leave the
/// same strip free are columns; a row that crosses it (a title, a wide
/// picture) ends them.
fn order(s: &[Seg], l: Vec<usize>, depth: usize, out: &mut Vec<Vec<usize>>, wide: f32) {
    if l.is_empty() {
        return;
    }
    if depth > 6 || l.len() < 2 {
        out.push(l);
        return;
    }
    let mut l = l;
    l.sort_by(|&a, &b| s[a].y0.total_cmp(&s[b].y0));
    let mut bands: Vec<Vec<usize>> = Vec::new();
    let mut end = f32::MIN;
    for &i in &l {
        if s[i].y0 > end - 0.5 || bands.is_empty() {
            bands.push(Vec::new());
        }
        bands.last_mut().unwrap().push(i);
        end = end.max(s[i].y1);
    }
    let free = (usual(s, &l) * 0.95).max(7.0);
    let mut part: Vec<usize> = Vec::new();
    let mut part_bands: Vec<Vec<usize>> = Vec::new();
    let mut taken: Vec<[f32; 2]> = Vec::new();
    let mut cols = false;
    let mut done: Vec<(Vec<usize>, bool)> = Vec::new();
    for b in bands {
        let mut t = with_all(taken.clone(), s, &b);
        let mut both = !gaps(&t, free).is_empty();
        let alone = !gaps(&with_all(Vec::new(), s, &b), free).is_empty();
        if !part.is_empty() && !both && (cols || alone) {
            let mut next: Vec<usize> = Vec::new();
            t = with_all(Vec::new(), s, &b);
            both = alone;
            // Lines above that stand in one of the columns belong to it: the other begins lower.
            let loose = !cols || columns(s, &part, free, wide).is_none();
            while loose {
                let Some(up) = part_bands.last() else { break };
                let u = with_all(t.clone(), s, up);
                if gaps(&u, free).is_empty() {
                    break;
                }
                t = u;
                let mut n = part_bands.pop().unwrap();
                n.append(&mut next);
                next = n;
            }
            if !part_bands.is_empty() {
                done.push((part_bands.concat(), cols && !loose));
            }
            part_bands.clear();
            if !next.is_empty() {
                part_bands.push(next.clone());
            }
            part = next;
        }
        part.extend(&b);
        part_bands.push(b);
        taken = t;
        cols = both;
    }
    done.push((part, cols));
    let mut run: Vec<usize> = Vec::new();
    for (d, c) in done {
        match c.then(|| columns(s, &d, free, wide)).flatten() {
            None => run.extend(d),
            Some(c) => {
                if !run.is_empty() {
                    out.push(std::mem::take(&mut run));
                }
                for x in c {
                    order(s, x, depth + 1, out, wide);
                }
            }
        }
    }
    if !run.is_empty() {
        out.push(run);
    }
}

/// The columns of a part, or none when what stands side by side isn't
/// running text (a table, a list with its numbers).
fn columns(s: &[Seg], l: &[usize], free: f32, wide: f32) -> Option<Vec<Vec<usize>>> {
    let mut cuts = gaps(&with_all(Vec::new(), s, l), free);
    while !cuts.is_empty() {
        let mut parts: Vec<Vec<usize>> = vec![Vec::new(); cuts.len() + 1];
        for &i in l {
            parts[cuts.iter().take_while(|c| s[i].x0 >= c[1] - 0.1).count()].push(i);
        }
        let Some(weak) = parts.iter().position(|p| !running(s, p, wide)) else {
            return if level(s, &parts) { None } else { Some(parts) };
        };
        // The narrow one belongs to a neighbour: its side with the smaller gap goes.
        if cuts.len() == 1 {
            return None;
        }
        let w = |k: usize| cuts[k][1] - cuts[k][0];
        let drop = if weak == 0 { 0 } else if weak == cuts.len() || w(weak - 1) < w(weak) { weak - 1 } else { weak };
        cuts.remove(drop);
    }
    None
}

/// Does this look like a column of sentences (or hold a picture)?
fn running(s: &[Seg], l: &[usize], wide: f32) -> bool {
    if l.iter().any(|&i| s[i].pic.is_some() && s[i].x1 - s[i].x0 > 40.0) {
        return true;
    }
    let text: Vec<usize> = l.iter().copied().filter(|&i| s[i].pic.is_none()).collect();
    let a = text.iter().map(|&i| s[i].x0).fold(f32::MAX, f32::min);
    let b = text.iter().map(|&i| s[i].x1).fold(f32::MIN, f32::max);
    let n = rows(s, &text).len();
    let chars: usize = text.iter().map(|&i| s[i].chars).sum();
    let sum: f32 = text.iter().map(|&i| s[i].x1 - s[i].x0).sum();
    n >= 3 && b - a > wide * 0.13 && chars as f32 / n as f32 >= 11.0 && sum / n as f32 > (b - a) * 0.5
}

/// Parts whose rows begin at the same heights again and again, with space
/// between: the cells of a table.
fn level(s: &[Seg], parts: &[Vec<usize>]) -> bool {
    let mut starts: Vec<Vec<f32>> = Vec::new();
    for l in parts {
        let (us, mut was, mut n) = (usual(s, l), f32::MIN, 0);
        let mut at = Vec::new();
        for r in rows(s, l) {
            let m = &s[main_of(s, &r)];
            if m.pic.is_some() {
                return false;
            }
            if m.y - was > us * 1.65 {
                at.push(m.y);
            }
            was = m.y;
            n += 1;
        }
        if at.len() < 3 || n > at.len() * 5 {
            return false;
        }
        starts.push(at);
    }
    let of: usize = starts[1..].iter().map(Vec::len).sum();
    let same = starts[1..].iter().flatten().filter(|y| starts[0].iter().any(|v| (*v - **y).abs() < 2.5)).count();
    same >= 3 && same as f32 > of as f32 * 0.7
}

/// A large first letter over two or three lines goes with the first of them.
fn drop_cap(s: &mut [Seg], l: &[usize]) {
    let us = usual(s, l);
    for &i in l {
        let c = s[i].frags.first().and_then(|f| f.text.trim().chars().next()).unwrap_or(' ');
        if s[i].chars > 2 || s[i].size < us * 1.7 || !c.is_alphabetic() {
            continue;
        }
        let a = &s[i];
        let near: Vec<usize> = l.iter().copied().filter(|&k| {
            let o = &s[k];
            k != i && o.pic.is_none() && o.size < a.size * 0.7 && o.x0 > a.x0 && o.x0 < a.x1 + us * 2.5 && o.y > a.y - a.size * 0.8 && o.y < a.y + us * 0.4
        }).collect();
        let Some(&top) = near.iter().min_by(|&&a, &&b| s[a].y.total_cmp(&s[b].y)) else { continue };
        if near.len() < 2 {
            continue;
        }
        let (y, size, y0, y1, x) = (s[top].y, s[top].size, s[top].y0, s[top].y1, s[top].x0);
        let low = s[top].frags[0].text.chars().next().is_some_and(char::is_lowercase);
        let apart = "AIO".contains(c) && low && x - s[i].x1 > us * 0.45;
        let a = &mut s[i];
        (a.y, a.size, a.y0, a.y1) = (y, size, y0, y1);
        a.x1 = if apart { x - us * 0.3 } else { x };
        for f in &mut a.frags {
            (f.y, f.size) = (y, size);
            f.x1 = if apart { x - us * 0.3 } else { x };
            f.text = f.text.trim().to_string();
        }
    }
}

/// The pieces on one line into words.
fn line(row: &[usize], s: &[Seg], page: usize) -> Option<Line> {
    let mut f: Vec<&Frag> = row.iter().flat_map(|&i| s[i].frags.iter()).collect();
    f.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let count = |f: &Frag| f.text.trim().chars().count();
    let size = most(f.iter().map(|f| (f.size, count(f))), 4.0).0;
    let base = f.iter().filter(|f| (f.size - size).abs() < 0.2).max_by_key(|f| count(f)).map(|f| f.y).unwrap_or(f[0].y);
    let mut n = Line { page, size, y: base, x0: f32::MAX, x1: f32::MIN, y0: f32::MAX, y1: f32::MIN, parts: 1, ..Default::default() };
    let (mut all, mut bold, mut italic, mut mono, mut math) = (0, 0, 0, 0, 0);
    let mut end: Option<f32> = None;
    for p in f {
        let mut st = p.style & !MATH;
        if p.size < size * 0.89 && base - p.y > size * 0.14 {
            st |= SUP;
        } else if p.size < size * 0.86 && p.y - base > size * 0.07 {
            st |= SUB;
        }
        let c: Vec<char> = p.text.chars().collect();
        let k = c.len().max(1) as f32;
        let gap = end.map(|e| p.x0 - e);
        if gap.is_some_and(|g| g > p.size.min(size) * 0.16) && n.text.last().is_some_and(|c| *c != ' ') {
            // In a program the space in front says what belongs together.
            let wide = if p.style & MONO != 0 && (n.text.len() < 4 || n.style.last().is_some_and(|s| s & MONO != 0)) { (gap.unwrap_or(0.0) / (p.size * 0.6)).round().clamp(1.0, 40.0) as usize } else { 1 };
            for _ in 0..wide {
                n.push(' ', end.unwrap_or(p.x0), st & n.style.last().copied().unwrap_or(0), 0);
            }
        }
        for (i, &u) in c.iter().enumerate() {
            let x = p.x0 + (p.x1 - p.x0) * i as f32 / k;
            let u = if u.is_whitespace() { ' ' } else { u };
            // Where a word may be cut, inside a line: nothing to see there.
            if n.text.last() == Some(&'\u{ad}') {
                n.pop();
            }
            if u == ' ' && n.text.last().is_none_or(|c| *c == ' ') || (u as u32) < 32 || (127..160).contains(&(u as u32)) || matches!(u, '\u{200b}' | '\u{feff}') {
                continue;
            }
            match u {
                '\u{fb00}'..='\u{fb06}' => ["ff", "fi", "fl", "ffi", "ffl", "st", "st"][u as usize - 0xfb00].chars().for_each(|c| n.push(c, x, st, p.link)),
                _ => {
                    // Accents that are printed on their own, before their letter: "na¨ıve".
                    let on = n.text.last().and_then(|a| "\u{a8}\u{b4}`\u{2c6}\u{2dc}\u{2c7}\u{b8}\u{2da}".chars().position(|c| c == *a)).filter(|k| u.is_alphabetic() && (*k != 2 || n.text.len() > 1 && n.text[n.text.len() - 2].is_alphabetic()));
                    if on.is_some() {
                        n.pop();
                    }
                    n.push(if on.is_some() && u == '\u{131}' { 'i' } else { u }, x, st, p.link);
                    if let Some(k) = on {
                        n.push(['\u{308}', '\u{301}', '\u{300}', '\u{302}', '\u{303}', '\u{30c}', '\u{327}', '\u{30a}'][k], x, st, p.link);
                    }
                }
            }
        }
        let c = count(p);
        all += c;
        bold += if st & BOLD != 0 { c } else { 0 };
        italic += if st & ITALIC != 0 { c } else { 0 };
        mono += if st & MONO != 0 { c } else { 0 };
        math += if p.style & MATH != 0 { c } else { p.text.chars().filter(|c| matches!(*c as u32, 0x2200..=0x22ff) || "=+<>\u{b1}\u{d7}".contains(*c)).count() };
        end = Some(p.x1);
        n.x0 = n.x0.min(p.x0);
        n.x1 = n.x1.max(p.x1);
        n.y0 = n.y0.min(p.y - p.size * 0.76);
        n.y1 = n.y1.max(p.y + p.size * 0.23);
    }
    while n.text.last() == Some(&' ') {
        n.pop();
    }
    if n.text.is_empty() {
        return None;
    }
    n.xs.push(end.unwrap_or(n.x1));
    let all = all.max(1) as f32;
    n.bold = bold as f32 > all * 0.85;
    n.italic = italic as f32 > all * 0.85;
    n.mono = mono as f32 > all * 0.8 && all > 1.0;
    let plain: usize = n.string().split(' ').filter(|w| w.chars().count() > 2 && w.trim_matches(|c: char| ".,;:()\"\u{201c}\u{201d}".contains(c)).chars().skip(1).all(|c| c.is_lowercase())).map(|w| w.chars().count()).sum();
    n.math = all > 2.0 && !n.mono && (plain as f32) < all * 0.45 && math as f32 > all * 0.3 && math > 2;
    n.leader();
    Some(n)
}

impl Line {
    fn push(&mut self, c: char, x: f32, st: u8, link: u32) {
        self.text.push(c);
        self.xs.push(x);
        self.style.push(st);
        self.link.push(link);
    }
    fn pop(&mut self) {
        self.text.pop();
        self.xs.pop();
        self.style.pop();
        self.link.pop();
    }
    /// The row of dots that leads to a page number becomes one sign: on a
    /// phone it would fill lines of its own.
    fn leader(&mut self) {
        let dot = |c: char| "._\u{b7}\u{2024}\u{2026}".contains(c);
        let mut i = 1;
        while i < self.text.len() {
            let (mut k, mut dots) = (i, 0);
            while k < self.text.len() && (dot(self.text[k]) || self.text[k] == ' ') {
                dots += dot(self.text[k]) as usize * if self.text[k] == '\u{2026}' { 3 } else { 1 };
                k += 1;
            }
            if dots >= 5 && k < self.text.len() {
                let x = [self.xs[i], self.xs[i], self.xs[k]];
                self.text.splice(i..k, [' ', '\u{2026}', ' ']);
                self.xs.splice(i..k, x);
                self.style.splice(i..k, [0; 3]);
                self.link.splice(i..k, [0; 3]);
                self.entry = true;
                return;
            }
            i = k.max(i + 1);
        }
    }
    /// The words that stand in one of its parts.
    fn cell(&self, c: [f32; 2]) -> String {
        let s: String = (0..self.text.len()).filter(|&i| { let m = (self.xs[i] + self.xs[i + 1]) / 2.0; m >= c[0] - 0.5 && m <= c[1] + 0.5 }).map(|i| self.text[i]).collect();
        s.trim().to_string()
    }
}

/// Do the parts of these rows begin (or end) under each other?
fn under(l: &[Line]) -> bool {
    let (mut same, mut of) = (0, 0);
    for (i, a) in l.iter().enumerate().filter(|(_, a)| a.parts > 1) {
        for c in &a.cells[1..] {
            of += 1;
            same += l.iter().enumerate().any(|(k, b)| k != i && b.parts > 1 && b.cells[1..].iter().any(|d| (d[0] - c[0]).abs() < 2.5 || (d[1] - c[1]).abs() < 2.5 || (d[0] + d[1] - c[0] - c[1]).abs() < 5.0)) as usize;
        }
    }
    of > 0 && same as f32 >= of as f32 * 0.6
}

fn picture<'a>(l: impl Iterator<Item = &'a Line>, page: usize, table: bool, p: &Page) -> Pic {
    let mut q = Pic { page, x0: f32::MAX, y0: f32::MAX, x1: f32::MIN, y1: f32::MIN, table, of: 1.0 };
    for n in l {
        q.x0 = q.x0.min(n.x0 - 2.0);
        q.y0 = q.y0.min(n.y0 - 1.0);
        q.x1 = q.x1.max(n.x1 + 2.0);
        q.y1 = q.y1.max(n.y1 + 1.0);
    }
    (q.x0, q.y0, q.x1, q.y1) = (q.x0.max(p.shown[0]), q.y0.max(p.shown[1]), q.x1.min(p.shown[2]), q.y1.min(p.shown[3]));
    q
}

/// Rows of a part into lines; rows that are a table without lines, and
/// formulas, into pictures.
fn lines(s: &mut [Seg], l: &[usize], page: usize, p: &Page) -> Region {
    let mut out: Vec<Item> = l.iter().filter_map(|&i| s[i].pic).map(Item::P).collect();
    let text: Vec<usize> = l.iter().copied().filter(|&i| s[i].pic.is_none()).collect();
    drop_cap(s, &text);
    let left = text.iter().map(|&i| s[i].x0).fold(f32::MAX, f32::min);
    let right = text.iter().map(|&i| s[i].x1).fold(f32::MIN, f32::max);
    let mut made: Vec<Line> = Vec::new();
    for row in rows(s, &text) {
        let Some(mut n) = line(&row, s, page) else { continue };
        // How many parts it has once numbers in front, page numbers behind and stretched lines are left out.
        let mut cells: Vec<[f32; 2]> = Vec::new();
        for &i in &row {
            cells = with(&cells, s[i].x0 - s[i].size * 0.05, s[i].x1 + s[i].size * 0.05);
        }
        for i in (1..cells.len()).rev() {
            let gap = cells[i][0] - cells[i - 1][1];
            if gap < n.size || gap < n.size * 1.7 && n.x1 > right - n.size * 0.5 && n.x0 < left + n.size * 2.0 {
                cells[i - 1][1] = cells[i][1];
                cells.remove(i);
            }
        }
        n.parts = cells.len();
        if n.parts > 1 {
            let (first, last) = (n.cell(cells[0]), n.cell(cells[cells.len() - 1]));
            if label(&first) || digits(&first.replace('.', ""), 5) {
                n.parts -= 1;
            }
            if page_no(&last) && letters(&n.string()) >= 3 && n.parts == 2 {
                n.entry = cells.len() < 4;
            }
        }
        if n.entry || n.mono {
            n.parts = 1;
        }
        n.cells = cells;
        made.push(n);
    }
    // Three rows or more with their parts under each other.
    let mut i = 0;
    let mut made: Vec<Option<Line>> = made.into_iter().map(Some).collect();
    while i < made.len() {
        let (mut k, mut several, mut one, mut last) = (i, 0, 0, i);
        while k < made.len() {
            let n = made[k].as_ref().unwrap();
            if k > i && n.y - made[k - 1].as_ref().unwrap().y > n.size * 3.2 {
                break;
            }
            if n.parts > 1 {
                several += 1;
                one = 0;
                last = k;
            } else {
                one += 1;
                if several == 0 || one > 2 || n.x1 - n.x0 > (right - left) * 0.75 {
                    break;
                }
            }
            k += 1;
        }
        if several >= 3 {
            let t: Vec<Line> = made[i..=last].iter().flatten().cloned().collect();
            if under(&t) {
                out.push(Item::P(picture(t.iter(), page, true, p)));
                i = last + 1;
                continue;
            }
        }
        let n = made[i].take().unwrap();
        i += 1;
        if !n.math {
            out.push(Item::L(n));
            continue;
        }
        // A formula: with the rows above and below that reach into it (limits, fractions).
        let small = |l: &Line| l.text.len() < 24 && (l.size < n.size * 0.85 || l.text.len() < 8) && !l.string().split(|c: char| !c.is_lowercase()).any(|w| w.len() > 3);
        let mut f = vec![n.clone()];
        while i < made.len() && made[i].as_ref().is_some_and(|l| (l.math || small(l)) && l.y0 < f.last().unwrap().y1 + n.size * 0.45) {
            f.extend(made[i].take());
            i += 1;
        }
        while matches!(out.last(), Some(Item::L(l)) if small(l) && l.y1 > n.y0 - n.size * 0.3) {
            if let Some(Item::L(l)) = out.pop() {
                f.push(l);
            }
        }
        out.push(Item::P(picture(f.iter(), page, false, p)));
    }
    out.sort_by(|a, b| a.y0().total_cmp(&b.y0()));
    let mut r = Region { left: f32::MAX, right: f32::MIN, right_set: false, items: out };
    for i in &mut r.items {
        let (a, b) = match i {
            Item::L(l) => (l.x0, l.x1),
            Item::P(q) => {
                q.of = ((q.x1 - q.x0) / (right.max(q.x1) - left.min(q.x0)).max(1.0)).min(1.0);
                (q.x0, q.x1)
            }
        };
        r.left = r.left.min(a);
        r.right = r.right.max(b);
    }
    r
}

/// The words along the edges of a chart (years, amounts) are part of it.
fn with_labels(q: &mut Pic, s: &[Seg]) {
    if q.x1 - q.x0 < 60.0 || q.y1 - q.y0 < 40.0 {
        return;
    }
    let short = |i: &usize| s[*i].pic.is_none() && s[*i].chars > 0 && s[*i].chars <= 14;
    let at = *q;
    // A row of them just under or over it.
    for i in (0..s.len()).filter(short) {
        let a = &s[i];
        let reach = a.size * 1.6;
        let near = a.y0 >= at.y1 - 2.0 && a.y0 < at.y1 + reach || a.y1 <= at.y0 + 2.0 && a.y1 > at.y0 - reach;
        if !near {
            continue;
        }
        let row: Vec<usize> = (0..s.len()).filter(|&k| s[k].pic.is_none() && (s[k].y - a.y).abs() < 1.5 && s[k].x1 > at.x0 - 30.0 && s[k].x0 < at.x1 + 30.0).collect();
        if row.len() >= 3 && row.iter().all(short) {
            for &k in &row {
                (q.x0, q.y0, q.x1, q.y1) = (q.x0.min(s[k].x0 - 1.0), q.y0.min(s[k].y0 - 1.0), q.x1.max(s[k].x1 + 1.0), q.y1.max(s[k].y1 + 1.0));
            }
        }
    }
    // One above the other beside it.
    for left in [true, false] {
        let side: Vec<usize> = (0..s.len()).filter(short).filter(|&i| {
            let a = &s[i];
            let gap = if left { at.x0 - a.x1 } else { a.x0 - at.x1 };
            gap > -2.0 && gap < a.size * 1.6 && a.y > at.y0 && a.y0 < at.y1 && a.x1 - a.x0 < (at.x1 - at.x0) * 0.4
        }).collect();
        if side.len() >= 3 {
            for k in side {
                (q.x0, q.y0, q.x1, q.y1) = (q.x0.min(s[k].x0 - 1.0), q.y0.min(s[k].y0 - 1.0), q.x1.max(s[k].x1 + 1.0), q.y1.max(s[k].y1 + 1.0));
            }
        }
    }
}

/// Does a box hold a table rather than a drawing or a frame around text?
fn holds_table(s: &[Seg], inside: &[usize]) -> bool {
    let r = rows(s, inside);
    let several = r.iter().filter(|r| r.len() > 1).count();
    let longest = inside.iter().map(|&i| s[i].x1 - s[i].x0).fold(0.0, f32::max);
    // Two columns of a page inside a frame are no table.
    let prose = r.len() > 14 && several as f32 > r.len() as f32 * 0.6 && longest > 150.0;
    several >= 2 && several as f32 >= r.len() as f32 * 0.34 && !prose
}

fn split(p: &Page, page: usize) -> Vec<Region> {
    if p.whole {
        let [x0, y0, x1, y1] = p.shown;
        return vec![Region { left: x0, right: x1, right_set: false, items: vec![Item::P(Pic { page, x0, y0, x1, y1, table: false, of: 1.0 })] }];
    }
    let mut segs = segments(&p.frags);
    let mut pics: Vec<Pic> = Vec::new();
    for q in &p.pics {
        let mut q = Pic { page, ..*q };
        with_labels(&mut q, &segs);
        let inside: Vec<usize> = (0..segs.len()).filter(|&i| { let s = &segs[i]; let (x, y) = ((s.x0 + s.x1) / 2.0, (s.y0 + s.y1) / 2.0); s.pic.is_none() && s.chars > 0 && x > q.x0 && x < q.x1 && y > q.y0 && y < q.y1 }).collect();
        q.table = !inside.is_empty() && holds_table(&segs, &inside);
        let n: usize = inside.iter().map(|&i| segs[i].chars).sum();
        let ink: f32 = inside.iter().map(|&i| segs[i].chars as f32 * segs[i].size * segs[i].size * 0.6).sum();
        let full = ink / ((q.x1 - q.x0) * (q.y1 - q.y0)).max(1.0);
        // A frame around paragraphs, or a tint they are printed on, is no picture itself.
        if !q.table && (n > 80 && full > 0.2 || n > 500 && full > 0.12) {
            continue;
        }
        for &i in &inside {
            // The words in a drawing are part of it.
            let s = &mut segs[i];
            (q.x0, q.y0, q.x1, q.y1) = (q.x0.min(s.x0 - 1.0), q.y0.min(s.y0 - 1.0), q.x1.max(s.x1 + 1.0), q.y1.max(s.y1 + 1.0));
            s.chars = 0;
            s.frags.clear();
        }
        pics.push(q);
    }
    segs.retain(|s| !s.frags.is_empty());
    segs.extend(pics.iter().map(|q| Seg { x0: q.x0, y0: q.y0, x1: q.x1, y1: q.y1, pic: Some(*q), ..Default::default() }));
    let mut parts = Vec::new();
    order(&segs, (0..segs.len()).collect(), 0, &mut parts, p.w);
    parts.into_iter().map(|l| lines(&mut segs, &l, page, p)).filter(|r| !r.items.is_empty()).collect()
}

// ---------------------------------------------------------------- 2. what the whole PDF has in common

struct Edge {
    region: usize,
    item: usize,
    top: bool,
    key: String,
    text: String,
    row: usize,
    gap: f32,
    y: f32,
    size: f32,
    odd: bool,
}

struct Maker<'a> {
    doc: &'a Doc,
    pages: Vec<Vec<Region>>,
    labels: Vec<Option<String>>,
    words: HashMap<String, u32>,
    /// The size of most of the text, and the space from line to line, in letters.
    body: f32,
    lead: f32,
    indented: bool,
    /// Paragraphs are set apart by space, so a line that merely ends early ends nothing.
    spaced: bool,
    /// Words are cut at the ends of lines.
    cuts: bool,
    /// Cut words have a hyphen that is only used for that.
    own: bool,
}

fn first_word(l: &Line) -> f32 {
    l.text.iter().position(|c| *c == ' ').map_or(l.x1 - l.x0, |k| l.xs[k] - l.xs[0])
}

/// Is there room at the end of this line for the next word? Then it was ended on purpose.
fn ends_early(l: &Line, right: f32, next: &Line) -> bool {
    right - l.x1 > (first_word(next) + l.size * 0.45).max(l.size * 1.6)
}

fn same_look(a: &Line, b: &Line) -> bool {
    (a.size - b.size).abs() < (a.size * 0.06).max(0.7) && a.mono == b.mono
}

fn centered(l: &Line, r: &Region) -> bool {
    let (a, b) = (l.x0 - r.left, r.right - l.x1);
    a > l.size * 1.2 && b > l.size * 1.2 && (a - b).abs() < (l.size * 0.5).max(3.0)
}

/// Where the words begin behind the sign or number of a list.
fn hang(l: &Line) -> f32 {
    bullet(&l.text).map_or(l.x0, |k| l.xs[k])
}

/// The raised numbers and signs in a line, as from and to.
fn calls(l: &Line) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < l.text.len() {
        let c = l.text[i];
        let up = l.style[i] & SUP != 0;
        let sign = SIGNS.contains(c);
        if !(up && c.is_ascii_digit() || sign && c != '\u{a7}') {
            i += 1;
            continue;
        }
        let mut e = i + 1;
        while e < l.text.len() && (up && l.style[e] & SUP != 0 && l.text[e].is_ascii_digit() || sign && l.text[e] == c) {
            e += 1;
        }
        if e - i <= 3 {
            out.push((i, e));
        }
        i = e;
    }
    out
}

/// The number or sign a note begins with.
fn mark(l: &Line) -> Option<String> {
    let c = l.first();
    let n = if c.is_ascii_digit() { l.text.iter().take_while(|c| c.is_ascii_digit()).count() } else if SIGNS.contains(c) { l.text.iter().take_while(|x| **x == c).count() } else { return None };
    if n > 3 {
        return None;
    }
    let mut e = n;
    if matches!(l.text.get(e), Some('.' | ')')) {
        e += 1;
    }
    let space = l.text.get(e) == Some(&' ');
    let next = *l.text.get(e + space as usize)?;
    if !space && !next.is_alphabetic() && !"\"\u{201c}(".contains(next) {
        return None;
    }
    let up = l.style[0] & SUP != 0;
    (up || next.is_uppercase() || !next.is_alphanumeric() || space).then(|| l.text[..n].iter().collect())
}

fn ends_with_word(l: &Line) -> (String, String) {
    // The cut word at the end of a line, without its hyphen, and all of it since the last space.
    let k = l.text.len() - 1;
    let a = l.text[..k].iter().rposition(|c| !(c.is_alphabetic() || matches!(c, '-' | '\u{2019}'))).map_or(0, |x| x + 1);
    let b = l.text[..k].iter().rposition(|c| *c == ' ').map_or(0, |x| x + 1);
    (l.text[a..k].iter().collect::<String>().to_lowercase(), l.text[b..k].iter().collect::<String>().to_lowercase())
}

impl Maker<'_> {
    fn all(&self) -> impl Iterator<Item = &Line> {
        self.pages.iter().flatten().flat_map(|r| r.lines())
    }

    /// Letters of equal width are program code, or a typewriter's plain
    /// words: those read as any other text.
    fn typed(&mut self) {
        let (mut code, mut prose) = (0, 0);
        let (mut all, mut equal) = (0, 0);
        let mut plain: HashSet<(usize, usize, usize)> = HashSet::new();
        for (p, page) in self.pages.iter().enumerate() {
            for (r, region) in page.iter().enumerate() {
                let mut run: Vec<usize> = Vec::new();
                for i in 0..=region.items.len() {
                    let l = region.items.get(i).and_then(|i| i.line());
                    if let Some(l) = l {
                        all += l.text.len();
                        if l.mono {
                            equal += l.text.len();
                            run.push(i);
                            continue;
                        }
                    }
                    if run.is_empty() {
                        continue;
                    }
                    let (mut signs, mut len) = (0, 0);
                    for c in run.iter().filter_map(|&k| region.items[k].line()).flat_map(|l| &l.text) {
                        len += 1;
                        signs += "{}[]();=<>_|\\$#+&%".contains(*c) as usize;
                    }
                    if (signs as f32) < len as f32 * 0.03 + 1.0 {
                        prose += 1;
                        plain.extend(run.iter().map(|&k| (p, r, k)));
                    } else {
                        code += 1;
                    }
                    run.clear();
                }
            }
        }
        let every = equal as f32 > all as f32 * 0.6 && prose > code || prose > 2 && prose > code;
        for (p, page) in self.pages.iter_mut().enumerate() {
            for (r, region) in page.iter_mut().enumerate() {
                for (k, i) in region.items.iter_mut().enumerate() {
                    let Item::L(l) = i else { continue };
                    if plain.contains(&(p, r, k)) {
                        l.mono = false;
                        l.style.iter_mut().for_each(|s| *s &= !MONO);
                        l.entry |= l.cells.len() == 2 && page_no(&l.cell(l.cells[1])) && letters(&l.string()) >= 3;
                    } else if every && !l.mono {
                        l.style.iter_mut().for_each(|s| *s &= !MONO);
                    }
                }
            }
        }
    }

    fn measure(&mut self) {
        self.body = most(self.all().map(|l| (l.size, l.text.len())), 2.0).0.max(4.0);
        let body = self.body;
        let mut leads: Vec<(f32, usize)> = Vec::new();
        for r in self.pages.iter().flatten() {
            for w in r.items.windows(2) {
                if let (Some(a), Some(b)) = (w[0].line(), w[1].line()) {
                    if (a.size - body).abs() < 0.6 && (b.size - body).abs() < 0.6 && b.y > a.y && b.y - a.y < body * 2.5 {
                        leads.push(((b.y - a.y) / body, 1));
                    }
                }
            }
        }
        let (lead, n) = most(leads.into_iter(), 20.0);
        self.lead = if n == 0 { 1.2 } else { lead.clamp(1.0, 2.4) };
        let mut words: HashMap<String, u32> = HashMap::new();
        for l in self.all() {
            let s = l.string();
            let t: Vec<&str> = s.split(|c: char| !(c.is_alphabetic() || matches!(c, '\u{2019}' | '\'' | '-'))).collect();
            for (x, w) in t.iter().enumerate() {
                // The first may be the second half of a cut word, unless it has a hyphen of its own.
                if (x > 0 || w.contains('-')) && w.chars().count() > 3 && !(x == t.len() - 1 && w.ends_with('-')) {
                    *words.entry(w.to_lowercase()).or_default() += 1;
                }
            }
        }
        // Does this PDF cut words at the end of a line at all?
        self.cuts = self.pages.iter().flatten().flat_map(|r| r.items.windows(2)).any(|w| {
            let (Some(a), Some(b)) = (w[0].line(), w[1].line()) else { return false };
            if a.text.len() < 2 || !matches!(a.last(), '-' | '\u{2010}') || !a.text[a.text.len() - 2].is_alphabetic() || !b.first().is_lowercase() {
                return false;
            }
            let x = ends_with_word(a).1;
            let y: String = b.text.iter().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
            words.contains_key(&format!("{x}{y}")) || !words.contains_key(&x) && x.len() < 4 && x.bytes().all(|b| b.is_ascii_lowercase())
        });
        // Programs that cut words with a sign of their own leave the usual hyphen to words that have one.
        let ends = |c: char| self.all().filter(|l| l.last() == c).count();
        self.own = ends('\u{2010}') + ends('\u{ad}') > ends('-');
        self.words = words;
    }

    /// Takes out the lines that belong to the paper: titles and numbers at
    /// the top and bottom of every page.
    fn margins(&mut self) {
        let n = self.pages.len();
        let body = self.body;
        let mut edges: Vec<Vec<Edge>> = Vec::with_capacity(n);
        for (p, page) in self.pages.iter().enumerate() {
            let shown = self.doc.pages[p].shown;
            let high = shown[3] - shown[1];
            let mut all: Vec<(usize, usize, &Line)> = page.iter().enumerate().flat_map(|(r, g)| g.items.iter().enumerate().filter_map(move |(i, x)| x.line().map(|l| (r, i, l)))).collect();
            all.sort_by(|a, b| a.2.y.total_cmp(&b.2.y));
            let mut e = Vec::new();
            for top in [true, false] {
                let (mut row, mut was) = (0, None);
                for k in 0..all.len() {
                    let (r, i, l) = all[if top { k } else { all.len() - 1 - k }];
                    if was.is_some_and(|w: f32| (l.y - w).abs() > 3.0) {
                        row += 1;
                    }
                    was = Some(l.y);
                    let at = l.y - shown[1];
                    if row > 2 || top && at > high * 0.2 || !top && at < high * 0.8 {
                        break;
                    }
                    let text = l.string();
                    // How much space there is towards the text.
                    let gap = all.iter().filter(|o| if top { o.2.y > l.y + 3.0 } else { o.2.y < l.y - 3.0 }).map(|o| (o.2.y - l.y).abs()).fold(f32::MAX, f32::min);
                    let numbered = text.split(' ').next().is_some_and(|w| digits(w, 4)) || text.rsplit(' ').next().is_some_and(|w| digits(w, 4));
                    e.push(Edge { region: r, item: i, top, key: key(&text), row, gap, y: if top { l.y } else { shown[3] - l.y }, size: l.size, odd: (l.size - body).abs() > 0.7 || l.italic || l.bold || shouted(&text) || numbered, text });
                }
            }
            edges.push(e);
        }
        self.numbers(&edges);
        let mut gone: Vec<(usize, usize, usize)> = Vec::new();
        for p in 0..n {
            for e in &edges[p] {
                let told = self.told(e, p);
                let (mut like, mut spot, mut near) = (0, 0, 0);
                for q in p.saturating_sub(6)..(p + 7).min(n) {
                    if q == p {
                        continue;
                    }
                    near += 1;
                    let (mut a, mut b) = (false, false);
                    for o in edges[q].iter().filter(|o| o.top == e.top) {
                        let dy = (o.y - e.y).abs();
                        a |= dy < 5.0 && o.key == e.key && (o.text.eq_ignore_ascii_case(&e.text) || !told && counts(&e.text, &o.text, q as i64 - p as i64));
                        b |= dy < 2.5 && (o.size - e.size).abs() < 0.6 && o.row == e.row;
                    }
                    like += a as usize;
                    spot += b as usize;
                }
                let mut out = like >= 2 || like == 1 && near <= 3;
                // The chapter's name changes, but it stands apart in a place that every page keeps for it.
                out |= !told && e.row == 0 && spot as f32 >= (near as f32 * 0.3).max(2.0) && e.odd && e.gap > e.size * (self.lead * 1.15).max(1.5) && e.text.chars().count() < 110;
                let number = |t: &str| self.labels[p].as_deref().is_some_and(|l| t.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case(l))) || t.split(|c: char| !c.is_alphanumeric()).any(|w| w == (p + 1).to_string());
                let bare: String = e.key.chars().filter(|c| !"-\u{2013}\u{2014}\u{b7}|/. ".contains(*c)).collect();
                out |= e.row == 0 && matches!(bare.as_str(), "#" | "page#" | "p#" | "seite#" | "#of#" | "##" | "page#of#" | "#von#" | "seite#von#") && number(&e.text);
                if let Some(l) = &self.labels[p] {
                    let (ends, begins) = (e.text.ends_with(&format!(" {l}")), e.text.starts_with(&format!("{l} ")));
                    out |= !told && e.row == 0 && e.text.chars().count() < 90 && (ends || begins) && (e.odd && !begins || (e.size - body).abs() > 0.7 || e.gap > e.size * self.lead * 1.5);
                }
                if out {
                    gone.push((p, e.region, e.item));
                }
            }
        }
        for (p, r, i) in gone {
            if let Item::L(l) = &mut self.pages[p][r].items[i] {
                l.gone = true;
            }
        }
        for page in &mut self.pages {
            for r in page.iter_mut() {
                r.items.retain(|i| i.line().is_none_or(|l| !l.gone));
                edges_of(r);
            }
            page.retain(|r| !r.items.is_empty());
        }
        // A short part has no edge of its own: it takes that of a longer one in the same place nearby.
        let known: Vec<Vec<(f32, f32, usize)>> = self.pages.iter().map(|p| p.iter().map(|r| (r.left, r.right, r.lines().count())).collect()).collect();
        for p in 0..n {
            for r in self.pages[p].iter_mut().filter(|r| r.lines().count() < 5) {
                for &(a, b, k) in known[p.saturating_sub(3)..(p + 4).min(n)].iter().flatten() {
                    if k >= 5 && r.left >= a - 3.0 && r.right <= b + 3.0 && r.left < a + (b - a) * 0.4 {
                        r.left = r.left.min(a);
                        r.right = r.right.max(b);
                    }
                }
            }
        }
    }

    /// Words of the book, though they stand where a running title may: large
    /// letters, the name of a numbered part, or a note at the foot.
    fn told(&self, e: &Edge, p: usize) -> bool {
        let s = e.text.trim();
        if e.size > self.body * 1.15 && letters(s) >= 2 {
            return true;
        }
        if e.top {
            // "Chapter 1: Beginnings 6" on page 6 is a running title, "Chapter 6" is not.
            let page = self.labels[p].as_deref().is_some_and(|l| s.split(' ').count() > 3 && s.ends_with(&format!(" {l}")));
            return numbered_part(s) && !page;
        }
        let first = s.split(' ').next().unwrap_or("");
        let note = first.chars().next().is_some_and(|c| SIGNS.contains(c)) || digits(first.trim_end_matches(['.', ')']), 3);
        note && letters(s) > 2 && self.labels[p].as_deref() != Some(first) && first != (p + 1).to_string()
    }

    /// The numbers printed on the pages: those that go up by one from page to page.
    fn numbers(&mut self, edges: &[Vec<Edge>]) {
        let n = edges.len();
        let at = |p: usize, small: bool| -> HashSet<i64> { edges[p].iter().flat_map(|e| ends(&e.text, small)).map(|v| v - p as i64).collect() };
        let vote = |r: std::ops::Range<usize>, small: bool| {
            let mut v: BTreeMap<i64, usize> = BTreeMap::new();
            r.flat_map(|p| at(p, small)).for_each(|d| *v.entry(d).or_default() += 1);
            v.into_iter().fold((0, 0), |b, x| if x.1 > b.1 { x } else { b })
        };
        let (best, by) = vote(0..n, false);
        if by < 3 || (by as f32) < n as f32 * 0.25 {
            return;
        }
        let Some(first) = (0..n).find(|&p| at(p, false).contains(&best)) else { return };
        for p in first..n {
            self.labels[p] = Some((p as i64 + best).to_string());
        }
        // The pages before may have small Roman numbers.
        let (small, by) = vote(0..first, true);
        for p in 0..first {
            let v = p as i64 + if by >= 2 { small } else { best };
            if v > 0 {
                self.labels[p] = Some(if by >= 2 { to_roman(v) } else { v.to_string() });
            }
        }
    }
}

/// Two lines that differ in their numbers: does one of those go up with the
/// pages, as a page number does?
fn counts(a: &str, b: &str, pages: i64) -> bool {
    numbers_in(a).iter().zip(numbers_in(b)).any(|(x, y)| y - x == pages || y - x == pages * 2)
}

/// The numbers at either end of a line.
fn ends(s: &str, small: bool) -> Vec<i64> {
    let t: Vec<&str> = s.split([' ', '|', '\u{2022}', '\u{b7}', '\u{2013}', '\u{2014}', '-']).filter(|t| !t.is_empty()).collect();
    t.iter().enumerate().filter(|(k, _)| *k < 2 || *k == t.len() - 1).filter_map(|(_, w)| if small { let w = w.to_lowercase(); is_roman(&w, 8).then(|| roman(&w)) } else { digits(w, 4).then(|| w.parse().ok()).flatten() }).collect()
}

/// The edges of a column, once the lines that aren't its own are out.
fn edges_of(r: &mut Region) {
    let n = r.lines().count();
    if n == 0 {
        return;
    }
    r.left = r.lines().map(|l| l.x0).fold(f32::MAX, f32::min);
    r.right = r.lines().map(|l| l.x1).fold(f32::MIN, f32::max);
    if n < 6 {
        return;
    }
    let (a, b): (Vec<f32>, Vec<f32>) = r.lines().map(|l| (l.x0, l.x1)).unzip();
    let often = |v: &[f32]| v.iter().map(|x| (v.iter().filter(|y| (*y - x).abs() < 1.2).count(), *x)).fold((0, 0.0), |m, x| if x.0 > m.0 { x } else { m });
    let (ends, right) = often(&b);
    let (begins, left) = often(&a);
    let n = n as f32;
    // Where most lines end is the edge, not where one of them sticks out.
    if ends as f32 > n * 0.4 {
        r.right = right + 0.5;
    }
    r.right_set = ends as f32 > n * 0.6 && (begins as f32) < n * 0.3;
    // Unless what stands further out are the first lines or signs of a list.
    if begins as f32 > n * 0.6 && left - r.left > 3.0 && a.iter().filter(|x| **x < left - 3.0).count() <= 3 {
        r.left = left;
    }
}

// ---------------------------------------------------------------- 3. lines into paragraphs

impl Maker<'_> {
    /// Do most paragraphs begin with a step in?
    fn steps(&mut self) {
        let (mut stepped, mut not) = (0, 0);
        for r in self.pages.iter().flatten() {
            for w in r.items.windows(2) {
                let (Some(a), Some(b)) = (w[0].line(), w[1].line()) else { continue };
                if (b.size - self.body).abs() < 0.6 && (a.size - self.body).abs() < 0.6 && (a.x0 - r.left).abs() < 2.0 && r.right - a.x1 > b.size * 3.0 {
                    let (step, down) = (b.x0 - r.left, b.y - a.y);
                    if down < self.body * self.lead * 1.25 && step > b.size * 0.7 && step < b.size * 4.5 {
                        stepped += 1;
                    } else if down > self.body * self.lead * 1.25 && step < 2.0 {
                        not += 1;
                    }
                }
            }
        }
        self.indented = stepped > not && stepped > 2;
        self.spaced = not > stepped * 3 && not > 2;
    }

    fn blocks(&mut self) -> Vec<Block> {
        self.steps();
        let mut out: Vec<Block> = Vec::new();
        // The paragraph that may go on in the next column or on the next page.
        let mut open: Option<usize> = None;
        for p in 0..self.pages.len() {
            let notes = self.notes(p, &mut out);
            for mut r in std::mem::take(&mut self.pages[p]) {
                let beside = beside(&r);
                let (left, right) = (r.left, r.right);
                let items = std::mem::take(&mut r.items);
                let mut items = items.into_iter().peekable();
                let mut b: Option<usize> = None;
                let mut start = true;
                while let Some(it) = items.next() {
                    let mut l = match it {
                        Item::P(q) => {
                            // The same place cut out twice: once shows it all.
                            let again = out.iter().rev().take(4).filter_map(|b| b.pic).any(|o| o.page == q.page && q.x0 >= o.x0 - 1.0 && q.y0 >= o.y0 - 1.0 && q.x1 <= o.x1 + 1.0 && q.y1 <= o.y1 + 1.0);
                            if !again {
                                let mut k = Block::new(Kind::Pic);
                                k.pic = Some(q);
                                out.push(k);
                                open = b.or(open);
                                b = None;
                                start = true;
                            }
                            continue;
                        }
                        Item::L(l) => l,
                    };
                    let next = items.peek().and_then(|i| i.line());
                    // Next to a picture the column is only as wide as the picture leaves it.
                    (r.left, r.right) = (left, right);
                    for (q, a, b) in beside.iter().filter(|(q, ..)| l.y0 < q.y1 && l.y1 > q.y0) {
                        if q.x0 > l.x0 { r.right = r.right.min(*b) } else { r.left = r.left.max(*a) }
                    }
                    (l.left, l.right) = (r.left, r.right);
                    let on = if std::mem::take(&mut start) {
                        match open {
                            Some(o) if self.goes_on(&out[o], &l, &r, next) => Some(o),
                            _ => self.broken(&out, open, &l, &r, next),
                        }
                    } else {
                        b.filter(|&b| !self.begins(&out[b], &l, &r, next))
                    };
                    if let Some(k) = on {
                        out[k].lines.push(l);
                        (out[k].left, out[k].right) = (r.left, r.right);
                        b = Some(k);
                        continue;
                    }
                    let mut k = Block::new(if l.mono { Kind::Code } else { Kind::P });
                    (k.left, k.right, k.size) = (r.left, r.right, l.size);
                    if k.kind == Kind::P && bullet(&l.text).is_some() && (next.is_none_or(|n| n.x0 > l.x0 + l.size * 0.4 || (n.x0 - l.x0).abs() < 1.0 && bullet(&n.text).is_some() || n.y - l.y > l.size * self.lead * 1.25) || "\u{2022}\u{25aa}\u{25cf}\u{25e6}\u{25a0}\u{2023}\u{2756}\u{27a2}".contains(l.first())) {
                        k.kind = Kind::List;
                    }
                    k.step_in = l.x0 > r.left + l.size * 0.7;
                    k.lines.push(l);
                    out.push(k);
                    b = Some(out.len() - 1);
                }
                open = b.or(open);
            }
            out.extend(notes);
        }
        shape(&mut out, self);
        for b in &mut out {
            // A word cut at the end of a paragraph has no second half to be joined to.
            if let Some(c) = b.lines.last_mut().and_then(|l| l.text.last_mut()).filter(|c| **c == '\u{ad}') {
                *c = '-';
            }
        }
        out
    }

    /// The line begins something new, seen from the block above it in the same column.
    fn begins(&self, b: &Block, l: &Line, r: &Region, next: Option<&Line>) -> bool {
        let (Some(was), Some(first)) = (b.lines.last(), b.lines.first()) else { return true };
        if !same_look(was, l) {
            return true;
        }
        let em = l.size;
        let (down, mut usual) = (l.y - was.y, em * self.lead);
        if b.kind == Kind::Code {
            return down > usual * 2.6;
        }
        if (em - self.body).abs() > 0.6 {
            usual = usual.max(em * 1.28);
        }
        // Wide spacing all through (a manuscript) is no break.
        if (down > usual * 1.27 || down < 0.0) && (b.lines.len() < 2 || down > spacing(b) * 1.2) {
            return true;
        }
        let early = ends_early(was, was.right, l);
        if was.bold != l.bold && (was.bold && b.lines.len() <= 3 || l.bold) && early || was.entry || l.entry {
            return true;
        }
        if r.right_set {
            return false;
        }
        let flush = (l.x0 - was.x0).abs() < 1.2;
        // Two lines in a row at the step in, and the next one back at the edge or a new speaker: the first was a paragraph of its own.
        let step = was.x0 - r.left;
        let spoken = ".!?\u{201d}\u{2019}\"'\u{bb}".contains(was.last()) && "\u{201c}\u{2018}\"\u{ab}\u{2014}\u{2013}".contains(l.first());
        if self.indented && flush && b.kind == Kind::P && b.lines.len() == 1 && step > em * 0.7 && step < em * 4.5 && (next.is_none_or(|n| (n.x0 - r.left).abs() < 1.5) || spoken) {
            return true;
        }
        if centered(was, r) && centered(l, r) && !flush {
            return false;
        }
        let list = b.kind == Kind::List;
        let point = bullet(&l.text).is_some();
        if point && (list && l.x0 <= first.x0 + em * 1.5 || early) && !(list && flush && b.lines.len() > 1 && l.x0 > first.x0 + 2.0) {
            return true;
        }
        // Under the first word after a sign or number: the same point of the list.
        if list && !point && (l.x0 - hang(first)).abs() < em * 0.4 {
            return false;
        }
        if early {
            // Lines broken by hand, or never filled: a sentence that isn't over goes on.
            let open = !ENDS.contains(was.last());
            let full = (was.x1 - was.left) / (was.right - was.left).max(1.0);
            let flat = (l.x0 - was.x0).abs() < 1.5;
            // A part set in from both sides has its own right edge: where two of its lines end.
            let near = |a: f32, b: f32| (a - b).abs() < 1.5;
            // Such a part whose first line has a step in.
            if self.indented && b.kind == Kind::P && b.lines.len() == 1 && l.x0 > r.left + em * 0.9 && was.x0 - l.x0 > em * 0.7 && was.x0 - l.x0 < em * 4.5 && near(was.x1, l.x1) {
                return false;
            }
            if flat && was.x0 > r.left + em * 0.9 && (near(was.x1, l.x1) || next.is_some_and(|n| near(was.x1, n.x1) && near(was.x0, n.x0)) || b.lines[..b.lines.len() - 1].iter().any(|x| near(x.x1, was.x1))) {
                return false;
            }
            if !(flat && open && l.first().is_lowercase() && full > 0.45 || flat && self.spaced && full > if open { 0.6 } else { 0.7 }) {
                return true;
            }
        }
        let step = l.x0 - was.x0;
        if step > em * 0.7 {
            // Further in: a new paragraph, unless what follows stays there too (a list or a book list with hanging lines).
            if list && b.lines.len() == 1 {
                return false;
            }
            let stays = next.is_some_and(|n| (n.x0 - l.x0).abs() < 1.5 && same_look(l, n));
            let hangs = b.lines.len() == 1 && (was.x0 - r.left).abs() < 1.5 && (stays || next.is_none_or(|n| n.x0 <= r.left + 1.5 && !self.indented)) && step < em * 4.5 && !(self.indented && next.is_some_and(|n| n.x0 < l.x0 - em * 0.5));
            return !hangs;
        }
        if step < -em * 0.7 {
            return b.lines.len() > 1 || !(b.step_in && -step < em * 5.0) && !list;
        }
        false
    }

    /// Does the paragraph above go on here, at the top of the next column or page?
    fn goes_on(&self, b: &Block, l: &Line, r: &Region, next: Option<&Line>) -> bool {
        let Some(was) = b.lines.last() else { return false };
        if b.kind == Kind::Note || was.bold != l.bold || was.entry || l.entry || !same_look(was, l) {
            return false;
        }
        if b.kind == Kind::Code {
            return l.mono && l.page - was.page <= 1;
        }
        let stays = next.is_some_and(|n| (n.x0 - l.x0).abs() < 1.5);
        let (end, begin) = (was.last(), l.first());
        if l.page - was.page > 2 || centered(l, r) && !(begin.is_lowercase() && stays) {
            return false;
        }
        let em = l.size;
        let mut step = !r.right_set && l.x0 > r.left + em * 0.7 && !stays;
        // A short paragraph at the top with another below it: the one above ended at the edge.
        step |= self.indented && b.kind == Kind::P && !r.right_set && !begin.is_lowercase() && ".!?\u{201d}\u{2019}\"'\u{bb}".contains(end) && l.x0 > r.left + em * 0.7 && l.x0 < r.left + em * 4.5 && was.x0 < b.left + 1.5;
        if end == '-' || end == '\u{ad}' || begin.is_lowercase() {
            return !step || end == '-';
        }
        if step || ends_early(was, b.right, l) || bullet(&l.text).is_some() {
            return false;
        }
        !ENDS.contains(end) || self.indented && (em - self.body).abs() < 0.6 && (b.size - self.body).abs() < 0.6
    }

    /// The paragraph a few blocks back that stopped in the middle of a
    /// sentence, with a picture, a caption or small print set in between.
    fn broken(&self, out: &[Block], open: Option<usize>, l: &Line, r: &Region, next: Option<&Line>) -> Option<usize> {
        if !l.first().is_lowercase() || (l.size - self.body).abs() > 0.6 {
            return None;
        }
        for (i, b) in out.iter().enumerate().rev().take(9) {
            if Some(i) == open || matches!(b.kind, Kind::Pic | Kind::Note) {
                continue;
            }
            let was = b.lines.last()?;
            if was.page + 2 < l.page {
                return None;
            }
            if b.kind == Kind::P && b.len() > 60 && (b.size - self.body).abs() < 0.6 && !".!?:\u{201d}\"".contains(was.last()) && self.goes_on(b, l, r, next) {
                return Some(i);
            }
        }
        None
    }

    /// Is there a raised number like this in the text of the page?
    fn called(&self, page: usize, mark: &str) -> bool {
        self.pages[page].iter().flat_map(|r| r.lines()).any(|l| calls(l).iter().any(|c| c.0 > 0 && l.text[c.0..c.1].iter().collect::<String>() == mark))
    }

    /// The small print at the foot of a page that begins with a number or a
    /// sign: its notes. What goes on from the page before joins that note.
    fn notes(&mut self, page: usize, before: &mut [Block]) -> Vec<Block> {
        let mut out: Vec<Block> = Vec::new();
        let shown = self.doc.pages[page].shown;
        let above = self.doc.pages[page].above;
        for ri in 0..self.pages[page].len() {
            let r = &self.pages[page][ri];
            let n = r.items.len();
            let tail = |f: &dyn Fn(&Line) -> bool| n - r.items.iter().rev().take_while(|i| i.line().is_some_and(f)).count();
            let mut from = tail(&|l| l.size < self.body * 0.93 && !l.mono);
            if above > 0.0 {
                let k = tail(&|l| l.y > above);
                if k < n {
                    from = k;
                }
            }
            if from == n {
                let all = tail(&|_| true);
                from = (all..n).find(|&i| r.items[i].line().is_some_and(|l| l.style[0] & SUP != 0 && mark(l).is_some_and(|m| self.called(page, &m)))).unwrap_or(n);
            }
            let Some(top) = r.items.get(from).and_then(|i| i.line()) else { continue };
            if top.y0 < shown[1] + (shown[3] - shown[1]) * 0.3 {
                continue;
            }
            // Begins where the first number is; what stands before it goes on from the page before.
            let first = (from..n).find(|&i| r.items[i].line().is_some_and(|l| mark(l).is_some()));
            let last = before.iter().rposition(|b| b.kind == Kind::Note).filter(|&i| i + 80 > before.len() && before[i].last_page() + 1 == page);
            match first {
                None => match last {
                    Some(k) if from > 0 && before[k].lines.last().is_some_and(|w| !ends_early(w, before[k].right, top)) => {}
                    _ => continue,
                },
                Some(f) => {
                    if last.is_none() {
                        from = f;
                    }
                    if !self.called(page, &r.items[f].line().and_then(mark).unwrap_or_default()) {
                        continue;
                    }
                }
            }
            let (left, right) = (r.left, r.right);
            for i in self.pages[page][ri].items.split_off(from) {
                let Item::L(mut l) = i else { continue };
                (l.left, l.right) = (left, right);
                match (mark(&l), out.last_mut(), last) {
                    (None, Some(b), _) => b.lines.push(l),
                    (None, None, Some(k)) => before[k].lines.push(l),
                    (m, ..) => {
                        let mut b = Block::new(Kind::Note);
                        (b.note, b.left, b.right, b.size) = (m.unwrap_or_default(), left, right, l.size);
                        b.lines.push(l);
                        out.push(b);
                    }
                }
            }
        }
        self.pages[page].retain(|r| !r.items.is_empty());
        out
    }
}

/// The pictures that lines stand next to, and where those lines begin and end.
fn beside(r: &Region) -> Vec<(Pic, f32, f32)> {
    r.items.iter().filter_map(|i| match i {
        Item::P(q) => {
            let l: Vec<&Line> = r.lines().filter(|l| l.y0 < q.y1 && l.y1 > q.y0 && (l.x1 <= q.x0 + 2.0 || l.x0 >= q.x1 - 2.0)).collect();
            (l.len() > 2).then(|| (*q, l.iter().map(|l| l.x0).fold(f32::MAX, f32::min), l.iter().map(|l| l.x1).fold(f32::MIN, f32::max)))
        }
        _ => None,
    }).collect()
}

fn spacing(b: &Block) -> f32 {
    let d: Vec<f32> = b.lines.windows(2).filter(|w| w[0].page == w[1].page && w[1].y > w[0].y).map(|w| w[1].y - w[0].y).collect();
    if d.is_empty() { f32::MAX } else { d.iter().sum::<f32>() / d.len() as f32 }
}

/// What kind each block is, once all are known: lines kept apart (verse,
/// addresses), in the middle, set in from the side.
fn shape(l: &mut Vec<Block>, m: &Maker) {
    for b in l.iter_mut() {
        if b.kind == Kind::Code && b.lines.len() == 1 {
            b.kind = Kind::P;
        }
        if b.lines.is_empty() || matches!(b.kind, Kind::Note | Kind::Code) {
            continue;
        }
        let (page, em, entry) = (b.lines[0].page, b.lines[0].size, b.lines[0].entry);
        let x: Vec<f32> = b.lines.iter().map(|l| l.x0).collect();
        let least = b.lines.iter().map(|l| l.x0 - l.left).fold(f32::MAX, f32::min);
        let mut mid = b.lines.iter().all(|l| {
            let (a, c) = (l.x0 - l.left, l.right - l.x1);
            l.page == page && a > em * 1.2 && c > em * 1.2 && (a - c).abs() < (em * 0.7).max(4.0)
        });
        if x.len() > 1 && (x[1] - x[0]).abs() < 1.2 || x.len() > 2 && (x[1] - x[2]).abs() < 1.2 {
            mid = false;
        }
        b.center = mid && b.right - b.left > em * 12.0;
        let spread = x.iter().fold(f32::MIN, |a, b| a.max(*b)) - x.iter().fold(f32::MAX, |a, b| a.min(*b));
        b.inset = !b.center && !entry && spread < b.size * 5.0 && b.kind == Kind::P && x.len() > 1 && least > em * 0.9;
    }
    // Short lines one under the other are lines on purpose: a poem, an address, a title page.
    let mut out: Vec<Block> = Vec::with_capacity(l.len());
    for b in l.drain(..) {
        if let (Some(a), true) = (out.last_mut(), b.kind == Kind::P && b.lines.len() == 1) {
            if let (Some(x), Some(y)) = (a.lines.last(), b.lines.first()) {
                let verse = matches!(a.kind, Kind::P | Kind::Lines) && !(a.kind == Kind::P && a.lines.len() > 1) && !x.entry && !y.entry && same_look(x, y) && x.bold == y.bold && x.page == y.page
                    && y.y >= x.y && y.y - x.y <= m.lead.max(1.2) * x.size * 1.27 && a.center == b.center && (x.size - m.body).abs() <= m.body * 0.15
                    && !(m.indented && (x.x0 - y.x0).abs() < 1.0 && y.x0 > a.left + 2.0 && ".!?\u{201d}\"".contains(x.last()));
                if verse {
                    a.kind = Kind::Lines;
                    a.lines.extend(b.lines);
                    continue;
                }
            }
        }
        out.push(b);
    }
    *l = out;
}

// ---------------------------------------------------------------- 4. headings and contents

/// An entry of the contents, and the block or else the page it leads to.
struct Lead {
    title: String,
    depth: usize,
    block: Option<usize>,
    page: usize,
}

fn flat(s: &str) -> String {
    s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

impl Maker<'_> {
    fn headings(&self, l: &mut Vec<Block>) {
        for i in 0..l.len() {
            let b = &l[i];
            let Some(f) = b.lines.first() else { continue };
            if matches!(b.kind, Kind::Note | Kind::Code) || f.entry || b.lines.len() > 5 {
                continue;
            }
            let t = b.text();
            let len = t.chars().count();
            let big = f.size / self.body;
            if big >= 1.12 && len < 260 && (letters(&t) > 0 || digits(t.trim_end_matches('.'), 6)) {
                let level = if big >= 1.7 { 1 } else if big >= 1.35 { 2 } else { 3 };
                (l[i].kind, l[i].level) = (Kind::Head, level);
                continue;
            }
            if big < 0.9 || b.lines.len() > 2 || len > 140 || b.kind == Kind::Lines || letters(&t) < 2 {
                continue;
            }
            let next = l.get(i + 1).filter(|n| !n.lines.is_empty());
            let caps = shouted(&t) && letters(&t) >= 4;
            let bold = b.lines.iter().all(|x| x.bold);
            let slant = b.lines.iter().all(|x| x.italic);
            let named = b.lines.len() == 1 && named_head(&t);
            let ends = ".,;:!".contains(t.chars().last().unwrap_or(' ')) && !named;
            let before = next.is_some_and(|n| !n.lines[0].bold && n.kind != Kind::List || n.kind == Kind::Head);
            let last = b.lines.last().unwrap();
            let room = b.center || next.is_some_and(|n| n.lines[0].page == last.page && n.lines[0].y - last.y > self.body * self.lead * 1.2);
            // "2.1 Methods"
            let numbered = b.kind != Kind::List && b.lines.len() == 1 && t.split_once(' ').is_some_and(|(a, z)| a.contains('.') && a.trim_end_matches('.').split('.').count() > 1 && a.trim_end_matches('.').split('.').all(|x| digits(x, 2)) && z.chars().next().is_some_and(char::is_uppercase) && z.chars().count() < 80);
            let unbroken = next.is_some_and(|n| n.kind != Kind::Lines);
            if numbered && !ends && unbroken || bold && !ends && before || (caps || named) && !ends && room && (unbroken || named && next.is_some()) || slant && b.center && room && !ends && len < 70 && before && next.is_some_and(|n| n.kind == Kind::P && n.lines.len() > 2) {
                (l[i].kind, l[i].level) = (Kind::Head, 4);
            }
        }
        // A heading over two lines may have come as two.
        let mut out: Vec<Block> = Vec::with_capacity(l.len());
        for b in l.drain(..) {
            if let Some(a) = out.last_mut().filter(|a| a.kind == Kind::Head && b.kind == Kind::Head && a.level == b.level) {
                let (x, y) = (a.lines.last().unwrap(), &b.lines[0]);
                let under = a.center && b.center || (x.x0 + x.x1 - y.x0 - y.x1).abs() < a.size * 1.5 || (x.x0 - y.x0).abs() < 2.0 && a.right - x.x1 < a.size * 6.0;
                if under && same_look(x, y) && x.page == y.page && y.y - x.y <= a.size * 1.5 {
                    a.center &= b.center || (x.x0 - y.x0).abs() > 2.0;
                    a.lines.extend(b.lines);
                    continue;
                }
            }
            out.push(b);
        }
        *l = out;
    }

    /// The contents: the PDF's own, each entry led to its heading, or else the headings.
    fn contents(&self, l: &mut [Block]) -> Vec<Lead> {
        let mut out: Vec<Lead> = Vec::new();
        if self.doc.outline.len() >= 2 {
            let mut on: HashMap<usize, Vec<usize>> = HashMap::new();
            for (i, b) in l.iter().enumerate().filter(|(_, b)| b.kind != Kind::Note && !b.lines.is_empty() && b.lines.len() <= 6) {
                on.entry(b.page()).or_default().push(i);
            }
            for o in &self.doc.outline {
                let t = flat(&o.title);
                let mut best: Option<(usize, usize)> = None;
                for &i in (o.page..o.page + 2).filter_map(|p| on.get(&p)).flatten() {
                    if t.is_empty() || best.is_some_and(|b| b.0 >= 4) {
                        break;
                    }
                    let s = flat(&l[i].text());
                    let (a, z) = (s.len().min(t.len()), s.len().max(t.len()));
                    let score = if s == t { 4 } else if s.len() > 3 && (s.ends_with(&t) || t.ends_with(&s)) && a * 2 > z { 3 } else if l[i].kind == Kind::Head && (s.contains(&t) || s.len() > 3 && t.contains(&s)) { 2 } else { 0 };
                    if score > best.map_or(0, |b| b.0) {
                        best = Some((score, i));
                    }
                }
                let mut block = best.map(|b| b.1);
                if let Some((score, i)) = best {
                    if score >= 3 && l[i].kind == Kind::P {
                        (l[i].kind, l[i].level) = (Kind::Head, if o.depth > 0 { 4 } else { 3 });
                    }
                    // A number and its name on two lines: from the first of them.
                    if i > 0 && l[i - 1].kind == Kind::Head && l[i - 1].page() == l[i].page() && l[i - 1].len() < 17 {
                        block = Some(i - 1);
                    }
                }
                out.push(Lead { title: o.title.clone(), depth: o.depth, block, page: o.page });
            }
            return out;
        }
        // Sizes from large to small are the levels; a title page isn't a chapter.
        let many = self.doc.pages.len();
        let real = |b: &Block| b.kind == Kind::Head && flat(&b.text()).chars().count() > 1 && !(b.page() == 0 && many > 20);
        let size = |b: &Block| if b.level == 4 { (self.body * 2.0) as i32 - 1 } else { (b.size * 2.0).round() as i32 };
        let mut levels: BTreeMap<i32, usize> = BTreeMap::new();
        for b in l.iter().filter(|b| real(b)) {
            *levels.entry(-size(b)).or_default() += 1;
        }
        let heads: usize = levels.values().sum();
        if heads < 2 || heads > many * 6 + 10 {
            return out;
        }
        for i in 0..l.len() {
            let b = &l[i];
            if !real(b) {
                continue;
            }
            let depth = levels.iter().take_while(|(k, _)| **k != -size(b)).filter(|(_, n)| **n > 1).count();
            if depth > 2 {
                continue;
            }
            let t = b.text();
            // "Chapter 3" and the name under it are one entry.
            if let Some(was) = out.last_mut().filter(|w| w.block == i.checked_sub(1) && w.title.chars().count() < 20 && (named_head(&w.title) || digits(w.title.trim_end_matches('.'), 3))) {
                was.title = format!("{}: {t}", was.title.trim_end_matches(['.', ':']));
                was.depth = was.depth.min(depth);
                continue;
            }
            let title = if t.chars().count() > 90 { t.chars().take(90).collect::<String>() + "\u{2026}" } else { t };
            out.push(Lead { title, depth, block: Some(i), page: b.page() });
        }
        let least = out.iter().map(|e| e.depth).min().unwrap_or(0);
        out.iter_mut().for_each(|e| e.depth -= least);
        if out.len() < 2 {
            out.clear();
        }
        out
    }
}

/// About as many letters as one file of the book holds at most.
const LONG: usize = 60_000;

/// Which file each block goes in: a chapter each, a long one in several, a short PDF in one.
fn cut(l: &mut [Block], leads: &[Lead]) {
    let all: usize = l.iter().map(Block::len).sum();
    let mut at: HashMap<usize, usize> = HashMap::new();
    for e in leads {
        if let Some(b) = e.block {
            let d = at.entry(b).or_insert(e.depth);
            *d = (*d).min(e.depth);
        }
    }
    let shallow = at.values().copied().min().unwrap_or(0);
    let count = |d: usize| at.values().filter(|x| **x <= d).count();
    // When the first level has only one or two entries (the book's name), the chapters are the next.
    let level = if count(shallow) < 3 && all > LONG { shallow + 1 } else { shallow };
    let tops = count(level);
    let each = tops > 0 && all / tops > 3000;
    let (mut sec, mut size) = (0, 0);
    for (i, b) in l.iter_mut().enumerate() {
        let chapter = at.get(&i).is_some_and(|d| *d <= level) && (each && size > 600 || size > 20_000);
        if i > 0 && all > LONG / 4 && b.kind != Kind::Note && (chapter || size > LONG && (b.kind == Kind::Head || size > LONG * 13 / 10)) {
            sec += 1;
            size = 0;
        }
        b.sec = sec;
        size += b.len() + if b.kind == Kind::Pic { 300 } else { 0 };
    }
}

// ---------------------------------------------------------------- 5. writing it down

struct Writer<'a> {
    m: &'a Maker<'a>,
    out: String,
    /// The pages that have begun, and in which file.
    begun: BTreeMap<usize, usize>,
    /// The notes, and in which file each is.
    notes: HashMap<String, usize>,
    called: HashSet<String>,
    /// Notes at the end of the book or chapter: the block of each, by its page and number.
    late: HashMap<(usize, String), usize>,
    /// In which file each place is that a link leads to from another.
    spots: HashMap<String, usize>,
    pics: Vec<Pic>,
    sec: usize,
}

fn note_id(page: usize, mark: &str) -> String {
    let m: String = mark.chars().map(|c| if c.is_ascii_digit() { c.to_string() } else { format!("{}x", c as u32) }).collect();
    format!("fn{}_{m}", page + 1)
}

/// How long the number is that a note at the end of a book begins with: "12.", "12)", "12 ".
fn late_mark(l: &Line) -> Option<usize> {
    let k = l.text.iter().take_while(|c| c.is_ascii_digit()).count();
    ((1..=4).contains(&k) && l.text.get(k).is_some_and(|c| ".) ".contains(*c) || l.style[0] & SUP != 0)).then_some(k)
}

fn late_id(page: usize, mark: &str) -> String {
    format!("en{}_{mark}", page + 1)
}

impl Writer<'_> {
    /// The note behind a raised number that the PDF links to another page.
    fn late_note(&self, l: &Line, x: usize, y: usize) -> Option<String> {
        let to = l.link[x..y].iter().filter_map(|k| k.checked_sub(1)).find_map(|k| match self.m.doc.links[k as usize] {
            Link::Page(p) => Some(p),
            _ => None,
        })?;
        let mark: String = l.text[x..y].iter().collect();
        // The link may lead to the very end of the page before.
        [to, to + 1].into_iter().find(|p| *p >= l.page && self.late.contains_key(&(*p, mark.clone()))).map(|p| late_id(p, &mark))
    }

    fn anchor(&mut self, page: usize) {
        if let std::collections::btree_map::Entry::Vacant(e) = self.begun.entry(page) {
            e.insert(self.sec);
            self.out.push_str(&format!("<span id=\"pg{}\"></span>", page + 1));
        }
    }

    fn block(&mut self, b: &Block) {
        let ids: String = b.ids.iter().map(|i| format!("<span id=\"{i}\"></span>")).collect();
        if let Some(q) = b.pic {
            let what = if q.table { "Table" } else { "Picture" };
            let wide = (q.of.max(0.12) * 100.0).round();
            self.out.push_str("<div class=\"pic\">");
            self.out.push_str(&ids);
            self.anchor(q.page);
            self.out.push_str(&format!("<img src=\"{}\" alt=\"{what} on page {}\" style=\"width:{wide}%\"/></div>\n", pic(self.pics.len()), q.page + 1));
            self.pics.push(q);
            return;
        }
        let f = &b.lines[0];
        let step = f.x0 > b.left + f.size * 1.6;
        let (open, close) = match b.kind {
            Kind::Head => (format!("<h{}{}>", b.level, if b.center { " class=\"mid\"" } else { "" }), format!("</h{}>", b.level)),
            Kind::Code => ("<pre>".into(), "</pre>".into()),
            Kind::Note => (if b.note.is_empty() { "<aside epub:type=\"footnote\"><p class=\"note\">".into() } else { format!("<aside epub:type=\"footnote\" id=\"{}\"><p class=\"note\">", note_id(f.page, &b.note)) }, "</p></aside>".into()),
            Kind::List => (format!("<p class=\"li{}\">", if step { " in" } else { "" }), "</p>".into()),
            _ if f.entry => (format!("<p class=\"toc{}\">", if f.x0 > b.left + f.size * 0.7 { " in" } else { "" }), "</p>".into()),
            _ => {
                let class = if b.center { " class=\"mid\"" } else if b.inset { " class=\"in\"" } else if b.kind == Kind::Lines { " class=\"lines\"" } else if f.size < self.m.body * 0.9 { " class=\"small\"" } else if self.m.indented && b.lines.len() > 1 && !b.step_in { " class=\"on\"" } else { "" };
                (format!("<p{class}>"), "</p>".into())
            }
        };
        self.out.push_str(&open);
        self.out.push_str(&ids);
        for (i, l) in b.lines.iter().enumerate() {
            let next = b.lines.get(i + 1);
            let mut n = l.text.len();
            let mut join = false;
            if let Some(x) = next.filter(|_| n > 1 && !matches!(b.kind, Kind::Code | Kind::Lines)) {
                (join, n) = self.m.join(l, x);
            }
            if b.kind == Kind::Code {
                let one = letter(l);
                let from = b.lines.iter().filter(|x| x.page == l.page).map(|x| x.x0).fold(f32::MAX, f32::min);
                self.out.push_str(&" ".repeat((((l.x0 - from) / one).round() as usize).min(60)));
            }
            self.line(l, n, b);
            let Some(x) = next else { break };
            match b.kind {
                Kind::Code => {
                    self.out.push('\n');
                    if x.page == l.page && x.y - l.y > l.size * self.m.lead * 1.7 {
                        self.out.push('\n');
                    }
                }
                Kind::Lines => self.out.push_str("<br/>\n"),
                _ if !join => self.out.push(' '),
                _ => {}
            }
        }
        self.out.push_str(&close);
        self.out.push('\n');
    }

    fn line(&mut self, l: &Line, n: usize, b: &Block) {
        self.anchor(l.page);
        // Links and note numbers, letter by letter.
        let mut href: Vec<Option<String>> = vec![None; n];
        let mut raised = vec![false; n];
        // A link inside the PDF is only sure when all of the line is one: many programs draw them a little beside their words.
        let whole = l.link.iter().zip(&l.text).filter(|(k, c)| **k != 0 && **c != ' ').count() * 10 >= l.text.iter().filter(|c| **c != ' ').count() * 7;
        for i in 0..n {
            href[i] = match l.link[i].checked_sub(1).map(|k| &self.m.doc.links[k as usize]) {
                Some(Link::Web(u)) => Some(u.clone()),
                Some(Link::Page(p)) if whole && b.kind != Kind::Note => Some(format!("\u{2}{p}\u{2}")),
                _ => None,
            };
        }
        if b.kind == Kind::Note && !b.note.is_empty() && std::ptr::eq(l, &b.lines[0]) {
            let id = note_id(l.page, &b.note);
            if self.called.contains(&id) {
                let k = b.note.chars().count().min(n);
                href[..k].iter_mut().for_each(|h| *h = Some(format!("#r{id}")));
            }
        }
        let mut refs: HashMap<usize, String> = HashMap::new();
        if !matches!(b.kind, Kind::Note | Kind::Code) {
            for (x, y) in calls(l).into_iter().filter(|c| c.1 <= n) {
                let id = note_id(l.page, &l.text[x..y].iter().collect::<String>());
                if self.notes.get(&id) == Some(&self.sec) {
                    href[x..y].iter_mut().for_each(|h| *h = Some(format!("#{id}")));
                    raised[x..y].iter_mut().for_each(|h| *h = true);
                    if self.called.insert(id.clone()) {
                        refs.insert(x, id);
                    }
                    continue;
                }
                // A number that the PDF links to a note further on.
                let Some(id) = self.late_note(l, x, y) else { continue };
                href[x..y].iter_mut().for_each(|h| *h = Some(format!("\u{2}#{id}\u{2}")));
                raised[x..y].iter_mut().for_each(|h| *h = true);
                if self.called.insert(id.clone()) {
                    self.spots.insert(format!("r{id}"), self.sec);
                    refs.insert(x, id);
                }
            }
        }
        if let Some((id, k)) = b.ids.iter().find(|i| self.called.contains(*i)).zip(late_mark(l)).filter(|_| std::ptr::eq(l, &b.lines[0])) {
            href[..k.min(n)].iter_mut().for_each(|h| *h = Some(format!("\u{2}#r{id}\u{2}")));
        }
        let skip = match b.kind {
            Kind::Head => BOLD | MONO,
            Kind::Code => MONO | SUP | SUB,
            _ => 0,
        };
        const TAGS: [(u8, &str); 5] = [(BOLD, "b"), (ITALIC, "i"), (MONO, "code"), (SUP, "sup"), (SUB, "sub")];
        let (mut st, mut at): (u8, Option<String>) = (0, None);
        for i in 0..=n {
            let (s, h) = if i == n { (0, None) } else { ((l.style[i] & !skip) | if raised[i] { SUP } else { 0 }, href[i].clone()) };
            if s != st || h != at {
                TAGS.iter().rev().filter(|t| st & t.0 != 0).for_each(|t| self.out.push_str(&format!("</{}>", t.1)));
                if h != at {
                    if at.is_some() {
                        self.out.push_str("</a>");
                    }
                    if let Some(h) = &h {
                        let kind = if raised[i] { " epub:type=\"noteref\"" } else { "" };
                        let id = refs.get(&i).map(|i| format!(" id=\"r{i}\"")).unwrap_or_default();
                        // A page's place stands between two signs that `esc` would take away.
                        self.out.push_str(&format!("<a{id}{kind} href=\"{}\">", if h.starts_with('\u{2}') { h.clone() } else { esc(h) }));
                    }
                    at = h;
                }
                TAGS.iter().filter(|t| s & t.0 != 0).for_each(|t| self.out.push_str(&format!("<{}>", t.1)));
                st = s;
            }
            if i == n {
                break;
            }
            self.out.push_str(&esc(&l.text[i].to_string()));
        }
    }
}

/// How wide a letter is in a line where all are equally wide.
fn letter(l: &Line) -> f32 {
    ((l.x1 - l.x0) / l.text.len().max(1) as f32).max(1.0)
}

impl Maker<'_> {
    /// Does the next line's first word belong to this line's last, and how
    /// many letters of this line stay?
    fn join(&self, l: &Line, next: &Line) -> (bool, usize) {
        let n = l.text.len();
        let (end, before, c) = (l.text[n - 1], l.text[n - 2], next.first());
        if end == '\u{ad}' {
            return (true, n - 1);
        }
        if matches!(end, '-' | '\u{2010}') && before.is_alphanumeric() && c.is_alphanumeric() {
            // 1914-1918 keeps it.
            let goes = c.is_alphabetic() && before.is_alphabetic() && if c.is_lowercase() { !self.hyphen_stays(l, next) } else { self.together(l, next) };
            return (true, n - goes as usize);
        }
        (cjk(end) && cjk(c) || end == '\u{2014}' || c == '\u{2014}', n)
    }

    /// A word cut at the end of a line: is its hyphen its own (well-known),
    /// or only there for the cut?
    fn hyphen_stays(&self, a: &Line, b: &Line) -> bool {
        let x = ends_with_word(a).0;
        let y: String = b.text.iter().take_while(|c| c.is_alphabetic() || matches!(c, '\u{2019}' | '-')).collect::<String>().to_lowercase();
        let y = y.trim_end_matches('-').to_string();
        if self.own && a.last() == '-' {
            return true;
        }
        let seen = |w: &str| self.words.get(w).copied().unwrap_or(0);
        let (whole, cut) = (seen(&format!("{x}{y}")), seen(&format!("{x}-{y}")));
        if cut > whole || !self.cuts && whole == 0 {
            return true;
        }
        // The second is only ever set by a program that cuts words.
        if a.last() == '\u{2010}' || whole > 0 {
            return false;
        }
        if y.contains('-') {
            return seen(&x) > 0;
        }
        // Never seen elsewhere: two words that each stand alone in this PDF, neither of them a mere ending.
        const ENDINGS: &str = " able ably less ness ship work works time times hood like ward wards wise side self selves fully over ever thing body where what land ment most ings ally ";
        !x.contains('-') && x.chars().count() > 3 && y.chars().count() > 3 && !ENDINGS.contains(&format!(" {y} ")) && seen(&x) > 0 && seen(&y) > 0 && seen(&x) + seen(&y) > 4
    }

    /// "Trace-" and "Monkey": elsewhere it is written TraceMonkey.
    fn together(&self, a: &Line, b: &Line) -> bool {
        let x = ends_with_word(a).1;
        let y: String = b.text.iter().take_while(|c| c.is_alphabetic()).collect::<String>().to_lowercase();
        self.words.contains_key(&format!("{x}{y}")) && !self.words.contains_key(&format!("{x}-{y}"))
    }
}

/// The whole of it: pages in, the book's files out. `skip`: pages that are
/// left out (the cover, which has a place of its own).
pub fn flow(doc: &Doc, skip: Option<usize>) -> Flow {
    let pages: Vec<Vec<Region>> = doc.pages.iter().enumerate().map(|(i, p)| if Some(i) == skip { Vec::new() } else { split(p, i) }).collect();
    let mut m = Maker { doc, labels: vec![None; pages.len()], pages, words: HashMap::new(), body: 10.0, lead: 1.2, indented: false, spaced: false, cuts: false, own: false };
    m.typed();
    m.measure();
    m.margins();
    let mut blocks = m.blocks();
    m.headings(&mut blocks);
    let leads = m.contents(&mut blocks);
    cut(&mut blocks, &leads);
    for (k, e) in leads.iter().enumerate() {
        if let Some(b) = e.block {
            blocks[b].ids.push(format!("h{k}"));
        }
    }
    // A page may go on in the next file: its notes go where they are called.
    let mut where_called: HashMap<String, usize> = HashMap::new();
    for b in blocks.iter().filter(|b| !matches!(b.kind, Kind::Note | Kind::Code)) {
        for l in &b.lines {
            for (x, y) in calls(l) {
                where_called.entry(note_id(l.page, &l.text[x..y].iter().collect::<String>())).or_insert(b.sec);
            }
        }
    }
    let mut notes: HashMap<String, usize> = HashMap::new();
    for b in blocks.iter_mut().filter(|b| b.kind == Kind::Note && !b.note.is_empty()) {
        let id = note_id(b.page(), &b.note);
        if notes.contains_key(&id) {
            // Two notes with one number on a page: only the first can be led to.
            b.note.clear();
            continue;
        }
        b.sec = where_called.get(&id).copied().unwrap_or(b.sec);
        notes.insert(id, b.sec);
    }
    let mut late: HashMap<(usize, String), usize> = HashMap::new();
    let mut spots: HashMap<String, usize> = HashMap::new();
    for (i, b) in blocks.iter_mut().enumerate().filter(|(_, b)| matches!(b.kind, Kind::P | Kind::List)) {
        let Some(k) = b.lines.first().and_then(late_mark) else { continue };
        let at = (b.page(), b.lines[0].text[..k].iter().collect::<String>());
        if let std::collections::hash_map::Entry::Vacant(e) = late.entry(at) {
            let id = late_id(e.key().0, &e.key().1);
            e.insert(i);
            spots.insert(id.clone(), b.sec);
            b.ids.push(id);
        }
    }
    let mut w = Writer { m: &m, out: String::new(), begun: BTreeMap::new(), notes, called: HashSet::new(), late, spots, pics: Vec::new(), sec: 0 };
    let mut sections: Vec<String> = Vec::new();
    for sec in 0..blocks.iter().map(|b| b.sec + 1).max().unwrap_or(0) {
        w.sec = sec;
        blocks.iter().filter(|b| b.sec == sec && b.kind != Kind::Note).for_each(|b| w.block(b));
        if blocks.iter().any(|b| b.sec == sec && b.kind == Kind::Note) {
            w.out.push_str("<hr/>\n");
            blocks.iter().filter(|b| b.sec == sec && b.kind == Kind::Note).for_each(|b| w.block(b));
        }
        sections.push(std::mem::take(&mut w.out));
    }
    // Where a page begins: an empty one is where the next begins.
    let (begun, spots) = (w.begun, w.spots);
    let place = |p: usize| begun.range(p..).next().or(begun.iter().next_back()).map(|(p, s)| (*s, format!("pg{}", p + 1)));
    for s in &mut sections {
        if s.contains('\u{2}') {
            *s = s.split('\u{2}').enumerate().map(|(i, t)| if i % 2 == 0 { t.to_string() } else { t.strip_prefix('#').map_or_else(|| t.parse().ok().and_then(place), |id| spots.get(id).map(|s| (*s, id.to_string()))).map(|(s, id)| format!("{}#{id}", file(s))).unwrap_or_default() }).collect();
        }
    }
    let toc = leads.iter().enumerate().filter_map(|(k, e)| {
        let (sec, id) = match e.block {
            Some(b) => (blocks[b].sec, format!("h{k}")),
            None => place(e.page)?,
        };
        Some(Toc { title: e.title.clone(), depth: e.depth, sec, id })
    }).collect();
    Flow { sections, toc, pics: w.pics, indented: m.indented }
}

/// The name of the n-th file of the book.
pub fn file(n: usize) -> String {
    format!("part{:03}.xhtml", n + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, y: f32, size: f32, text: &str) -> Frag {
        Frag { x0: x, x1: x + text.chars().count() as f32 * size * 0.5, y, size, text: text.into(), ..Default::default() }
    }

    fn page(frags: Vec<Frag>) -> Page {
        Page { w: 400.0, h: 600.0, frags, shown: [0.0, 0.0, 400.0, 600.0], ..Default::default() }
    }

    fn all(d: &Doc) -> String {
        flow(d, None).sections.concat()
    }

    /// A column of lines, each as wide as it goes but the last.
    fn lines(x: f32, y: f32, l: &[&str]) -> Vec<Frag> {
        l.iter().enumerate().map(|(i, t)| {
            let mut f = at(x, y + i as f32 * 12.0, 10.0, t);
            if i + 1 < l.len() {
                f.x1 = x + 300.0;
            }
            f
        }).collect()
    }

    #[test]
    fn a_paragraph_goes_on_over_the_page_and_a_cut_word_is_one_again() {
        let mut one = lines(50.0, 100.0, &["The orchard stood at the end of the long lane, and nobody had", "walked there since the winter in which the old gar\u{ad}"]);
        one[1].x1 = 350.0;
        let mut two = lines(50.0, 60.0, &["dener had left it to the wind and to the birds of the"]);
        two.extend(lines(50.0, 72.0, &["valley."]));
        two[0].x1 = 350.0;
        let s = all(&Doc { pages: vec![page(one), page(two)], ..Default::default() });
        let plain: String = s.split('<').map(|p| p.split_once('>').map_or(p, |x| x.1)).collect();
        assert!(plain.contains("the old gardener had left it to the wind and to the birds of the valley."), "{s}");
        assert_eq!(s.matches("<p").count(), 1, "{s}");
        // Links to a page find the place where it begins, in the middle of the paragraph.
        assert!(s.contains("id=\"pg2\""), "{s}");
    }

    #[test]
    fn the_title_and_number_of_every_page_go_and_headings_stay() {
        const T: [&str; 6] = ["rain", "bread", "a boat", "two dogs", "the clock", "snow"];
        let pages: Vec<Page> = (0..6).map(|i| {
            let mut f = vec![at(50.0, 30.0, 8.0, &format!("Chapter 1: The Glass Orchard {}", i + 1)), at(195.0, 580.0, 8.0, &(i + 1).to_string())];
            if i % 3 == 0 {
                f.push(at(50.0, 80.0, 18.0, &format!("About {}", T[i])));
            }
            f.extend(lines(50.0, 120.0, &[&format!("This page tells of {} and of what came of it in the end,", T[i]), "though not all of it is true."]));
            page(f)
        }).collect();
        let f = flow(&Doc { pages, ..Default::default() }, None);
        let s = f.sections.concat();
        assert!(!s.contains("Glass Orchard"), "{s}");
        assert!(s.contains("About rain</h") && s.contains("About two dogs</h"), "{s}");
        assert_eq!(f.toc.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["About rain", "About two dogs"]);
        assert_eq!(s.matches("This page tells").count(), 6);
    }

    #[test]
    fn two_columns_are_read_one_after_the_other() {
        let mut f = Vec::new();
        for i in 0..14 {
            for (x, side) in [(40.0, "left"), (215.0, "right")] {
                let mut l = at(x, 80.0 + i as f32 * 12.0, 10.0, &format!("{side}{i} words that run on"));
                l.x1 = x + 145.0;
                f.push(l);
            }
        }
        let s = all(&Doc { pages: vec![page(f)], ..Default::default() });
        let pos = |w: &str| s.find(w).unwrap_or_else(|| panic!("{w}: {s}"));
        assert!(pos("left0 ") < pos("left13 ") && pos("left13 ") < pos("right0 ") && pos("right0 ") < pos("right13 "), "{s}");
    }

    #[test]
    fn a_raised_number_leads_to_its_note_and_back() {
        let mut f = lines(50.0, 100.0, &["Nobody knows who planted the first tree in this place, though", "some say it was the miller"]);
        f.push(Frag { style: 0, ..at(f[1].x1, 108.0, 6.0, "1") });
        f.extend(lines(50.0, 140.0, &["and others that it had always been there, older than the lane", "and older than the mill."]));
        f.push(at(50.0, 520.0, 7.0, "1 So says the parish book of that year."));
        let s = all(&Doc { pages: vec![page(f)], ..Default::default() });
        assert!(s.contains("epub:type=\"noteref\" href=\"#fn1_1\"") && s.contains("<aside epub:type=\"footnote\" id=\"fn1_1\">") && s.contains("href=\"#rfn1_1\""), "{s}");
    }

    #[test]
    fn a_chart_keeps_the_words_along_its_edge() {
        let mut f = lines(50.0, 60.0, &["What each year brought is easy to see when it is drawn like this,", "one bar for each."]);
        f.extend((0..4).map(|i| at(70.0 + i as f32 * 60.0, 260.0, 8.0, &format!("202{i}"))));
        let mut p = page(f);
        p.pics.push(Pic { x0: 60.0, y0: 120.0, x1: 300.0, y1: 250.0, ..Default::default() });
        let got = flow(&Doc { pages: vec![p], ..Default::default() }, None);
        assert!(!got.sections.concat().contains("2021"), "{}", got.sections.concat());
        assert!(got.pics.len() == 1 && got.pics[0].y1 > 258.0, "{:?}", got.pics);
    }

    #[test]
    fn words_of_a_pdf_are_words_and_no_markup() {
        let s = all(&Doc { pages: vec![page(vec![at(50.0, 100.0, 10.0, "<script>alert(1)</script> & \u{1}7\u{1} \u{2}3\u{2}")])], ..Default::default() });
        assert!(s.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp;") && !s.contains('\u{1}') && !s.contains('\u{2}'), "{s}");
    }

    #[test]
    fn accents_printed_before_their_letter() {
        let s = all(&Doc { pages: vec![page(vec![at(50.0, 100.0, 10.0, "a na\u{a8}\u{131}ve caf\u{b4}e")])], ..Default::default() });
        assert!(s.contains("nai\u{308}ve cafe\u{301}"), "{s}");
    }
}
