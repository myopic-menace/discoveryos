//! A whole table changed by the app: which rows stay, their order, a new
//! column, a file for each team. The model only says what. Writing 240 rows
//! out again takes a small model ten minutes, and some of them go missing.

use crate::localai_make::{self as make, Made};
use crate::localai_read::number;
use crate::localai_tools::{calc, fmt_num, Ctx, Outcome};
use serde_json::{json, Value};
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// A file for each, up to so many.
const MOST_FILES: usize = 40;

#[derive(Clone, Debug, PartialEq)]
struct Table {
    head: Vec<String>,
    rows: Vec<Vec<String>>,
    /// The last row, when it is the sum of the others.
    total: Option<Vec<String>>,
}

fn is_total(r: &[String]) -> bool {
    r.iter().find(|c| !c.trim().is_empty()).is_some_and(|c| matches!(c.trim().trim_end_matches(':').to_lowercase().as_str(), "total" | "totals" | "sum" | "grand total"))
}

fn read(text: &str, sheet: &str) -> Result<Table, String> {
    let text = text.trim_start_matches('\u{feff}');
    let whole = format!("\n{text}");
    let mut body = text;
    if text.starts_with(crate::office::SHEET) {
        let mark = format!("\n{}", crate::office::SHEET);
        let all: Vec<(&str, &str)> = whole.split(&mark).skip(1).map(|s| s.split_once('\n').unwrap_or((s, ""))).collect();
        body = match all.iter().find(|s| !sheet.is_empty() && s.0.trim().eq_ignore_ascii_case(sheet.trim())).or(all.first().filter(|_| all.len() == 1)) {
            Some(s) => s.1,
            None => return Err(format!("It has several sheets: {}. Say which one in sheet.", all.iter().map(|s| s.0.trim()).collect::<Vec<_>>().join(", "))),
        };
    }
    let first = body.lines().find(|l| !l.trim().is_empty()).ok_or("There is nothing in that file.")?;
    let between = [',', ';', '\t'].into_iter().max_by_key(|s| first.matches(*s).count()).unwrap_or(',');
    let mut rows: Vec<Vec<String>> = crate::localai_slides::read_cells(body, between).into_iter().filter(|r| r.iter().any(|c| !c.trim().is_empty())).collect();
    if rows.len() < 2 {
        return Err("That file has no table with a heading and rows under it.".into());
    }
    let head: Vec<String> = rows.remove(0).into_iter().map(|c| c.trim().to_string()).collect();
    if let Some(r) = rows.iter().find(|r| r.len() > head.len() && r[head.len()..].iter().any(|c| !c.trim().is_empty())) {
        return Err(format!("The row \u{201c}{}\u{201d} has more cells than the heading, so the columns aren't sure.", r.join(",")));
    }
    rows.iter_mut().for_each(|r| r.resize(head.len(), String::new()));
    let total = rows.last().filter(|r| rows.len() > 2 && is_total(r)).cloned();
    if total.is_some() {
        rows.pop();
    }
    Ok(Table { head, rows, total })
}

fn words(t: &Table) -> String {
    let cell = |c: &String| if c.contains([',', '"', '\n']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() };
    std::iter::once(&t.head).chain(&t.rows).chain(&t.total).map(|r| r.iter().map(cell).collect::<Vec<_>>().join(",") + "\n").collect()
}

/// A column by its name, or by what it is called in part when only one is.
fn column(t: &Table, name: &str) -> Result<usize, String> {
    let n = name.trim().to_lowercase();
    let low: Vec<String> = t.head.iter().map(|h| h.trim().to_lowercase()).collect();
    if let Some(i) = low.iter().position(|h| *h == n) {
        return Ok(i);
    }
    let near: Vec<usize> = (0..low.len()).filter(|i| n.len() > 1 && !low[*i].is_empty() && (low[*i].contains(&n) || n.contains(&low[*i]))).collect();
    match near[..] {
        [i] => Ok(i),
        _ => Err(format!("There is no column \u{201c}{}\u{201d}. The columns are: {}.", name.trim(), t.head.join(", "))),
    }
}

/// 2026-03-05, 3/5/2026, March 5, 2026 and 5 March 2026 as 20260305.
pub(crate) fn date(c: &str) -> Option<i64> {
    let c = c.trim();
    let n = |x: &str| x.parse::<i64>().ok();
    let put = |y: i64, m: i64, d: i64| (y > 1000 && (1..=12).contains(&m) && (1..=31).contains(&d)).then_some(y * 10_000 + m * 100 + d);
    let parts: Vec<&str> = c.split(['-', '/', '.', ' ', ',', 'T']).filter(|p| !p.is_empty()).collect();
    let [a, b, y, ..] = parts[..] else { return None };
    if a.len() == 4 && c.contains('-') {
        return put(n(a)?, n(b)?, n(y)?);
    }
    let month = |w: &str| ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"].iter().position(|m| w.len() >= 3 && w.to_lowercase().starts_with(m)).map(|i| i as i64 + 1);
    if let Some(m) = month(a) {
        return put(n(y)?, m, n(b.trim_end_matches(|c: char| c.is_alphabetic()))?);
    }
    if let Some(m) = month(b) {
        return put(n(y)?, m, n(a)?);
    }
    if c.contains('/') {
        // 25/3 can only be a day first.
        let (p, q) = (n(a)?, n(b)?);
        return if p > 12 { put(n(y)?, q, p) } else { put(n(y)?, p, q) };
    }
    if c.contains('.') { put(n(y)?, n(b)?, n(a)?) } else { None }
}

/// Numbers by their size, dates by their day, words by the alphabet; empty
/// cells at the end.
fn order(a: &str, b: &str) -> Ordering {
    match (a.trim().is_empty(), b.trim().is_empty()) {
        (true, true) => return Ordering::Equal,
        (true, _) => return Ordering::Greater,
        (_, true) => return Ordering::Less,
        _ => {}
    }
    if let (Some(x), Some(y)) = (number(a), number(b)) {
        return x.total_cmp(&y);
    }
    if let (Some(x), Some(y)) = (date(a), date(b)) {
        return x.cmp(&y);
    }
    a.trim().to_lowercase().cmp(&b.trim().to_lowercase())
}

pub const TOOL: &str = "change_table";

pub const TESTS: [&str; 10] = ["is", "is not", "contains", "contains not", "over", "under", "at least", "at most", "empty", "not empty"];

fn passes(cell: &str, test: &str, value: &str) -> Result<bool, String> {
    let (c, v) = (cell.trim().to_lowercase(), value.trim().to_lowercase());
    let same = |v: &str| c == v || matches!((number(&c), number(v)), (Some(a), Some(b)) if (a - b).abs() < 1e-9) || matches!((date(&c), date(v)), (Some(a), Some(b)) if a == b);
    // "Oakdale or Milton" comes as one value now and then.
    let any = |v: &str| same(v) || v.contains(" or ") && v.split(" or ").any(|x| same(x.trim()));
    let size = || -> Result<Option<Ordering>, String> {
        if c.is_empty() {
            return Ok(None);
        }
        match (number(&c), number(&v), date(&c), date(&v)) {
            (Some(a), Some(b), ..) => Ok(a.partial_cmp(&b)),
            (_, _, Some(a), Some(b)) => Ok(Some(a.cmp(&b))),
            (_, None, _, None) => Err(format!("\u{201c}{value}\u{201d} is no number and no date, so nothing can be over or under it.")),
            _ => Ok(None),
        }
    };
    Ok(match test.trim().to_lowercase().as_str() {
        "is" | "" | "=" | "==" | "equals" => any(&v),
        "is not" | "not" | "!=" => !any(&v),
        "contains" => c.contains(&v),
        "contains not" | "not contains" | "does not contain" => !c.contains(&v),
        "over" | ">" | "after" | "more than" => size()? == Some(Ordering::Greater),
        "under" | "<" | "before" | "less than" => size()? == Some(Ordering::Less),
        "at least" | ">=" | "from" => matches!(size()?, Some(Ordering::Greater | Ordering::Equal)),
        "at most" | "<=" | "until" | "up to" => matches!(size()?, Some(Ordering::Less | Ordering::Equal)),
        "empty" | "is empty" => c.is_empty(),
        "not empty" | "is not empty" => !c.is_empty(),
        t => return Err(format!("\u{201c}{t}\u{201d} isn't a test. There are: {}.", TESTS.join(", "))),
    })
}

/// The signs around a number, and its places behind the point: "$8.00".
fn looks(cells: &[&str]) -> Option<(String, usize)> {
    let one = |c: &str| {
        let c = c.trim();
        number(c)?;
        let sign: String = c.chars().take_while(|x| matches!(x, '$' | '\u{20ac}' | '\u{a3}')).collect();
        Some((sign, c.rsplit_once('.').map_or(0, |x| x.1.chars().take_while(char::is_ascii_digit).count())))
    };
    let all: Vec<(String, usize)> = cells.iter().filter(|c| !c.trim().is_empty()).map(|c| one(c)).collect::<Option<_>>()?;
    let first = all.first()?.clone();
    all.iter().all(|x| *x == first).then_some(first)
}

