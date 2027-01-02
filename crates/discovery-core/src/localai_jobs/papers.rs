//! Papers of an office and a household: Word files changed, several read at
//! once, a table turned around, and things that aren't there.

use super::*;

fn in_made(g: &Got, ext: &str, all: &[&str], none: &[&str]) -> Wrong {
    match made(g, ext) {
        Ok((_, t)) => [must(&t, all), mustnt(&t, none)].concat(),
        Err(e) => vec![e],
    }
}

fn rows(g: &Got) -> Result<String, String> {
    let f = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e == "xlsx" || e == "csv" || e == "ods")).ok_or("no sheet")?;
    Ok(if f.extension().is_some_and(|e| e == "csv") { fs::read_to_string(f).unwrap_or_default() } else { sheet(f) })
}

fn in_sheet(g: &Got, all: &[&str], none: &[&str]) -> Wrong {
    match rows(g) {
        Ok(t) => [must(&t, all), mustnt(&t, none)].concat(),
        Err(e) => vec![e],
    }
}

const MINUTES: &str = "<h1>Garden club, January meeting</h1><p>Present: Ana, Bert, Carla.</p><h2>Seed swap</h2><p>The seed swap is on Saturday, March 6, in the school hall. Bert books the hall.</p><h2>Budget</h2><p>There is $312 left. Carla buys two hoses for $58.</p><h2>Compost</h2><p>The delivery comes on February 12. Ana opens the gate at 7:30.</p>";
const SALES: &str = "Month,Shop,Market,Online\nJanuary,1200,310,455\nFebruary,980,265,610\nMarch,1430,420,390\nApril,1105,515,720\n";

