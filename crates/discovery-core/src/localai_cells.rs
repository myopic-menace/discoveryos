//! An Excel file that somebody dropped in, changed where it lies: a row put
//! in, a number made another. Made anew from its text it had lost its colors
//! and widths, and every formula had become a number. Whatever isn't plain
//! here gives None, and the sheet is made anew as before.

use crate::localai_doc::zip;
use crate::localai_read::number;
use crate::localai_word::{escape, unescape, unzip};

/// More rows than this aren't compared one by one.
const MOST: usize = 1_500;

#[derive(Debug, Clone, Default, PartialEq)]
struct Cell {
    col: usize,
    /// Its look, as the file counts them ("" = none).
    look: String,
    /// What it works out, without the =.
    formula: Option<String>,
    value: Value,
    /// As it stands in the file: its kind, and what is in it. None when it
    /// is another now.
    kept: Option<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
enum Value {
    #[default]
    Empty,
    Number(f64),
    /// Words, a date in words, yes or no.
    Words(String),
    /// Kept as it stands in the file: an index, a mistake (#N/A).
    AsIs(String, String),
}

#[derive(Debug, Clone, Default)]
struct Row {
    /// Which row it was; 0 for a new one.
    was: usize,
    /// Its height and the like, without its number.
    tag: String,
    cells: Vec<Cell>,
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let i = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[i..].split('"').next()
}

fn column(s: &str) -> Option<usize> {
    (!s.is_empty() && s.len() < 4 && s.bytes().all(|b| b.is_ascii_uppercase())).then(|| s.bytes().fold(0, |n, b| n * 26 + (b - b'A') as usize + 1))
}

fn letters(mut n: usize) -> String {
    let mut s = Vec::new();
    while n > 0 {
        s.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    s.iter().rev().map(|b| *b as char).collect()
}

/// The rows between `<sheetData>` and its end.
fn read(x: &str, words: &[String]) -> Option<Vec<Row>> {
    let (mut rows, mut rest) = (Vec::new(), x);
    while let Some(i) = rest.find("<row") {
        let end = rest[i..].find('>')? + i;
        let tag = &rest[i + 4..end];
        let was: usize = attr(tag, "r")?.parse().ok()?;
        let (body, after) = if tag.ends_with('/') { ("", &rest[end + 1..]) } else { rest[end + 1..].split_once("</row>")? };
        let mut row = Row { was, tag: tag.trim_end_matches('/').trim_end().replacen(&format!(" r=\"{was}\""), "", 1).replace(&format!(" spans=\"{}\"", attr(tag, "spans").unwrap_or("")), ""), cells: Vec::new() };
        let mut c = body;
        while let Some(i) = c.find("<c") {
            let end = c[i..].find('>')? + i;
            let tag = &c[i + 2..end];
            let (inner, after) = if tag.ends_with('/') { ("", &c[end + 1..]) } else { c[end + 1..].split_once("</c>")? };
            let col = column(attr(tag, "r")?.trim_end_matches(|c: char| c.is_ascii_digit()))?;
            let part = |name: &str| -> Option<Option<&str>> {
                let Some(i) = inner.find(&format!("<{name}")) else { return Some(None) };
                let end = inner[i..].find('>')? + i;
                if inner[i..end].ends_with('/') {
                    return Some(None);
                }
                Some(Some(inner[end + 1..].split(&format!("</{name}>")).next()?))
            };
            // Words of several looks in one cell.
            if inner.matches("<t").count() > 1 {
                return None;
            }
            // One formula shared by many cells, or spilled over them.
            if inner.find("<f").is_some_and(|i| { let t = inner[i..].split('>').next().unwrap_or(""); t.contains(" t=\"") || t.ends_with('/') }) {
                return None;
            }
            let formula = part("f")?.map(unescape).map_or(Some(None), |f| f.map(Some))?;
            let v = part("v")?;
            let kind = attr(tag, "t").unwrap_or("n");
            let value = match (kind, v) {
                ("s", Some(v)) => Value::Words(words.get(v.trim().parse::<usize>().ok()?)?.clone()),
                ("inlineStr", _) => Value::Words(unescape(part("t")?.unwrap_or(""))?),
                ("str", Some(v)) => Value::Words(unescape(v)?),
                (_, None) => Value::Empty,
                ("n", Some(v)) => Value::Number(v.trim().parse().ok()?),
                (k, Some(v)) => Value::AsIs(k.to_string(), v.to_string()),
            };
            row.cells.push(Cell { col, look: attr(tag, "s").unwrap_or("").to_string(), kept: (formula.is_none() && !inner.is_empty()).then(|| (attr(tag, "t").unwrap_or("").to_string(), inner.to_string())), formula, value });
            c = after;
        }
        rows.push(row);
        rest = after;
    }
    Some(rows)
}

/// What a cell shows, and what stands in the text made from the file: the
/// same? "$1,340.00" is 1340, and a date is a number of days in there.
fn shows(c: Option<&Cell>, t: &str) -> bool {
    let t = t.trim();
    match c.map(|c| (&c.value, &c.formula)) {
        None => t.is_empty(),
        Some((Value::Empty, None)) => t.is_empty(),
        Some((Value::Empty, Some(_)) | (Value::AsIs(..), _)) => true,
        Some((Value::Words(w), _)) => w.split_whitespace().eq(t.split_whitespace()),
        Some((Value::Number(n), _)) => match number(t) {
            Some(x) if t.ends_with('%') => (n * 100.0 - x).abs() < 0.51,
            // As many decimals as are shown.
            Some(x) => (n - x).abs() <= 0.51 * 0.1f64.powi(t.trim_end_matches(|c: char| !c.is_ascii_digit()).rsplit_once('.').map_or(0, |d| d.1.len() as i32)) || (n + x).abs() < 0.01,
            None => !t.is_empty(),
        },
    }
}

/// The day a date is in a sheet: 2027-01-03 is 46390.
fn day(t: &str) -> Option<f64> {
    use crate::localai_today::{civil_from_days, days_from_civil};
    let p: Vec<i64> = t.trim().split(['-', '/']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c] = p[..] else { return None };
    let (y, m, d) = if t.contains('-') && a > 999 { (a, b, c) } else if t.contains('/') { (if c < 100 { 2000 + c } else { c }, a, b) } else { return None };
    let n = days_from_civil(y, u32::try_from(m).ok().filter(|m| (1..=12).contains(m))?, u32::try_from(d).ok().filter(|d| (1..=31).contains(d))?);
    (civil_from_days(n) == (y, m as u32, d as u32) && y > 1901).then_some((n + 25_569) as f64)
}

/// What is typed for a cell, as the cell beside or above it has it.
fn typed(t: &str, like: Option<&Cell>) -> Value {
    let t = t.trim();
    if t.is_empty() {
        return Value::Empty;
    }
    // "0042" and a phone number aren't numbers.
    let code = t.len() > 1 && t.starts_with('0') && !t.starts_with("0.") || t.starts_with('+');
    match number(t).filter(|_| !code) {
        Some(n) if t.ends_with('%') => Value::Number(n / 100.0),
        Some(n) if !like.is_some_and(|c| matches!(c.value, Value::Words(_))) || t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == '-') => Value::Number(n),
        _ => match day(t).filter(|_| like.is_some_and(|c| matches!(c.value, Value::Number(_)))) {
            Some(d) => Value::Number(d),
            None => Value::Words(t.to_string()),
        },
    }
}

/// The formula with each of its cells sent through `to`: (column, row, is it
/// the end of a range from this row, is it held with a $).
fn sent(f: &str, to: &dyn Fn(usize, Option<usize>, bool) -> Option<usize>) -> Option<String> {
    let b: Vec<char> = f.chars().collect();
    let (mut out, mut i) = (String::new(), 0);
    let mut from: Option<usize> = None;
    while i < b.len() {
        let c = b[i];
        if c == '"' || c == '\'' {
            let end = (i + 1..b.len()).find(|j| b[*j] == c)?;
            out.extend(&b[i..=end]);
            i = end + 1;
            continue;
        }
        if c.is_alphanumeric() || c == '$' || c == '_' || c == '.' {
            let end = (i..b.len()).find(|j| !(b[*j].is_alphanumeric() || "$_.".contains(b[*j]))).unwrap_or(b.len());
            let w: String = b[i..end].iter().collect();
            let bare = w.trim_start_matches('$');
            let col: String = bare.chars().take_while(|c| c.is_ascii_uppercase()).collect();
            let rest = &bare[col.len()..];
            let held = rest.starts_with('$');
            let row = rest.trim_start_matches('$').parse::<usize>().ok().filter(|r| *r > 0 && column(&col).is_some() && b.get(end) != Some(&'('));
            match row {
                Some(r) => {
                    let first = from.take().filter(|_| out.ends_with(':'));
                    out.push_str(&w[..w.len() - rest.trim_start_matches('$').len()]);
                    out.push_str(&to(r, first, held)?.to_string());
                    from = Some(r);
                }
                None => {
                    // "3:3", whole rows: left alone they would be wrong.
                    if b.get(end) == Some(&':') && w.trim_start_matches('$').chars().all(|c| c.is_ascii_digit()) {
                        return None;
                    }
                    out.push_str(&w);
                }
            }
            i = end;
            continue;
        }
        out.push(c);
        i += 1;
    }
    Some(out)
}

/// Which lines of `b` are lines of `a`, in their order (the longest run).
fn lined_up(a: &[Vec<String>], b: &[Vec<String>], same: &dyn Fn(&[String], &[String]) -> bool) -> Vec<(usize, usize)> {
    let mut t = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            t[i][j] = if same(&a[i], &b[j]) { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() && j < b.len() {
        if same(&a[i], &b[j]) {
            out.push((i, j));
            (i, j) = (i + 1, j + 1);
        } else if t[i + 1][j] >= t[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim(), b.trim());
    a == b || number(a).is_some() && number(a) == number(b) && a.ends_with('%') == b.ends_with('%')
}

/// Is this table a changed copy of that one?
pub fn a_copy(before: &[Vec<String>], after: &[Vec<String>]) -> bool {
    let full = |t: &[Vec<String>]| t.iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).cloned().collect::<Vec<_>>();
    let (a, b) = (full(before), full(after));
    if a.len() < 2 || a.len() > MOST || b.len() > MOST {
        return false;
    }
    let most = |r: &[String], q: &[String]| {
        let n = r.iter().filter(|c| !c.trim().is_empty()).count();
        n > 0 && r.iter().zip(q).filter(|(x, y)| !x.trim().is_empty() && alike(x, y)).count() * 2 >= n
    };
    lined_up(&a, &b, &most).len() * 10 >= a.len() * 6
}

/// The file `b`, which reads as `before`, changed so that it reads as `after`.
pub fn changed(b: &[u8], before: &[Vec<String>], after: &[Vec<String>]) -> Option<Vec<u8>> {
    let mut files = unzip(b)?;
    let text = |n: &str| files.iter().find(|f| f.0 == n).and_then(|f| String::from_utf8(f.1.clone()).ok());
    let book = text("xl/workbook.xml")?;
    let sheets: Vec<String> = files.iter().map(|f| f.0.clone()).filter(|n| n.starts_with("xl/worksheets/") && n.ends_with(".xml")).collect();
    let [sheet] = &sheets[..] else { return None };
    let words: Vec<String> = text("xl/sharedStrings.xml").map_or(Some(Vec::new()), |s| {
        s.split("<si>").skip(1).map(|i| {
            // What is read out beside Asian letters isn't a part of them.
            let i = i.split("<rPh").next()?;
            i.split("<t").skip(1).filter(|t| t.starts_with(['>', ' '])).map(|t| unescape(t.split_once('>')?.1.split("</t>").next()?)).collect::<Option<String>>()
        }).collect()
    })?;
    let x = text(sheet)?;
    let (head, rest) = x.split_once("<sheetData>")?;
    let (data, foot) = rest.split_once("</sheetData>")?;
    let rows = read(data, &words)?;
    let full = |r: &[String]| r.iter().any(|c| !c.trim().is_empty());
    let (before, after): (Vec<Vec<String>>, Vec<Vec<String>>) = (before.iter().filter(|r| full(r)).cloned().collect(), after.iter().filter(|r| full(r)).cloned().collect());
    if before.is_empty() || before.len() > MOST || after.len() > MOST {
        return None;
    }
    // Where each line of the text stands in the file.
    let mut at = Vec::new();
    let mut next = 0;
    for l in &before {
        let fits = |r: &Row| (0..l.len().max(r.cells.iter().filter(|c| c.value != Value::Empty).map(|c| c.col).max().unwrap_or(0))).all(|i| shows(r.cells.iter().find(|c| c.col == i + 1), l.get(i).map_or("", |s| s)));
        let shown = |r: &Row| r.cells.iter().any(|c| c.value != Value::Empty);
        let k = (next..rows.len()).find(|k| shown(&rows[*k]))?;
        if !fits(&rows[k]) {
            return None;
        }
        at.push(k);
        next = k + 1;
    }
    let wide = before.iter().map(|r| r.len()).max()?;
    let wider = after.iter().map(|r| r.len()).max()?;
    // A column more only at the right end: its name is the last of its line.
    if wider < wide || wider > wide && !before.iter().zip(&after).any(|(a, b)| a.len() > 1 && a.iter().zip(b).all(|(x, y)| alike(x, y)) && b.len() > a.len()) {
        return None;
    }
    let same = |a: &[String], b: &[String]| (0..wide).all(|i| alike(a.get(i).map_or("", |s| s), b.get(i).map_or("", |s| s)));
    let mut kept = lined_up(&before, &after, &same);
    kept.push((before.len(), after.len()));
    // Between two lines that stay: changed ones, new ones, gone ones.
    let (mut now, mut gone): (Vec<(Option<usize>, usize)>, Vec<usize>) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    for (a, b) in kept {
        let (old, new): (Vec<usize>, Vec<usize>) = ((i..a).collect(), (j..b).collect());
        let close = |o: usize, n: usize| (0..wide).filter(|k| { let (x, y) = (before[o].get(*k).map_or("", |s| s.trim()), after[n].get(*k).map_or("", |s| s.trim())); !x.is_empty() && alike(x, y) }).count();
        let mut left = old.clone();
        for n in &new {
            // The same number of lines: one for one. Else by what they share.
            let hit = if old.len() == new.len() { left.first().copied() } else { left.iter().copied().filter(|o| close(*o, *n) > 0).max_by_key(|o| (close(*o, *n), std::cmp::Reverse(*o))) };
            match hit {
                Some(o) => {
                    gone.extend(left.iter().filter(|x| **x < o));
                    left.retain(|x| *x > o);
                    now.push((Some(o), *n));
                }
                None => now.push((None, *n)),
            }
        }
        gone.extend(left);
        if b < after.len() {
            now.push((Some(a), b));
        }
        (i, j) = (a + 1, b + 1);
    }
    let changes = now.iter().filter(|(o, n)| o.is_none_or(|o| !same(&before[o], &after[*n]))).count() + gone.len();
    let moved = !gone.is_empty() || now.iter().any(|n| n.0.is_none());
    // Notes, tables and groups stand by row in other parts of the file.
    if moved && (["<legacyDrawing", "<tableParts", "<extLst"].iter().any(|w| foot.contains(w)) || files.iter().any(|f| f.0.contains("pivot"))) {
        return None;
    }
    // The new order of the rows, the empty ones between them included.
    let mut out: Vec<Row> = Vec::new();
    let mut used = 0;
    let gone_rows: Vec<usize> = gone.iter().map(|g| at[*g]).collect();
    for (o, n) in &now {
        let line = &after[*n];
        let cell = |i: usize| line.get(i).map_or("", |s| s.trim());
        let mut row = match o {
            Some(o) => {
                out.extend(rows[used..at[*o]].iter().enumerate().filter(|(k, _)| !gone_rows.contains(&(used + k))).map(|(_, r)| r.clone()));
                used = at[*o] + 1;
                rows[at[*o]].clone()
            }
            None => {
                // Like the line above it, or below when that is the head.
                let a = out.iter().rposition(|r| r.cells.iter().any(|c| matches!(c.value, Value::Number(_)))).or(out.len().checked_sub(1))?;
                let above = out[a].clone();
                Row { was: 0, tag: above.tag.clone(), cells: above.cells.iter().filter(|c| c.col <= wide).map(|c| {
                    let t = cell(c.col - 1);
                    // "Left" is worked out from the same row: here too.
                    let same_row = c.formula.as_ref().filter(|_| !t.is_empty()).filter(|f| f.ends_with('\u{0}') || {
                        let any = std::cell::Cell::new(false);
                        above.was > 0 && sent(f, &|r, _, held| { any.set(true); (r == above.was && !held).then_some(r) }).is_some() && any.get()
                    });
                    Cell { col: c.col, look: c.look.clone(), kept: None, formula: same_row.cloned().map(|f| format!("{}\u{0}", f.trim_end_matches('\u{0}'))), value: if same_row.is_some() { Value::Empty } else { typed(t, Some(c)) } }
                }).collect() }
            }
        };
        let was: &[String] = o.map_or(&[], |o| &before[o]);
        for i in 0..wider {
            let t = cell(i);
            let there = row.cells.iter().position(|c| c.col == i + 1);
            if o.is_some() && alike(t, was.get(i).map_or("", |s| s)) {
                continue;
            }
            match there {
                Some(k) if o.is_some() => {
                    // A sum goes on being one, unless it alone was changed.
                    if row.cells[k].formula.is_some() && changes > 1 {
                        continue;
                    }
                    let like = row.cells[k].clone();
                    let like = if like.value == Value::Empty { None } else { Some(like) };
                    row.cells[k].value = typed(t, like.as_ref());
                    row.cells[k].formula = None;
                    row.cells[k].kept = None;
                }
                Some(_) => {}
                None if t.is_empty() => {}
                None => {
                    let look = row.cells.iter().filter(|c| c.col <= i).max_by_key(|c| c.col).filter(|c| !matches!(c.value, Value::Words(_)) || number(t).is_none()).map_or(String::new(), |c| c.look.clone());
                    row.cells.push(Cell { col: i + 1, look, formula: None, kept: None, value: typed(t, None) });
                }
            }
        }
        row.cells.sort_by_key(|c| c.col);
        out.push(row);
    }
    out.extend(rows[used..].iter().enumerate().filter(|(k, _)| !gone_rows.contains(&(used + k))).map(|(_, r)| r.clone()));
    // Their numbers: the gaps between rows stay as they were.
    let (mut numbers, mut last_was, mut last_now) = (Vec::new(), 0, 0);
    let mut lost = 0;
    for r in &out {
        let n = if r.was == 0 { last_now + 1 } else {
            let between = gone_rows.iter().filter(|g| rows[**g].was > last_was && rows[**g].was < r.was).count();
            lost += between;
            last_now + (r.was - last_was) - between
        };
        if r.was > 0 {
            last_was = r.was;
        }
        last_now = n;
        numbers.push(n);
    }
    let end = (last_was, last_now);
    let dead: Vec<usize> = gone_rows.iter().map(|g| rows[*g].was).collect();
    let place = |r: usize| -> Option<usize> {
        if dead.contains(&r) {
            return None;
        }
        // A row with nothing in it has moved with the one before it.
        out.iter().zip(&numbers).filter(|(o, _)| o.was > 0 && o.was <= r).max_by_key(|(o, _)| o.was).map_or(Some(r), |(o, n)| Some(n + (r - o.was) - dead.iter().filter(|d| **d > o.was && **d < r).count()))
    };
    let _ = (lost, end);
    // The new rows right below a row, as many as there are.
    let below = |r: usize| out.iter().position(|o| o.was == r).map_or(0, |k| out[k + 1..].iter().take_while(|o| o.was == 0).count());
    let to = |r: usize, first: Option<usize>, _: bool| -> Option<usize> {
        match first {
            // A range that ends above the new rows takes them in.
            Some(f) if f < r => match place(r) {
                Some(n) => Some(n + below(r)),
                None => (f..r).rev().find_map(|k| place(k).map(|n| n + below(k))),
            },
            _ => place(r).or_else(|| (r + 1..r + 50).find_map(place).filter(|_| first.is_none() && out.iter().any(|o| o.was > r))),
        }
    };
    let mut body = String::new();
    for (r, n) in out.iter().zip(&numbers) {
        body.push_str(&format!("<row r=\"{n}\"{}>", r.tag));
        for c in &r.cells {
            let look = if c.look.is_empty() { String::new() } else { format!(" s=\"{}\"", c.look) };
            let place = format!("{}{n}", letters(c.col));
            body.push_str(&match (&c.formula, &c.value) {
                (Some(f), _) => {
                    let f = match f.strip_suffix('\u{0}') {
                        Some(f) => sent(f, &|_, _, _| Some(*n))?,
                        None => sent(f, &to)?,
                    };
                    format!("<c r=\"{place}\"{look}><f>{}</f></c>", escape(&f))
                }
                (None, _) if c.kept.is_some() => {
                    let (k, v) = c.kept.clone().unwrap_or_default();
                    format!("<c r=\"{place}\"{look}{}>{v}</c>", if k.is_empty() { String::new() } else { format!(" t=\"{k}\"") })
                }
                (None, Value::Empty) => format!("<c r=\"{place}\"{look}/>"),
                (None, Value::Number(v)) => format!("<c r=\"{place}\"{look}><v>{v}</v></c>"),
                (None, Value::Words(w)) => format!("<c r=\"{place}\"{look} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", escape(w)),
                (None, Value::AsIs(k, v)) => format!("<c r=\"{place}\"{look} t=\"{k}\"><v>{v}</v></c>"),
            });
        }
        body.push_str("</row>");
    }
    // Joined cells, filters, colors by rule: wherever the file names cells.
    let others = |t: &str| -> Option<String> {
        let mut s = t.to_string();
        for a in ["ref", "sqref"] {
            let mut done = String::new();
            let mut rest = s.as_str();
            while let Some(i) = rest.find(&format!(" {a}=\"")) {
                let from = i + a.len() + 3;
                let end = rest[from..].find('"')? + from;
                done.push_str(&rest[..from]);
                done.push_str(&sent(&rest[from..end], &to)?);
                rest = &rest[end..];
            }
            s = done + rest;
        }
        Some(s)
    };
    let (mut head, foot) = (head.to_string(), if moved { others(foot)? } else { foot.to_string() });
    // The size of the sheet is optional, and now another.
    if let Some(i) = head.find("<dimension") {
        let end = head[i..].find("/>")? + i + 2;
        head.replace_range(i..end, "");
    }
    let mut book = book;
    if let Some((a, b)) = book.find("<definedNames>").zip(book.find("</definedNames>")).filter(|_| moved) {
        let t: Vec<String> = book[a..b].split_inclusive('>').map(|p| match p.rsplit_once("</") { Some((f, e)) if !f.is_empty() => Some(format!("{}</{e}", escape(&sent(&unescape(f)?, &to)?))), _ => Some(p.to_string()) }).collect::<Option<_>>()?;
        book.replace_range(a..b, &t.concat());
    }
    // A chart draws the new row too.
    for f in files.iter_mut().filter(|f| moved && f.0.starts_with("xl/charts/chart") && f.0.ends_with(".xml")) {
        let t = String::from_utf8(f.1.clone()).ok()?;
        let mut done = String::new();
        for (i, p) in t.split("<c:f>").enumerate() {
            if i == 0 {
                done.push_str(p);
                continue;
            }
            let (cells, rest) = p.split_once("</c:f>")?;
            done.push_str(&format!("<c:f>{}</c:f>{rest}", escape(&sent(&unescape(cells)?, &to)?)));
        }
        f.1 = done.into_bytes();
    }
    let whole = format!("{head}<sheetData>{body}</sheetData>{foot}");
    // The order Excel worked things out in last time: it makes a new one.
    files.retain(|f| f.0 != "xl/calcChain.xml");
    for f in &mut files {
        match f.0.as_str() {
            n if n == sheet => f.1 = whole.clone().into_bytes(),
            "xl/workbook.xml" => f.1 = book.clone().into_bytes(),
            "[Content_Types].xml" | "xl/_rels/workbook.xml.rels" => {
                let t = String::from_utf8(f.1.clone()).ok()?;
                f.1 = t.split_inclusive('>').filter(|t| !t.contains("calcChain")).collect::<String>().into_bytes();
            }
            _ => {}
        }
    }
    Some(zip(&files, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::localai_slides::sheet_rows;

    const TEXT: &str = "Budget,,,\nItem,Plan,Paid,Left\nRent,\"$1,340.00\",1340,0\nPower,$90.00,86.5,3.5\nPhone,$30.00,25,5\nTotal,\"$1,460.00\",1451.5,8.5\n";

    fn file() -> Vec<u8> {
        let row = |n: usize, name: usize, a: f64, b: f64| format!("<row r=\"{n}\" ht=\"15\" spans=\"1:4\"><c r=\"A{n}\" s=\"2\" t=\"s\"><v>{name}</v></c><c r=\"B{n}\" s=\"3\"><v>{a}</v></c><c r=\"C{n}\"><v>{b}</v></c><c r=\"D{n}\"><f>B{n}-C{n}</f><v>{}</v></c></row>", a - b);
        let x = format!("<worksheet><dimension ref=\"A1:D7\"/><sheetData><row r=\"1\"><c r=\"A1\" s=\"9\" t=\"s\"><v>0</v></c></row><row r=\"3\"><c r=\"A3\" t=\"s\"><v>1</v></c><c r=\"B3\" t=\"s\"><v>2</v></c><c r=\"C3\" t=\"s\"><v>3</v></c><c r=\"D3\" t=\"s\"><v>4</v></c></row>{}{}{}<row r=\"7\"><c r=\"A7\" t=\"s\"><v>8</v></c><c r=\"B7\" s=\"3\"><f>SUM(B4:B6)</f><v>1460</v></c><c r=\"C7\"><f>SUM(C$4:C$6)</f><v>1451.5</v></c><c r=\"D7\"><f>B7-C7</f><v>8.5</v></c></row></sheetData><mergeCells count=\"1\"><mergeCell ref=\"A1:D1\"/></mergeCells></worksheet>", row(4, 5, 1340.0, 1340.0), row(5, 6, 90.0, 86.5), row(6, 7, 30.0, 25.0));
        let words: String = ["Budget", "Item", "Plan", "Paid", "Left", "Rent", "Power", "Phone", "Total"].iter().map(|w| format!("<si><t>{w}</t></si>")).collect();
        zip(&[("[Content_Types].xml".into(), b"<Types><Override PartName=\"/xl/calcChain.xml\"/><Override PartName=\"/xl/workbook.xml\"/></Types>".to_vec()), ("xl/workbook.xml".into(), b"<workbook><sheets/><definedNames><definedName name=\"_xlnm.Print_Area\">Sheet1!$A$1:$D$7</definedName></definedNames></workbook>".to_vec()), ("xl/sharedStrings.xml".into(), format!("<sst>{words}</sst>").into_bytes()), ("xl/worksheets/sheet1.xml".into(), x.into_bytes()), ("xl/calcChain.xml".into(), b"<calcChain/>".to_vec()), ("xl/charts/chart1.xml".into(), b"<c:chart><c:f>'My Sheet'!$B$4:$B$6</c:f><c:f>Sheet1!$B$3</c:f></c:chart>".to_vec())], false)
    }

    fn sheet(after: &str) -> Option<String> {
        let f = unzip(&changed(&file(), &sheet_rows(TEXT), &sheet_rows(after))?).unwrap();
        assert!(!f.iter().any(|f| f.0.contains("calcChain") || f.1.windows(9).any(|w| w == b"calcChain")));
        Some(String::from_utf8(f.iter().find(|f| f.0.ends_with("sheet1.xml")).unwrap().1.clone()).unwrap())
    }

    #[test]
    fn a_new_row_is_in_the_sums() {
        let x = sheet(&TEXT.replace("Total,\"$1,460.00\",1451.5,8.5", "Internet,$45.00,45,0\nTotal,\"$1,505.00\",1496.5,8.5")).unwrap();
        assert!(x.contains("<row r=\"7\" ht=\"15\"><c r=\"A7\" s=\"2\" t=\"inlineStr\"><is><t xml:space=\"preserve\">Internet</t></is></c><c r=\"B7\" s=\"3\"><v>45</v></c><c r=\"C7\"><v>45</v></c><c r=\"D7\"><f>B7-C7</f></c></row>"), "{x}");
        let f = unzip(&changed(&file(), &sheet_rows(TEXT), &sheet_rows(&TEXT.replace("Total,", "Internet,45,45,0\nTotal,"))).unwrap()).unwrap();
        assert_eq!(f.last().unwrap().1, b"<c:chart><c:f>'My Sheet'!$B$4:$B$7</c:f><c:f>Sheet1!$B$3</c:f></c:chart>");
        assert!(x.contains("<row r=\"8\">") && x.contains("<f>SUM(B4:B7)</f>") && x.contains("<f>SUM(C$4:C$7)</f>") && x.contains("<f>B8-C8</f>") && x.contains("ref=\"A1:D1\""), "{x}");
    }

    #[test]
    fn a_number_a_gone_row_and_a_new_column() {
        let x = sheet(&TEXT.replace("Power,$90.00,86.5,3.5", "Power,$95.00,86.5,8.5").replace("$1,460.00\",1451.5,8.5", "$1,465.00\",1451.5,13.5")).unwrap();
        assert!(x.contains("<c r=\"B5\" s=\"3\"><v>95</v></c><c r=\"C5\"><v>86.5</v></c><c r=\"D5\"><f>B5-C5</f></c>") && x.contains("<f>SUM(B4:B6)</f>"), "{x}");
        // The last of the range goes, and the one in its middle.
        for (gone, left) in [("Phone,$30.00,25,5\n", "t=\"s\"><v>6</v>"), ("Power,$90.00,86.5,3.5\n", "t=\"s\"><v>7</v>")] {
            let x = sheet(&TEXT.replace(gone, "")).unwrap();
            assert!(x.contains("<f>SUM(B4:B5)</f>") && x.contains("<row r=\"6\"><c r=\"A6\"") && x.contains("<f>B6-C6</f>") && x.contains(left) && !x.contains("r=\"7\""), "{x}");
        }
        let x = sheet("Budget,,,\nItem,Plan,Paid,Left,Who\nRent,\"$1,340.00\",1340,0,Ana\nPower,$90.00,86.5,3.5,Leo\nPhone,$30.00,25,5,Leo\nTotal,\"$1,460.00\",1451.5,8.5,\n").unwrap();
        assert!(x.contains("<c r=\"E3\" t=\"inlineStr\"><is><t xml:space=\"preserve\">Who</t>") && x.contains("<t xml:space=\"preserve\">Ana</t>"), "{x}");
    }

    #[test]
    fn what_is_not_plain_is_left_to_be_made_anew() {
        // Another table, a column in the middle, a file that reads otherwise.
        assert!(sheet("a,b\n1,2\n").is_none());
        assert!(sheet(&TEXT.replace("Item,Plan", "Item,Who,Plan").replace("Rent,", "Rent,Ana,")).is_none());
        assert!(changed(&file(), &sheet_rows("x,y\n1,2\n"), &sheet_rows("x,y\n1,3\n")).is_none() && changed(b"PK", &[], &[]).is_none());
        assert!(a_copy(&sheet_rows(TEXT), &sheet_rows(&TEXT.replace("Phone", "Mobile"))) && !a_copy(&sheet_rows(TEXT), &sheet_rows("a,b\n1,2\n")));
        assert_eq!((day("2027-01-03"), day("1/3/2027"), day("2027-02-30"), day("5")), (Some(46390.0), Some(46390.0), None, None));
        assert_eq!(sent("IF(A1=\"B2\",LOG10(C3),$D$4)", &|r, _, _| Some(r + 1)).unwrap(), "IF(A2=\"B2\",LOG10(C4),$D$5)");
        assert_eq!((letters(28), column("AB")), ("AB".into(), Some(28)));
    }
}
