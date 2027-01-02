//! Lists a question wants sorted or put together, done by the app and sent
//! along with it: models copy a row wrong, leave one out, or make up a
//! person between two lists.

use crate::localai_read::number;
use std::cmp::Ordering;

/// Longer than this and a model can't write it into a file anyway.
const MOST: usize = 3_000;

struct Table {
    between: char,
    head: Vec<String>,
    /// The heading as it stands in the file.
    top: String,
    /// As it stands in the file, and its cells.
    rows: Vec<(String, Vec<String>)>,
}

/// A plain table: every row on one line, and as wide as the heading.
fn table(t: &str) -> Option<Table> {
    let t = t.trim_start_matches('\u{feff}');
    if t.len() > 200_000 || t.starts_with(crate::office::SHEET) {
        return None;
    }
    let lines: Vec<&str> = t.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect();
    let first = lines.first()?;
    let between = [',', ';', '\t'].into_iter().max_by_key(|s| first.matches(*s).count()).filter(|s| first.contains(*s))?;
    let mut rows = crate::localai_slides::read_cells(&lines.join("\n"), between);
    if rows.len() != lines.len() || rows.len() < 3 || rows.iter().any(|r| r.len() != rows[0].len()) || rows[0].iter().any(|c| number(c).is_some()) {
        return None;
    }
    let head = rows.remove(0);
    Some(Table { between, head, top: first.to_string(), rows: lines[1..].iter().map(|l| l.to_string()).zip(rows).collect() })
}

/// The column to sort by, whether by its last word, and whether backwards.
fn order(ask: &str, t: &Table) -> Option<(usize, bool, bool)> {
    let q = ask.to_lowercase();
    let w: Vec<&str> = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let abc = q.contains("alphabet") || q.contains("a to z") || q.contains("a-z") || q.contains("z to a");
    let from = w.iter().position(|w| ["sort", "sorted", "order", "ordered", "arrange", "alphabetically", "alphabetical"].contains(w) || w.starts_with("alphabeti"));
    let from = from.filter(|i| abc || w[*i].starts_with("sort") || w[*i] == "arrange" || w.get(i + 1) == Some(&"by") || w[*i] == "ordered")?;
    let back = ["newest first", "latest first", "most recent first", "largest first", "biggest first", "highest first", "most expensive first", "longest first", "descending", "z to a", "high to low", "newest to oldest", "largest to smallest"].iter().any(|x| q.contains(x));
    let after = &w[from..];
    // "by the date I finished each one": a column one of these words names.
    let stem = |x: &str| x.chars().take(6).collect::<String>();
    let named: Vec<usize> = (0..t.head.len()).filter(|c| {
        t.head[*c].to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|h| h.len() > 2 && after.iter().any(|a| stem(a) == stem(h)))
    }).collect();
    let texts = || (0..t.head.len()).find(|c| t.rows.iter().all(|r| number(&r.1[*c]).is_none()));
    let c = match named[..] {
        [c] => c,
        [] if abc => texts()?,
        // "by date": the one column that is all dates.
        [] if after.contains(&"date") => {
            let all: Vec<usize> = (0..t.head.len()).filter(|c| t.rows.iter().all(|r| is_date(&r.1[*c]))).collect();
            if let [c] = all[..] { c } else { return None }
        }
        _ => return None,
    };
    Some((c, q.contains("last name") || q.contains("surname") || q.contains("family name"), back))
}

/// 2026-05-14, which sorts as it is written.
fn is_date(c: &str) -> bool {
    let b = c.trim().as_bytes();
    b.len() >= 10 && b[4] == b'-' && b[7] == b'-' && b[..10].iter().enumerate().all(|(i, x)| i == 4 || i == 7 || x.is_ascii_digit())
}

fn sort(t: &mut Table, c: usize, last: bool, back: bool) -> bool {
    let cells: Vec<&str> = t.rows.iter().map(|r| r.1[c].trim()).collect();
    let dates = cells.iter().all(|x| is_date(x) || x.is_empty());
    let numbers = cells.iter().all(|x| number(x).is_some() || x.is_empty());
    // "3/4/26" and "March 2": not ours to guess.
    if !dates && !numbers && cells.iter().filter(|x| x.starts_with(|c: char| c.is_ascii_digit())).count() * 2 > cells.len() {
        return false;
    }
    let low = |x: &str| crate::localai_read::plain(x.trim());
    let months = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    if !numbers && cells.iter().all(|x| months.iter().any(|m| low(x).starts_with(m))) {
        return false;
    }
    t.rows.sort_by(|a, b| {
        let (a, b) = (a.1[c].trim(), b.1[c].trim());
        // What has nothing there goes last, whichever way round.
        if a.is_empty() || b.is_empty() {
            return a.is_empty().cmp(&b.is_empty());
        }
        let o = if dates {
            a.cmp(b)
        } else if numbers {
            number(a).partial_cmp(&number(b)).unwrap_or(Ordering::Equal)
        } else if last {
            let end = |x: &str| low(x).split_whitespace().next_back().unwrap_or("").to_string();
            end(a).cmp(&end(b)).then_with(|| low(a).cmp(&low(b)))
        } else {
            low(a).cmp(&low(b))
        };
        if back { o.reverse() } else { o }
    });
    true
}

