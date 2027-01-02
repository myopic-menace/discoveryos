//! Slide decks made by Local AI itself (build 5.137), as real PowerPoint
//! files with no office app needed. The model writes the deck as plain
//! Markdown, one slide after another with --- between them, which even small
//! models do well; this lays each slide out by what's on it (a title, a list,
//! columns, big numbers, a table, a chart, a picture, a quote) and sizes the
//! words to fit. Titles, lists, tables and charts are the real things, so
//! they can be changed in PowerPoint or LibreOffice afterwards.

use crate::localai_doc::{self as doc, cells, core_props, bare_table, esc, inline, is_divider, item, picture_line, plain, root_rels, zip, Line, Run, PKG, R_NS, XML};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Chart {
    /// column, bar, line or pie
    pub kind: String,
    pub title: String,
    pub series: Vec<String>,
    pub rows: Vec<(String, Vec<f64>)>,
    /// What stands after each number ("%"), or before it ("$").
    pub unit: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Slide {
    pub title: Line,
    pub paras: Vec<Line>,
    pub items: Vec<(u8, Option<u32>, Line)>,
    pub numbers: Vec<(String, String)>,
    pub columns: Vec<(Line, Vec<(u8, Option<u32>, Line)>)>,
    pub table: Vec<Vec<Line>>,
    pub chart: Option<Chart>,
    pub quote: Line,
    pub picture: Option<(String, String)>,
    pub notes: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Deck {
    pub style: String,
    pub slides: Vec<Slide>,
}

/// How to write a deck, for the model.
pub const HOW: &str = "Call save_file with a name ending in .pptx and the whole deck as its content, in Markdown: slides separated by a line with only ---. The first line may be `style: clean` (or dark, warm, forest). Each slide starts with `# Title` (say the point, not just the topic). First slide: the title and one line under it. After the title use ONE of these: up to 6 short `- bullets`; two or three `### Heading` parts with bullets under each (they become columns); up to 4 lines like `Number: 42% | fewer calls`; a Markdown table (up to 7 rows); `> a quote` then a line `\u{2014} who`; or a chart: ```chart column (or bar, line, pie), then `title: ...`, optional `unit: %`, optional `series: 2025, 2026`, then one line for each bar with its own name, like `Tools: 250` (or `Tools: 250, 310` with two series), then ```. One table or one chart on a slide, always with a `# Title` too. A chart or a picture may stand beside 2 to 4 bullets. A slide with only a title opens a new part. `![what it shows](name.png)` puts in a picture made in this chat. End a slide with `Notes: ...` for what to say. Vary the slides; keep words few. Quotes, sources and figures only from the person or what you know for certain: never make one up.";

pub const STYLES: [(&str, [&str; 11]); 4] = [
    // background, words, card, quiet words, six accents, title-slide background
    ("clean", ["FFFFFF", "1B2533", "F0F4F8", "566579", "1F6FB2", "E07A3F", "2E9E83", "8A63B8", "C9A227", "5B7083", "14324E"]),
    ("dark", ["12161F", "F2F5FA", "1E2532", "A9B4C4", "5CB3F0", "F2A65A", "5FD0B0", "B79CED", "E8C95A", "8FA3B8", "0B0E15"]),
    ("warm", ["FBF7F1", "33261D", "F2E9DC", "75645A", "B4532A", "2F6F73", "D39B2A", "7A4B6A", "6B8E4E", "8C7B6D", "4A2A1C"]),
    ("forest", ["F8FAF6", "1E2B22", "E8EFE4", "57695C", "2F7D4F", "C77D2E", "2D7C95", "8B6BA8", "B9A02E", "6F8577", "173B28"]),
];

// ---------------------------------------------------------------- reading

fn number(s: &str) -> Option<f64> {
    let t: String = s.trim().chars().filter(|c| !matches!(c, ',' | '$' | '%' | '\u{20ac}' | '\u{a3}' | ' ' | '_')).collect();
    t.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn read_chart(head: &str, body: &[&str]) -> Option<Chart> {
    let mut c = Chart { kind: head.split_whitespace().nth(1).unwrap_or("column").to_lowercase(), ..Default::default() };
    if !["bar", "line", "pie"].contains(&c.kind.as_str()) {
        c.kind = if matches!(c.kind.as_str(), "doughnut" | "donut") { "pie".into() } else { "column".into() };
    }
    for l in body {
        let Some((k, v)) = l.rsplit_once(':').filter(|(k, _)| !k.trim().is_empty()) else { continue };
        let (k, v) = (k.trim().trim_start_matches("- "), v.trim());
        match k.to_lowercase().as_str() {
            "title" => c.title = v.into(),
            "unit" => c.unit = v.into(),
            "series" => c.series = v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            _ => {
                if c.unit.is_empty() {
                    c.unit = ["%", "$", "\u{20ac}", "\u{a3}"].iter().find(|u| v.contains(**u)).map(|u| u.to_string()).unwrap_or_default();
                }
                // "1,200" is one number unless there are series to share it out.
                let nums: Vec<f64> = if c.series.len() > 1 { v.split(',').filter_map(number).collect() } else { number(v).into_iter().collect() };
                if !nums.is_empty() {
                    c.rows.push((k.to_string(), nums));
                }
            }
        }
    }
    // Every line called the same, with the names under series: read as meant.
    if c.rows.len() > 1 && c.rows.len() == c.series.len() && c.rows.iter().all(|r| r.0 == c.rows[0].0) {
        for (r, n) in c.rows.iter_mut().zip(std::mem::take(&mut c.series)) {
            r.0 = n;
        }
    }
    // One number each: the names under series are only the labels again.
    if c.series.len() > 1 && c.rows.iter().all(|r| r.1.len() == 1) {
        c.series.clear();
    }
    if c.series.is_empty() {
        c.series.push(if c.title.is_empty() { "Value".into() } else { c.title.clone() });
    }
    let n = c.series.len();
    c.rows.iter_mut().for_each(|r| r.1.resize(n, 0.0));
    c.rows.truncate(24);
    (!c.rows.is_empty()).then_some(c)
}

/// A second big thing on a slide goes on one of its own, under the same title.
fn split(s: &mut Slide, d: &mut Deck) {
    let mut next = Slide { title: s.title.clone(), ..Default::default() };
    if s.columns.last().is_some_and(|c| c.1.is_empty()) {
        next.paras.extend(s.columns.pop().map(|c| c.0));
    }
    d.slides.push(std::mem::replace(s, next));
}

pub fn read(text: &str) -> Deck {
    let mut d = Deck { style: "clean".into(), slides: Vec::new() };
    let mut lines: Vec<&str> = text.lines().collect();
    // The whole deck in a fence, as models like to do.
    if lines.first().is_some_and(|l| matches!(l.trim(), "```" | "```markdown" | "```md")) && lines.len() > 1 && lines.last().is_some_and(|l| l.trim() == "```") {
        lines = lines[1..lines.len() - 1].to_vec();
    }
    let mut s = Slide::default();
    let mut notes = false;
    let mut i = 0;
    let done = |s: &mut Slide, d: &mut Deck| {
        if *s != Slide::default() {
            d.slides.push(std::mem::take(s));
        }
    };
    while i < lines.len() {
        let l = lines[i];
        let t = l.trim();
        i += 1;
        if t.len() >= 3 && t.bytes().all(|b| b == b'-') {
            done(&mut s, &mut d);
            notes = false;
            continue;
        }
        if t.is_empty() {
            continue;
        }
        let low = t.to_lowercase();
        if d.slides.is_empty() && s == Slide::default() {
            if let Some(v) = low.strip_prefix("style:").or(low.strip_prefix("theme:")) {
                if let Some(k) = STYLES.iter().find(|k| v.contains(k.0)) {
                    d.style = k.0.into();
                }
                continue;
            }
        }
        if t.starts_with("```") {
            let from = i;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                i += 1;
            }
            let body = &lines[from..i.min(lines.len())];
            i += 1;
            let head = t.trim_start_matches('`').trim();
            if head.to_lowercase().starts_with("chart") {
                if s.chart.is_some() || !s.table.is_empty() || s.columns.iter().any(|c| !c.1.is_empty()) {
                    split(&mut s, &mut d);
                }
                s.chart = read_chart(head, body);
            } else {
                s.paras.extend(body.iter().map(|b| vec![Run { text: b.to_string(), code: true, ..Default::default() }]));
            }
            continue;
        }
        let hashes = t.bytes().take_while(|b| *b == b'#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            let words = inline(t[hashes..].trim());
            // A new title without --- before it starts a new slide too.
            if hashes <= 2 && !s.title.is_empty() {
                if hashes == 2 && s == (Slide { title: s.title.clone(), ..Default::default() }) {
                    s.paras.push(words);
                    continue;
                }
                done(&mut s, &mut d);
            }
            // A heading after the chart or table opens the next slide.
            if hashes > 2 && !s.title.is_empty() && (s.chart.is_some() || !s.table.is_empty()) {
                done(&mut s, &mut d);
            }
            notes = false;
            if s.title.is_empty() && (hashes <= 2 || s == Slide::default()) {
                s.title = words;
            } else {
                s.columns.push((words, Vec::new()));
            }
            continue;
        }
        let bare = low.trim_start_matches('*');
        if bare.starts_with("notes:") || bare.starts_with("speaker notes:") {
            notes = true;
            s.notes = t.split_once(':').map(|x| x.1.trim_start_matches('*').trim().to_string()).unwrap_or_default();
            continue;
        }
        if notes {
            s.notes.push_str(if s.notes.is_empty() { "" } else { "\n" });
            s.notes.push_str(&plain(&inline(t)));
            continue;
        }
        let num = t.trim_start_matches(['-', '*', ' ']);
        if num.to_lowercase().starts_with("number:") {
            let v = num[7..].trim().trim_start_matches('*');
            let (n, w) = v.split_once('|').unwrap_or((v, ""));
            s.numbers.push((plain(&inline(n)), plain(&inline(w))));
            continue;
        }
        if let Some(p) = picture_line(t) {
            s.picture = Some(p);
            continue;
        }
        if t.contains('|') && i < lines.len() && (is_divider(lines[i]) || bare_table(t, lines[i])) {
            let mut rows = vec![cells(t)];
            i += usize::from(is_divider(lines[i]));
            while i < lines.len() && lines[i].contains('|') {
                rows.push(cells(lines[i]));
                i += 1;
            }
            let n = rows.iter().map(Vec::len).max().unwrap_or(1).min(10);
            if s.chart.is_some() || !s.table.is_empty() {
                split(&mut s, &mut d);
            }
            s.table = rows.iter().map(|r| (0..n).map(|c| inline(r.get(c).map_or("", String::as_str))).collect()).collect();
            continue;
        }
        if let Some(q) = t.strip_prefix('>') {
            if !s.quote.is_empty() {
                s.quote.push(Run { text: " ".into(), ..Default::default() });
            }
            s.quote.extend(inline(q.trim()));
            continue;
        }
        if let Some((pad, n, w)) = item(l) {
            let it = ((pad / 2).min(2) as u8, n, inline(w));
            match s.columns.last_mut() {
                Some(c) => c.1.push(it),
                None => s.items.push(it),
            }
            continue;
        }
        // A bold line of its own over a list is a heading too.
        let bold = t.len() > 4 && t.starts_with("**") && t.ends_with("**") && !t[2..t.len() - 2].contains("**");
        if bold && s.items.is_empty() && lines[i..].iter().find(|l| !l.trim().is_empty()).is_some_and(|l| item(l).is_some()) {
            s.columns.push((inline(t), Vec::new()));
            continue;
        }
        match s.columns.last_mut() {
            Some(c) => c.1.push((0, Some(0), inline(t))),
            None => s.paras.push(inline(t)),
        }
    }
    done(&mut s, &mut d);
    // The deck's title with one part under it: the title gets a slide alone.
    if let Some(f) = d.slides.first_mut().filter(|f| !f.title.is_empty() && f.columns.len() == 1 && !f.columns[0].1.is_empty() && f.items.is_empty()) {
        let (title, items) = f.columns.remove(0);
        let mut rest = std::mem::replace(f, Slide { title: f.title.clone(), paras: f.paras.clone(), ..Default::default() });
        (rest.title, rest.items, rest.paras) = (title, items, Vec::new());
        d.slides.insert(1, rest);
    }
    // Columns of one are just a list with a heading.
    for s in &mut d.slides {
        // A heading with only a table or chart under it names that.
        if !s.table.is_empty() || s.chart.is_some() {
            let (bare, full) = std::mem::take(&mut s.columns).into_iter().partition(|c| c.1.is_empty());
            s.columns = full;
            s.paras.extend(Vec::<(Line, _)>::into_iter(bare).map(|c| c.0));
        }
        if let Some(c) = s.chart.as_mut().filter(|c| s.title.is_empty() && !c.title.is_empty()) {
            s.title = inline(&std::mem::take(&mut c.title));
        }
        if s.columns.len() == 1 && s.items.is_empty() {
            let (h, its) = s.columns.remove(0);
            s.paras.push(h);
            s.items = its;
        }
        if let Some(i) = s.columns.iter().position(|c| c.1.is_empty() && plain(&c.0).is_empty()) {
            s.columns.remove(i);
        }
    }
    d
}

// ---------------------------------------------------------------- laying out

const IN: f64 = 914_400.0;
const W: f64 = 13.333;
const LEFT: f64 = 0.8;
const FULL: f64 = W - 2.0 * LEFT;

#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

impl Area {
    fn xfrm(&self, tag: &str) -> String {
        let e = |v: f64| (v * IN).round() as i64;
        format!("<{tag}:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></{tag}:xfrm>", e(self.x), e(self.y), e(self.w), e(self.h))
    }
}

/// How tall this text will be, in inches, at this size.
fn tall(lines: &[(f64, String)], pt: f64, w: f64, gap: f64) -> f64 {
    lines
        .iter()
        .map(|(indent, t)| {
            let per = ((w - indent - 0.1) * 72.0 / (pt * 0.51)).max(4.0);
            // Words don't break in the middle, so lines fill to about nine tenths.
            let n = (t.chars().count() as f64 / (per * 0.94)).ceil().max(1.0);
            n * pt * 1.2 / 72.0 + gap * pt / 72.0
        })
        .sum()
}

struct Out {
    xml: String,
    rels: String,
    n: u32,
    id: u32,
    parts: Vec<(String, Vec<u8>)>,
    charts: usize,
    media: usize,
    problems: Vec<String>,
}

fn color(c: &str) -> String {
    format!("<a:solidFill><a:schemeClr val=\"{c}\"/></a:solidFill>")
}

fn a_runs(l: &[Run], pt: f64, c: &str, bold: bool) -> String {
    l.iter()
        .flat_map(|r| {
            let attr = format!("lang=\"en-US\" sz=\"{}\"{}{}{}{}", (pt * 100.0) as u32, if bold || r.bold { " b=\"1\"" } else { "" }, if r.italic { " i=\"1\"" } else { "" }, if r.under { " u=\"sng\"" } else { "" }, if r.strike { " strike=\"sngStrike\"" } else { "" });
            let mono = if r.code { "<a:latin typeface=\"Consolas\"/>" } else { "<a:latin typeface=\"+mn-lt\"/>" };
            let mut v = Vec::new();
            for (i, t) in r.text.split('\n').enumerate() {
                if i > 0 {
                    v.push("<a:br/>".to_string());
                }
                if !t.is_empty() {
                    v.push(format!("<a:r><a:rPr {attr}>{}{mono}</a:rPr><a:t>{}</a:t></a:r>", color(c), esc(t)));
                }
            }
            v
        })
        .collect()
}

impl Out {
    /// A box of words. `ph`: which part of the slide's layout it is.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, name: &str, ph: &str, a: Area, fill: Option<&str>, anchor: &str, inset: f64, paras: &str) {
        self.id += 1;
        let geom = if fill.is_some() { "<a:prstGeom prst=\"roundRect\"><a:avLst><a:gd name=\"adj\" fmla=\"val 4000\"/></a:avLst></a:prstGeom>" } else { "<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>" };
        let e = (inset * IN) as i64;
        self.xml.push_str(&format!(
            "<p:sp><p:nvSpPr><p:cNvPr id=\"{0}\" name=\"{name} {0}\"/><p:cNvSpPr{1}/><p:nvPr>{ph}</p:nvPr></p:nvSpPr><p:spPr>{2}{geom}{3}</p:spPr><p:txBody><a:bodyPr wrap=\"square\" lIns=\"{e}\" tIns=\"{e}\" rIns=\"{e}\" bIns=\"{e}\" anchor=\"{anchor}\"><a:normAutofit/></a:bodyPr><a:lstStyle/>{4}</p:txBody></p:sp>",
            self.id,
            if ph.is_empty() { " txBox=\"1\"" } else { "" },
            a.xfrm("a"),
            fill.map(color).unwrap_or("<a:noFill/>".into()),
            if paras.is_empty() { "<a:p><a:endParaRPr lang=\"en-US\"/></a:p>" } else { paras }
        ));
    }

    fn bar(&mut self, a: Area, c: &str) {
        self.id += 1;
        self.xml.push_str(&format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{0}\" name=\"Line {0}\"/><p:cNvSpPr/><p:nvPr userDrawn=\"1\"/></p:nvSpPr><p:spPr>{1}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>{2}<a:ln><a:noFill/></a:ln></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:endParaRPr lang=\"en-US\"/></a:p></p:txBody></p:sp>", self.id, a.xfrm("a"), color(c)));
    }

    fn rel(&mut self, kind: &str, target: &str) -> String {
        self.n += 1;
        self.rels.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"{R_NS}/{kind}\" Target=\"{target}\"/>", self.n));
        format!("rId{}", self.n)
    }

    /// A list (and any sentences before it), as big as fits.
    fn list(&mut self, at: usize, a: Area, paras: &[Line], items: &[(u8, Option<u32>, Line)], ph: &str, fill: Option<&str>, head: Option<&Line>, most: f64) {
        let inset = if fill.is_some() { 0.25 } else { 0.0 };
        let indent = |d: u8, pt: f64| (d as f64 + 1.0) * pt * 1.05 / 72.0;
        let mut sizes: Vec<f64> = [28.0, 26.0, 24.0, 22.0, 20.0, 18.0, 16.0, 14.0].into_iter().filter(|s| *s <= most).collect();
        let least = *sizes.last().unwrap_or(&14.0);
        let room = a.h - 2.0 * inset;
        let fits = |pt: f64| {
            let mut v: Vec<(f64, String)> = paras.iter().map(|p| (0.0, plain(p))).collect();
            v.extend(items.iter().map(|(d, _, l)| (indent(*d, pt), plain(l))));
            let head_h = head.map_or(0.0, |h| tall(&[(0.0, plain(h))], pt + 3.0, a.w - 2.0 * inset, 0.6));
            tall(&v, pt, a.w - 2.0 * inset, 0.5) + head_h <= room
        };
        sizes.retain(|s| fits(*s));
        let pt = sizes.first().copied().unwrap_or(least);
        if sizes.is_empty() {
            self.problems.push(format!("Slide {at} has more words than fit. Shorten them or split it into two slides."));
        }
        let gap = format!("<a:spcAft><a:spcPts val=\"{}\"/></a:spcAft>", (pt * 50.0) as u32);
        let mut x = String::new();
        if let Some(h) = head {
            x.push_str(&format!("<a:p><a:pPr marL=\"0\" indent=\"0\">{}<a:buNone/></a:pPr>{}</a:p>", gap, a_runs(h, pt + 3.0, "accent1", true)));
        }
        for p in paras {
            x.push_str(&format!("<a:p><a:pPr marL=\"0\" indent=\"0\">{gap}<a:buNone/></a:pPr>{}</a:p>", a_runs(p, pt, "tx1", false)));
        }
        for (d, n, l) in items {
            // Some(0): a plain sentence among a column's bullets.
            if *n == Some(0) {
                x.push_str(&format!("<a:p><a:pPr marL=\"0\" indent=\"0\">{gap}<a:buNone/></a:pPr>{}</a:p>", a_runs(l, pt, "tx1", false)));
                continue;
            }
            let (mar, hang) = ((indent(*d, pt) * IN) as i64, (pt * 1.05 / 72.0 * IN) as i64);
            let mark = match n {
                Some(n) => format!("<a:buFont typeface=\"+mj-lt\"/><a:buAutoNum type=\"arabicPeriod\" startAt=\"{}\"/>", items.iter().find(|i| i.0 == *d && i.1.is_some()).and_then(|i| i.1).unwrap_or(*n).max(1)),
                None => "<a:buFont typeface=\"Arial\"/><a:buChar char=\"\u{2022}\"/>".into(),
            };
            x.push_str(&format!("<a:p><a:pPr marL=\"{mar}\" lvl=\"{d}\" indent=\"-{hang}\">{gap}<a:buClr><a:schemeClr val=\"accent1\"/></a:buClr>{mark}</a:pPr>{}</a:p>", a_runs(l, pt, "tx1", false)));
        }
        self.text("Text", ph, a, fill, "t", inset, &x);
    }

    fn table(&mut self, at: usize, a: Area, rows: &[Vec<Line>]) {
        let n = rows[0].len();
        let want: Vec<f64> = (0..n).map(|c| rows.iter().map(|r| plain(&r[c]).chars().count()).max().unwrap_or(1).clamp(6, 38) as f64).collect();
        let sum: f64 = want.iter().sum();
        let w: Vec<f64> = want.iter().map(|x| x / sum * a.w).collect();
        let row_h = |r: &Vec<Line>, pt: f64| r.iter().zip(&w).map(|(c, w)| tall(&[(0.0, plain(c))], pt, w - 0.25, 0.0)).fold(0.0, f64::max) + 0.2;
        let mut pt = 20.0;
        while pt > 12.0 && rows.iter().map(|r| row_h(r, pt)).sum::<f64>() > a.h {
            pt -= 2.0;
        }
        let need: f64 = rows.iter().map(|r| row_h(r, pt)).sum();
        if need > a.h {
            self.problems.push(format!("The table on slide {at} doesn't fit. Leave out rows or split it into two slides."));
        }
        // Air to spare goes into the rows, up to a point.
        let more = ((a.h - need) / rows.len() as f64).clamp(0.0, 0.22);
        self.id += 1;
        let line = |tag: &str, c: &str, w: u32| format!("<a:{tag} w=\"{w}\">{}</a:{tag}>", color(c));
        let none = |tag: &str| format!("<a:{tag} w=\"0\"><a:noFill/></a:{tag}>");
        let e = |v: f64| (v * IN).round() as i64;
        let mut x = format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{0}\" name=\"Table {0}\"/><p:cNvGraphicFramePr><a:graphicFrameLocks noGrp=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{1}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/table\"><a:tbl><a:tblPr firstRow=\"1\"/><a:tblGrid>{2}</a:tblGrid>", self.id, Area { h: need + more * rows.len() as f64, ..a }.xfrm("p"), w.iter().map(|w| format!("<a:gridCol w=\"{}\"/>", e(*w))).collect::<String>());
        for (i, r) in rows.iter().enumerate() {
            x.push_str(&format!("<a:tr h=\"{}\">", e(row_h(r, pt) + more)));
            for c in r {
                x.push_str(&format!(
                    "<a:tc><a:txBody><a:bodyPr/><a:lstStyle/><a:p>{}<a:endParaRPr lang=\"en-US\" sz=\"{}\"/></a:p></a:txBody><a:tcPr anchor=\"ctr\" marL=\"114300\" marR=\"114300\">{}{}{}{}{}</a:tcPr></a:tc>",
                    a_runs(c, pt, "tx1", i == 0),
                    (pt * 100.0) as u32,
                    none("lnL"),
                    none("lnR"),
                    none("lnT"),
                    if i == 0 { line("lnB", "accent1", 19_050) } else { line("lnB", "bg2", 12_700) },
                    if i == 0 { color("bg2") } else { "<a:noFill/>".into() }
                ));
            }
            x.push_str("</a:tr>");
        }
        x.push_str("</a:tbl></a:graphicData></a:graphic></p:graphicFrame>");
        self.xml.push_str(&x);
    }

    fn chart(&mut self, a: Area, c: &Chart) {
        self.charts += 1;
        let k = self.charts;
        let id = self.rel("chart", &format!("../charts/chart{k}.xml"));
        self.id += 1;
        self.xml.push_str(&format!("<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id=\"{0}\" name=\"Chart {0}\" descr=\"{1}\"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>{2}<a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/chart\"><c:chart xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" r:id=\"{id}\"/></a:graphicData></a:graphic></p:graphicFrame>", self.id, esc(&c.title), a.xfrm("p")));
        self.parts.push((format!("ppt/charts/chart{k}.xml"), chart_xml(c).into_bytes()));
        self.parts.push((format!("ppt/charts/_rels/chart{k}.xml.rels"), format!("{XML}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R_NS}/package\" Target=\"../embeddings/data{k}.xlsx\"/></Relationships>").into_bytes()));
        let mut rows = vec![std::iter::once(String::new()).chain(c.series.iter().cloned()).collect::<Vec<_>>()];
        rows.extend(c.rows.iter().map(|(l, v)| std::iter::once(l.clone()).chain(v.iter().map(f64::to_string)).collect()));
        self.parts.push((format!("ppt/embeddings/data{k}.xlsx"), xlsx(&rows)));
    }

    fn picture(&mut self, a: Area, bytes: Vec<u8>, kind: &str, alt: &str) {
        self.media += 1;
        let file = format!("picture{}.{kind}", self.media);
        let id = self.rel("image", &format!("../media/{file}"));
        let (w, h) = doc::picture_size(&bytes).unwrap_or((4, 3));
        let k = (a.w / w.max(1) as f64).min(a.h / h.max(1) as f64);
        let (w, h) = (w as f64 * k, h as f64 * k);
        let at = Area { x: a.x + (a.w - w) / 2.0, y: a.y + (a.h - h) / 2.0, w, h };
        self.id += 1;
        self.xml.push_str(&format!("<p:pic><p:nvPicPr><p:cNvPr id=\"{0}\" name=\"Picture {0}\" descr=\"{1}\"/><p:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"{id}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>{2}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>", self.id, esc(alt), at.xfrm("a")));
        self.parts.push((format!("ppt/media/{file}"), bytes));
    }
}

/// "42%", "$1,200", "3.5": a number as the chart's labels show it.
fn number_format(unit: &str, rows: &[(String, Vec<f64>)]) -> String {
    let whole = rows.iter().all(|r| r.1.iter().all(|v| v.fract() == 0.0));
    let n = if whole { "#,##0" } else { "#,##0.##" };
    let u = unit.trim().replace(['"', '\\'], "");
    match u.as_str() {
        "" => n.into(),
        "$" | "\u{20ac}" | "\u{a3}" => format!("\"{u}\"{n}"),
        "%" => format!("{n}\"%\""),
        _ => format!("{n}\" {u}\""),
    }
}

fn chart_xml(c: &Chart) -> String {
    let pie = c.kind == "pie";
    let many = c.series.len() > 1;
    let fmt = esc(&number_format(&c.unit, &c.rows));
    let n = c.rows.len();
    let col = |i: usize| (b'A' + (i as u8).min(25)) as char;
    let words = |pt: u32, clr: &str| format!("<c:txPr><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"{}\">{}</a:defRPr></a:pPr><a:endParaRPr lang=\"en-US\"/></a:p></c:txPr>", pt * 100, color(clr));
    let mut ser = String::new();
    for (i, name) in c.series.iter().enumerate().take(if pie { 1 } else { 6 }) {
        let clr = format!("accent{}", i % 6 + 1);
        let look = match c.kind.as_str() {
            "line" => format!("<c:spPr><a:ln w=\"34925\" cap=\"rnd\">{}<a:round/></a:ln></c:spPr><c:marker><c:symbol val=\"circle\"/><c:size val=\"7\"/><c:spPr>{}</c:spPr></c:marker>", color(&clr), color(&clr)),
            "pie" => (0..n).map(|j| {
                // More than six slices start again, paler.
                let fill = if j < 6 { color(&format!("accent{}", j + 1)) } else { format!("<a:solidFill><a:schemeClr val=\"accent{}\"><a:lumMod val=\"60000\"/><a:lumOff val=\"40000\"/></a:schemeClr></a:solidFill>", j % 6 + 1) };
                format!("<c:dPt><c:idx val=\"{j}\"/><c:bubble3D val=\"0\"/><c:spPr>{fill}<a:ln w=\"25400\">{}</a:ln></c:spPr></c:dPt>", color("bg1"))
            }).collect(),
            _ => format!("<c:spPr>{}</c:spPr><c:invertIfNegative val=\"0\"/>", color(&clr)),
        };
        let show = pie || n * c.series.len() <= 14;
        let place = match c.kind.as_str() {
            "pie" => "outEnd",
            "line" => "t",
            _ => "outEnd",
        };
        let labels = format!("<c:dLbls><c:numFmt formatCode=\"{fmt}\" sourceLinked=\"0\"/><c:spPr><a:noFill/><a:ln><a:noFill/></a:ln></c:spPr>{}{}<c:showLegendKey val=\"0\"/><c:showVal val=\"{}\"/><c:showCatName val=\"0\"/><c:showSerName val=\"0\"/><c:showPercent val=\"0\"/><c:showBubbleSize val=\"0\"/></c:dLbls>", words(14, "tx1"), if show { format!("<c:dLblPos val=\"{place}\"/>") } else { String::new() }, show as u8);
        ser.push_str(&format!(
            "<c:ser><c:idx val=\"{i}\"/><c:order val=\"{i}\"/><c:tx><c:strRef><c:f>Sheet1!${0}$1</c:f><c:strCache><c:ptCount val=\"1\"/><c:pt idx=\"0\"><c:v>{1}</c:v></c:pt></c:strCache></c:strRef></c:tx>{look}{labels}<c:cat><c:strRef><c:f>Sheet1!$A$2:$A${2}</c:f><c:strCache><c:ptCount val=\"{n}\"/>{3}</c:strCache></c:strRef></c:cat><c:val><c:numRef><c:f>Sheet1!${0}$2:${0}${2}</c:f><c:numCache><c:formatCode>General</c:formatCode><c:ptCount val=\"{n}\"/>{4}</c:numCache></c:numRef></c:val>{5}</c:ser>",
            col(i + 1),
            esc(name),
            n + 1,
            c.rows.iter().enumerate().map(|(j, r)| format!("<c:pt idx=\"{j}\"><c:v>{}</c:v></c:pt>", esc(&r.0))).collect::<String>(),
            c.rows.iter().enumerate().map(|(j, r)| format!("<c:pt idx=\"{j}\"><c:v>{}</c:v></c:pt>", r.1[i])).collect::<String>(),
            if c.kind == "line" { "<c:smooth val=\"0\"/>" } else { "" }
        ));
    }
    let ax = "<c:axId val=\"111\"/><c:axId val=\"222\"/>";
    let flat = c.kind == "bar";
    let plot = match c.kind.as_str() {
        "pie" => format!("<c:pieChart><c:varyColors val=\"1\"/>{ser}<c:firstSliceAng val=\"0\"/></c:pieChart>"),
        "line" => format!("<c:lineChart><c:grouping val=\"standard\"/><c:varyColors val=\"0\"/>{ser}<c:marker val=\"1\"/>{ax}</c:lineChart>"),
        _ => format!("<c:barChart><c:barDir val=\"{}\"/><c:grouping val=\"clustered\"/><c:varyColors val=\"0\"/>{ser}<c:gapWidth val=\"60\"/>{ax}</c:barChart>", if flat { "bar" } else { "col" }),
    };
    let axes = if pie {
        String::new()
    } else {
        // With each number written out, the scale beside them says nothing new.
        let hide = n * c.series.len() <= 14;
        format!(
            "<c:catAx><c:axId val=\"111\"/><c:scaling><c:orientation val=\"{}\"/></c:scaling><c:delete val=\"0\"/><c:axPos val=\"{}\"/><c:numFmt formatCode=\"General\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"low\"/><c:spPr><a:ln w=\"12700\">{}</a:ln></c:spPr>{}<c:crossAx val=\"222\"/></c:catAx><c:valAx><c:axId val=\"222\"/><c:scaling><c:orientation val=\"minMax\"/></c:scaling><c:delete val=\"{}\"/><c:axPos val=\"{}\"/>{}<c:numFmt formatCode=\"{fmt}\" sourceLinked=\"0\"/><c:majorTickMark val=\"none\"/><c:minorTickMark val=\"none\"/><c:tickLblPos val=\"nextTo\"/><c:spPr><a:ln><a:noFill/></a:ln></c:spPr>{}<c:crossAx val=\"111\"/></c:valAx>",
            if flat { "maxMin" } else { "minMax" },
            if flat { "l" } else { "b" },
            color("tx2"),
            words(14, "tx1"),
            hide as u8,
            if flat { "b" } else { "l" },
            if hide { String::new() } else { format!("<c:majorGridlines><c:spPr><a:ln w=\"9525\">{}</a:ln></c:spPr></c:majorGridlines>", color("bg2")) },
            words(12, "tx2")
        )
    };
    let title = if c.title.is_empty() {
        "<c:autoTitleDeleted val=\"1\"/>".to_string()
    } else {
        format!("<c:title><c:tx><c:rich><a:bodyPr/><a:lstStyle/><a:p><a:pPr><a:defRPr sz=\"1600\" b=\"0\"/></a:pPr><a:r><a:rPr lang=\"en-US\" sz=\"1600\" b=\"0\">{}</a:rPr><a:t>{}</a:t></a:r></a:p></c:rich></c:tx><c:overlay val=\"0\"/></c:title><c:autoTitleDeleted val=\"0\"/>", color("tx2"), esc(&c.title))
    };
    let legend = if many || pie { format!("<c:legend><c:legendPos val=\"{}\"/><c:overlay val=\"0\"/>{}</c:legend>", if pie { "r" } else { "b" }, words(14, "tx1")) } else { String::new() };
    format!("{XML}<c:chartSpace xmlns:c=\"http://schemas.openxmlformats.org/drawingml/2006/chart\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"{R_NS}\"><c:roundedCorners val=\"0\"/><c:chart>{title}<c:plotArea><c:layout/>{plot}{axes}</c:plotArea>{legend}<c:plotVisOnly val=\"1\"/><c:dispBlanksAs val=\"gap\"/></c:chart><c:externalData r:id=\"rId1\"><c:autoUpdate val=\"0\"/></c:externalData></c:chartSpace>")
}

/// "$1,340.00" as which sign it has, and its number.
fn money(t: &str) -> Option<(usize, f64)> {
    let sign = ['$', '\u{20ac}', '\u{a3}'].iter().position(|s| t.starts_with(*s))?;
    let rest = t.chars().skip(1).collect::<String>();
    // Three digits after the point aren't money, and mustn't be lost.
    rest.starts_with(|c: char| c.is_ascii_digit()).then_some(())?;
    (rest.split_once('.').map_or(0, |(_, d)| d.len()) < 3 && !rest.ends_with(['$', '\u{20ac}', '\u{a3}', '%'])).then_some(())?;
    Some((sign, crate::localai_read::number(&rest)?))
}

#[test]
fn money_in_a_sheet_is_a_number() {
    assert_eq!((money("$1,340.00"), money("\u{20ac}25"), money("$0.125"), money("$x"), money("$3,50"), money("25")), (Some((0, 1340.0)), Some((1, 25.0)), None, None, None, None));
}

/// A spreadsheet out of rows of cells: numbers as numbers, =SUM(A1:A3) as a
/// sum that Excel and LibreOffice work out, the rest as words.
pub fn xlsx(rows: &[Vec<String>]) -> Vec<u8> {
    book(&[("Sheet1".into(), rows.to_vec())])
}

/// A workbook out of what a model wrote: one sheet, or several, each under
/// its "Sheet: NAME" line, as office.rs reads them.
pub fn workbook(t: &str) -> Vec<u8> {
    let mark = crate::office::SHEET;
    if !t.trim_start().starts_with(mark) {
        return xlsx(&sheet_rows(t));
    }
    let mut all: Vec<(String, Vec<Vec<String>>)> = Vec::new();
    for s in format!("\n{}", t.trim_start()).split(&format!("\n{mark}")).skip(1).take(50) {
        let (name, rows) = s.split_once('\n').unwrap_or((s, ""));
        // What Excel takes as a name: 31 letters, none of these, each once.
        let name: String = name.trim().trim_matches('\'').chars().filter(|c| !"[]:*?/\\".contains(*c) && !c.is_control()).take(27).collect();
        let name = if name.trim().is_empty() { format!("Sheet{}", all.len() + 1) } else { name };
        let there = |n: &str| all.iter().any(|a| a.0.to_lowercase() == n.to_lowercase());
        let name = if there(&name) { (all.len() + 1..).map(|i| format!("{name} {i}")).find(|n| !there(n)).unwrap_or_default() } else { name };
        all.push((name, sheet_rows(rows.trim_matches('\n'))));
    }
    book(&all)
}

#[test]
fn every_sheet_has_a_name_of_its_own() {
    let m = crate::office::SHEET;
    let b = workbook(&format!("{m}Sales 3\na,b\n1,2\n{m}Sales\na,b\n1,2\n{m}Sales\na,b\n1,2\n"));
    let t = String::from_utf8_lossy(&b).into_owned();
    let names: Vec<&str> = t.split("<sheet name=\"").skip(1).filter_map(|x| x.split('"').next()).collect();
    assert_eq!(names.len(), 3);
    assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), 3, "{names:?}");
}

