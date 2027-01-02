//! The way people really type: no capitals, words left out, "this" and "the
//! last one", and a second question that leans on the first.

use super::*;
use crate::localai_today as td;

fn files_text(g: &Got) -> String {
    g.files.iter().map(|f| {
        let e = f.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        if e == "xlsx" || e == "ods" { sheet(f) } else { made(&Got { text: String::new(), tools: vec![], files: vec![f.clone()] }, &e).map(|x| x.1).unwrap_or_default() }
    }).collect::<Vec<_>>().join("\n")
}

/// In the answer or in the file that came with it.
fn anywhere(g: &Got, all: &[&str]) -> Wrong {
    must(&format!("{}\n{}", g.text, files_text(g)), all)
}

pub const JOBS: &[Job] = &[
    ("quick-bills", |s| {
        let g = s.ask("can u make a spreadsheet w my bills: rent 1340 internet 55.99 car 210.50 n the sum");
        if g.files.is_empty() { return vec!["no file".into()]; }
        must(&files_text(&g), &["1340", "55.99", "210.5", "1606.49"])
    }),
    ("quick-add-two", |s| {
        let g = s.ask_with("add mum and dad to this", &[s.put("guests.txt", "Guests\nLena\nOmar\nPia\n")]);
        anywhere(&g, &["lena", "omar", "pia", "mum", "dad"])
    }),
    ("quick-spanish", |s| {
        let g = s.ask_with("this but in spanish", &[s.put("sign.txt", "We are closed on Monday, January 11. We open again on Tuesday at 8:30.\n")]);
        anywhere(&g, &["cerrad", "lunes", "11", "martes", "8:30"])
    }),
    ("quick-shorter", |s| {
        s.ask("write a note to my neighbor Otto that the plumber comes thursday at 10 and the water is off until about noon, and that he should fill a bucket before");
        let g = s.ask("shorter");
        let w = anywhere(&g, &["otto", "thursday", "10", "noon|12", "water", "bucket"]);
        if g.text.split_whitespace().count() > 70 { [w, vec!["wrong: not short".into()]].concat() } else { w }
    }),
    ("quick-where-is", |s| {
        s.put("Documents/House/boiler.txt", "Boiler Norfield N4\nInstalled: October 9, 2023\nWarranty until: October 9, 2028\n");
        s.put("Documents/House/fridge.txt", "Fridge, no warranty left\n");
        let g = s.ask("wheres the thing about the boiler warranty");
        must(&g.text, &["boiler.txt", "2028"])
    }),
    ("quick-last-one-off", |s| {
        s.ask("todo: buy stamps, call Ines, clean the grill");
        let n = td::load(&s.home).open().count();
        s.ask("take the last one off again");
        let t = td::load(&s.home).open().map(|i| i.title.to_lowercase()).collect::<Vec<_>>().join("\n");
        [if n == 3 { vec![] } else { vec![format!("wrong: {n} on the list")] }, must(&t, &["stamps", "ines"]), mustnt(&t, &["grill"])].concat()
    }),
    ("quick-weeks-before", |s| {
        let g = s.ask("whats 3 weeks before june 12");
        must(&g.text, &["may 22|22 may"])
    }),
    ("quick-timer", |s| {
        s.ask("timer 12 min pasta");
        let now = crate::util::now_unix();
        let t: Vec<i64> = crate::localai_extras::timers(&s.home).iter().filter(|t| t.id != "stopwatch").map(|t| (t.ends - now + 59) / 60).collect();
        if t.len() == 1 && (10..=12).contains(&t[0]) { vec![] } else { vec![format!("wrong: {t:?}")] }
    }),
    ("quick-to-slides", |s| {
        let g = s.ask_with("turn this into slides", &[s.put("bike club.txt", "Bike club 2027\n\nRides: every Sunday at 9, from the library\nNew: a slow group for beginners\nCosts: 20 a year, kids free\nWanted: two people who can fix bikes\nFirst ride: March 7\n")]);
        match made(&g, "pptx") {
            Ok((_, t)) => must(&t, &["sunday", "library", "beginner", "20", "kids", "fix bikes|fixing bikes|repair|mechanic|fix", "march 7"]),
            Err(e) => vec![e],
        }
    }),
    ("quick-same-for", |s| {
        s.ask("make a spreadsheet for january: rent 1340, food 410, bus 60, with a total");
        let g = s.ask("same for february but food was 385");
        if g.files.is_empty() { return vec!["no file".into()]; }
        let t = files_text(&g);
        [must(&t, &["1340", "385", "60", "1785"])].concat()
    }),
    ("quick-per-kilo", |s| {
        let g = s.ask_with("which is cheapest per kilo", &[s.put("rice.csv", "Rice,Weight (g),Price\nGolden Field,500,1.45\nLotus,2000,4.90\nMill Road,1000,2.60\nAmberley,5000,13.50\n")]);
        // 2.90, 2.45, 2.60, 2.70.
        [must(&g.text, &["lotus", "2.45"]), mustnt(&g.text, &["mill road is the cheapest", "amberley is the cheapest", "golden field is the cheapest"])].concat()
    }),
    ("quick-as-pdf", |s| {
        s.ask("write house rules for our cabin: no shoes inside, quiet after 10, take the trash with you, key goes back in the box");
        let g = s.ask("can i get that to print");
        if g.files.is_empty() { return vec!["no file".into()]; }
        must(&files_text(&g), &["shoes", "10", "trash", "key", "box"])
    }),
];