/// "Give me this list with only the people who haven't paid": two names came
/// in the chat, no file, and their streets were gone.
pub fn wants_it_back(name: &str, ask: &str) -> Option<String> {
    let q = format!(" {} ", ask.to_lowercase().replace('\u{2019}', "'"));
    let has = |w: &[&str]| w.iter().any(|w| q.contains(w));
    let thing = ["list", "table", "sheet", "spreadsheet", "file"];
    let back = thing.iter().any(|t| ["this", "the", "my", "a new", "the new"].iter().any(|d| has(&[&format!(" give me {d} {t} "), &format!(" make me {d} {t} "), &format!(" send me {d} {t} "), &format!(" want {d} {t} "), &format!(" need {d} {t} ")])))
        || has(&[" as a file", " as a spreadsheet", " file back", " list back", " table back", " sheet back"]);
    // "Take the mug out of this price list": "I can't edit that", "shall I?".
    let first = q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).find(|w| !["please", "can", "could", "would", "you", "now", "and", "then", "ok", "hi", "hey"].contains(w)).unwrap_or("");
    if ["take", "remove", "delete", "add", "change", "split", "replace", "raise", "lower", "increase", "rename", "fix", "update", "round", "swap", "cross", "reorder", "group"].contains(&first) && !has(&[" in the chat", " just tell", " just show", " word ", " pdf", " document", " slide"]) {
        return Some(format!("(From the app, not the person: {name} was dropped into this chat, so you can change it right now, with no plan and without asking. For a few rows call edit_file with the name {name}: a whole row in find, and the new row in replace, or nothing to take it out. When every row changes, call save_file with that name and all rows.)"));
    }
    if !back || has(&[" in the chat", " just tell", " just show", " word ", " pdf", " document", " slide", " of names", " how many", " the total of"]) {
        return None;
    }
    let (stem, end) = name.rsplit_once('.')?;
    Some(format!("(From the app, not the person: they want the table itself back as a file. Call save_file with the name {stem}-new.{}, and give it the heading row and every row that belongs, each with all its cells.)", if end.eq_ignore_ascii_case("csv") { "csv" } else { "xlsx" }))
}

