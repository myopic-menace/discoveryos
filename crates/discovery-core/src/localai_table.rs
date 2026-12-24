//! Adding up a table file and drawing it as a chart (5.150).
//!
//! Asked for a chart of spending by category, a model charted one month's
//! groceries by day with bars that didn't match the numbers. The adding up and
//! the drawing are done here instead: the model only says which column.

use crate::localai_slides::read_csv;

/// What to work out.
#[derive(Debug, Clone, Default)]
pub struct Ask {
    /// The column with the numbers ("" with "count").
    pub value: String,
    /// One result for each of these: a column, or month, year or weekday of the date column.
    pub by: String,
    /// sum, average, count, largest, smallest
    pub how: String,
    /// Only rows where a column has these words ("Category", "Groceries").
    pub only: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Totals {
    /// "Amount", and what the rows are by: "Category".
    pub value: String,
    pub by: String,
    pub rows: Vec<(String, f64)>,
    pub all: f64,
    /// Rows counted, and rows whose number couldn't be read.
    pub counted: usize,
    pub unread: usize,
    /// "$" or "%", when the numbers had one.
    pub unit: String,
}

/// "$1,200.50", "(35.00)", "-12", "1.200,50 €": the number and its sign.
pub fn number(t: &str) -> Option<(f64, &'static str)> {
    let t = t.trim();
    let unit = ["$", "\u{a3}", "\u{20ac}", "%"].into_iter().find(|u| t.contains(u)).unwrap_or("");
    let minus = t.starts_with('-') || t.starts_with('\u{2212}') || (t.starts_with('(') && t.ends_with(')')) || t.trim_start_matches(['$', '\u{a3}', '\u{20ac}', ' ']).starts_with('-');
    let body: String = t.chars().filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
    // Letters, or a date's dashes and strokes: not a number.
    if body.is_empty() || !body.contains(|c: char| c.is_ascii_digit()) || t.chars().any(|c| !(c.is_ascii_digit() || c.is_whitespace() || "$\u{a3}\u{20ac}%.,-\u{2212}()+'".contains(c))) || t.trim_start_matches(['-', '\u{2212}']).contains(['-', '\u{2212}']) && unit.is_empty() {
        return None;
    }
    let (dot, comma) = (body.rfind('.'), body.rfind(','));
    let tail = |i: usize| body.len() - i - 1;
    let plain = match (dot, comma) {
        // The last of the two is the decimal sign.
        (Some(d), Some(c)) if c > d => body.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => body.replace(',', ""),
        // 12,50 but 1,200 and 1,200,000.
        (None, Some(c)) if tail(c) != 3 && body.matches(',').count() == 1 => body.replace(',', "."),
        (None, Some(_)) => body.replace(',', ""),
        (Some(_), None) if body.matches('.').count() > 1 => body.replace('.', ""),
        _ => body.clone(),
    };
    let n: f64 = plain.parse().ok()?;
    Some((if minus { -n } else { n }, unit))
}

/// 2026-11-03, 11/03/2026 or 3.11.2026 as (year, month, day). `day_first`
/// for 03/11: told from the whole column.
fn date(t: &str, day_first: bool) -> Option<(i32, u32, u32)> {
    let t = t.trim().split([' ', 'T']).next()?;
    let p: Vec<i32> = t.split(['-', '/', '.']).map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let [a, b, c] = p[..] else { return None };
    let (y, m, d) = if a > 31 { (a, b, c) } else if day_first { (c, b, a) } else { (c, a, b) };
    let y = if y < 100 { y + 2000 } else { y };
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then_some((y, m as u32, d as u32))
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn weekday((y, m, d): (i32, u32, u32)) -> usize {
    // Sakamoto's way: 0 is Sunday.
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + t[m as usize - 1] + d as i32).rem_euclid(7) as usize + 6) % 7
}