/// A new column, or an old one worked out anew: "Price * 1.05".
fn work_out(t: &mut Table, v: &Value) -> Result<String, String> {
    let (name, sum) = (v["name"].as_str().unwrap_or("").trim().to_string(), v["formula"].as_str().unwrap_or("").trim().trim_start_matches('=').to_string());
    if name.is_empty() || sum.is_empty() {
        return Err("new_column needs a name and a formula, like {\"name\": \"Total\", \"formula\": \"Price * Quantity\"}.".into());
    }
    let low = sum.to_lowercase();
    let mut by: Vec<usize> = (0..t.head.len()).filter(|i| !t.head[*i].trim().is_empty()).collect();
    by.sort_by_key(|i| std::cmp::Reverse(t.head[*i].len()));
    // The formula in pieces: a column, or the words between two of them.
    let (mut pieces, mut at, mut plain): (Vec<Result<usize, String>>, usize, String) = (Vec::new(), 0, String::new());
    while at < sum.len() {
        let edge = |i: usize| !low[..i].ends_with(|c: char| c.is_alphanumeric());
        let hit = by.iter().copied().find(|i| {
            let h = t.head[*i].trim().to_lowercase();
            low.len() == sum.len() && low[at..].starts_with(&h) && edge(at) && !low[at + h.len()..].starts_with(|c: char| c.is_alphanumeric())
        });
        if let Some(i) = hit {
            pieces.push(Err(std::mem::take(&mut plain)));
            pieces.push(Ok(i));
            at += t.head[i].trim().len();
        } else {
            let c = sum[at..].chars().next().unwrap_or(' ');
            if !matches!(c, '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '$' | '\u{20ac}') {
                plain.push(c);
            }
            at += c.len_utf8();
        }
    }
    pieces.push(Err(plain));
    if !pieces.iter().any(Result::is_ok) {
        return Err(format!("The formula has no column in it. The columns are: {}.", t.head.join(", ")));
    }
    let old = t.head.iter().position(|h| h.eq_ignore_ascii_case(&name));
    // Written as the numbers it comes from: $8.00 stays money.
    let from = old.or_else(|| pieces.iter().filter_map(|p| p.as_ref().ok().copied()).find(|i| looks(&t.rows.iter().map(|r| r[*i].as_str()).collect::<Vec<_>>()).is_some_and(|(sign, d)| !sign.is_empty() || d == 2)));
    let style = from.and_then(|i| looks(&t.rows.iter().map(|r| r[i].as_str()).collect::<Vec<_>>()));
    let round = v["decimals"].as_u64().map(|n| n.min(8) as usize);
    let (mut cells, mut empty) = (Vec::new(), 0);
    for r in &t.rows {
        let mut e = String::new();
        let mut whole = true;
        for p in &pieces {
            match p {
                Ok(i) => match number(&r[*i]) {
                    Some(n) => e += &format!("({n})"),
                    None => whole = false,
                },
                Err(w) => e += w,
            }
        }
        if !whole {
            empty += 1;
            cells.push(String::new());
            continue;
        }
        let n = calc(&e).map_err(|x| format!("The formula \u{201c}{sum}\u{201d} can't be worked out: {x}"))?;
        cells.push(match (&style, round) {
            (_, Some(d)) => format!("{}{n:.d$}", style.as_ref().map_or("", |s| &s.0)),
            (Some((sign, d)), _) if !sign.is_empty() || *d > 0 => format!("{sign}{n:.0$}", (*d).max(if sign.is_empty() { *d } else { 2 })),
            _ => fmt_num((n * 100.0).round() / 100.0),
        });
    }
    if empty == t.rows.len() {
        return Err(format!("The cells of that formula are no numbers. The first row is: {}.", t.rows[0].join(", ")));
    }
    let at = old.unwrap_or_else(|| {
        t.head.push(name.clone());
        t.rows.iter_mut().for_each(|r| r.push(String::new()));
        if let Some(r) = &mut t.total {
            r.push(String::new());
        }
        t.head.len() - 1
    });
    t.rows.iter_mut().zip(cells).for_each(|(r, c)| r[at] = c);
    Ok(format!("{} {name} as {sum}{}", if old.is_some() { "worked out" } else { "added" }, if empty > 0 { format!(", left empty in {empty} rows without a number") } else { String::new() }))
}

/// One row for each town, with how many rows it has and the sums.
fn gather(t: &Table, by: usize, add: &[usize]) -> Table {
    let mut groups: Vec<(String, usize, Vec<f64>)> = Vec::new();
    for r in &t.rows {
        let key = r[by].trim();
        let i = groups.iter().position(|g| g.0.eq_ignore_ascii_case(key)).unwrap_or_else(|| {
            groups.push((key.to_string(), 0, vec![0.0; add.len()]));
            groups.len() - 1
        });
        groups[i].1 += 1;
        add.iter().enumerate().for_each(|(n, c)| groups[i].2[n] += number(&r[*c]).unwrap_or(0.0));
    }
    let round = |n: f64| fmt_num((n * 100.0).round() / 100.0);
    let mut head = vec![t.head[by].clone(), "Rows".to_string()];
    head.extend(add.iter().map(|c| t.head[*c].clone()));
    Table { head, rows: groups.into_iter().map(|(k, n, s)| [k, n.to_string()].into_iter().chain(s.into_iter().map(round)).collect()).collect(), total: None }
}

fn list(v: &Value) -> Vec<Value> {
    match v {
        Value::Null => Vec::new(),
        Value::Array(a) => a.clone(),
        Value::String(s) if s.trim().is_empty() => Vec::new(),
        Value::String(s) => serde_json::from_str::<Value>(s).ok().filter(|v| v.is_array() || v.is_object()).map_or_else(|| s.split(',').map(|x| json!(x.trim())).collect(), |v| list(&v)),
        v => vec![v.clone()],
    }
}

/// Everything that was asked for, in the one order that makes sense.
/// A column of numbers that nobody adds up.
fn is_id(head: &str) -> bool {
    let h = head.trim().to_lowercase();
    matches!(h.as_str(), "id" | "no" | "no." | "nr" | "#" | "number" | "order" | "invoice" | "year" | "zip" | "phone" | "month" | "day" | "age" | "code") || [" id", "_id", " number", " no", " no.", " code"].iter().any(|e| h.ends_with(e))
}

/// What the new file is called after: "orders Oakdale", "orders sorted".
fn called(v: &Value) -> String {
    let has = |k: &str| !v[k].is_null() && v[k] != "" && v[k] != json!([]) && v[k] != false;
    let keep = list(&v["keep"]);
    let value = match &keep[..] { [k] if k["test"].as_str().is_none_or(|t| matches!(t, "is" | "=" | "==" | "contains")) => k["value"].as_str().map(|s| s.trim().replace(['/', '\\', ':'], "-")).filter(|s| !s.is_empty() && s.chars().count() < 30), _ => None };
    if let Some(s) = value {
        s
    } else if has("one_row_for_each") {
        format!("by {}", v["one_row_for_each"].as_str().unwrap_or("kind").trim().replace('/', "-"))
    } else if has("keep") {
        "picked".into()
    } else if has("tidy") {
        "clean".into()
    } else if has("no_doubles_by") && !has("new_column") {
        "without doubles".into()
    } else if has("sort_by") && !has("new_column") {
        "sorted".into()
    } else {
        "new".into()
    }
}