/// One sheet's rows: its XML.
fn sheet(rows: &[Vec<String>]) -> String {
    let col = |mut i: usize| {
        let mut s = String::new();
        loop {
            s.insert(0, (b'A' + (i % 26) as u8) as char);
            if i < 26 {
                return s;
            }
            i = i / 26 - 1;
        }
    };
    let mut x = String::new();
    for (r, row) in rows.iter().enumerate() {
        x.push_str(&format!("<row r=\"{}\">", r + 1));
        for (c, v) in row.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let at = format!("{}{}", col(c), r + 1);
            let t = v.trim();
            let bold = if r == 0 { " s=\"1\"" } else { "" };
            // 007 and +1 555 are words, not numbers.
            let digits = t.trim_start_matches('-');
            let is_number = digits.starts_with(|c: char| c.is_ascii_digit()) && t.parse::<f64>().is_ok_and(f64::is_finite) && !(digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.")) && digits.len() <= 15;
            x.push_str(&if let Some(f) = t.strip_prefix('=').filter(|f| !f.is_empty()) {
                format!("<c r=\"{at}\"{bold}><f>{}</f></c>", esc(f))
            } else if let Some((sign, n)) = money(t).filter(|_| r > 0) {
                // As words, "$25.00" counts as nothing in a sum.
                format!("<c r=\"{at}\" s=\"{}\"><v>{n}</v></c>", 2 + sign)
            } else if is_number {
                format!("<c r=\"{at}\"{bold}><v>{t}</v></c>")
            } else {
                format!("<c r=\"{at}\"{bold} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", esc(v))
            });
        }
        x.push_str("</row>");
    }
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths: String = (0..n).map(|c| format!("<col min=\"{0}\" max=\"{0}\" width=\"{1}\" customWidth=\"1\"/>", c + 1, rows.iter().filter_map(|r| r.get(c)).map(|v| if v.starts_with('=') { 10 } else { v.chars().count() }).max().unwrap_or(8).clamp(8, 60) + 2)).collect();
    format!("{XML}<worksheet xmlns=\"{SHEETS}\"><sheetViews><sheetView workbookViewId=\"0\"><pane ySplit=\"1\" topLeftCell=\"A2\" activePane=\"bottomLeft\" state=\"frozen\"/></sheetView></sheetViews>{}<sheetData>{x}</sheetData></worksheet>", if n > 0 { format!("<cols>{widths}</cols>") } else { String::new() })
}

