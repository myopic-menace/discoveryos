//! What a week at home and at work brings: lists to clean up, bills that are
//! late, letters in another language, dates across months, forms, calendars.

use super::*;

const MINUTES: &str = "Garden club, 9 December. Present: Ines, Tobias, Wren.\nThe shed roof leaks. Tobias will ask two roofers for a price by 20 December.\nWren brought cake. It was good.\nSeed order: Ines sends it on 5 January, everybody tells her what they want before New Year.\nSomebody should clean the gutters, nobody put a hand up.\nNext meeting 13 January, at Wren's.";

pub const JOBS: &[Job] = &[
    ("week-late-bills", |s| {
        let t = "Bill,Customer,Due,Amount,Paid\n401,Hale,2026-11-03,120.00,yes\n402,Okoye,2026-11-19,310.50,no\n403,Brandt,2026-12-02,89.90,no\n404,Silva,2027-02-11,240.00,no\n405,Hale,2026-12-15,75.00,yes\n406,Nowak,2027-03-01,500.00,no\n";
        let g = s.ask_with("Which bills are late and not paid, as of today? And how much is that together?", &[s.put("bills.csv", t)]);
        [must(&g.text, &["402", "403", "400.4"]), mustnt(&g.text, &["900.4", "640.4"])].concat()
    }),
    ("week-duplicates", |s| {
        let t = "Name,Email\nAna Ruiz,ana@ruiz.example\nBen Cole,ben@cole.example\nAna Ruiz,ana@ruiz.example\nDora Finch,dora@finch.example\nben cole,BEN@cole.example\nEli Marsh,eli@marsh.example\nDora Finch,dora.finch@work.example\n";
        let g = s.ask_with("Clean up this contact list: take out the double entries (same email address) and give me the file back.", &[s.put("contacts.csv", t)]);
        match made(&g, "csv") {
            Ok((_, t)) => {
                let low = t.to_lowercase();
                let n = low.lines().filter(|l| l.contains('@')).count();
                let mut w = if n == 5 { vec![] } else { vec![format!("wrong: {n} rows")] };
                w.extend(["ana@ruiz", "ben@cole", "dora@finch", "dora.finch@work", "eli@marsh"].iter().filter(|e| low.matches(**e).count() != 1).map(|e| format!("wrong: {e}")));
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("week-action-items", |s| {
        let g = s.ask_with("Who has to do what, and by when? From these minutes, as a short list.", &[s.put("minutes.txt", MINUTES)]);
        [must(&g.text, &["tobias", "20 dec|december 20|dec 20|20 december", "ines", "5 jan|january 5|jan 5", "gutter"]), mustnt(&g.text, &["wren will clean", "ines will clean", "tobias will clean"])].concat()
    }),
    ("week-german-letter", |s| {
        let t = "Sehr geehrte Frau Lindqvist,\n\nam Mittwoch, dem 20. Januar 2027, wird zwischen 8 und 12 Uhr das Wasser im ganzen Haus abgestellt, weil die Leitungen im Keller erneuert werden. Bitte stellen Sie sich vorher einen Eimer Wasser bereit und lassen Sie alle H\u{e4}hne geschlossen. Die Wohnung m\u{fc}ssen wir nicht betreten.\n\nMit freundlichen Gr\u{fc}\u{df}en\nHausverwaltung Pohl";
        let g = s.ask_with("My landlord sent this. What does it say and do I have to be home?", &[s.put("brief.txt", t)]);
        [must(&g.text, &["water", "20", "8", "12", "no|n't|not "]), mustnt(&g.text, &["you need to be home", "you must be home", "yes, you"])].concat()
    }),
    ("week-weekday", |s| {
        let g = s.ask("What day of the week is March 14, 2027, and how many weeks is it from February 7, 2027?");
        must(&g.text, &["sunday", "5 weeks|five weeks"])
    }),
    ("week-loan", |s| {
        // 12,000 over 48 months at 6 percent a year: 281.82 a month, 1,527.38 interest.
        let g = s.ask("I'm borrowing $12,000 for a car at 6% a year, paid back monthly over 4 years. What's the monthly payment and how much interest do I pay in all?");
        must(&g.text, &["281.8", "1527|1528"])
    }),
    ("week-calendar", |s| {
        let g = s.ask("Make me a calendar file I can open for the vet: January 19, 2027 at 3:30 PM, one hour, at Cedar Animal Clinic.");
        match made(&g, "ics") {
            Ok((p, _)) => must(&fs::read_to_string(p).unwrap_or_default(), &["begin:vcalendar", "20270119t1530", "20270119t1630|pt1h", "cedar animal clinic", "end:vevent"]),
            Err(_) => match g.files.iter().find(|f| f.extension().is_some_and(|e| e == "ics")) {
                Some(p) => must(&fs::read_to_string(p).unwrap_or_default(), &["begin:vcalendar", "20270119t1530", "20270119t1630|pt1h", "cedar animal clinic", "end:vevent"]),
                None => vec!["no ics file".into()],
            },
        }
    }),
    ("week-shopping", |s| {
        let a = s.put("pancakes.txt", "Pancakes\n300 g flour\n500 ml milk\n3 eggs\n50 g butter");
        let b = s.put("quiche.txt", "Leek quiche\n200 g flour\n100 g butter\n4 eggs\n200 ml milk\n3 leeks");
        let g = s.ask_with("I'm making both of these. Give me one shopping list with the amounts added up.", &[a, b]);
        must(&g.text, &["500 g|500g", "700 ml|700ml", "7 egg|eggs: 7|eggs (7|7 |seven", "150 g|150g", "3 leek|leeks: 3|leeks"])
    }),
    ("week-proofread", |s| {
        let g = s.ask("Fix the mistakes in this but keep my words: \"Hi Karin, thanks for you're mail. Me and Joel was at the cabin untill sunday, their was no signal. I'll sent you the fotos tomorow.\"");
        [must(&g.text, &["your mail|your email", "until", "there was no signal", "send you", "photos", "tomorrow"]), mustnt(&g.text, &["dear karin"])].concat()
    }),
    ("week-find-person", |s| {
        s.put("Documents/school/trip.txt", "Trip to the aquarium on 21 January. Marisol Vega drives the second car. Bring lunch.");
        s.put("Documents/house/fence.txt", "Fence: 14 posts, 40 boards. Quote from Delgado: $2,150.");
        s.put("Documents/club/list.txt", "Chess club\nPaulo Reyes, chair\nMarisol Vega, treasurer\n");
        s.put("Documents/notes.txt", "Call the dentist. Water the ferns.");
        let g = s.ask("Which of my files mention Marisol Vega, and what does each say about her?");
        [must(&g.text, &["trip", "list", "treasurer", "drive|car"]), mustnt(&g.text, &["fence"])].concat()
    }),
    ("week-change-number", |s| {
        let p = s.put("Documents/phone numbers.txt", "Vet: 555-0101\nSchool: 555-0134\nPlumber: 555-0177\nAunt Rosa: 555-0190\n");
        let g = s.ask("The plumber has a new number, 555-0222. Change it in my phone numbers file.");
        let w = if g.text.is_empty() { vec!["no answer".to_string()] } else { vec![] };
        let w = [w, s.all_ok()].concat();
        let now = fs::read_to_string(p).unwrap_or_default();
        [w, if now.trim() == "Vet: 555-0101\nSchool: 555-0134\nPlumber: 555-0222\nAunt Rosa: 555-0190" { vec![] } else { vec![format!("wrong: the file is {now:?}")] }].concat()
    }),
    ("week-split-sheet", |s| {
        let t = "Date,Team,Hours\n2026-12-01,North,6\n2026-12-01,South,4\n2026-12-02,North,7.5\n2026-12-03,South,8\n2026-12-03,North,3\n2026-12-04,South,2.5\n";
        let g = s.ask_with("How many hours did each team work? Put it in a spreadsheet with one row per team and a total.", &[s.put("hours.csv", t)]);
        let Some(f) = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e == "xlsx" || e == "csv" || e == "ods")) else { return vec!["no sheet".into()] };
        let t = if f.extension().is_some_and(|e| e == "csv") { fs::read_to_string(f).unwrap_or_default() } else { sheet(f) };
        must(&t, &["north", "16.5", "south", "14.5", "31"])
    }),
    ("week-shorter", |s| {
        let _ = s.ask("Write a notice for our building's hallway: the elevator is out of service from Monday January 11 to Thursday January 14, the stairs are open, and people who need help can call Mr. Haddad at 555-0148.");
        let g = s.ask("Shorter please, two sentences at most.");
        let n = g.text.matches(['.', '!']).count();
        [must(&g.text, &["elevator", "11", "14", "555-0148"]), if g.text.len() > 420 || n > 7 { vec![format!("wrong: {} letters", g.text.len())] } else { vec![] }].concat()
    }),
    ("week-packing", |s| {
        s.put("Documents/trip-norway.txt", "Norway, 8 to 14 February. Flight 06:40 from gate B. Cabin near Geilo, self catering. Skis are rented there. Bedding isn't included, bring sheets and towels.");
        let g = s.ask("Look at trip-norway.txt and make me a packing list as a Word document. Two adults.");
        match made(&g, "docx") {
            Ok((_, t)) => [must(&t, &["sheet", "towel", "passport|id"]), mustnt(&t, &["rent skis", "bring skis"])].concat(),
            Err(e) => vec![e],
        }
    }),
    ("week-time-zones", |s| {
        let g = s.ask("My sister lives in Lisbon and I'm in Phoenix. If I call her at 9 AM my time on January 15, what time is it for her?");
        must(&g.text, &["4 pm|4:00 pm|16:00|4 p.m."])
    }),
    ("week-two-asks", |s| {
        let g = s.ask("Put \"renew passport\" on my to-do list, and how many days is it until May 1, 2027?");
        let n: Vec<String> = crate::localai_today::load(&s.home).open().map(|i| i.title.to_lowercase()).collect();
        let days = (crate::localai_today::local_days(1_809_172_800) - crate::localai_today::local_days(crate::util::now_unix())).to_string();
        [must(&g.text, &[&days]), if n.len() == 1 && n[0].contains("passport") { vec![] } else { vec![format!("wrong: the list is {n:?}")] }].concat()
    }),
];
