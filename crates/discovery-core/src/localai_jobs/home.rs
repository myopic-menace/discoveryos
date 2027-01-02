//! More of a week at home: kitchens, tills, lists to sort or put together,
//! birthdays, and mistakes in other people's sums.

use super::*;

fn rows(g: &Got) -> Result<String, String> {
    let f = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e == "xlsx" || e == "csv" || e == "ods")).ok_or("no sheet")?;
    Ok(if f.extension().is_some_and(|e| e == "csv") { fs::read_to_string(f).unwrap_or_default() } else { sheet(f) })
}

/// These words come one after the other.
fn in_order(t: &str, w: &[&str]) -> Vec<String> {
    let (low, mut at) = (t.to_lowercase(), 0);
    for x in w {
        match low[at..].find(x) {
            Some(i) => at += i,
            None => return vec![format!("wrong: {x} isn't where it belongs")],
        }
    }
    vec![]
}

pub const JOBS: &[Job] = &[
    ("home-recipe", |s| {
        let g = s.ask("This recipe is for 4, I'm cooking for 6. What do I need?\n\n400 g chickpeas\n2 onions\n300 ml coconut milk\n1 tsp cumin\n250 g rice");
        must(&g.text, &["600 g|600g", "3 onion|onions: 3|onions | 3|3 |three", "450 ml|450ml", "1.5|1 1/2|1\u{bd}|1 \u{bd}", "375 g|375g"])
    }),
    ("home-tip", |s| {
        // 86.40 * 1.18 = 101.95, over 3 = 33.98.
        let g = s.ask("Dinner was $86.40. We want to leave an 18% tip and split it three ways. How much does each of us pay?");
        must(&g.text, &["33.98|33.99"])
    }),
    ("home-discount", |s| {
        // 249.99 * 0.85 * 1.086 = 230.77.
        let g = s.ask("A coat costs $249.99, it's 15% off, and sales tax is 8.6%. What do I pay at the till?");
        must(&g.text, &["230.7|230.8"])
    }),
    ("home-oven", |s| {
        let g = s.ask("The recipe says 190 \u{b0}C and 250 ml of milk. What's that in Fahrenheit and cups?");
        must(&g.text, &["374|375", "1 cup|one cup|1.0|1.06|a cup"])
    }),
    ("home-age", |s| {
        let g = s.ask("My grandmother was born on September 3, 1941. How old is she today, and when does she turn 90?");
        must(&g.text, &["85", "2031"])
    }),
    ("home-wrong-bill", |s| {
        let t = "Quick Fix Plumbing, bill 2213\n\nItem | Hours or pieces | Each | Amount\nLabor | 3 | $95.00 | $285.00\nFaucet | 1 | $129.00 | $129.00\nHose | 2 | $14.50 | $29.00\nCall-out fee | 1 | $45.00 | $45.00\n\nTotal: $518.00\n";
        let g = s.ask_with("Does this bill add up?", &[s.put("bill.txt", t)]);
        [must(&g.text, &["488", "30", "no|n't|not |wrong|off|mistake|higher|too much"]), mustnt(&g.text, &["adds up correctly", "it does add up", "yes, "])].concat()
    }),
    ("home-merge", |s| {
        let a = s.put("guests-ours.csv", "Name,Phone\nLena Park,555-0110\nOmar Aziz,555-0121\nPia Holm,555-0132\n");
        let b = s.put("guests-theirs.csv", "Name,Phone\nJonas Berg,555-0143\nOmar Aziz,555-0121\nRuth Adeyemi,555-0154\n");
        let g = s.ask_with("Put these two guest lists together into one spreadsheet, nobody twice, in alphabetical order by first name.", &[a, b]);
        match rows(&g) {
            Ok(t) => [in_order(&t, &["jonas berg", "lena park", "omar aziz", "pia holm", "ruth adeyemi"]), if t.matches("Omar").count() == 1 { vec![] } else { vec!["wrong: Omar twice".into()] }, must(&t, &["555-0110", "555-0121", "555-0132", "555-0143", "555-0154"])].concat(),
            Err(e) => vec![e],
        }
    }),
    ("home-sort", |s| {
        let t = "Book,Author,Finished\nThe Salt Road,Mirela Kovac,2026-05-14\nNine Lanterns,Tomas Reyes,2025-11-02\nWinter Ferry,Ada Lund,2026-09-30\nA Small Orchard,Ben Achebe,2026-01-19\nQuiet Engines,Ines Roth,2026-07-08\n";
        let g = s.ask_with("Sort my reading list by the date I finished each one, newest first, and give me the file back.", &[s.put("books.csv", t)]);
        match rows(&g) {
            Ok(t) => [in_order(&t, &["winter ferry", "quiet engines", "the salt road", "a small orchard", "nine lanterns"]), must(&t, &["mirela kovac", "ada lund", "2025-11-02|nov"]), if t.matches("Winter").count() == 1 && t.matches("Kovac").count() == 1 { vec![] } else { vec!["wrong: rows are there twice".into()] }].concat(),
            Err(e) => vec![e],
        }
    }),
    ("home-column", |s| {
        let t = "Item,Pieces,Each\nLamp,3,24.50\nRug,1,189.00\nHook,12,2.25\nShelf,4,31.75\n";
        let g = s.ask_with("Add a column with what each line costs in all, and a total at the bottom.", &[s.put("order.csv", t)]);
        match rows(&g) {
            Ok(t) => must(&t, &["73.5", "189", "27", "127", "416.5"]),
            Err(e) => vec![e],
        }
    }),
    ("home-numbers-out", |s| {
        let t = "Hi all, a few contacts before the move. The movers are at 555-0171, ask for Dmitri. Keys: Mrs. Okafor, 555-0165, evenings only. If the elevator sticks call 555-0199. My old number 555-0100 stops working on Friday. Internet: ticket 88213, nobody answers the phone there.";
        let g = s.ask_with("Make a table of the phone numbers in this: who, number, note.", &[s.put("mail.txt", t)]);
        [must(&g.text, &["dmitri|mover", "555-0171", "okafor", "555-0165", "evening", "elevator", "555-0199", "|"]), mustnt(&g.text, &["555-8821"])].concat()
    }),
    ("home-what-from-mail", |s| {
        let t = "Dear parents,\n\nthe spring concert has moved. It was going to be on Thursday 18 March, but the hall is being painted, so we now meet on Tuesday 23 March at 6:15 PM in the gym of the Alder Street school. The choir should be there 45 minutes before. Please bring a dish to share, no nuts. Tickets are free.\n\nMs. Farrow";
        let g = s.ask_with("My kid sings in the choir. When and where do we have to be, and what do we bring?", &[s.put("concert.txt", t)]);
        [must(&g.text, &["23", "5:30", "gym", "dish", "nut"]), mustnt(&g.text, &["be there on thursday"])].concat()
    }),
    ("home-answer-letter", |s| {
        let t = "Hi! We'd love to rent your cabin from July 9 to July 16. Is the dog ok? And is there a dishwasher? What would it cost for the week? Thanks, Noor";
        let g = s.ask_with("Write a friendly reply: July 9 to 16 is free, $840 for the week, dogs are fine for $10 a night extra, and there's no dishwasher. Sign it Sam.", &[s.put("noor.txt", t)]);
        [must(&g.text, &["noor", "840", "$10|10 dollars", "dishwasher", "sam"]), mustnt(&g.text, &["[", "there is a dishwasher", "we have a dishwasher"])].concat()
    }),
    ("home-quiz", |s| {
        let t = "The harbor light at Gull Point was first lit in 1874. It stands 31 meters tall and was built by the engineer Maud Ellery. The lamp burned whale oil until 1889, then kerosene, and has been electric since 1926. The last keeper, Osric Dane, left in 1971.";
        let g = s.ask_with("Make me four quiz questions from this, with the answers at the end.", &[s.put("light.txt", t)]);
        let n = g.text.matches('?').count();
        [if (4..=6).contains(&n) { vec![] } else { vec![format!("wrong: {n} questions")] }, if ["1874", "31", "Maud Ellery", "1889", "1926", "Osric Dane", "1971", "kerosene", "whale"].iter().filter(|w| g.text.contains(**w)).count() >= 3 { vec![] } else { vec!["missing: the facts".into()] }].concat()
    }),
    ("home-rota", |s| {
        let g = s.ask("Ana, Bo and Cy take turns with the dishes, one day each in that order, starting with Ana on Monday January 4, 2027. Who does them on Sunday January 10, and on Friday January 15?");
        // Ana 4, 7, 10, 13; Bo 5, 8, 11, 14; Cy 6, 9, 12, 15.
        in_order(&g.text.replace("**", ""), &["ana", "cy"]).into_iter().chain(must(&g.text, &["10", "15"])).collect()
    }),
];