fn change(mut t: Table, v: &Value) -> Result<(Vec<(String, Table)>, String), String> {
    let mut did = Vec::new();
    for n in list(&v["tidy"]) {
        did.push(tidy(&mut t, &n)?);
    }
    for n in list(&v["split_column"]) {
        did.push(split(&mut t, &n)?);
    }
    for n in list(&v["new_column"]) {
        did.push(work_out(&mut t, &n)?);
    }
    // The number columns whose total there was, to be added up again.
    let summed: Vec<usize> = t.total.iter().flat_map(|r| r.iter().enumerate().filter(|(_, c)| number(c).is_some() || c.trim().starts_with('=')).map(|x| x.0)).collect();
    let keep = list(&v["keep"]);
    for k in &keep {
        let k = if k.is_object() { k.clone() } else { return Err("Each keep is {\"column\": ..., \"test\": ..., \"value\": ...}.".into()) };
        let c = column(&t, k["column"].as_str().unwrap_or(""))?;
        let value = match &k["value"] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            x => x.to_string(),
        };
        let (test, n) = (k["test"].as_str().unwrap_or("is"), t.rows.len());
        // Several words for one column, as a list: any of them.
        let values: Vec<String> = k["value"].as_array().map_or_else(|| vec![value.clone()], |a| a.iter().map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_string)).collect());
        let not = test.contains("not") && !test.contains("empty") || test == "!=";
        let mut left = Vec::new();
        for r in &t.rows {
            let all: Vec<bool> = values.iter().map(|x| passes(&r[c], test, x)).collect::<Result<_, _>>()?;
            if if not { all.iter().all(|b| *b) } else { all.iter().any(|b| *b) } {
                left.push(r.clone());
            }
        }
        if left.is_empty() {
            let mut seen: Vec<&str> = Vec::new();
            for r in &t.rows {
                if !seen.contains(&r[c].trim()) && seen.len() < 12 {
                    seen.push(r[c].trim());
                }
            }
            return Err(format!("No row has {} {test} \u{201c}{value}\u{201d}, so nothing was made. In that column there is, for example: {}.", t.head[c], seen.join(", ")));
        }
        t.rows = left;
        did.push(format!("kept {} of {n} rows ({} {test} {})", t.rows.len(), t.head[c], values.join(", ")).trim_end_matches([' ']).to_string());
    }
    let same = list(&v["no_doubles_by"]);
    if !same.is_empty() {
        let by: Vec<usize> = if same.iter().any(|c| matches!(c.as_str().unwrap_or("").to_lowercase().as_str(), "all" | "every column" | "*")) { (0..t.head.len()).collect() } else { same.iter().map(|c| column(&t, c.as_str().unwrap_or(""))).collect::<Result<_, _>>()? };
        let (n, mut seen) = (t.rows.len(), std::collections::HashSet::new());
        t.rows.retain(|r| seen.insert(by.iter().map(|c| r[*c].trim().to_lowercase()).collect::<Vec<_>>()));
        did.push(format!("took {} double rows out", n - t.rows.len()));
    }
    if let Some(by) = v["one_row_for_each"].as_str().filter(|s| !s.trim().is_empty()) {
        let by = column(&t, by)?;
        let asked = list(&v["add_up"]);
        let add: Vec<usize> = if asked.is_empty() { (0..t.head.len()).filter(|c| *c != by && t.rows.iter().all(|r| number(&r[*c]).is_some())).filter(|c| !is_id(&t.head[*c])).collect() } else { asked.iter().map(|c| column(&t, c.as_str().unwrap_or(""))).collect::<Result<_, _>>()? };
        did.push(format!("one row for each {}", t.head[by]));
        t = gather(&t, by, &add);
    } else if t.total.is_some() && (!keep.is_empty() || !same.is_empty() || !v["new_column"].is_null()) {
        let sums: Vec<(usize, f64)> = (0..t.head.len()).filter(|c| summed.contains(c)).map(|c| (c, t.rows.iter().filter_map(|r| number(&r[c])).sum())).collect();
        if let Some(r) = &mut t.total {
            for (c, n) in sums {
                let style = looks(&t.rows.iter().map(|r| r[c].as_str()).collect::<Vec<_>>());
                r[c] = style.map_or_else(|| fmt_num((n * 100.0).round() / 100.0), |(sign, d)| format!("{sign}{n:.d$}"));
            }
        }
        did.push("added the total up again".into());
    }
    if let Some(by) = v["sort_by"].as_str().filter(|s| !s.trim().is_empty()) {
        let c = column(&t, by)?;
        let back = v["biggest_first"].as_bool().unwrap_or(false) || v["biggest_first"] == "true";
        t.rows.sort_by(|a, b| {
            let o = order(&a[c], &b[c]);
            if back && !a[c].trim().is_empty() && !b[c].trim().is_empty() { o.reverse() } else { o }
        });
        did.push(format!("sorted by {}{}", t.head[c], if back { ", the biggest or newest first" } else { "" }));
    }
    if let Some(n) = v["first_rows_only"].as_u64().filter(|n| *n > 0 && (*n as usize) < t.rows.len()) {
        t.rows.truncate(n as usize);
        t.total = None;
        did.push(format!("only the first {n}"));
    }
    let each = v["file_for_each"].as_str().filter(|s| !s.trim().is_empty()).map(|c| column(&t, c)).transpose()?;
    let mut parts: Vec<(String, Table)> = Vec::new();
    if let Some(c) = each {
        for r in &t.rows {
            let key = r[c].trim();
            let i = parts.iter().position(|p| p.0.eq_ignore_ascii_case(key)).unwrap_or_else(|| {
                parts.push((key.to_string(), Table { head: t.head.clone(), rows: Vec::new(), total: None }));
                parts.len() - 1
            });
            parts[i].1.rows.push(r.clone());
        }
        if parts.len() > MOST_FILES {
            return Err(format!("There are {} different things under {}, too many for a file each. Nothing was made.", parts.len(), t.head[c]));
        }
        did.push(format!("a file for each {}", t.head[c]));
    } else {
        parts.push((String::new(), t));
    }
    let cols = list(&v["columns"]);
    if !cols.is_empty() {
        let at: Vec<usize> = cols.iter().map(|c| column(&parts[0].1, c.as_str().unwrap_or(""))).collect::<Result<_, _>>()?;
        let same = at.iter().copied().eq(0..parts[0].1.head.len());
        let pick = |r: &Vec<String>| at.iter().map(|c| r[*c].clone()).collect::<Vec<_>>();
        for (_, t) in &mut parts {
            *t = Table { head: pick(&t.head), rows: t.rows.iter().map(pick).collect(), total: t.total.as_ref().map(pick).filter(|r| is_total(r)) };
        }
        if !same || did.is_empty() {
            did.push("with only these columns".into());
        }
    }
    if did.is_empty() {
        return Err("Nothing was asked of the table: fill in what is to change (keep, sort_by, tidy, split_column, new_column, no_doubles_by, one_row_for_each, file_for_each or columns).".into());
    }
    Ok((parts, did.join("; ")))
}

/// Several files one under the other, each column under its own heading.
fn together(all: Vec<(String, Table)>, from: &str) -> Table {
    let mut head: Vec<String> = Vec::new();
    for h in all.iter().flat_map(|t| &t.1.head) {
        if !head.iter().any(|x| x.eq_ignore_ascii_case(h)) {
            head.push(h.clone());
        }
    }
    let mut rows = Vec::new();
    for (name, t) in &all {
        let at: Vec<Option<usize>> = head.iter().map(|h| t.head.iter().position(|x| x.eq_ignore_ascii_case(h))).collect();
        let stem = Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let name = stem.chars().next().map(|c| c.to_uppercase().collect::<String>() + &stem[c.len_utf8()..]).unwrap_or_default();
        rows.extend(t.rows.iter().map(|r| (!from.is_empty()).then(|| name.clone()).into_iter().chain(at.iter().map(|i| i.map_or(String::new(), |i| r[i].clone()))).collect::<Vec<_>>()));
    }
    if !from.is_empty() {
        head.insert(0, from.to_string());
    }
    Table { head, rows, total: None }
}

/// Said with the question where writing the rows out isn't the way: a long
/// table, or a file for each.
pub fn hint(tables: &[(&str, &str)], ask: &str) -> Option<String> {
    let q = ask.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    let (name, text) = tables.first()?;
    if let Some(kind) = other_kind(name, ask).filter(|_| tables.len() == 1) {
        let stem = name.rsplit_once('.').map_or(*name, |x| x.0);
        return Some(format!("(From the app, not the person: don't write the rows of {name} out yourself. Call {TOOL} with \"file\": \"{name}\" and \"save_as\": \"{stem}.{kind}\", and with nothing else unless they want something changed as well: the app copies every row exactly.)"));
    }
    let each = has(&["separate file", "separate spreadsheet", "own file", "file for each", "file for every", "file per ", "spreadsheet for each", "spreadsheet for every", "list for each", "split"]);
    let rows = text.lines().count();
    // 40 rows a small model still writes out right, in about a minute.
    let long = rows > 40 || text.len() > 3_000;
    let file = has(&["file", "sheet", "list", "table", "sort", "only", "column", "remove", "delete", "take out", "double", "duplicate", "filter", "csv", "excel"]) && !has(&["word document", "as a pdf", "slides", " deck", "presentation"]);
    let messy = has(&["clean up", "clean this", "tidy", "messy", "capital", "same format", "same way", "phone numbers like", "numbers like", "dates like", "into first and last", "first name and last name", "first and last name"]) && !q.trim_end().ends_with('?');
    let many = tables.len() > 1 && has(&["together", "merge", "combine", "one file", "one list", "one spreadsheet", "one table"]);
    if !(each && file || messy || long && file && (!q.trim_end().ends_with('?') || q.contains("can you") || q.contains("could you")) || long && many) {
        return None;
    }
    Some(format!("(From the app, not the person: {name} has {} rows. If they want a file of it, don't write the rows out yourself: call {TOOL} once with {} and what is to change. It does every row exactly and saves the new file{}.)", rows - 1, if many { format!("files [{}]", tables.iter().map(|t| format!("\"{}\"", t.0)).collect::<Vec<_>>().join(", ")) } else { format!("the file {name}") }, if each { ". For a separate file for each, give the column in file_for_each" } else if messy { ". How cells are to be written goes in tidy, one for each column: like is Proper Capitals, or an example of a phone number or date; a column into two goes in split_column" } else { "" }))
}