const SHEETS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

fn book(sheets: &[(String, Vec<Vec<String>>)]) -> Vec<u8> {
    let ns = SHEETS;
    let ct = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let f = |n: &str, t: String| (n.to_string(), t.into_bytes());
    let each = |say: &dyn Fn(usize, &str) -> String| sheets.iter().enumerate().map(|(i, (name, _))| say(i + 1, name)).collect::<String>();
    let mut parts = vec![
            f("[Content_Types].xml", format!("{XML}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"{ct}.sheet.main+xml\"/>{}<Override PartName=\"/xl/styles.xml\" ContentType=\"{ct}.styles+xml\"/></Types>", each(&|n, _| format!("<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"{ct}.worksheet+xml\"/>")))),
            f("_rels/.rels", format!("{XML}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{R_NS}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")),
            f("xl/workbook.xml", format!("{XML}<workbook xmlns=\"{ns}\" xmlns:r=\"{R_NS}\"><sheets>{}</sheets><calcPr calcId=\"0\" fullCalcOnLoad=\"1\"/></workbook>", each(&|n, name| format!("<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>", esc(name))))),
            f("xl/_rels/workbook.xml.rels", format!("{XML}<Relationships xmlns=\"{PKG}/relationships\">{}<Relationship Id=\"rId{}\" Type=\"{R_NS}/styles\" Target=\"styles.xml\"/></Relationships>", each(&|n, _| format!("<Relationship Id=\"rId{n}\" Type=\"{R_NS}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>")), sheets.len() + 1)),
            f("xl/styles.xml", format!("{XML}<styleSheet xmlns=\"{ns}\"><numFmts count=\"3\"><numFmt numFmtId=\"164\" formatCode=\"&quot;$&quot;#,##0.00\"/><numFmt numFmtId=\"165\" formatCode=\"&quot;\u{20ac}&quot;#,##0.00\"/><numFmt numFmtId=\"166\" formatCode=\"&quot;\u{a3}&quot;#,##0.00\"/></numFmts><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border/></borders><cellStyleXfs count=\"1\"><xf/></cellStyleXfs><cellXfs count=\"5\"><xf xfId=\"0\"/><xf xfId=\"0\" fontId=\"1\" applyFont=\"1\"/><xf xfId=\"0\" numFmtId=\"164\" applyNumberFormat=\"1\"/><xf xfId=\"0\" numFmtId=\"165\" applyNumberFormat=\"1\"/><xf xfId=\"0\" numFmtId=\"166\" applyNumberFormat=\"1\"/></cellXfs></styleSheet>")),
    ];
    parts.extend(sheets.iter().enumerate().map(|(i, (_, rows))| f(&format!("xl/worksheets/sheet{}.xml", i + 1), sheet(rows))));
    zip(&parts, false)
}