/// Which column is meant: by its name, whole or in part.
fn column(head: &[String], name: &str) -> Option<usize> {
    let want = name.trim().to_lowercase();
    if want.is_empty() {
        return None;
    }
    let low: Vec<String> = head.iter().map(|h| h.trim().to_lowercase()).collect();
    low.iter().position(|h| *h == want).or_else(|| low.iter().position(|h| !h.is_empty() && (h.contains(&want) || want.contains(h.as_str()))))
}

/// The text of a table file as rows: commas, semicolons or tabs between.
pub fn rows(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let (c, s, t) = (first.matches(',').count(), first.matches(';').count(), first.matches('\t').count());
    let mut r = if t > c && t > s {
        text.lines().map(|l| l.split('\t').map(str::to_string).collect()).collect()
    } else if s > c {
        // The same reading, with the two signs changing places.
        let swap = |x: &str| x.chars().map(|c| match c { ';' => ',', ',' => ';', c => c }).collect::<String>();
        read_csv(&swap(text)).into_iter().map(|r| r.iter().map(|c| swap(c)).collect()).collect()
    } else {
        read_csv(text)
    };
    r.retain(|x: &Vec<String>| x.iter().any(|c| !c.trim().is_empty()));
    // The lines a bank puts above its table.
    let filled = |x: &Vec<String>| x.iter().filter(|c| !c.trim().is_empty()).count();
    let widest = r.iter().map(filled).max().unwrap_or(0);
    let above = r.iter().take_while(|x| filled(x) * 2 < widest).count();
    r.drain(..above);
    if let Some(c) = r.first_mut().and_then(|h| h.first_mut()) {
        *c = c.trim_start_matches('\u{feff}').to_string();
    }
    r
}

