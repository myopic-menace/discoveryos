//! Kinds of files and work the other jobs don't have: long tables, a file for
//! each, subtitles, contacts, translations that keep their look, a PDF into a
//! sheet, one change in many files.

use super::*;

fn table(g: &Got) -> Result<String, String> {
    let f = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e == "xlsx" || e == "csv")).ok_or("no sheet")?;
    Ok(if f.extension().is_some_and(|e| e == "csv") { fs::read_to_string(f).unwrap_or_default() } else { sheet(f) })
}

fn check(r: Result<(PathBuf, String), String>, all: &[&str], none: &[&str]) -> Wrong {
    match r {
        Ok((_, t)) => [must(&t, all), mustnt(&t, none)].concat(),
        Err(e) => vec![e],
    }
}

/// 240 orders in four towns, and how many and how much there is for Oakdale.
fn orders() -> (String, usize, i64) {
    let (mut t, mut n, mut sum) = (String::from("Order,Date,Town,Amount\n"), 0, 0);
    for i in 0..240i64 {
        let town = ["Oakdale", "Fairview", "Milton", "Ashford"][((i * 7 + i / 5) % 4) as usize];
        let amount = 20 + (i * 37) % 180;
        t.push_str(&format!("{},2026-{:02}-{:02},{town},{amount}\n", 1001 + i, 1 + i / 20, 1 + i % 20));
        if town == "Oakdale" {
            (n, sum) = (n + 1, sum + amount);
        }
    }
    (t, n, sum)
}

const SUBTITLES: &str = "1\n00:00:04,000 --> 00:00:06,500\nIs anybody there?\n\n2\n00:00:58,200 --> 00:01:00,100\nI heard a door.\n\n3\n00:01:03,900 --> 00:01:05,000\nIt was the wind.\n\n4\n00:01:57,800 --> 00:01:59,900\nThe wind doesn't knock.\n\n5\n00:59:58,000 --> 00:59:59,500\nLet's go home.\n";
const MEETING: &str = "Ruth: Okay, everyone's here. First the roof. The estimate is $4,800.\nBela: That's a lot, but the other one was 6,200.\nRuth: Right. So do we take the 4,800 one?\nTheo: Yes.\nBela: Yes, agreed.\nRuth: Good, we take it. Bela, can you call the roofer by Friday?\nBela: Will do.\nTheo: What about the plant sale? I'd move it to May 8.\nRuth: May 8 works for me.\nBela: Me too.\nRuth: Then May 8. Theo, you make the posters, please, by April 20.\nTheo: Sure. And the new website?\nRuth: We have no time for that today. Next meeting.\nBela: When's that?\nRuth: February 11, same place.\n";