/// "Turn this into a spreadsheet": a list in JSON as rows with commas. A
/// small model wrote "cruise" for crime on the way. None when it is no list.
pub fn json_rows(text: &str) -> Option<String> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).ok()?;
    let all = match &v {
        Value::Array(a) => a,
        // {"count": 3, "films": [...]}
        Value::Object(o) => {
            let mut lists = o.values().filter_map(|v| v.as_array()).filter(|a| a.iter().any(Value::is_object));
            lists.next().filter(|_| lists.next().is_none())?
        }
        _ => return None,
    };
    fn flat(key: &str, v: &Value, out: &mut Vec<(String, String)>) {
        match v {
            Value::Object(o) if !o.is_empty() => o.iter().for_each(|(k, v)| flat(&if key.is_empty() { k.clone() } else { format!("{key}.{k}") }, v, out)),
            Value::Array(a) if a.iter().all(|x| !x.is_object() && !x.is_array()) => out.push((key.into(), a.iter().map(plain).collect::<Vec<_>>().join(", "))),
            Value::Object(_) => out.push((key.into(), String::new())),
            v => out.push((key.into(), plain(v))),
        }
    }
    fn plain(v: &Value) -> String {
        match v {
            Value::Null => String::new(),
            Value::String(s) => s.replace(['\r', '\n'], " "),
            v => v.to_string(),
        }
    }
    let rows: Vec<Vec<(String, String)>> = all.iter().map(|x| { let mut r = Vec::new(); flat("", x, &mut r); r }).collect();
    if rows.is_empty() || !all.iter().all(Value::is_object) {
        return None;
    }
    let mut head: Vec<String> = Vec::new();
    rows.iter().flatten().for_each(|(k, _)| if !head.contains(k) { head.push(k.clone()) });
    // In the order the file has them.
    head.sort_by_key(|k| { let mut at = 0; k.split('.').for_each(|p| at += text[at..].find(&format!("\"{p}\"")).unwrap_or(0)); at });
    Some(words(&Table { rows: rows.iter().map(|r| head.iter().map(|h| r.iter().find(|c| c.0 == *h).map(|c| c.1.clone()).unwrap_or_default()).collect()).collect(), head, total: None }))
}

/// A table in a PDF, by where its cells stand on the page. None where it
/// isn't sure: text in two columns, a cell over two lines, no heading.
pub fn pdf_rows(text: &str) -> Option<String> {
    struct Cell { from: usize, to: usize, t: String }
    let cut = |l: &str| -> Vec<Cell> {
        let (mut out, mut c): (Vec<Cell>, Option<Cell>) = (Vec::new(), None);
        let mut gap = 0;
        for (i, x) in l.chars().enumerate() {
            if x.is_whitespace() {
                gap += 1;
                continue;
            }
            if gap > 1 {
                out.extend(c.take());
            }
            let d = c.get_or_insert(Cell { from: i, to: i, t: String::new() });
            if gap == 1 && !d.t.is_empty() {
                d.t.push(' ');
            }
            d.t.push(x);
            d.to = i + 1;
            gap = 0;
        }
        out.extend(c);
        out
    };
    let all: Vec<Vec<Cell>> = text.split(['\n', '\u{c}']).map(cut).filter(|l| !l.is_empty()).collect();
    let n = all.iter().map(Vec::len).max().filter(|n| (2..=14).contains(n))?;
    let at = all.iter().position(|l| l.len() == n)?;
    let head = &all[at];
    let figure = |t: &str| t.chars().filter(char::is_ascii_digit).count() * 2 > t.chars().filter(|c| !c.is_whitespace()).count();
    if head.iter().any(|c| figure(&c.t) || c.t.chars().count() > 40) {
        return None;
    }
    let said = |l: &[Cell]| l.iter().map(|c| c.t.clone()).collect::<Vec<_>>().join(" ");
    let above: Vec<String> = all[..=at].iter().map(|l| said(l)).collect();
    let page = |t: &str| { let w: Vec<&str> = t.split_whitespace().filter(|w| !matches!(w.to_lowercase().as_str(), "page" | "of" | "/" | "-")).collect(); !w.is_empty() && w.len() < 3 && w.iter().all(|w| w.chars().all(|c| c.is_ascii_digit() || c == '/')) };
    let mut rows: Vec<Vec<String>> = Vec::new();
    // What is only right when no row comes after it.
    let mut under = false;
    for l in &all[at + 1..] {
        let t = said(l);
        if page(&t) || above.contains(&t) {
            continue;
        }
        if l.len() == 1 {
            under = true;
            continue;
        }
        if under {
            return None;
        }
        let mut r = vec![String::new(); n];
        let mut ends = vec![0; n];
        let mut last: Option<(usize, usize)> = None;
        for c in l {
            let (k, _) = head.iter().enumerate().map(|(i, h)| (i, h.from.abs_diff(c.from).min(h.to.abs_diff(c.to)))).min_by_key(|x| x.1)?;
            // Two in one place.
            if last.is_some_and(|(p, _)| p >= k) {
                return None;
            }
            last = Some((k, c.to));
            r[k] = c.t.clone();
            ends[k] = c.to;
        }
        // One that runs over the place of the next, which then seems empty.
        if (1..n).any(|k| r[k].is_empty() && ends[k - 1] > head[k].from + 1) {
            return None;
        }
        rows.push(r);
    }
    let size: usize = rows.iter().flatten().map(|c| c.chars().count()).sum();
    let whole = rows.iter().filter(|r| r.iter().all(|c| !c.is_empty())).count();
    let figures = (0..n).any(|c| rows.iter().filter(|r| r[c].chars().any(|c| c.is_ascii_digit())).count() * 10 > rows.len() * 7);
    if rows.len() < 2 || size > rows.len() * n * 28 || n < 3 && !figures || n == 2 && whole * 10 < rows.len() * 8 {
        return None;
    }
    Some(words(&Table { head: head.iter().map(|c| c.t.clone()).collect(), rows, total: None }))
}

/// Rows as JSON: a number stays one, a code like 007 stays as it is written.
fn as_json(t: &Table) -> String {
    let cell = |c: &str| match c.parse::<f64>() {
        Ok(_) if serde_json::from_str::<serde_json::Number>(c).is_ok_and(|n| n.to_string() == c) => c.to_string(),
        _ => json!(c).to_string(),
    };
    let rows: Vec<String> = t.rows.iter().map(|r| format!("  {{ {} }}", t.head.iter().zip(r).map(|(h, c)| format!("{}: {}", json!(h), cell(c.trim()))).collect::<Vec<_>>().join(", "))).collect();
    format!("[\n{}\n]\n", rows.join(",\n"))
}

/// "omar AZIZ " as Omar Aziz; McKay and USA-born words that are mixed stay.
fn capitals(c: &str) -> String {
    let mixed = |w: &str| w.chars().any(char::is_lowercase) && w.chars().skip(1).any(char::is_uppercase);
    c.split_whitespace().map(|w| {
        if mixed(w) && c.split_whitespace().all(|w| w.chars().next().is_none_or(|f| !f.is_lowercase())) {
            return w.to_string();
        }
        let mut first = true;
        w.chars().flat_map(|x| {
            let up = first && x.is_alphabetic();
            first = if x.is_alphabetic() { false } else { matches!(x, '-' | '(' | '"' | '/' | '.') || first };
            if up { x.to_uppercase().collect::<Vec<_>>() } else { x.to_lowercase().collect() }
        }).collect()
    }).collect::<Vec<String>>().join(" ")
}