/// Rows out of comma-separated text, quotes and all.
/// The rows of a sheet a model wrote, with what small models get wrong put
/// right: "Total: =SUM(B2:B4)" in one cell, and a formula cut in two at its commas.
pub fn sheet_rows(t: &str) -> Vec<Vec<String>> {
    let mut rows = read_csv(t);
    for r in &mut rows {
        let mut out: Vec<String> = Vec::new();
        for c in r.drain(..) {
            match out.last_mut().filter(|l| l.trim_start().starts_with('=') && l.matches('(').count() > l.matches(')').count()) {
                Some(l) => {
                    l.push(',');
                    l.push_str(&c);
                }
                None => out.push(c),
            }
        }
        if let [one] = out.as_slice() {
            let split = one.find('=').filter(|i| *i > 0).map(|i| (one[..i].trim().trim_end_matches(':').trim_end().to_string(), one[i..].trim().to_string()));
            if let Some((label, sum)) = split.filter(|(l, f)| !l.is_empty() && is_formula(f)) {
                out = vec![label, sum];
            }
        }
        *r = out;
    }
    rows
}

/// "=SUM(B2:B4)" or "=B2*3", not "= about ten".
fn is_formula(f: &str) -> bool {
    let b = &f.as_bytes()[1..];
    let letters = b.iter().take_while(|c| c.is_ascii_uppercase()).count();
    (1..=12).contains(&letters) && b.get(letters).is_some_and(|c| *c == b'(' || c.is_ascii_digit()) && (b[letters] != b'(' || f.ends_with(')') || f.contains(')'))
}

