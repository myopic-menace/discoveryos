//! Files that are made, changed and changed again in one chat: bills, lists,
//! letters, plans. What was right has to stay right.

use super::*;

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

fn in_made(g: &Got, ext: &str, all: &[&str], none: &[&str]) -> Wrong {
    match made(g, ext) {
        Ok((_, t)) => [must(&t, all), mustnt(&t, none)].concat(),
        Err(e) => vec![e],
    }
}

const PRICES: &str = "Product,Price\nCandle,8.00\nSoap,4.50\nTea towel,12.00\nMug,16.00\nBasket,35.00\n";
const PEOPLE: &str = "Name,Street,Paid\nLena Park,Elm St 4,yes\nOmar Aziz,Oak Ave 12,no\nPia Holm,Elm St 9,yes\nJonas Berg,Mill Rd 3,no\nRuth Adeyemi,Oak Ave 2,yes\n";

pub const JOBS: &[Job] = &[
    ("file-budget-changed", |s| {
        s.ask("Make me a spreadsheet of my monthly costs with a total: rent 1,180, power 96, phone 45, groceries 420, bus pass 60.");
        let g = s.ask("Rent goes up to 1,250, and add the gym for 35.");
        // 1250 + 96 + 45 + 420 + 60 + 35.
        in_sheet(&g, &["1250", "96", "45", "420", "60", "gym", "35", "1906"], &["1180", "1801", "1871"])
    }),
    ("file-invoice", |s| {
        // 510 + 50 = 560, tax 44.80.
        let g = s.ask("Make an invoice as a PDF for Harbor Dental: 6 hours of cabling at $85 an hour and 4 wall plates at $12.50 each, plus 8% sales tax. It's from Whitlock Wiring, invoice number 41, due on February 1.");
        in_made(&g, "pdf", &["harbor dental", "whitlock wiring", "41", "510", "50", "560", "44.8", "604.8", "february 1|feb 1|1 february|2027-02-01"], &["[your", "[date", "[address"])
    }),
    ("file-only-unpaid", |s| {
        let g = s.ask_with("Give me this list with only the people who haven't paid yet.", &[s.put("members.csv", PEOPLE)]);
        in_sheet(&g, &["omar aziz", "oak ave 12", "jonas berg", "mill rd 3"], &["lena", "pia", "ruth"])
    }),
    ("file-average", |s| {
        let t = "Student,Test 1,Test 2,Test 3\nAnna,82,90,77\nBo,65,71,80\nCaro,94,88,97\nDev,58,73,64\n";
        let g = s.ask_with("Add a column with each student's average.", &[s.put("grades.csv", t)]);
        in_sheet(&g, &["anna,82,90,77,83", "bo,65,71,80,72", "caro,94,88,97,93", "dev,58,73,64,65"], &[])
    }),
    ("file-prices-up", |s| {
        let g = s.ask_with("Raise all my prices by 5% and give me the new price list as a file.", &[s.put("prices.csv", PRICES)]);
        in_sheet(&g, &["8.4", "4.73|4.72|4.725", "12.6", "16.8", "36.75"], &[])
    }),
    ("file-minutes", |s| {
        let t = "pta mtg jan 2\n- present: dana, luis, mei, omar\n- spring fair = sat may 8, 11-4, gym if rain\n- luis asks the fire dept abt truck, by jan 15\n- mei: posters, done by mar 1\n- budget 650, last yr we spent 712\n- omar not sure he can do the grill, will say next time\n- next mtg feb 6, 7pm library\n";
        let g = s.ask_with("Turn these into proper minutes as a Word document, with a table of who does what by when.", &[s.put("notes.txt", t)]);
        in_made(&g, "docx", &["dana", "may 8|8 may", "gym", "luis", "fire", "january 15|jan 15|15 jan", "mei", "poster", "march 1|mar 1|1 mar", "650", "712", "omar", "grill", "february 6|feb 6|6 feb", "library"], &["[", "tbd by jan"])
    }),
    ("file-resume", |s| {
        let t = "<html><body><h1>Sam Whitlock</h1><p>555-0177</p><h2>Work</h2><p>Warehouse Associate, Norfield Logistics, 2021 to now</p><p>Packs 120 orders a day. Trained 6 new people.</p><p>Cashier, Juniper Market, 2018 to 2021</p><h2>Certificates</h2><p>First aid, 2024</p></body></html>";
        let f = s.office("Documents/Resume.docx", t);
        let g = s.ask_with("I was promoted: change my current job title to Shift Lead, and add my forklift certificate from 2026.", &[f]);
        in_made(&g, "docx", &["sam whitlock", "555-0177", "shift lead", "norfield logistics", "120 orders", "6 new people", "cashier", "juniper market", "first aid", "forklift", "2026"], &["warehouse associate"])
    }),
    ("file-report-from-sheet", |s| {
        let t = "Date,What,Kind,Amount\n2026-12-02,Tiles,Bathroom,412.50\n2026-12-05,Paint,Bedroom,88.20\n2026-12-09,Grout,Bathroom,31.00\n2026-12-14,Curtains,Bedroom,140.00\n2026-12-20,Mirror,Bathroom,119.90\n";
        let g = s.ask_with("Write a one-page Word report on what the two rooms cost us, with the total for each room and for both.", &[s.put("rooms.csv", t)]);
        // 563.40, 228.20, 791.60.
        in_made(&g, "docx", &["bathroom", "bedroom", "563.4", "228.2", "791.6"], &["[your", "[name"])
    }),
    ("file-back-again", |s| {
        s.ask_with("Take the mug out of this price list.", &[s.put("prices.csv", PRICES)]);
        let g = s.ask("Sorry, I meant the soap. Put the mug back and take the soap out.");
        in_sheet(&g, &["candle", "tea towel", "mug,16", "basket"], &["soap"])
    }),
    ("file-two-names", |s| {
        let g = s.ask_with("Split the name into a first name and a last name column, and keep the rest.", &[s.put("members.csv", PEOPLE)]);
        in_sheet(&g, &["lena,park,elm st 4,yes", "omar,aziz,oak ave 12,no", "pia,holm,elm st 9,yes", "jonas,berg,mill rd 3,no", "ruth,adeyemi,oak ave 2,yes"], &[])
    }),
    ("file-as-pdf", |s| {
        let f = s.office("Documents/House rules.docx", "<html><body><h1>House rules</h1><p>Quiet after 22:00.</p><p>Shoes stay in the hall.</p><p>Bins go out on Wednesday evening.</p><p>Wi-Fi: MapleGuest, password ferry-lantern-88.</p></body></html>");
        let g = s.ask_with("Give me this as a PDF.", &[f]);
        in_made(&g, "pdf", &["house rules", "quiet after 22:00", "shoes stay in the hall", "wednesday evening", "mapleguest", "ferry-lantern-88"], &[])
    }),
    ("file-not-in-both", |s| {
        let a = s.put("invited.csv", "Name,Phone\nLena Park,555-0110\nOmar Aziz,555-0121\nPia Holm,555-0132\nJonas Berg,555-0143\nRuth Adeyemi,555-0154\n");
        let b = s.put("answered.csv", "Name,Coming\nPia Holm,yes\nLena Park,no\nRuth Adeyemi,yes\n");
        let g = s.ask_with("Who was invited and hasn't answered yet? Make me a list with their phone numbers as a spreadsheet.", &[a, b]);
        in_sheet(&g, &["omar aziz", "555-0121", "jonas berg", "555-0143"], &["pia", "lena", "ruth"])
    }),
    ("file-chore-plan", |s| {
        let g = s.ask("Make a spreadsheet with a cleaning plan for the next 4 weeks, starting on Monday, January 4. Ana, Ben and Cleo take turns, one each week, Ana first.");
        match rows(&g) {
            Ok(t) => {
                let t = flat(&t);
                let mut w = must(&t, &["january 4|jan 4|2027-01-04|1/4|01/04|4 jan", "january 11|jan 11|2027-01-11|1/11|01/11|11 jan", "january 18|jan 18|2027-01-18|1/18|01/18|18 jan", "january 25|jan 25|2027-01-25|1/25|01/25|25 jan"]);
                // One row for each task of a week is as good as one for the week.
                let mut who: Vec<&str> = t.lines().filter(|l| !l.starts_with('#') && !l.starts_with("**")).filter_map(|l| ["ana", "ben", "cleo"].into_iter().find(|n| l.split(|c: char| !c.is_alphabetic()).any(|x| x == *n))).collect();
                who.dedup();
                if who != ["ana", "ben", "cleo", "ana"] {
                    w.push(format!("wrong: turns {who:?}"));
                }
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("file-letter-again", |s| {
        s.ask("Write a letter as a Word document to my landlord Mr. Okafor: the heating in the living room has been broken since December 28, I called twice, and I want it fixed by January 9. My name is Sam Whitlock, apartment 4B.");
        let g = s.ask("Make it a bit firmer, and say that I'll pay less rent from then on if it isn't fixed.");
        in_made(&g, "docx", &["okafor", "living room", "december 28|28 december", "twice|two calls|two times|again", "january 9|9 january", "sam whitlock", "4b", "rent"], &["[your", "[date", "[address", "[landlord"])
    }),
];