/// Every cell of a column written one way: by a word for it, or by an example
/// of a phone number or a date. What doesn't fit stays and is told.
fn tidy(t: &mut Table, v: &Value) -> Result<String, String> {
    let c = column(t, v["column"].as_str().unwrap_or(""))?;
    let like = v["like"].as_str().unwrap_or("").trim().to_string();
    let low = like.to_lowercase();
    let digits = |x: &str| x.chars().filter(char::is_ascii_digit).collect::<String>();
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let day = |n: i64| -> String {
        let (y, m, d) = (n / 10_000, n / 100 % 100, n % 100);
        let long = MONTHS[(m - 1) as usize];
        let wide = like.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).all(|p| p.len() > 1);
        let two = |x: i64| if wide { format!("{x:02}") } else { x.to_string() };
        if let Some(name) = low.split(|c: char| !c.is_alphabetic()).find(|w| w.len() > 2) {
            let m = if name.len() > 3 || long.len() == 3 { long } else { &long[..3] };
            return if low.starts_with(|c: char| c.is_ascii_digit()) { format!("{d} {m} {y}") } else { format!("{m} {d}, {y}") };
        }
        let sign = like.chars().find(|c| !c.is_ascii_digit()).unwrap_or('-');
        let parts: Vec<&str> = like.split(sign).collect();
        if parts[0].len() == 4 { format!("{y}{sign}{m:02}{sign}{d:02}") } else if sign == '.' || parts[0].parse::<i64>().is_ok_and(|x| x > 12) { format!("{}{sign}{}{sign}{y}", two(d), two(m)) } else { format!("{}{sign}{}{sign}{y}", two(m), two(d)) }
    };
    let phone = digits(&like).len() > 6 && date(&like).is_none();
    let is_date = date(&like).is_some();
    let way: Box<dyn Fn(&str) -> Option<String>> = match low.as_str() {
        _ if is_date => Box::new(move |x| date(x).map(day)),
        _ if phone => Box::new(|x| {
            let (d, n) = (digits(x), digits(&like).len());
            let d = if d.len() == n + 1 && d.starts_with('1') { d[1..].to_string() } else { d };
            // An extension or words beside it aren't dropped.
            if d.len() != n || x.chars().any(char::is_alphabetic) {
                return None;
            }
            let mut d = d.chars();
            Some(like.chars().map(|c| if c.is_ascii_digit() { d.next().unwrap_or(c) } else { c }).collect())
        }),
        "small letters" | "lowercase" | "lower case" | "lower" => Box::new(|x| Some(x.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase())),
        "capitals" | "uppercase" | "upper case" | "upper" | "all caps" => Box::new(|x| Some(x.split_whitespace().collect::<Vec<_>>().join(" ").to_uppercase())),
        "no extra spaces" | "trim" | "trimmed" => Box::new(|x| Some(x.split_whitespace().collect::<Vec<_>>().join(" "))),
        w if w.contains("capital") || w.contains("proper") || w.contains("title") || w.contains("name") => Box::new(|x| Some(capitals(x))),
        _ => return Err("like is \"Proper Capitals\", \"CAPITALS\", \"small letters\", \"no extra spaces\", or an example: 555-010-2244 for a phone number, 2027-01-31 for a date.".into()),
    };
    let (mut n, mut left) = (0, Vec::new());
    for r in &mut t.rows {
        if r[c].trim().is_empty() {
            continue;
        }
        match way(&r[c]) {
            Some(new) if new != r[c] => { r[c] = new; n += 1; }
            Some(_) => {}
            None => left.push(r[c].trim().to_string()),
        }
    }
    if n == 0 && !left.is_empty() {
        return Err(format!("Nothing in {} can be written that way, for example \u{201c}{}\u{201d}.", t.head[c], left[0]));
    }
    Ok(format!("{} tidied ({n} changed){}", t.head[c], if left.is_empty() { String::new() } else { format!(", but these stayed as they were, tell the person: {}", left.iter().take(6).cloned().collect::<Vec<_>>().join(", ")) }))
}

/// "Name" into First and Last: at a sign, or at the last space for two.
fn split(t: &mut Table, v: &Value) -> Result<String, String> {
    let c = column(t, v["column"].as_str().unwrap_or(""))?;
    let into: Vec<String> = list(&v["into"]).iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).filter(|s| !s.is_empty()).collect();
    if !(2..=6).contains(&into.len()) {
        return Err("into needs the names of the new columns, like [\"First name\", \"Last name\"].".into());
    }
    let at = v["at"].as_str().filter(|a| !a.is_empty() && *a != "space").unwrap_or(" ").to_string();
    let was = t.head[c].clone();
    let n = into.len();
    let cut = |x: &str| -> Vec<String> {
        let x = x.trim();
        let mut p: Vec<String> = if at.trim().is_empty() && n == 2 {
            // "Park, Lena" has the last name first.
            match x.split_once(',').filter(|_| into[0].to_lowercase().contains("first")) {
                Some((l, f)) => vec![f.trim().into(), l.trim().into()],
                None => x.rsplit_once(char::is_whitespace).map_or(vec![x.into()], |(a, b)| vec![a.trim().into(), b.into()]),
            }
        } else if at.trim().is_empty() { x.splitn(n, char::is_whitespace).map(|p| p.trim().to_string()).collect() } else { x.splitn(n, at.trim()).map(|p| p.trim().to_string()).collect() };
        p.resize(n, String::new());
        p
    };
    for r in t.rows.iter_mut().chain(&mut t.total) {
        let p = cut(&r[c]);
        r.splice(c..=c, p);
    }
    t.head.splice(c..=c, into.iter().cloned());
    Ok(format!("{was} split into {}", into.join(" and ")))
}

/// A list of people as contact cards, by what its columns are called. None
/// without names, or without a way to reach anyone.
fn as_cards(t: &Table) -> Option<String> {
    let low: Vec<Vec<String>> = t.head.iter().map(|h| h.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()).collect();
    let is = |c: usize, w: &[&str]| low[c].iter().any(|x| w.contains(&x.as_str()));
    let col = |w: &[&str]| (0..low.len()).find(|c| is(*c, w));
    let (first, last) = (col(&["first", "given", "firstname"]), col(&["last", "surname", "family", "lastname"]));
    let whole = (0..low.len()).find(|c| is(*c, &["name", "who", "person", "contact"]) && Some(*c) != first && Some(*c) != last && !is(*c, &["company", "phone", "email"]));
    if whole.is_none() && first.is_none() {
        return None;
    }
    let (mut reach, mut out) = (false, String::new());
    let safe = |x: &str| x.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,");
    for r in &t.rows {
        let get = |c: Option<usize>| c.map(|c| r[c].trim().to_string()).unwrap_or_default();
        let (mut a, mut b) = (get(first), get(last));
        if a.is_empty() && b.is_empty() {
            let n = get(whole);
            (a, b) = match n.split_once(',') { Some((l, f)) => (f.trim().into(), l.trim().into()), None => n.rsplit_once(' ').map_or((n.clone(), String::new()), |(x, y)| (x.trim().into(), y.into())) };
        }
        let name = format!("{a} {b}").trim().to_string();
        if name.is_empty() {
            continue;
        }
        out += &format!("BEGIN:VCARD\nVERSION:3.0\nN:{};{};;;\nFN:{}\n", safe(&b), safe(&a), safe(&name));
        for c in (0..low.len()).filter(|c| ![first, last, whole].contains(&Some(*c)) && !r[*c].trim().is_empty()) {
            let x = r[c].trim();
            if is(c, &["email", "mail", "e"]) || x.contains('@') && !x.contains(' ') {
                out += &format!("EMAIL:{x}\n");
                reach = true;
            } else if is(c, &["phone", "tel", "telephone", "mobile", "cell", "number", "home", "work"]) && x.chars().filter(char::is_ascii_digit).count() > 4 && !x.chars().any(|c| c.is_alphabetic()) {
                out += &format!("TEL;TYPE={}:{x}\n", if is(c, &["home"]) { "HOME" } else if is(c, &["work", "office"]) { "WORK" } else { "CELL" });
                reach = true;
            } else if is(c, &["address", "street"]) {
                out += &format!("ADR:;;{};;;;\n", safe(x));
            } else if is(c, &["company", "organization", "firm", "employer"]) {
                out += &format!("ORG:{}\n", safe(x));
            } else if let Some(d) = date(x).filter(|_| is(c, &["birthday", "born", "birthdate", "birth"])) {
                out += &format!("BDAY:{}-{:02}-{:02}\n", d / 10_000, d / 100 % 100, d % 100);
            } else {
                out += &format!("NOTE:{}: {}\n", safe(&t.head[c]), safe(x));
            }
        }
        out += "END:VCARD\n";
    }
    reach.then_some(out)
}

/// The same table as another kind of file, when that is what they ask for:
/// the kind it becomes.
fn other_kind(name: &str, ask: &str) -> Option<&'static str> {
    let (n, q) = (name.to_lowercase(), ask.to_lowercase());
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    if !has(&["turn ", "convert", "make ", "change ", "save ", "give me", "export", " into ", " as a", "need "]) {
        return None;
    }
    match n.rsplit('.').next()? {
        "csv" | "tsv" | "xlsx" | "xls" | "ods" if has(&["vcf", "vcard", "contacts file", "contact file", "contact card", "phone's contacts", "phone contacts", "into my contacts", "in my contacts"]) => Some("vcf"),
        "json" | "pdf" if has(&["csv"]) => Some("csv"),
        "json" | "pdf" if has(&["spreadsheet", "excel", "xlsx", "a table", "a sheet"]) => Some("xlsx"),
        "csv" | "tsv" if has(&["spreadsheet", "excel", "xlsx"]) && has(&["into ", "convert", "as a", "as an", "to excel", "to xlsx"]) => Some("xlsx"),
        "xlsx" | "xls" | "ods" if has(&["csv"]) => Some("csv"),
        "csv" | "tsv" | "xlsx" | "xls" | "ods" if has(&["json"]) => Some("json"),
        _ => None,
    }
}