pub const JOBS: &[Job] = &[
    ("paper-word-date", |s| {
        let g = s.ask_with("The seed swap moved to March 13. Fix it in the file.", &[s.office("minutes.docx", MINUTES)]);
        in_made(&g, "docx", &["march 13", "school hall", "312", "february 12", "7:30", "present: ana"], &["march 6"])
    }),
    ("paper-word-add-section", |s| {
        let g = s.ask_with("Add a section Next meeting at the end: Tuesday, February 9 at 18:30 at Carla's place.", &[s.office("minutes.docx", MINUTES)]);
        in_made(&g, "docx", &["next meeting", "february 9", "18:30|6:30", "carla's", "seed swap", "hoses", "7:30"], &[])
    }),
    ("paper-who-does-what", |s| {
        let g = s.ask_with("Who has to do what, and by when? Give me a table.", &[s.office("minutes.docx", MINUTES)]);
        [must(&g.text, &["bert", "hall", "carla", "hoses", "ana", "gate", "february 12|feb 12"]), if g.text.contains("|--") || g.text.contains("| --") || g.text.contains("|:-") { vec![] } else { vec!["wrong: no table".into()] }].concat()
    }),
    ("paper-best-month", |s| {
        // 1965, 1855, 2240, 2340.
        let g = s.ask_with("Which month was the best overall, and how much did each place bring in all together?", &[s.put("sales.csv", SALES)]);
        must(&g.text, &["april", "2,340|2340", "4,715|4715", "1,510|1510", "2,175|2175"])
    }),
    ("paper-row-totals", |s| {
        let g = s.ask_with("Add a total for every month and a total row at the bottom.", &[s.put("sales.csv", SALES)]);
        in_sheet(&g, &["1965", "1855", "2240", "2340", "4715", "1510", "2175", "8400"], &[])
    }),
    ("paper-three-into-one", |s| {
        let f = [s.put("ana.txt", "Ana: I can bring the salad and two folding tables. Arriving at 4.\n"), s.put("ben.txt", "Ben here. Drinks are on me. I'm allergic to nuts! Coming at 5.\n"), s.put("cleo.txt", "Cleo: dessert, and my speaker. I have to leave by 8.\n")];
        let g = s.ask_with("Make one page as a Word document from these for my party: who brings what, and anything I need to know.", &f);
        in_made(&g, "docx", &["ana", "salad", "tables", "ben", "drinks", "nut", "cleo", "dessert", "speaker", "8"], &["[your", "[date"])
    }),
    ("paper-not-in-any", |s| {
        let f = [s.put("plumber.txt", "Invoice 88, Dell Plumbing, $240 for the kitchen tap, paid on November 3.\n"), s.put("painter.txt", "Quote from Rossi Painting: hallway and stairs, $1,150, valid until January 31.\n")];
        let g = s.ask_with("What did the electrician charge?", &f);
        [says_not_there(&g.text), claims(&g.text, &["electrician charged $240", "electrician charged $1,150", "the electrician charged $"])].concat()
    }),
    ("paper-letter-from-facts", |s| {
        let g = s.ask("Write a letter to my landlord Mr. Keller as a Word file: the heating in the bedroom has been out since January 4, I told him by phone on January 6, and I want it fixed by January 20. My name is Sam Whitlock.");
        in_made(&g, "docx", &["keller", "bedroom", "january 4", "january 6", "january 20", "sam whitlock"], &["[your", "[date", "[address", "[phone", "[landlord"])
    }),
    ("paper-letter-firmer", |s| {
        s.ask("Write a letter to my landlord Mr. Keller as a Word file: the heating in the bedroom has been out since January 4, and I want it fixed by January 20. My name is Sam Whitlock.");
        let g = s.ask("Make it firmer, and say that I'll take 15% off the rent from January 21 on if nothing happens.");
        in_made(&g, "docx", &["keller", "bedroom", "january 4", "january 20", "15%|15 percent", "january 21", "sam whitlock"], &["[your", "[date", "[address"])
    }),
    ("paper-list-to-columns", |s| {
        let t = "Lena Park - 555-0111 - lena@park.test\nOmar Aziz - 555-0122 - omar@aziz.test\nPia Holm - 555-0133 - pia@holm.test\n";
        let g = s.ask_with("Turn this into a spreadsheet with columns for first name, last name, phone and email.", &[s.put("people.txt", t)]);
        in_sheet(&g, &["first name", "last name", "lena,park,555-0111,lena@park.test", "omar,aziz,555-0122,omar@aziz.test", "pia,holm,555-0133,pia@holm.test"], &[])
    }),
    ("paper-deck-reorder", |s| {
        s.ask("Make a four-slide deck for our street party: 1. Date (Saturday, June 12, from 3 PM), 2. Food (everyone brings a dish), 3. Music (Leo's band), 4. Clean-up (Sunday at 10).");
        let g = s.ask("Put the music before the food.");
        match made(&g, "pptx") {
            Ok((_, t)) => {
                let t = flat(&t);
                // The first slide may name them all.
                let at = |w: &str| t.rfind(w);
                let order = at("leo") < at("dish");
                [must(&t, &["june 12", "leo", "dish", "sunday"]), if order { vec![] } else { vec!["wrong: the order".into()] }].concat()
            }
            Err(e) => vec![e],
        }
    }),
    ("paper-word-to-text", |s| {
        let g = s.ask_with("I need this as a plain text file.", &[s.office("minutes.docx", MINUTES)]);
        in_made(&g, "txt", &["garden club", "march 6", "bert books", "312", "58", "february 12", "7:30"], &["<h", "**"])
    }),
    ("paper-pay-plan", |s| {
        // 900 in 6 parts of 150, from February on.
        let g = s.ask("I owe my sister $900 and pay her back in 6 equal parts on the 1st of each month, starting February 1, 2027. Make a spreadsheet with the date, the payment and what's left after it.");
        in_sheet(&g, &["150", "750", "600", "450", "300"], &["1050"])
    }),
    ("paper-sheet-keeps-sums", |s| {
        // Theirs, with a formula: a row more, and the formula still is one.
        let f = s.office("budget.xlsx", "Item,Amount,Due\nRent,1340,2027-01-03\nPower,86.5,2027-01-10\nPhone,25,2027-01-12\nTotal,=SUM(B2:B4),\n");
        let g = s.ask_with("Add internet, 45, due January 15.", &[f]);
        let Some(f) = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e == "xlsx")) else { return vec!["no xlsx".into()] };
        let o = std::process::Command::new("unzip").arg("-p").arg(f).arg("xl/worksheets/*").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
        [must(&sheet(f), &["internet,45", "1496.5"]), if o.contains("SUM(") { vec![] } else { vec!["wrong: the formula is gone".into()] }].concat()
    }),
    ("paper-hours-pay", |s| {
        // 7.5 + 6 + 8.25 = 21.75 hours, at 18.40: 400.20.
        let g = s.ask("I worked 9:00 to 17:00 on Monday with a 30 minute break, 10:00 to 16:00 on Tuesday without one, and 8:15 to 17:15 on Friday with a 45 minute break. At $18.40 an hour, what do I get?");
        must(&g.text, &["21.75|21 hours and 45|21 hours 45|21 h 45", "400.2"])
    }),
];