pub fn read_csv(t: &str) -> Vec<Vec<String>> {
    read_cells(t, ',')
}

pub fn read_cells(t: &str, between: char) -> Vec<Vec<String>> {
    let mut rows = vec![vec![String::new()]];
    let mut quoted = false;
    let mut it = t.trim_end().chars().peekable();
    while let Some(c) = it.next() {
        let row = rows.last_mut().expect("a row");
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                row.last_mut().expect("a cell").push('"');
            }
            '"' if quoted || row.last().is_some_and(|s| s.is_empty()) => quoted = !quoted,
            c if c == between && !quoted => row.push(String::new()),
            '\r' if !quoted => {}
            '\n' if !quoted => rows.push(vec![String::new()]),
            c => row.last_mut().expect("a cell").push(c),
        }
    }
    rows
}

const P_NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const GROUP: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";

const TITLE: Area = Area { x: LEFT, y: 0.55, w: FULL, h: 1.05 };
const BODY: Area = Area { x: LEFT, y: 1.95, w: FULL, h: 4.75 };

/// Lay one slide out. Gives its shapes and whether it stands on the dark
/// title background.
fn slide(o: &mut Out, s: &Slide, at: usize, picture: &dyn Fn(&str) -> Option<PathBuf>) -> bool {
    let t = plain(&s.title);
    let nothing = s.items.is_empty() && s.numbers.is_empty() && s.columns.is_empty() && s.table.is_empty() && s.chart.is_none() && s.quote.is_empty() && s.picture.is_none();
    let head = |l: &Line, pt: f64, c: &str, al: &str| format!("<a:p><a:pPr algn=\"{al}\"/>{}</a:p>", a_runs(l, pt, c, true));
    // The opening slide, and one that opens a new part.
    // A few bullets under the deck's own title still open the deck.
    let opening = Slide { items: Vec::new(), paras: s.paras.iter().cloned().chain(s.items.iter().map(|i| i.2.clone())).collect(), ..s.clone() };
    if at == 1 && !s.items.is_empty() && s.items.len() < 5 && s.numbers.is_empty() && s.columns.is_empty() && s.table.is_empty() && s.chart.is_none() && s.quote.is_empty() && s.picture.is_none() && opening.paras.iter().map(|p| plain(p).chars().count()).sum::<usize>() < 220 {
        return slide(o, &opening, at, picture);
    }
    if nothing && (at == 1 || s.paras.is_empty()) && s.paras.iter().map(|p| plain(p).chars().count()).sum::<usize>() < 220 {
        let mut pt = if at == 1 { 48.0 } else { 40.0 };
        while pt > 28.0 && tall(&[(0.0, t.clone())], pt, 10.5, 0.0) > 2.4 {
            pt -= 4.0;
        }
        o.text("Title", "<p:ph type=\"title\"/>", Area { x: LEFT, y: 1.3, w: 10.8, h: 2.6 }, None, "b", 0.0, &head(&s.title, pt, "lt1", "l"));
        let sub: String = s.paras.iter().map(|p| format!("<a:p><a:pPr marL=\"0\" indent=\"0\"><a:buNone/></a:pPr>{}</a:p>", a_runs(p, 22.0, "lt1", false))).collect();
        if !sub.is_empty() {
            o.text("Subtitle", "<p:ph type=\"body\" idx=\"1\"/>", Area { x: LEFT, y: 4.15, w: 10.8, h: 1.6 }, None, "t", 0.0, &sub);
        }
        return true;
    }
    // A quote on its own.
    if !s.quote.is_empty() && s.items.is_empty() && s.table.is_empty() && s.chart.is_none() && s.columns.is_empty() {
        let q = plain(&s.quote);
        let mut pt = 36.0;
        while pt > 20.0 && tall(&[(0.0, q.clone())], pt, 10.4, 0.0) > 3.4 {
            pt -= 2.0;
        }
        let y = if t.is_empty() { 1.5 } else { 2.0 };
        if !t.is_empty() {
            o.text("Title", "<p:ph type=\"title\"/>", TITLE, None, "ctr", 0.0, &head(&s.title, 28.0, "tx2", "l"));
        }
        o.bar(Area { x: LEFT, y, w: 0.09, h: 3.6 }, "accent1");
        let mut x = format!("<a:p><a:pPr marL=\"0\" indent=\"0\"><a:spcAft><a:spcPts val=\"1800\"/></a:spcAft><a:buNone/></a:pPr>{}</a:p>", a_runs(&s.quote, pt, "tx1", false));
        for p in &s.paras {
            x.push_str(&format!("<a:p><a:pPr marL=\"0\" indent=\"0\"><a:buNone/></a:pPr>{}</a:p>", a_runs(p, 20.0, "tx2", false)));
        }
        o.text("Quote", "", Area { x: LEFT + 0.5, y, w: 10.6, h: 3.6 }, None, "ctr", 0.0, &x);
        return false;
    }
    if !t.is_empty() {
        let mut pt = 34.0;
        while pt > 22.0 && tall(&[(0.0, t.clone())], pt, FULL, 0.0) > TITLE.h {
            pt -= 2.0;
        }
        o.text("Title", "<p:ph type=\"title\"/>", TITLE, None, "ctr", 0.0, &head(&s.title, pt, "tx1", "l"));
    }
    let mut a = BODY;
    if t.is_empty() {
        a = Area { y: 0.8, h: 5.9, ..a };
    }
    let words = !s.items.is_empty() || !s.paras.is_empty() || !s.quote.is_empty();
    let mut paras = s.paras.clone();
    if !s.quote.is_empty() {
        paras.push(s.quote.iter().map(|r| Run { italic: true, ..r.clone() }).collect());
    }
    let body_ph = "<p:ph type=\"body\" idx=\"1\"/>";
    // One big thing beside the words, or across the slide without any.
    let pic = s.picture.as_ref().and_then(|(n, alt)| match picture(n).and_then(|p| doc::load_picture(&p)) {
        Some((b, k)) => Some((b, k, alt.clone())),
        None => {
            o.problems.push(format!("The picture {n} on slide {at} isn't in this chat. Make it first with make_picture, or leave it out."));
            None
        }
    });
    let beside = (s.chart.is_some() || pic.is_some()) && s.columns.is_empty() && s.numbers.is_empty() && s.table.is_empty();
    if beside {
        let big = if words {
            let w = a.w * 0.40;
            o.list(at, Area { w, ..a }, &paras, &s.items, body_ph, None, None, 24.0);
            Area { x: a.x + w + 0.45, w: a.w - w - 0.45, ..a }
        } else {
            a
        };
        let half = if s.chart.is_some() && pic.is_some() { (big.h - 0.2) / 2.0 } else { big.h };
        if let Some(c) = &s.chart {
            o.chart(Area { h: half, ..big }, c);
        }
        if let Some((b, k, alt)) = pic {
            o.picture(Area { y: big.y + big.h - half, h: half, ..big }, b, k, &alt);
        }
        return false;
    }
    // Otherwise from the top down: numbers, words, columns, the table.
    if !s.numbers.is_empty() {
        let n = s.numbers.len().min(4);
        if s.numbers.len() > 4 {
            o.problems.push(format!("Slide {at} has more than 4 big numbers: only the first 4 are shown."));
        }
        let gap = 0.3;
        let w = (a.w - gap * (n as f64 - 1.0)) / n as f64;
        let alone = !words && s.columns.is_empty() && s.table.is_empty();
        let h = if alone { 3.2 } else { 2.1 };
        let y = if alone { a.y + 0.4 } else { a.y };
        let longest = s.numbers.iter().take(n).map(|x| x.0.chars().count()).max().unwrap_or(1) as f64;
        let pt = ((w - 0.6) * 72.0 / (longest * 0.62)).min(if alone { 60.0 } else { 44.0 }).max(18.0).floor();
        for (i, (big, small)) in s.numbers.iter().take(n).enumerate() {
            let one = |t: &str| vec![Run { text: t.into(), ..Default::default() }];
            let x = format!("<a:p>{}</a:p><a:p>{}</a:p>", a_runs(&one(big), pt, "accent1", true), a_runs(&one(small), if alone { 20.0 } else { 16.0 }, "tx1", false));
            o.text("Number", "", Area { x: a.x + i as f64 * (w + gap), y, w, h }, Some("bg2"), "ctr", 0.28, &x);
        }
        a = Area { y: y + h + 0.3, h: a.y + a.h - (y + h + 0.3), ..a };
    }
    let more = !s.columns.is_empty() || !s.table.is_empty();
    if words {
        let mut v: Vec<(f64, String)> = paras.iter().map(|p| (0.0, plain(p))).collect();
        v.extend(s.items.iter().map(|i| (0.3, plain(&i.2))));
        // Beside nothing, the words take what's left; above something, what they need.
        let h = if more { (tall(&v, 18.0, a.w, 0.5) + 0.1).min(a.h * 0.5) } else { a.h };
        o.list(at, Area { h, ..a }, &paras, &s.items, body_ph, None, None, if more { 18.0 } else { 28.0 });
        a = Area { y: a.y + h + 0.2, h: a.h - h - 0.2, ..a };
    }
    if !s.columns.is_empty() {
        let n = s.columns.len().min(4);
        if s.columns.len() > 4 {
            o.problems.push(format!("Slide {at} has more than 4 columns: only the first 4 are shown."));
        }
        let gap = 0.3;
        let w = (a.w - gap * (n as f64 - 1.0)) / n as f64;
        // All the same size: the one the fullest column needs.
        let size = |c: &(Line, Vec<(u8, Option<u32>, Line)>)| {
            let v: Vec<(f64, String)> = c.1.iter().map(|i| (0.3 * (i.0 as f64 + 1.0), plain(&i.2))).collect();
            let hold = |pt: f64| tall(&v, pt, w - 0.5, 0.5) + tall(&[(0.0, plain(&c.0))], pt + 3.0, w - 0.5, 0.6);
            [24.0, 22.0, 20.0, 18.0, 16.0, 14.0].into_iter().find(|pt| hold(*pt) <= a.h - 0.5).map_or((14.0, a.h), |pt| (pt, hold(pt) + 0.6))
        };
        let all: Vec<(f64, f64)> = s.columns.iter().take(n).map(size).collect();
        let pt = all.iter().map(|x| x.0).fold(24.0, f64::min);
        let h = all.iter().map(|x| x.1).fold(2.4, f64::max).min(a.h);
        for (i, c) in s.columns.iter().take(n).enumerate() {
            o.list(at, Area { x: a.x + i as f64 * (w + gap), w, h, ..a }, &[], &c.1, "", Some("bg2"), Some(&c.0), pt);
        }
        a = Area { y: a.y + h + 0.25, h: a.h - h - 0.25, ..a };
    }
    if !s.table.is_empty() {
        o.table(at, a, &s.table);
    }
    if s.chart.is_some() && !beside {
        o.problems.push(format!("Slide {at} has a chart and other big things: the chart was left out. Give it a slide of its own."));
    }
    false
}