/// Is there a table in this chat, or one asked about?
pub fn offered(ctx: &Ctx) -> bool {
    let is = |n: &str| crate::localai_read::is_table(n) || n.to_lowercase().ends_with(".json") || n.to_lowercase().ends_with(".pdf") && ctx.chat.msgs.iter().rev().find(|m| m.user).is_some_and(|m| other_kind(n, &m.text).is_some());
    ctx.chat.msgs.iter().any(|m| m.attachments.iter().any(|a| !a.image && is(&a.name)) || m.files.iter().any(|f| is(f)))
        || ctx.chat.msgs.iter().rev().find(|m| m.user).is_some_and(|m| { let t = m.text.to_lowercase(); [".csv", ".xlsx", "spreadsheet", "csv file", "excel"].iter().any(|w| t.contains(w)) && ["file", "folder", "documents", "downloads"].iter().any(|w| t.contains(w)) })
}

pub fn tool(ctx: &Ctx, v: &Value) -> Outcome {
    match run(ctx, v) {
        Ok((mut all, did, rows)) => {
            let first = all.remove(0);
            let name = |m: &Made| m.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let names: Vec<String> = std::iter::once(&first).chain(&all).map(name).collect();
            let mut r = json!({ "saved": true, "file": names[0], "done": did, "rows": rows, "note": "Every row was done by the app, exactly. The person sees the file under your answer with Open and Download buttons; don't paste its content. Say in a sentence or two what it is." });
            if names.len() > 1 {
                r["files"] = json!(names);
                r["_more_files"] = json!(all.iter().map(|m| m.path.display().to_string()).collect::<Vec<_>>());
            }
            if let Some(p) = &first.instead_of {
                r["_instead_of"] = json!(p.display().to_string());
            }
            Outcome { words: if names.len() > 1 { format!("Made {} files", names.len()) } else { format!("Made {}", names[0]) }, file: Some(first.path.display().to_string()), result: r }
        }
        Err(e) => Outcome { result: json!({ "error": e }), words: "Couldn't change the table".into(), file: None },
    }
}

/// A new column of "SUM(Hours)": a formula works on one row, so what is meant
/// is the sum of each group, or a total at the bottom (then true). A small
/// model asked for it five times over and then wrote a wrong table itself.
fn sum_meant(v: &Value) -> (Value, bool) {
    let f = v["new_column"]["formula"].as_str().unwrap_or("").trim().trim_start_matches('=');
    let of = f.split_once('(').filter(|(w, r)| matches!(w.trim().to_lowercase().as_str(), "sum" | "total") && r.ends_with(')') && !r.contains(['(', ',', '+', '*', '/', ':'])).map(|(_, r)| r.trim_end_matches(')').trim().trim_matches(['"', '\'', '[', ']']).to_string());
    let Some(of) = of.filter(|x| !x.is_empty()) else { return (v.clone(), false) };
    let (mut v, new) = (v.clone(), v["new_column"]["name"].as_str().unwrap_or("").to_string());
    let groups = v["one_row_for_each"].as_str().is_some_and(|x| !x.trim().is_empty());
    if let Some(o) = v.as_object_mut() {
        o.remove("new_column");
        if groups && o.get("add_up").is_none_or(|a| list(a).is_empty()) {
            o.insert("add_up".into(), json!([of]));
        }
        if let Some(c) = o.get("columns").map(list).filter(|c| !c.is_empty()) {
            let mut left: Vec<Value> = c.into_iter().filter(|c| !c.as_str().is_some_and(|c| c.trim().eq_ignore_ascii_case(&new))).collect();
            if !left.iter().any(|c| c.as_str().is_some_and(|c| c.trim().eq_ignore_ascii_case(&of))) {
                left.push(json!(of));
            }
            o.insert("columns".into(), json!(left));
        }
    }
    (v, !groups)
}

/// "And the grand total at the bottom": a row under the others.
fn total_asked(ask: &str) -> bool {
    let q = ask.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    has(&["total row", "row with the total", "row for the total", "grand total"]) || has(&["total", "sum", "add up", "added up"]) && has(&["at the bottom", "at the end", "underneath", "last row", "in the bottom"]) || !q.contains("column") && has(&["and a total", "with a total", "plus a total", "and the total", "with the total", "and totals"]) && !q.trim_end().ends_with("total?")
}

/// The sums under the columns where a sum says something: not under what one
/// piece costs, a year or a percentage. Under the new column alone when there
/// is one.
fn add_total(t: &mut Table, new: &str) -> bool {
    if t.total.is_some() || t.rows.is_empty() {
        return false;
    }
    let only = (1..t.head.len()).find(|c| !new.is_empty() && t.head[*c].trim().eq_ignore_ascii_case(new));
    let mut row = vec![String::new(); t.head.len()];
    for c in 1..t.head.len() {
        let low = t.head[c].to_lowercase();
        let of_one = low.split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "each" | "per" | "price" | "rate" | "unit" | "year" | "age" | "percent" | "rating" | "score" | "average" | "month" | "week" | "day" | "date"));
        let cells: Vec<&str> = t.rows.iter().map(|r| r[c].as_str()).collect();
        let n: Vec<f64> = cells.iter().filter_map(|x| number(x)).collect();
        if n.is_empty() || cells.iter().any(|x| !x.trim().is_empty() && (number(x).is_none() || x.contains('%'))) || only.map_or(of_one || is_id(&t.head[c]), |o| o != c) {
            continue;
        }
        let sum: f64 = n.iter().sum();
        row[c] = looks(&cells).map_or_else(|| fmt_num((sum * 100.0).round() / 100.0), |(sign, d)| format!("{sign}{sum:.d$}"));
    }
    if row.iter().all(String::is_empty) {
        return false;
    }
    row[0] = "Total".into();
    t.total = Some(row);
    true
}

/// Only what was asked for: a small model fills in "no doubles" by itself,
/// and two people with the same shirt became one.
fn asked_only(v: &Value, asked: &str) -> Value {
    let q = asked.to_lowercase();
    let mut v = v.clone();
    if let Some(o) = v.as_object_mut().filter(|_| !["doubl", "duplic", "twice", "repeat", "dedup", "unique", "same ", "only once", "clean", "distinct", "each only", "copies"].iter().any(|w| q.contains(w))) {
        o.remove("no_doubles_by");
    }
    // A list that was only to be tidied came back in another order.
    if let Some(o) = v.as_object_mut().filter(|o| o.len() > 2 && !["sort", "order", "alphabet", "biggest", "newest", "oldest", "first", "last", "top ", "rank", "largest", "smallest", "highest", "lowest", "most ", "least ", "arrange", "cheapest", "latest", "earliest", "a to z", " by "].iter().any(|w| q.contains(w))) {
        o.remove("sort_by");
    }
    // "Put this price list into a spreadsheet", and the plants' names were
    // left out. A column goes when they say so, or name the ones they want.
    let words = ["column", "without", "leave out", "drop ", "remove", "just the", "field", "nothing but"].iter().any(|w| q.contains(w));
    let named = list(&v["columns"]).iter().all(|c| c.as_str().is_some_and(|c| q.contains(c.trim().to_lowercase().trim_end_matches('s'))));
    let more = ["keep", "sort_by", "tidy", "split_column", "new_column", "one_row_for_each", "file_for_each", "save_as"].iter().any(|k| !v[*k].is_null());
    if let Some(o) = v.as_object_mut().filter(|_| more && !words && !named) {
        o.remove("columns");
    }
    v
}