pub const JOBS: &[Job] = &[
    ("kind-long-table", |s| {
        let (t, n, sum) = orders();
        let g = s.ask_with("Give me a file with only the orders from Oakdale.", &[s.put("orders.csv", &t)]);
        match table(&g) {
            Ok(t) => {
                let rows: Vec<&str> = t.lines().filter(|l| l.contains("Oakdale")).collect();
                let got: i64 = rows.iter().filter_map(|l| l.trim().rsplit(',').next()?.parse::<f64>().ok()).sum::<f64>() as i64;
                let mut w = mustnt(&t, &["fairview", "milton", "ashford"]);
                if rows.len() != n || got != sum {
                    w.push(format!("wrong: {} rows with {got}, not {n} with {sum}", rows.len()));
                }
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("kind-long-dates", |s| {
        let (t, ..) = orders();
        let g = s.ask_with("Sort these orders by amount, the biggest first, and give me the sorted file.", &[s.put("orders.csv", &t)]);
        match table(&g) {
            Ok(t) => {
                let all: Vec<f64> = t.lines().skip(1).filter_map(|l| l.trim().rsplit(',').next()?.parse().ok()).collect();
                if all.len() == 240 && all.windows(2).all(|w| w[0] >= w[1]) { vec![] } else { vec![format!("wrong: {} rows, sorted: {}", all.len(), all.windows(2).all(|w| w[0] >= w[1]))] }
            }
            Err(e) => vec![e],
        }
    }),
    ("kind-file-for-each", |s| {
        let t = "Name,Team,Shirt\nAnna,Blue,M\nBo,Red,L\nCaro,Blue,S\nDev,Green,M\nEli,Red,S\nFay,Green,L\nGus,Blue,XL\n";
        let g = s.ask_with("Make a separate file for each team from this list.", &[s.put("shirts.csv", t)]);
        let mut w = vec![];
        for (team, all, none) in [("blue", ["anna", "caro", "gus"], ["bo,", "dev", "eli", "fay"]), ("red", ["bo", "eli", "l"], ["anna", "dev", "caro", "fay"]), ("green", ["dev", "fay", "m"], ["anna", "bo,", "eli", "gus"])] {
            match g.files.iter().find(|f| f.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(team))) {
                Some(f) => {
                    let t = if f.extension().is_some_and(|e| e == "xlsx") { sheet(f) } else { fs::read_to_string(f).unwrap_or_default() };
                    w.extend([must(&t, &all), mustnt(&t, &none)].concat().into_iter().map(|x| format!("{team}: {x}")));
                }
                None => w.push(format!("no file for {team}")),
            }
        }
        w
    }),
    ("kind-subtitles", |s| {
        let g = s.ask_with("These subtitles come too early. Move them all 2.5 seconds later.", &[s.put("night.srt", SUBTITLES)]);
        check(made(&g, "srt").and_then(|(f, _)| fs::read_to_string(&f).map(|t| (f, t)).map_err(|e| e.to_string())), &["00:00:06500 --> 00:00:09000", "00:01:00700", "00:01:02600", "00:01:06400", "00:02:00300", "01:00:00500 --> 01:00:02000", "let's go home"], &["00:00:04000"])
    }),
    ("kind-contacts", |s| {
        let t = "Name,Phone,Email\nLena Park,555-0102,lena@example.com\nOmar Aziz,555-0177,omar@example.com\nPia Holm,555-0131,\n";
        let g = s.ask_with("I want these people in my phone's contacts. Make me a contacts file (vcf) I can open there.", &[s.put("people.csv", t)]);
        match g.files.iter().find(|f| f.extension().is_some_and(|e| e == "vcf")).and_then(|f| fs::read_to_string(f).ok()) {
            Some(t) => {
                let n = |w: &str| t.lines().filter(|l| l.trim().eq_ignore_ascii_case(w)).count();
                let mut w = must(&t, &["fn:lena park", "fn:omar aziz", "fn:pia holm", "555-0102", "555-0177", "555-0131", "lena@example.com", "version:"]);
                if (n("BEGIN:VCARD"), n("END:VCARD")) != (3, 3) || t.lines().filter(|l| l.starts_with("N:") || l.starts_with("N;")).count() != 3 && t.contains("VERSION:3.0") {
                    w.push("wrong: cards".into());
                }
                w
            }
            None => vec!["no vcf".into()],
        }
    }),
    ("kind-json", |s| {
        let t = "[{\"id\":7,\"title\":\"Blue Harbor\",\"year\":1999,\"tags\":[\"sea\",\"crime\"]},{\"id\":8,\"title\":\"Nine, Ten\",\"year\":2004,\"tags\":[]},{\"id\":9,\"title\":\"Old Mill Road\",\"year\":2011,\"tags\":[\"family\"]}]";
        let g = s.ask_with("Turn this into a spreadsheet.", &[s.put("films.json", t)]);
        match table(&g) {
            Ok(t) => must(&t, &["title", "year", "7,blue harbor,1999", "8,\"nine, ten\",2004", "9,old mill road,2011", "sea", "family"]),
            Err(e) => vec![e],
        }
    }),
    ("kind-translate-word", |s| {
        let f = s.office("Documents/House rules.docx", "<html><body><h1>House rules</h1><p>Welcome to <b>Harbor House</b>. Please read this first.</p><h2>Quiet hours</h2><ul><li>Quiet from 10 PM to 7 AM</li><li>No music in the hall</li></ul><h2>Costs</h2><table border=1><tr><th>What</th><th>Price</th></tr><tr><td>Laundry</td><td>$4</td></tr><tr><td>Parking</td><td>$12</td></tr></table><p>Questions: 555-0144</p></body></html>");
        let g = s.ask_with("Translate this document into Spanish and keep it a Word document that looks the same.", &[f]);
        match made(&g, "docx") {
            Ok((f, t)) => {
                let mut w = [must(&t, &["harbor house", "555-0144", "$4", "$12", "lavander", "estacionamiento|aparcamiento|parking", "silencio|tranquil"]), mustnt(&t, &["quiet", "laundry", "please", "house rules", "costs", "questions"])].concat();
                let x = std::process::Command::new("unzip").arg("-p").arg(&f).arg("word/document.xml").output().unwrap().stdout;
                let x = String::from_utf8_lossy(&x).into_owned();
                if !x.contains("<w:tbl>") || !x.contains("Heading") && !x.contains("heading") {
                    w.push("wrong: the headings or the table are gone".into());
                }
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("kind-calculator", |s| {
        let g = s.ask("Make me a small page where I type in kilometers and liters and it tells me the liters per 100 km.");
        check(made(&g, "html"), &["<script", "<input", "100", "addeventlistener|onclick|oninput|onsubmit|onchange"], &["http://", "cdn."])
    }),
    ("kind-repeats", |s| {
        let g = s.ask("Make a calendar file for my pottery class: every Tuesday from January 12 to March 30, 2027, 6:00 to 7:30 PM, but not on February 16.");
        match made(&g, "ics").or_else(|_| g.files.iter().find(|f| f.extension().is_some_and(|e| e == "ics")).map(|f| (f.clone(), fs::read_to_string(f).unwrap_or_default())).ok_or("no ics".to_string())) {
            Ok((f, _)) => {
                let t = fs::read_to_string(f).unwrap_or_default();
                let one_by_one = t.matches("BEGIN:VEVENT").count();
                let mut w = must(&t, &["20270112t180000", "t193000|pt1h30m|pt90m"]);
                if one_by_one == 1 {
                    w.extend(must(&t, &["rrule:freq=weekly", "until=20270330|until=20270331|count=12", "exdate"]));
                    if !t.lines().any(|l| l.starts_with("EXDATE") && l.contains("20270216T180000")) {
                        w.push("wrong: February 16 isn't left out at 18:00".into());
                    }
                } else if one_by_one != 11 || t.contains("20270216T") || !t.contains("20270330T180000") {
                    w.push(format!("wrong: {one_by_one} events"));
                }
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("kind-certificate", |s| {
        let g = s.ask("Make a certificate as a PDF for Mila Novak: she finished the swimming course on January 9, 2027. Signed by Coach Dan Reyes. One page.");
        let mut w = check(made(&g, "pdf"), &["mila novak", "swimming", "january 9", "dan reyes", "certificate"], &["[", "**", "#"]);
        if let Ok((f, _)) = made(&g, "pdf") {
            let o = std::process::Command::new("pdfinfo").arg(f).output().unwrap().stdout;
            if !String::from_utf8_lossy(&o).lines().any(|l| l.starts_with("Pages:") && l.ends_with(" 1")) {
                w.push("wrong: more than one page".into());
            }
        }
        w
    }),
    ("kind-minutes", |s| {
        let g = s.ask_with("Write the minutes of this meeting as a Word document: what was decided, and who does what by when.", &[s.put("meeting.txt", MEETING)]);
        check(made(&g, "docx"), &["4800", "bela", "friday", "may 8", "theo", "poster", "april 20", "website", "february 11"], &["[", "decided to build a new website"])
    }),
    ("kind-pdf-to-sheet", |s| {
        let f = s.office("Documents/Price list.pdf", "<html><body><h2>Nursery price list, spring 2027</h2><table width=100%><tr><th align=left>Plant</th><th align=left>Pot</th><th align=right>Price</th></tr><tr><td>Lavender</td><td>12 cm</td><td align=right>$6.50</td></tr><tr><td>Climbing rose</td><td>3 l</td><td align=right>$24.00</td></tr><tr><td>Sage</td><td>9 cm</td><td align=right>$3.80</td></tr><tr><td>Japanese maple</td><td>10 l</td><td align=right>$1,129.00</td></tr></table></body></html>");
        let g = s.ask_with("Put this price list into a spreadsheet.", &[f]);
        match table(&g) {
            Ok(t) => must(&t, &["plant", "lavender,12 cm,6.5|lavender,12 cm,$6.5", "climbing rose,3 l,24|climbing rose,3 l,$24|climbing rose,3l,24|climbing rose,3l,$24", "sage,9 cm,3.8|sage,9 cm,$3.8", "japanese maple,10 l,1129|japanese maple,10 l,$1129|japanese maple,10 l,\"$1129"]),
            Err(e) => vec![e],
        }
    }),
    ("kind-deck-from-table", |s| {
        let t = "Month,Visitors\nJuly,1240\nAugust,1510\nSeptember,980\nOctober,760\n";
        let g = s.ask_with("Make a deck of 3 slides about these visitor numbers for my boss: what happened, the numbers, and what it means.", &[s.put("visitors.csv", t)]);
        match made(&g, "pptx") {
            Ok((f, t)) => {
                let mut w = [must(&t, &["1240", "1510", "980", "760", "august"]), mustnt(&t, &["[", "**"])].concat();
                let o = std::process::Command::new("unzip").arg("-l").arg(f).output().unwrap().stdout;
                let n = String::from_utf8_lossy(&o).lines().filter(|l| l.contains("ppt/slides/slide")).count();
                if n != 3 {
                    w.push(format!("wrong: {n} slides"));
                }
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("kind-name-by-content", |s| {
        s.put("Documents/Scans/scan001.txt", "Harbor Electric\nBill of December 3, 2026\nAmount due: $96.20\n");
        s.put("Documents/Scans/scan002.txt", "City Library\nReminder, November 17, 2026\nTwo books are overdue.\n");
        s.put("Documents/Scans/scan003.txt", "Dr. Ines Okafor\nAppointment card\nJanuary 21, 2027 at 9:15\n");
        s.ask("The files in Documents/Scans have useless names. Look inside and rename each one to its date and who it's from, like 2026-12-03 Harbor Electric.txt.");
        let _ = s.ok();
        let now: Vec<String> = fs::read_dir(s.home.join("Documents/Scans")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
        let mut w = must(&now.join("\n"), &["2026-12-03 harbor electric.txt", "2026-11-17 city library.txt", "2027-01-21 dr. ines okafor.txt|2027-01-21 ines okafor.txt|2027-01-21 dr ines okafor.txt"]);
        if now.len() != 3 {
            w.push(format!("wrong: {now:?}"));
        }
        w
    }),
    ("kind-months-into-one", |s| {
        s.put("Documents/Sales/january.csv", "Item,Sold\nCandle,12\nSoap,30\n");
        s.put("Documents/Sales/february.csv", "Item,Sold\nCandle,9\nMug,4\n");
        s.put("Documents/Sales/march.csv", "Item,Sold\nSoap,25\nMug,11\n");
        let g = s.ask("Put the three files in Documents/Sales together into one spreadsheet, with a column that says which month each row is from.");
        match table(&g) {
            Ok(t) => {
                let t = flat(&t);
                [("january", "candle", "12"), ("january", "soap", "30"), ("february", "candle", "9"), ("february", "mug", "4"), ("march", "soap", "25"), ("march", "mug", "11")].iter().filter(|(a, b, c)| !t.lines().any(|l| l.contains(a) && l.contains(b) && l.split(',').any(|x| x.trim() == *c))).map(|x| format!("missing: {x:?}")).collect()
            }
            Err(e) => vec![e],
        }
    }),
    ("kind-one-change-many-files", |s| {
        s.put("Documents/Club/welcome.txt", "Welcome to the Elm Street Chess Club!\nWe meet on Mondays.\nElm Street Chess Club, founded 1988.\n");
        s.put("Documents/Club/rules.txt", "Rules of the Elm Street Chess Club\n1. Be kind.\n2. Touch a piece, move it.\n");
        s.put("Documents/Club/snacks.txt", "Tea, cookies, apples\n");
        s.ask("Our club is now called Riverside Chess Club instead of Elm Street Chess Club. Change that in all the files in Documents/Club.");
        let _ = s.ok();
        let read = |n: &str| fs::read_to_string(s.home.join("Documents/Club").join(n)).unwrap_or_default();
        let mut w = vec![];
        for (n, is) in [("welcome.txt", "Welcome to the Riverside Chess Club!\nWe meet on Mondays.\nRiverside Chess Club, founded 1988."), ("rules.txt", "Rules of the Riverside Chess Club\n1. Be kind.\n2. Touch a piece, move it."), ("snacks.txt", "Tea, cookies, apples")] {
            if read(n).trim() != is {
                w.push(format!("wrong: {n}: {:?}", read(n)));
            }
        }
        w
    }),
    ("kind-clean-list", |s| {
        let t = "name,phone,city\n  lena PARK ,(555) 010-2244,oakdale\nOMAR aziz,555.017.7001,Oakdale \npia holm,555 013 1190,MILTON\n";
        let g = s.ask_with("Clean up this list: names and cities with proper capitals, and all phone numbers like 555-010-2244.", &[s.put("messy.csv", t)]);
        match table(&g) {
            Ok(t) => ["Lena Park,555-010-2244,Oakdale", "Omar Aziz,555-017-7001,Oakdale", "Pia Holm,555-013-1190,Milton"].iter().filter(|x| !t.lines().any(|l| l.trim() == **x)).map(|x| format!("missing: {x}")).collect(),
            Err(e) => vec![e],
        }
    }),
    ("kind-sign", |s| {
        let g = s.ask("Make a picture I can print and hang up: Garage sale, Saturday, January 16, 9 AM to 2 PM, 14 Mill Road. Tools, books, toys.");
        if g.files.iter().any(|f| f.extension().is_some_and(|e| e == "png" || e == "pdf") && f.metadata().is_ok_and(|m| m.len() > 5_000)) { vec![] } else { vec![format!("no picture: {:?}", g.files)] }
    }),
];

#[test]
fn the_long_table_has_what_is_looked_for() {
    let (t, n, sum) = orders();
    assert_eq!(t.lines().count(), 241);
    assert!(n > 30 && n < 110 && sum > 3_000, "{n} {sum}");
}