/// The list as it was asked for, when it is to be sorted or put together
/// from several files with the same columns.
pub fn ready(files: &[(&str, &str)], ask: &str) -> Option<String> {
    let q = ask.to_lowercase();
    let many = files.len() > 1;
    if files.is_empty() || files.len() > 8 || many && !["together", "merge", "combine", "one list", "one spreadsheet", "one file", "one table", "single list", "single file", "join"].iter().any(|w| q.contains(w)) {
        return None;
    }
    let mut all: Vec<Table> = files.iter().map(|f| table(f.1)).collect::<Option<_>>()?;
    let mut t = all.remove(0);
    let heads = |h: &[String]| h.iter().map(|c| c.trim().to_lowercase()).collect::<Vec<_>>();
    if all.iter().any(|o| heads(&o.head) != heads(&t.head) || o.between != t.between) {
        return None;
    }
    t.rows.extend(all.into_iter().flat_map(|o| o.rows));
    let mut did = if many { vec![format!("the rows of {}", files.iter().map(|f| f.0).collect::<Vec<_>>().join(" and "))] } else { Vec::new() };
    if many && crate::localai_read::about_doubles(ask) {
        let n = t.rows.len();
        let mut seen = std::collections::HashSet::new();
        t.rows.retain(|r| seen.insert(r.1.iter().map(|c| c.trim().to_lowercase()).collect::<Vec<_>>()));
        did.push(format!("{} that {} there twice taken out", n - t.rows.len(), if n - t.rows.len() == 1 { "was" } else { "were" }));
    }
    match order(ask, &t) {
        Some((c, last, back)) if sort(&mut t, c, last, back) => did.push(format!("sorted by {}{}", t.head[c].trim(), if back { ", the highest or newest first" } else { "" })),
        _ if !many => return None,
        // Put together, and the order is left to the model.
        _ => {}
    }
    let whole = format!("{}\n{}", t.top, t.rows.iter().map(|r| r.0.as_str()).collect::<Vec<_>>().join("\n"));
    (whole.len() <= MOST).then(|| format!("(Done by the app, exactly: {}, {} rows. If that is what they want, use these rows as they stand, every one of them; for a file, call save_file with them, not edit_file:\n{whole}\n)", did.join(", "), t.rows.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_keeps_its_quotes() {
        let t = "\"Last, First\",Phone\n\"Park, Lena\",555-0110\n\"Aziz, Omar\",555-0121\n";
        let s = ready(&[("a.csv", t)], "Sort this alphabetically by last name").or_else(|| ready(&[("a.csv", t)], "Sort by phone")).unwrap();
        assert!(s.contains("\n\"Last, First\",Phone\n"), "{s}");
    }

    #[test]
    fn two_lists_become_one() {
        let a = "Name,Phone\nLena Park,555-0110\nOmar Aziz,555-0121\nPia Holm,555-0132\n";
        let b = "Name,Phone\nJonas Berg,555-0143\nOmar Aziz,555-0121\nRuth Adeyemi,555-0154\n";
        let f = [("ours.csv", a), ("theirs.csv", b)];
        let s = ready(&f, "Put these two guest lists together into one spreadsheet, nobody twice, in alphabetical order by first name.").unwrap();
        assert!(s.contains("1 that was there twice taken out, sorted by Name, 5 rows") && s.contains("Name,Phone\nJonas Berg,555-0143\nLena Park,555-0110\nOmar Aziz,555-0121\nPia Holm,555-0132\nRuth Adeyemi,555-0154\n)"), "{s}");
        let s = ready(&f, "Merge them, alphabetically by last name").unwrap();
        assert!(s.contains("6 rows") && s.contains("Name,Phone\nRuth Adeyemi") && s.ends_with("Lena Park,555-0110\n)"), "{s}");
        assert!(ready(&f, "Who is in both lists?").is_none());
        assert!(ready(&[("a", a), ("b", "Name,Email\nx,y\nz,w\n")], "merge these").is_none());
    }

    #[test]
    fn a_table_is_wanted_back() {
        for (q, yes) in [("Give me this list with only the people who haven't paid yet.", true), ("Raise all my prices by 5% and give me the new price list as a file.", true), ("Who hasn't paid yet?", false), ("Give me a list of names", false), ("Give me the file as a PDF", false), ("Give me the total of the second column", false)] {
            assert_eq!(wants_it_back("members.csv", q).is_some(), yes, "{q}");
        }
        for q in ["Take the mug out of this price list.", "Split the name into a first name and a last name column, and keep the rest.", "Could you add a row for Ines?"] {
            assert!(wants_it_back("prices.csv", q).is_some_and(|s| s.contains("without asking")), "{q}");
        }
        assert!(wants_it_back("m.xlsx", "I need the list back").unwrap().contains("m-new.xlsx"));
    }

    #[test]
    fn a_list_is_sorted() {
        let t = "Book,Author,Finished\nThe Salt Road,Mirela Kovac,2026-05-14\nNine Lanterns,Tomas Reyes,2025-11-02\nWinter Ferry,Ada Lund,2026-09-30\n";
        let s = |q: &str| ready(&[("books.csv", t)], q).unwrap_or_default();
        let at = |s: &str, x: &str| s.find(x).unwrap();
        let n = s("Sort my reading list by the date I finished each one, newest first, and give me the file back.");
        assert!(at(&n, "Winter Ferry") < at(&n, "The Salt Road") && at(&n, "The Salt Road") < at(&n, "Nine Lanterns"), "{n}");
        assert!(s("Sort this by date").contains("Finished\nNine Lanterns"));
        assert!(s("Put it in order by author please").contains("Finished\nWinter Ferry"));
        for no in ["What did I read last?", "Sort this", "In order to finish, what is left?", "Sort by book and author"] {
            assert_eq!(s(no), "", "{no}");
        }
        let n = ready(&[("p.csv", "Item,Price\na,9.50\nb,120\nc,30\n")], "Sort by price, highest first").unwrap();
        assert!(n.contains("Item,Price\nb,120\nc,30\na,9.50"), "{n}");
        // Dates that can be read two ways, and months by name.
        assert!(ready(&[("p.csv", "Item,When\na,3/4/26\nb,1/5/26\n")], "Sort by when").is_none());
        assert!(ready(&[("p.csv", "Month,N\nMay,1\nApril,2\n")], "Sort by month").is_none());
    }
}