fn run(ctx: &Ctx, v: &Value) -> Result<(Vec<Made>, String, Value), String> {
    let asked: Vec<&str> = ctx.chat.msgs.iter().rev().filter(|m| m.user).take(3).map(|m| m.text.as_str()).collect();
    let (v, sum_wanted) = sum_meant(&asked_only(v, &asked.join(" ")));
    let v = &v;
    let mut names: Vec<String> = list(&v["files"]).iter().filter_map(|n| n.as_str().map(str::to_string)).collect();
    if names.is_empty() {
        names.push(v["file"].as_str().unwrap_or("").to_string());
    }
    let sheet = v["sheet"].as_str().unwrap_or("");
    let mut all: Vec<(PathBuf, Table)> = Vec::new();
    for n in &names {
        // "--- people.csv ---" and all that stands under it.
        let n = n.lines().next().unwrap_or("").trim_matches(['-', ' ']);
        let (p, text) = make::table_text(ctx, n)?;
        all.push((p, read(&text, sheet).map_err(|e| format!("{n}: {e}"))?));
    }
    let src = all[0].0.clone();
    let from = v["column_with_file_name"].as_str().unwrap_or("").trim();
    let several = all.len() > 1;
    let t = if several {
        together(all.into_iter().map(|(p, t)| (p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), t)).collect(), from)
    } else {
        all.remove(0).1
    };
    let wanted = v["save_as"].as_str().unwrap_or("").trim().to_string();
    let kind_of = |n: &str| n.rsplit_once('.').map(|x| x.1.to_lowercase()).filter(|e| matches!(e.as_str(), "csv" | "xlsx" | "json" | "vcf"));
    let here = src.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (parts, did) = match change(t.clone(), v) {
        Err(e) if several && e.starts_with("Nothing was asked") => (vec![(String::new(), t)], String::new()),
        Err(e) if e.starts_with("Nothing was asked") && (kind_of(&wanted).is_some_and(|k| k != here) || here == "json" || here == "pdf") => (vec![(String::new(), t)], "the same rows as another kind of file".into()),
        r => r?,
    };
    let (mut parts, mut did) = (parts, did);
    if sum_wanted || asked.first().is_some_and(|a| total_asked(a)) {
        let new = v["new_column"]["name"].as_str().unwrap_or("").trim().to_string();
        if parts.iter_mut().map(|p| add_total(&mut p.1, &new)).filter(|x| *x).count() > 0 {
            did = format!("{did}{}a total row at the bottom", if did.is_empty() { "" } else { "; " });
        }
    }
    let did = if several { format!("put {} files together{}{did}", names.len(), if did.is_empty() { "" } else { "; " }) } else { did };
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "table".into());
    let ext = src.extension().map(|e| e.to_string_lossy().to_lowercase()).filter(|e| e == "csv").unwrap_or_else(|| "xlsx".into());
    let (stem, ext) = match wanted.rsplit_once('.') {
        Some((s, e)) if matches!(e.to_lowercase().as_str(), "csv" | "xlsx" | "json" | "vcf") => (s.to_string(), e.to_lowercase()),
        _ if !wanted.is_empty() => (wanted, ext),
        _ if several => ("together".into(), ext),
        // Under its old name nobody can tell the two apart.
        _ if v["file_for_each"].as_str().is_none_or(str::is_empty) && here == ext => (format!("{stem} {}", called(v)), ext),
        _ => (stem, ext),
    };
    let mut made = Vec::new();
    let mut rows = Vec::new();
    let single = parts.len() == 1 && parts[0].0.is_empty();
    for (key, t) in parts {
        let name = if single { format!("{stem}.{ext}") } else { format!("{stem}-{}.{ext}", if key.is_empty() { "none".into() } else { key.replace(['/', '\\', ':'], "-") }) };
        made.push(if ext == "vcf" { make::save(ctx, &name, &as_cards(&t).ok_or("There are no names with a phone number or an email address in it.")?)? } else if ext == "json" { make::save_table(ctx, &name, &as_json(&t))? } else { make::save_table(ctx, &name, &words(&t))? });
        let plain = t.rows.iter().flatten().all(|c| !c.contains(['$', '\u{20ac}', '\u{a3}', '\u{a5}']));
        let sums: Vec<String> = (0..t.head.len()).filter(|c| !is_id(&t.head[*c])).filter_map(|c| {
            let n: Vec<f64> = t.rows.iter().map(|r| number(&r[c])).collect::<Option<_>>()?;
            Some(format!("{} {}", t.head[c], fmt_num((n.iter().sum::<f64>() * 100.0).round() / 100.0)))
        }).take(4).collect();
        let mut one = json!({ "rows": t.rows.len(), "heading": t.head.join(","), "first_rows": words(&t).lines().skip(1).take(t.rows.len().min(if single { 4 } else { 1 })).collect::<Vec<_>>(), "adds_up_to": sums.join("; ") });
        if !single {
            one["for"] = json!(key);
        } else if plain && !sums.is_empty() {
            one["money"] = json!("The file has no currency sign: say the numbers as they are, without one.");
        }
        rows.push(one);
    }
    Ok((made, did, if single { rows.remove(0) } else { json!(rows) }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORDERS: &str = "Order,Date,Town,Amount\n1,2026-03-05,Oakdale,$20.00\n2,2026-01-09,Milton,$110.50\n3,2026-02-01,oakdale ,$9.00\n4,2026-02-20,\"Ashford, East\",$110.50\n";

    fn go(t: &str, v: Value) -> Result<String, String> {
        let (p, _) = change(read(t, "")?, &v)?;
        Ok(p.iter().map(|(k, t)| format!("{k}{}{}", if k.is_empty() { "" } else { ":" }, words(t))).collect())
    }

    #[test]
    fn a_list_in_json_becomes_rows_and_back() {
        let t = json_rows(r#"{"n":2,"films":[{"title":"Nine, Ten","year":2004,"tags":["sea","crime"],"by":{"name":"Ana"}},{"title":"Old","year":null,"tags":[],"code":"007"}]}"#).unwrap();
        assert_eq!(t, "title,year,tags,by.name,code\n\"Nine, Ten\",2004,\"sea, crime\",Ana,\nOld,,,,007\n");
        assert_eq!(as_json(&read(&t, "").unwrap()), "[\n  { \"title\": \"Nine, Ten\", \"year\": 2004, \"tags\": \"sea, crime\", \"by.name\": \"Ana\", \"code\": \"\" },\n  { \"title\": \"Old\", \"year\": \"\", \"tags\": \"\", \"by.name\": \"\", \"code\": \"007\" }\n]\n");
        for no in ["[1,2]", "{\"a\":1}", "nothing", "[]"] {
            assert!(json_rows(no).is_none(), "{no}");
        }
        for (name, ask, kind) in [("films.json", "Turn this into a spreadsheet.", Some("xlsx")), ("a.csv", "Convert this to Excel", Some("xlsx")), ("a.xlsx", "I need this as a csv", Some("csv")), ("a.csv", "Make a budget spreadsheet like this", None), ("a.json", "What is in this?", None)] {
            assert_eq!(other_kind(name, ask), kind, "{ask}");
        }
    }

    #[test]
    fn a_sum_as_a_new_column_is_the_sum_of_each_group() {
        let (v, total) = sum_meant(&json!({"columns": ["Team", "Total Hours"], "one_row_for_each": "Team", "new_column": {"name": "Total Hours", "formula": "SUM(Hours)"}}));
        assert!(!total);
        assert_eq!(go("Date,Team,Hours\n1,North,6\n1,South,4\n2,North,7.5\n", v).unwrap(), "Team,Hours\nNorth,13.5\nSouth,4\n");
        assert!(sum_meant(&json!({"new_column": {"name": "Total", "formula": "=sum(Amount)"}})).1);
        let same = json!({"new_column": {"name": "Total", "formula": "Quantity * Price"}});
        assert_eq!(sum_meant(&same), (same.clone(), false));
    }

    #[test]
    fn a_total_at_the_bottom() {
        let t = || read("Item,Quantity,Price each,Total\nPens,24,1.15,27.60\nStapler,1,14.5,14.50\n", "").unwrap();
        let mut a = t();
        assert!(add_total(&mut a, "Total") && words(&a).ends_with("\nTotal,,,42.10\n"), "{}", words(&a));
        let mut a = t();
        assert!(add_total(&mut a, "") && words(&a).ends_with("\nTotal,25,,42.10\n"), "{}", words(&a));
        assert!(!add_total(&mut a, ""));
        assert!(!add_total(&mut read("Name,Year\nAna,1990\n", "").unwrap(), ""));
        assert!(total_asked("Add a column with the total for each line, and the grand total at the bottom."));
        assert!(!total_asked("What is the total for each town?"));
        assert!(total_asked("How many hours did each team work? Put it in a spreadsheet with one row per team and a total."));
        assert!(!total_asked("Add a column with the total for each line"));
    }

    #[test]
    fn a_list_of_people_becomes_cards() {
        let t = read("Name,Phone,Email,Birthday,Likes\nLena Park,555-0102,lena@example.com,3/5/1990,tea\n\"Holm, Pia\",555-0131,,,\n", "").unwrap();
        assert_eq!(as_cards(&t).unwrap(), "BEGIN:VCARD\nVERSION:3.0\nN:Park;Lena;;;\nFN:Lena Park\nTEL;TYPE=CELL:555-0102\nEMAIL:lena@example.com\nBDAY:1990-03-05\nNOTE:Likes: tea\nEND:VCARD\nBEGIN:VCARD\nVERSION:3.0\nN:Holm;Pia;;;\nFN:Pia Holm\nTEL;TYPE=CELL:555-0131\nEND:VCARD\n");
        assert!(as_cards(&read("Item,Price\nMug,8\n", "").unwrap()).is_none());
        assert_eq!(other_kind("people.csv", "I want these people in my phone's contacts. Make me a contacts file (vcf) I can open there."), Some("vcf"));
    }

    #[test]
    fn nobody_is_dropped_unasked() {
        let v = json!({ "sort_by": "Name", "no_doubles_by": ["all"] });
        assert!(asked_only(&v, "Sort this by name")["no_doubles_by"].is_null() && asked_only(&v, "Sort it and take out the duplicates")["no_doubles_by"].is_array());
        let v = json!({ "sort_by": "Name", "file": "a.csv", "tidy": [{ "column": "Name", "like": "Proper Capitals" }] });
        assert!(asked_only(&v, "Clean up the names")["sort_by"].is_null() && asked_only(&v, "Clean up the names and sort them")["sort_by"].is_string());
        let v = json!({ "columns": ["Pot", "Price"], "save_as": "list.xlsx" });
        assert!(asked_only(&v, "Put this price list into a spreadsheet.")["columns"].is_null());
        for yes in ["Only the pot and the prices, as a spreadsheet", "A spreadsheet without the plants"] {
            assert!(asked_only(&v, yes)["columns"].is_array(), "{yes}");
        }
    }

    #[test]
    fn a_messy_list_is_cleaned() {
        let t = "name,phone,born\n  lena PARK ,(555) 010-2244,3/5/1990\nOMAR o'neill-aziz,1 555.017.7001,1988-12-01\nIan McKay,call him,\n";
        let s = go(t, json!({ "tidy": [{ "column": "name", "like": "Proper Capitals" }, { "column": "phone", "like": "555-010-2244" }, { "column": "born", "like": "January 31, 2027" }] })).unwrap();
        assert_eq!(s, "name,phone,born\nLena Park,555-010-2244,\"March 5, 1990\"\nOmar O'neill-Aziz,555-017-7001,\"December 1, 1988\"\nIan McKay,call him,\n");
        let like = |x: &str| go("d\n2027-03-05\n2027-03-06\n", json!({ "tidy": [{ "column": "d", "like": x }] })).unwrap().lines().nth(1).unwrap().to_string();
        assert_eq!([like("01/31/2027"), like("31.01.2027"), like("31/01/2027"), like("31 Jan 2027")], ["03/05/2027", "05.03.2027", "05/03/2027", "5 Mar 2027"]);
        assert!(go(t, json!({ "tidy": [{ "column": "name", "like": "nice" }] })).is_err());
        assert_eq!(go("Who,Town\nAna Maria Park,X\n\"Aziz, Omar\",Y\nPia,Z\n", json!({ "split_column": { "column": "Who", "into": ["First", "Last"] } })).unwrap(), "First,Last,Town\nAna Maria,Park,X\nOmar,Aziz,Y\nPia,,Z\n");
    }

    #[test]
    fn a_table_in_a_pdf_is_read_by_its_places() {
        let t = "Nursery price list, spring 2027\n\nPlant               Pot        Price\nLavender            12 cm      $6.50\nClimbing rose       3 l       $24.00\nSage                           $3.80\n\nPage 1 of 2\n\u{c}Plant               Pot        Price\nMaple, red          10 l   $1,129.00\n\nPrices include tax.\n";
        assert_eq!(pdf_rows(t).unwrap(), "Plant,Pot,Price\nLavender,12 cm,$6.50\nClimbing rose,3 l,$24.00\nSage,,$3.80\n\"Maple, red\",10 l,\"$1,129.00\"\n");
        for (no, why) in [
            ("The first column of a page that goes on   and the second one of it, which is\nas long as this line and has no numbers   about as long as the other one was\nin it at all, so it is not a table here   which is how a paper is often set.\n", "two columns of text"),
            ("Plant          Price\nLavender and   $6.50\nmore of it\nSage           $3.80\n", "a cell over two lines"),
            ("1    2    3\n4    5    6\n7    8    9\n", "no heading"),
            ("Just a letter.\nWith lines.\n", "no table"),
            ("Plant       Pot     Price\nJapanese maple 10 l  $12\nSage        9 cm    $3\n", "one runs into the next"),
        ] {
            assert!(pdf_rows(no).is_none(), "{why}: {:?}", pdf_rows(no));
        }
    }

    #[test]
    fn rows_are_picked_sorted_and_split() {
        assert_eq!(go(ORDERS, json!({ "keep": [{ "column": "Town", "test": "is", "value": "Oakdale" }] })).unwrap(), "Order,Date,Town,Amount\n1,2026-03-05,Oakdale,$20.00\n3,2026-02-01,oakdale ,$9.00\n");
        assert_eq!(go(ORDERS, json!({ "keep": [{ "column": "amount", "test": "over", "value": "$15" }, { "column": "date", "test": "before", "value": "February 1, 2026" }] })).unwrap(), "Order,Date,Town,Amount\n2,2026-01-09,Milton,$110.50\n");
        assert_eq!(go(ORDERS, json!({ "keep": [{ "column": "Town", "test": "is not", "value": ["Oakdale", "Milton"] }], "columns": ["Town", "Order"] })).unwrap(), "Town,Order\n\"Ashford, East\",4\n");
        let s = go(ORDERS, json!({ "sort_by": "Amount", "biggest_first": true })).unwrap();
        assert!(s.contains("Amount\n2,") && s.contains("$20.00\n3,"), "the same amounts stay in their order: {s}");
        let s = go(ORDERS, json!({ "file_for_each": "Town" })).unwrap();
        assert!(s.starts_with("Oakdale:Order") && s.contains("\n3,2026-02-01") && s.contains("Milton:Order,Date,Town,Amount\n2,") && s.contains("Ashford, East:Order"), "{s}");
        assert!(go(ORDERS, json!({ "keep": [{ "column": "Town", "test": "is", "value": "Salem" }] })).unwrap_err().contains("for example: Oakdale, Milton"));
        assert!(go(ORDERS, json!({ "sort_by": "Price" })).unwrap_err().contains("Order, Date, Town, Amount"));
        assert!(go(ORDERS, json!({})).is_err());
    }

    #[test]
    fn columns_are_worked_out() {
        let t = "Product,Price,Left\nMug,8.00,3\nTin,12.50,2\nTotal,20.50,5\n";
        assert_eq!(go(t, json!({ "new_column": { "name": "Price", "formula": "Price * 1.05" } })).unwrap(), "Product,Price,Left\nMug,8.40,3\nTin,13.12,2\nTotal,21.52,5\n".replace("13.12", &format!("{:.2}", 12.5f64 * 1.05)).replace("21.52", &format!("{:.2}", 8.4 + format!("{:.2}", 12.5f64 * 1.05).parse::<f64>().unwrap())));
        assert!(go(t, json!({ "new_column": { "name": "Worth", "formula": "[Price] * [Left]" } })).unwrap().contains("Mug,8.00,3,24.00\nTin,12.50,2,25.00\n"));
        assert!(go(t, json!({ "new_column": { "name": "Worth", "formula": "Cost * 2" } })).is_err());
        assert!(go("A,B\nx,$5\ny,\n", json!({ "new_column": { "name": "C", "formula": "B*2" } })).unwrap().contains("x,$5,$10.00\ny,,\n"));
        assert_eq!(go(ORDERS, json!({ "one_row_for_each": "Town", "sort_by": "Amount" })).unwrap(), "Town,Rows,Amount\nOakdale,2,29\nMilton,1,110.5\n\"Ashford, East\",1,110.5\n");
        let t = "Item,Cost\nTent,180\nStove,65\nLamp,24\nTotal,269\n";
        assert_eq!(go(t, json!({ "keep": [{ "column": "Item", "test": "is not", "value": "Stove" }] })).unwrap(), "Item,Cost\nTent,180\nLamp,24\nTotal,204\n");
        assert_eq!(go("A,B\n1,x\n1,X \n2,y\n", json!({ "no_doubles_by": "all" })).unwrap(), "A,B\n1,x\n2,y\n");
    }

    #[test]
    fn long_tables_go_to_the_tool() {
        let long = "A,B\n".to_string() + &"1,2\n".repeat(60);
        let f = [("orders.csv", long.as_str())];
        assert!(hint(&f, "Give me a file with only the orders from Oakdale.").unwrap().contains("has 60 rows"));
        assert!(hint(&f, "Which town has the most orders?").is_none() && hint(&[("a.csv", "A,B\n1,2\n")], "Sort this list").is_none());
        assert!(hint(&[("a.csv", "A,B\n1,2\n")], "Make a separate file for each team from this list.").unwrap().contains("file_for_each"));
    }

    #[test]
    fn files_come_together() {
        let one = |n: &str, t: &str| (n.to_string(), read(t, "").unwrap());
        let t = together(vec![one("january.csv", "Item,Sold\nCandle,12\n"), one("february.csv", "Sold,Item,Note\n4,Mug,new\n")], "Month");
        assert_eq!(words(&t), "Month,Item,Sold,Note\nJanuary,Candle,12,\nFebruary,Mug,4,new\n");
        let two = format!("{0}May\nA,B\n1,2\n{0}June\nA,B\n3,4\n", crate::office::SHEET);
        assert!(read(&two, "").unwrap_err().contains("May, June"));
        assert_eq!(words(&read(&two, "june").unwrap()), "A,B\n3,4\n");
        assert_eq!(words(&read(&two, "May").unwrap()), "A,B\n1,2\n");
        for (d, n) in [("2026-03-05", 20260305), ("3/5/2026", 20260305), ("25/3/2026", 20260325), ("March 5, 2026", 20260305), ("5 Mar 2026", 20260305), ("05.03.2026", 20260305)] {
            assert_eq!(date(d), Some(n), "{d}");
        }
        assert_eq!((date("555-0102"), date("10.5"), date("1.2.3")), (None, None, None));
    }
}