pub fn work_out(table: &[Vec<String>], ask: &Ask) -> Result<Totals, String> {
    let Some((head, body)) = table.split_first().filter(|t| !t.1.is_empty()) else { return Err("That file has no rows to add up.".into()) };
    let names = || head.iter().map(|h| h.trim()).filter(|h| !h.is_empty()).collect::<Vec<_>>().join(", ");
    let cell = |r: &'_ Vec<String>, i: usize| r.get(i).map(|c| c.trim().to_string()).unwrap_or_default();
    // A column of dates: most of it reads as one.
    let dates = |i: usize| body.iter().filter(|r| date(&cell(r, i), true).or(date(&cell(r, i), false)).is_some()).count() * 10 >= body.len() * 8;
    let numbers = |i: usize| body.iter().filter(|r| number(&cell(r, i)).is_some()).count() * 10 >= body.len() * 6;
    let how = match ask.how.to_lowercase().as_str() {
        "average" | "mean" => "average",
        "count" | "how many" => "count",
        "largest" | "max" | "maximum" | "highest" => "largest",
        "smallest" | "min" | "minimum" | "lowest" => "smallest",
        _ => "sum",
    };
    let value = match column(head, &ask.value) {
        Some(i) => Some(i),
        None if how == "count" => None,
        // Not named, or named wrongly, and there is only one it can be.
        None => {
            let fit: Vec<usize> = (0..head.len()).filter(|i| numbers(*i) && !dates(*i)).collect();
            match fit[..] {
                [one] => Some(one),
                _ => return Err(format!("Which column has the numbers? The columns are: {}.", names())),
            }
        }
    };
    if let Some(v) = value.filter(|v| how != "count" && !numbers(*v)) {
        return Err(format!("The column {} isn't numbers. The columns are: {}.", head[v].trim(), names()));
    }
    let by = ask.by.trim().to_lowercase();
    let part = ["month", "year", "weekday", "day of the week"].into_iter().find(|p| by == *p);
    // A column of that very name comes first: "Month" may be one.
    let group = match (column(head, &by).filter(|i| part.is_none() || head[*i].trim().to_lowercase() == by), part) {
        (Some(i), _) => Some((i, "")),
        (None, Some(p)) => Some(((0..head.len()).find(|i| dates(*i)).ok_or_else(|| format!("No column has dates to tell the {p} from. The columns are: {}.", names()))?, p)),
        (None, None) if by.is_empty() => None,
        _ => return Err(format!("There is no column called {}. The columns are: {}.", ask.by, names())),
    };
    let day_first = |i: usize| body.iter().any(|r| cell(r, i).split(['/', '.', '-']).next().and_then(|x| x.parse::<u32>().ok()).is_some_and(|x| (13..=31).contains(&x)));
    let first = group.is_some_and(|g| day_first(g.0));
    let mut only = Vec::new();
    for (c, words) in &ask.only {
        let want = c.trim().to_lowercase();
        if let Some(i) = column(head, c) {
            only.push((i, "", words.trim().to_lowercase()));
        } else if let Some(p) = ["month", "year"].into_iter().find(|p| want == *p) {
            only.push(((0..head.len()).find(|i| dates(*i)).ok_or("No column has dates.")?, p, words.trim().to_lowercase()));
        } else {
            return Err(format!("There is no column called {c}. The columns are: {}.", names()));
        }
    }
    let of_date = |t: &str, part: &str, first: bool| -> Option<(i64, String)> {
        let d = date(t, first)?;
        Some(match part {
            "month" => (d.0 as i64 * 12 + d.1 as i64, format!("{} {}", MONTHS[d.1 as usize - 1], d.0)),
            "year" => (d.0 as i64, d.0.to_string()),
            _ => (weekday(d) as i64, DAYS[weekday(d)].to_string()),
        })
    };
    let (mut unread, mut counted, mut unit) = (0, 0, "");
    let mut sets: Vec<(i64, String, Vec<f64>)> = Vec::new();
    for r in body {
        let passes = only.iter().all(|(i, part, want)| {
            let c = cell(r, *i);
            if part.is_empty() {
                let c = c.to_lowercase();
                c == *want || (want.len() > 2 && c.contains(want.as_str()))
            } else {
                of_date(&c, part, day_first(*i)).is_some_and(|d| d.1.to_lowercase().contains(want.as_str()) || c.starts_with(want.as_str()))
            }
        });
        // A total the file already has would be counted twice.
        let total = r.iter().find(|c| !c.trim().is_empty()).is_some_and(|c| matches!(c.trim().trim_end_matches(':').to_lowercase().as_str(), "total" | "totals" | "sum" | "grand total"));
        if !passes || total {
            continue;
        }
        let n = match value {
            Some(v) if how != "count" => match number(&cell(r, v)) {
                Some((n, u)) => {
                    if unit.is_empty() {
                        unit = u;
                    }
                    n
                }
                None => {
                    unread += 1;
                    continue;
                }
            },
            _ => 1.0,
        };
        let (at, name) = match group {
            None => (0, "All".to_string()),
            Some((i, "")) => {
                let c = cell(r, i);
                (0, if c.is_empty() { "(empty)".into() } else { c })
            }
            Some((i, p)) => of_date(&cell(r, i), p, first).unwrap_or((i64::MAX, "(no date)".into())),
        };
        counted += 1;
        match sets.iter_mut().find(|s| s.1.to_lowercase() == name.to_lowercase()) {
            Some(s) => s.2.push(n),
            None => sets.push((at, name, vec![n])),
        }
    }
    if counted == 0 {
        return Err(if only.is_empty() { "No row has a number to add up.".into() } else { "No row matches that.".into() });
    }
    let work = |v: &[f64]| {
        let sum: f64 = v.iter().sum();
        let n = match how {
            "average" => sum / v.len() as f64,
            "largest" => v.iter().copied().fold(f64::MIN, f64::max),
            "smallest" => v.iter().copied().fold(f64::MAX, f64::min),
            _ => sum,
        };
        (n * 100.0).round() / 100.0
    };
    let every: Vec<f64> = sets.iter().flat_map(|s| s.2.iter().copied()).collect();
    // By time in its own order, everything else the largest first.
    if group.is_some_and(|g| !g.1.is_empty()) {
        sets.sort_by_key(|s| s.0);
    } else {
        sets.sort_by(|a, b| work(&b.2).abs().total_cmp(&work(&a.2).abs()));
    }
    let title = |t: &str| {
        let mut c = t.trim().chars();
        c.next().map(|f| f.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
    };
    Ok(Totals {
        value: match (how, value) { ("count", _) | (_, None) => "Rows".into(), ("sum", Some(v)) => title(&head[v]), (h, Some(v)) => format!("{} {}", title(h), head[v].trim().to_lowercase()) },
        by: group.map(|g| if g.1.is_empty() { title(&head[g.0]) } else { title(g.1) }).unwrap_or_default(),
        rows: sets.iter().map(|s| (s.1.clone(), work(&s.2))).collect(),
        all: work(&every),
        counted,
        unread,
        unit: unit.into(),
    })
}

/// What save_file makes the picture from (localai_poster's own way of writing).
pub fn drawing(t: &Totals, title: &str, kind: &str) -> String {
    const MOST: usize = 12;
    let months = t.by == "Month" || t.by == "Year" || t.by == "Weekday";
    let mut rows = t.rows.clone();
    // Too many for a chart to be read: the small ones together.
    if !months && rows.len() > MOST && t.value != "Rows" && !t.value.starts_with("Average") {
        let rest: f64 = rows[MOST - 1..].iter().map(|r| r.1).sum();
        rows.truncate(MOST - 1);
        rows.push(("Everything else".into(), (rest * 100.0).round() / 100.0));
    }
    let below = rows.iter().any(|r| r.1 < 0.0) && rows.iter().any(|r| r.1 > 0.0);
    let kind = match kind {
        // Parts of a whole only, and few enough to tell apart.
        "pie" if rows.len() <= 6 && rows.iter().all(|r| r.1 >= 0.0) => "pie",
        "line" if months && rows.len() > 2 => "line",
        "column" if rows.len() <= 7 => "column",
        "" if months && rows.len() > 7 => "line",
        "" if months => "column",
        _ => "bar",
    };
    // "Jan 2026" under a line or a column.
    if t.by == "Month" {
        for r in &mut rows {
            if let Some((m, y)) = r.0.split_once(' ').filter(|x| MONTHS.contains(&x.0)) {
                r.0 = format!("{} {y}", &m[..3]);
            }
        }
    }
    let one = |s: &str| s.replace(['\n', '`', ':'], " ").trim().to_string();
    let title = if title.trim().is_empty() { format!("{}{}", t.value, if t.by.is_empty() { String::new() } else { format!(" by {}", t.by.to_lowercase()) }) } else { title.trim().to_string() };
    let mut m = format!("style: clean\n# {}\n\n## By {}\n```chart {kind}\n", one(&title), if t.by.is_empty() { "row".into() } else { t.by.to_lowercase() });
    if !t.unit.is_empty() {
        m.push_str(&format!("unit: {}\n", t.unit));
    }
    for (n, v) in &rows {
        m.push_str(&format!("{}: {v}\n", one(n)));
    }
    m.push_str("```\n");
    let shown = crate::localai_poster::amount(t.all, &t.unit);
    let what = if t.value.starts_with("Average") { "on average" } else if t.value.starts_with("Largest") || t.value.starts_with("Smallest") { "of all" } else { "in all" };
    m.push_str(&format!("\n## {}\nNumber: {shown} | {what}, from {} row{}\n", if below { "Together" } else { "In all" }, t.counted, if t.counted == 1 { "" } else { "s" }));
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPENT: &str = "Date,Category,Note,Amount\n2026-10-30,Groceries,Market,$43.10\n2026-11-02,Groceries,\"Bread, milk\",$140.00\n2026-11-03,Rent,,\"$1,200.00\"\n2026-11-09,groceries,Corner shop,$20.50\n2026-11-20,Fun,Cinema,$24\n2026-11-21,Fun,Lost ticket,n/a\nTotal,,,\"$1,427.60\"\n";

    #[test]
    fn a_table_is_added_up_exactly() {
        let t = rows(SPENT);
        let r = work_out(&t, &Ask { value: "amount".into(), by: "category".into(), ..Default::default() }).unwrap();
        assert_eq!(r.rows, [("Rent".to_string(), 1200.0), ("Groceries".into(), 203.6), ("Fun".into(), 24.0)]);
        assert_eq!((r.all, r.counted, r.unread, r.unit.as_str()), (1427.6, 5, 1, "$"));
        // By month, in order, and the number's column found by itself.
        let r = work_out(&t, &Ask { by: "month".into(), ..Default::default() }).unwrap();
        assert_eq!(r.rows, [("October 2026".to_string(), 43.1), ("November 2026".into(), 1384.5)]);
        let r = work_out(&t, &Ask { by: "Category".into(), only: vec![("month".into(), "November".into())], how: "count".into(), ..Default::default() }).unwrap();
        assert_eq!(r.rows, [("Groceries".to_string(), 2.0), ("Fun".into(), 2.0), ("Rent".into(), 1.0)]);
        let r = work_out(&t, &Ask { how: "average".into(), only: vec![("category".into(), "groceries".into())], ..Default::default() }).unwrap();
        assert_eq!((r.all, r.rows.len()), (67.87, 1));
        let e = work_out(&t, &Ask { by: "Shop".into(), ..Default::default() }).unwrap_err();
        assert!(e.contains("Date, Category, Note, Amount"), "{e}");
    }

    #[test]
    fn numbers_and_dates_are_read_as_people_write_them() {
        for (t, n) in [("$1,200.50", 1200.5), ("(35.00)", -35.0), ("-$4", -4.0), ("1.200,50 \u{20ac}", 1200.5), ("12,5", 12.5), ("1,200", 1200.0), ("7%", 7.0)] {
            assert_eq!(number(t).map(|x| x.0), Some(n), "{t}");
        }
        assert!(["", "n/a", "2026-11-03", "12 eggs", "-"].iter().all(|t| number(t).is_none()));
        assert_eq!((date("25/11/2026", true), date("11/25/2026", false), date("2026-11-25T10:00", false)), (Some((2026, 11, 25)), Some((2026, 11, 25)), Some((2026, 11, 25))));
        assert_eq!(DAYS[weekday((2026, 12, 24))], "Thursday");
        let t = rows("Tag;Betrag\n01.02.2026;1.200,50\n15.02.2026;2,50\n");
        assert_eq!(work_out(&t, &Ask { by: "month".into(), ..Default::default() }).unwrap().rows, [("February 2026".to_string(), 1203.0)]);
    }

    #[test]
    fn the_drawing_says_what_was_added_up() {
        let r = work_out(&rows(SPENT), &Ask { by: "category".into(), ..Default::default() }).unwrap();
        let d = drawing(&r, "", "pie");
        assert!(d.contains("# Amount by category") && d.contains("chart pie") && d.contains("Rent: 1200\n") && d.contains("Number: $1,427.60 | in all, from 5 rows"), "{d}");
        assert!(crate::localai_poster::is_one(&d));
        let (_, problems) = crate::localai_poster::html(&d, &|_| None).unwrap();
        assert!(problems.is_empty(), "{problems:?}");
        let many = Totals { value: "Amount".into(), by: "Shop".into(), rows: (0..30).map(|i| (format!("S{i}"), 30.0 - i as f64)).collect(), all: 465.0, counted: 30, ..Default::default() };
        assert_eq!(drawing(&many, "", "pie").matches("\nS").count(), 11);
        assert!(drawing(&many, "", "pie").contains("Everything else: 190"));
    }
}