fn theme(style: &str, name: &str) -> String {
    let c = STYLES.iter().find(|s| s.0 == style).unwrap_or(&STYLES[0]).1;
    let clr = |t: &str, v: &str| format!("<a:{t}><a:srgbClr val=\"{v}\"/></a:{t}>");
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let ln = format!("<a:ln w=\"9525\">{fill}</a:ln>");
    format!(
        "{XML}<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"{name}\"><a:themeElements><a:clrScheme name=\"{style}\">{}{}{}{}{}{}{}</a:clrScheme><a:fontScheme name=\"{style}\"><a:majorFont><a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:majorFont><a:minorFont><a:latin typeface=\"Calibri\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/></a:minorFont></a:fontScheme><a:fmtScheme name=\"{style}\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{ln}{ln}{ln}</a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>",
        clr("dk1", c[1]),
        clr("lt1", "FFFFFF"),
        clr("dk2", c[3]),
        clr("lt2", c[2]),
        (0..6).map(|i| clr(&format!("accent{}", i + 1), c[4 + i])).collect::<String>(),
        clr("hlink", c[4]),
        clr("folHlink", c[7]),
    )
}

/// The deck as a PowerPoint file, and what to put right about it.
pub fn pptx(title: &str, d: &Deck, picture: &dyn Fn(&str) -> Option<PathBuf>) -> Result<(Vec<u8>, Vec<String>), String> {
    if d.slides.is_empty() || d.slides.iter().all(|s| s.title.is_empty() && s.paras.is_empty()) {
        return Err(format!("There are no slides in that. {HOW}"));
    }
    if d.slides.len() > 80 {
        return Err("That's more than 80 slides: make a shorter deck.".into());
    }
    let c = STYLES.iter().find(|s| s.0 == d.style).unwrap_or(&STYLES[0]).1;
    let bg = |hex: &str| format!("<p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"{hex}\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg>");
    let ph = |name: &str, kind: &str, id: u32, a: Area| format!("<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"{name}\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph {kind}/></p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:normAutofit/></a:bodyPr><a:lstStyle/><a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{name}</a:t></a:r></a:p></p:txBody></p:sp>", a.xfrm("a"));
    let holders = format!("{}{}", ph("Title", "type=\"title\"", 2, TITLE), ph("Text", "type=\"body\" idx=\"1\"", 3, BODY));
    let rels = |inside: &str| format!("{XML}<Relationships xmlns=\"{PKG}/relationships\">{inside}</Relationships>");
    let rel = |id: usize, kind: &str, to: &str| format!("<Relationship Id=\"rId{id}\" Type=\"{R_NS}/{kind}\" Target=\"{to}\"/>");
    let map = "bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"";
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut problems = Vec::new();
    let mut ids = String::new();
    let mut main_rels = rel(1, "slideMaster", "slideMasters/slideMaster1.xml") + &rel(2, "theme", "theme/theme1.xml");
    let mut types = String::new();
    let any_notes = d.slides.iter().any(|s| !s.notes.trim().is_empty());
    if any_notes {
        main_rels.push_str(&rel(3, "notesMaster", "notesMasters/notesMaster1.xml"));
    }
    let (mut charts, mut media) = (0, 0);
    for (i, s) in d.slides.iter().enumerate() {
        let at = i + 1;
        let mut o = Out { xml: String::new(), rels: String::new(), n: 1, id: 1, parts: Vec::new(), charts, media, problems: Vec::new() };
        let opening = slide(&mut o, s, at, picture);
        if !opening {
            // Its number, small, at the foot.
            o.text("Number", "", Area { x: W - LEFT - 1.0, y: 6.95, w: 1.0, h: 0.3 }, None, "ctr", 0.0, &format!("<a:p><a:pPr algn=\"r\"/><a:fld id=\"{{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}}\" type=\"slidenum\"><a:rPr lang=\"en-US\" sz=\"1200\">{}</a:rPr><a:t>{at}</a:t></a:fld></a:p>", color("tx2")));
        }
        (charts, media) = (o.charts, o.media);
        let mut r = rel(1, "slideLayout", "../slideLayouts/slideLayout1.xml") + &o.rels;
        if !s.notes.trim().is_empty() {
            r.push_str(&rel(o.n as usize + 1, "notesSlide", &format!("../notesSlides/notesSlide{at}.xml")));
            let ps: String = s.notes.lines().map(|l| format!("<a:p><a:r><a:rPr lang=\"en-US\"/><a:t>{}</a:t></a:r></a:p>", esc(l))).collect();
            files.push((format!("ppt/notesSlides/notesSlide{at}.xml"), format!("{XML}<p:notes {P_NS}><p:cSld><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\"/></p:nvPr></p:nvSpPr><p:spPr/></p:sp><p:sp><p:nvSpPr><p:cNvPr id=\"3\" name=\"Notes\"/><p:cNvSpPr><a:spLocks noGrp=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"body\" idx=\"1\"/></p:nvPr></p:nvSpPr><p:spPr/><p:txBody><a:bodyPr/><a:lstStyle/>{ps}</p:txBody></p:sp></p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:notes>").into_bytes()));
            files.push((format!("ppt/notesSlides/_rels/notesSlide{at}.xml.rels"), rels(&(rel(1, "notesMaster", "../notesMasters/notesMaster1.xml") + &rel(2, "slide", &format!("../slides/slide{at}.xml")))).into_bytes()));
            types.push_str(&format!("<Override PartName=\"/ppt/notesSlides/notesSlide{at}.xml\" ContentType=\"{P_CT}.notesSlide+xml\"/>"));
        }
        files.push((format!("ppt/slides/slide{at}.xml"), format!("{XML}<p:sld {P_NS}><p:cSld>{}<p:spTree>{GROUP}{}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>", if opening { bg(c[10]) } else { String::new() }, o.xml).into_bytes()));
        files.push((format!("ppt/slides/_rels/slide{at}.xml.rels"), rels(&r).into_bytes()));
        types.push_str(&format!("<Override PartName=\"/ppt/slides/slide{at}.xml\" ContentType=\"{P_CT}.slide+xml\"/>"));
        ids.push_str(&format!("<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 255 + at, 10 + at));
        main_rels.push_str(&rel(10 + at, "slide", &format!("slides/slide{at}.xml")));
        files.extend(o.parts);
        problems.extend(o.problems);
    }
    for k in 1..=charts {
        types.push_str(&format!("<Override PartName=\"/ppt/charts/chart{k}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.drawingml.chart+xml\"/>"));
    }
    let style = |pt: u32, clr: &str, b: &str| format!("<a:lvl1pPr algn=\"l\"><a:defRPr sz=\"{}\"{b}>{}<a:latin typeface=\"+mn-lt\"/></a:defRPr></a:lvl1pPr>", pt * 100, color(clr));
    if any_notes {
        types.push_str(&format!("<Override PartName=\"/ppt/notesMasters/notesMaster1.xml\" ContentType=\"{P_CT}.notesMaster+xml\"/><Override PartName=\"/ppt/theme/theme2.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/>"));
        let pic = Area { x: 0.75, y: 0.9, w: 6.0, h: 3.375 };
        files.push(("ppt/notesMasters/notesMaster1.xml".into(), format!("{XML}<p:notesMaster {P_NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{GROUP}<p:sp><p:nvSpPr><p:cNvPr id=\"2\" name=\"Slide\"/><p:cNvSpPr><a:spLocks noGrp=\"1\" noRot=\"1\" noChangeAspect=\"1\"/></p:cNvSpPr><p:nvPr><p:ph type=\"sldImg\" idx=\"2\"/></p:nvPr></p:nvSpPr><p:spPr>{}<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom><a:noFill/></p:spPr></p:sp>{}</p:spTree></p:cSld><p:clrMap {map}/></p:notesMaster>", pic.xfrm("a"), ph("Notes", "type=\"body\" sz=\"quarter\" idx=\"1\"", 3, Area { x: 0.75, y: 4.6, w: 6.0, h: 4.6 })).into_bytes()));
        files.push(("ppt/notesMasters/_rels/notesMaster1.xml.rels".into(), rels(&rel(1, "theme", "../theme/theme2.xml")).into_bytes()));
        files.push(("ppt/theme/theme2.xml".into(), theme("clean", "Notes").into_bytes()));
    }
    let mut all: Vec<(String, Vec<u8>)> = vec![
        ("[Content_Types].xml".into(), format!("{XML}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpeg\" ContentType=\"image/jpeg\"/><Default Extension=\"xlsx\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\"/><Override PartName=\"/ppt/presentation.xml\" ContentType=\"{P_CT}.presentation.main+xml\"/><Override PartName=\"/ppt/slideMasters/slideMaster1.xml\" ContentType=\"{P_CT}.slideMaster+xml\"/><Override PartName=\"/ppt/slideLayouts/slideLayout1.xml\" ContentType=\"{P_CT}.slideLayout+xml\"/><Override PartName=\"/ppt/theme/theme1.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.theme+xml\"/><Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>{types}</Types>").into_bytes()),
        ("_rels/.rels".into(), root_rels("ppt/presentation.xml").into_bytes()),
        ("docProps/core.xml".into(), core_props(title).into_bytes()),
        ("ppt/presentation.xml".into(), format!("{XML}<p:presentation {P_NS} saveSubsetFonts=\"1\"><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst>{}<p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"12192000\" cy=\"6858000\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", if any_notes { "<p:notesMasterIdLst><p:notesMasterId r:id=\"rId3\"/></p:notesMasterIdLst>" } else { "" }).into_bytes()),
        ("ppt/_rels/presentation.xml.rels".into(), rels(&main_rels).into_bytes()),
        ("ppt/theme/theme1.xml".into(), theme(&d.style, "Local AI").into_bytes()),
        ("ppt/slideMasters/slideMaster1.xml".into(), format!("{XML}<p:sldMaster {P_NS}><p:cSld>{}<p:spTree>{GROUP}{holders}</p:spTree></p:cSld><p:clrMap {map}/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst><p:txStyles><p:titleStyle>{}</p:titleStyle><p:bodyStyle>{}</p:bodyStyle><p:otherStyle>{}</p:otherStyle></p:txStyles></p:sldMaster>", bg(c[0]), style(34, "tx1", " b=\"1\""), style(24, "tx1", ""), style(18, "tx1", "")).into_bytes()),
        ("ppt/slideMasters/_rels/slideMaster1.xml.rels".into(), rels(&(rel(1, "slideLayout", "../slideLayouts/slideLayout1.xml") + &rel(2, "theme", "../theme/theme1.xml"))).into_bytes()),
        ("ppt/slideLayouts/slideLayout1.xml".into(), format!("{XML}<p:sldLayout {P_NS} type=\"obj\" preserve=\"1\"><p:cSld name=\"Title and text\"><p:spTree>{GROUP}{holders}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>").into_bytes()),
        ("ppt/slideLayouts/_rels/slideLayout1.xml.rels".into(), rels(&rel(1, "slideMaster", "../slideMasters/slideMaster1.xml")).into_bytes()),
    ];
    all.extend(files);
    Ok((zip(&all, false), problems))
}

const P_CT: &str = "application/vnd.openxmlformats-officedocument.presentationml";

#[cfg(test)]
mod tests {
    use super::*;

    pub const DECK: &str = "style: warm\n# Why we should move the food pantry\nA short case for the board, January 2027\nNotes: Say hello first.\n---\n# The building is costing us visitors\n- Only **12 parking spots** for 90 families a day\n- No ramp at the side door\n- The freezer fails about once a month\n  - 340 lb of food lost last year\nNotes: Pause here.\nAsk if anyone has seen the line.\n---\n# Visits have doubled since 2024\n```chart column\ntitle: Families served per month\n2024: 410\n2025: 640\n2026: 835\n```\n- Growth is steady, not a spike\n- Saturday is the busiest day\n---\n# What the new site gives us\n### Space\n- 2,400 sq ft\n- Walk-in freezer\n### Access\n- 45 spots\n- Bus stop at the door\n### Cost\n- $1,850 a month\n- Heat included\n---\n# The numbers\nNumber: 2x | the floor space\nNumber: $310 | more a month\nNumber: 6 weeks | to move\n---\n# Two sites, side by side\n| | Now | Elm Street |\n|---|---|---|\n| Rent | $1,540 | $1,850 |\n| Parking | 12 | 45 |\n| Freezer | Chest | Walk-in |\n---\n# Next steps\n---\n> We turned people away twice in November.\n\u{2014} Saturday volunteer lead\n---\n# Where the food comes from\n```chart pie\nunit: %\nGrocery stores: 48\nFood drives: 27\nFarms & gardens: 15\nBought: 10\n```\n---\n# This year against last\n```chart line\nseries: 2025, 2026\nJan: 510, 700\nFeb: 530, 760\nMar: 610, 835\n```\n";

    #[test]
    fn a_deck_is_read() {
        let d = read(DECK);
        assert_eq!((d.style.as_str(), d.slides.len()), ("warm", 10));
        assert_eq!(d.slides[0].paras.len(), 1);
        assert_eq!(d.slides[1].items.len(), 4);
        assert_eq!(d.slides[1].items[3].0, 1);
        assert_eq!(d.slides[1].notes, "Pause here.\nAsk if anyone has seen the line.");
        let c = d.slides[2].chart.as_ref().unwrap();
        assert_eq!((c.kind.as_str(), c.rows.len(), c.rows[2].1[0]), ("column", 3, 835.0));
        assert_eq!(d.slides[3].columns.len(), 3);
        assert_eq!(d.slides[4].numbers[1], ("$310".into(), "more a month".into()));
        assert_eq!(d.slides[5].table.len(), 4);
        assert_eq!(d.slides[9].chart.as_ref().unwrap().rows[1].1, [530.0, 760.0]);
    }

    #[test]
    fn a_deck_opens_in_the_office_app() {
        let (b, problems) = pptx("Pantry", &read(DECK), &|_| None).unwrap();
        assert_eq!(problems, Vec::<String>::new());
        let d = std::env::var_os("DISCOVERY_KEEP_DECK").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join(format!("discovery-deck-{}", std::process::id())));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("pantry.pptx");
        std::fs::write(&f, b).unwrap();
        if crate::office::available() && crate::util::have("pdftotext") {
            let t = crate::office::text(&f).expect("the office app reads it");
            for w in ["food pantry", "12 parking spots", "Families served per month", "Bus stop at the", "Walk-in", "turned people away"] {
                assert!(t.contains(w), "{w} in {t}");
            }
        }
        if std::env::var_os("DISCOVERY_KEEP_DECK").is_none() {
            let _ = std::fs::remove_dir_all(&d);
        }
    }

    /// As a small model wrote it (Qwen 3.5 9B).
    #[test]
    fn two_tables_and_a_chart_without_a_title_are_put_right() {
        let d = read("# Budget\n**Year 1**\n### Once\n| Item | Cost |\n| :--- | :--- |\n| Beds | $600 |\n### Yearly\n| Item | Cost |\n|---|---|\n| Water | $40 |\nNotes: ask\n---\n```chart column\ntitle: Cost by kind\nunit: $\nseries: Setup, Yearly\nLabel: 1075\nLabel: 2520\n```\nNotes: explain");
        let t: Vec<String> = d.slides.iter().map(|s| plain(&s.title)).collect();
        assert_eq!(t, ["Budget", "Yearly", "Cost by kind"]);
        assert_eq!(d.slides[0].paras.iter().map(|p| plain(p)).collect::<Vec<_>>(), ["Year 1", "Once"]);
        assert_eq!((plain(&d.slides[1].table[1][0]), d.slides[1].notes.as_str()), ("Water".into(), "ask"));
        assert_eq!(d.slides[2].chart.as_ref().unwrap().rows, [("Setup".to_string(), vec![1075.0]), ("Yearly".to_string(), vec![2520.0])]);
        assert_eq!(pptx("x", &d, &|_| None).unwrap().1, Vec::<String>::new());
    }

    #[test]
    fn labels_written_twice_make_one_row_of_bars() {
        let d = read("# Costs\n```chart bar\nseries: Soil, Seeds\nSoil: 100\nSeeds: 30\n```");
        let c = d.slides[0].chart.as_ref().unwrap();
        assert_eq!((c.series.len(), c.rows[1].1.as_slice()), (1, &[30.0][..]));
    }

    /// Another by the same model: ### for titles, bold lines for headings.
    #[test]
    fn titles_and_headings_are_found_however_they_are_written() {
        let d = read("# Garden\n*A shared space*\n### The Vision\n- Grow\n- Connect\n---\n### What We'll Grow\n**Crops**\n- Beans\n**Zones**\n- A\n- B\n---\n### Costs\n```chart pie\nBeds: 10\nSoil: 5\n```\n### Phases\n**One:** clear\n---\n# End\n**Come along**\n- Now");
        let t: Vec<String> = d.slides.iter().map(|s| plain(&s.title)).collect();
        assert_eq!(t, ["Garden", "The Vision", "What We'll Grow", "Costs", "Phases", "End"]);
        assert_eq!((d.slides[1].items.len(), d.slides[2].columns.len(), d.slides[5].items.len()), (2, 2, 1));
    }

    #[test]
    #[ignore = "makes a deck out of a file you name"]
    fn one_from_a_file() {
        let f = PathBuf::from(std::env::var_os("DISCOVERY_DECK").expect("DISCOVERY_DECK"));
        let (b, p) = pptx("Deck", &read(&std::fs::read_to_string(&f).unwrap()), &|_| None).unwrap();
        eprintln!("{p:?}");
        std::fs::write(f.with_extension("pptx"), b).unwrap();
    }

    #[test]
    fn too_much_is_said_and_odd_text_never_stops_it() {
        let long = format!("# Long\n{}", "- a very long bullet with a great many words in it that goes on and on and on for ever and ever without saying much\n".repeat(20));
        assert!(pptx("x", &read(&long), &|_| None).unwrap().1[0].contains("Slide 1 has more words"));
        assert!(pptx("x", &read("# A\n- b\n![x](no.png)"), &|_| None).unwrap().1[0].contains("no.png"));
        assert!(pptx("x", &read(""), &|_| None).is_err());
        for t in ["---", "# ", "# a\n```chart", "# a\n```chart pie\nx: y\n```", "# a\n|\n|-|", "# a\n| |\n|-|", "Number:", "# a\nnumber: |", ">", "```\n```", "# \u{e9}\n### b", "# a\n```chart\nseries: a,b\nx: 1\n```", "style: dark", "```", "# a\n# b\n## c\n### d\n#### e"] {
            let _ = pptx("t", &read(t), &|_| None);
        }
    }

    #[test]
    fn a_table_becomes_a_spreadsheet() {
        assert_eq!(sheet_rows("Item,Cost\nRent,900\nTotal formula: =SUM(B2:B4)")[2], ["Total formula", "=SUM(B2:B4)"]);
        // Several sheets, there and back.
        let two = workbook("Sheet: May & June\nItem,Cost\nRent,900\nAll,=SUM(B2:B2)\n\nSheet: a/b\nx,y\n1,2\n\nSheet: AB\nz,w\n");
        let f = std::env::temp_dir().join(format!("two-sheets-{}.xlsx", std::process::id()));
        std::fs::write(&f, &two).unwrap();
        if crate::office::available() {
            let t = crate::office::text(&f).expect("the office app reads it");
            assert!(t.starts_with("Sheet: May & June\nItem,Cost\nRent,900\nAll,900\n\nSheet: ab\nx,y\n1,2\n\nSheet: AB 3\nz,w"), "{t}");
        }
        let _ = std::fs::remove_file(&f);
        assert_eq!(sheet_rows("All,=SUM(B2,B3,B4),ok")[0], ["All", "=SUM(B2,B3,B4)", "ok"]);
        assert_eq!(sheet_rows("x = about ten\nE=mc2")[0], ["x = about ten"]);
        assert_eq!(sheet_rows("x\nE=mc2")[1], ["E=mc2"]);
        let rows = read_csv("Item,Cost\n\"Milk, 2%\",3.50\nZip,00501\nTotal,=SUM(B2:B2)\nRent,\"$1,340.00\"\nBoth,=SUM(B4:B5)\n");
        assert_eq!(rows[1], ["Milk, 2%", "3.50"]);
        assert_eq!(rows.len(), 6);
        let d = std::env::temp_dir().join(format!("discovery-sheet-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("list.xlsx");
        std::fs::write(&f, xlsx(&rows)).unwrap();
        if crate::office::available() {
            let t = crate::office::text(&f).expect("the office app reads it");
            // Decimals come back as this computer's language writes them.
            let t = t.replace("\"3,5\"", "3.5").replace("1343,5", "1343.5");
            assert!(t.contains("\"Milk, 2%\",3.5") && t.contains("Zip,00501") && t.contains("Total,3.5") && t.contains("1343.5"), "{t}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
