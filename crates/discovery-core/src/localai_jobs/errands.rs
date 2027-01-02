//! Errands between two files: a bill that changes, an agenda with times, who
//! is owed what, what is cheaper with the delivery.

use super::*;

fn last(g: &Got, ext: &str, all: &[&str], none: &[&str]) -> Wrong {
    match made(g, ext) {
        Ok((_, t)) => [must(&t, all), mustnt(&t, none)].concat(),
        Err(e) => vec![e],
    }
}

fn table(g: &Got) -> Result<String, String> {
    let f = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e == "xlsx" || e == "csv")).ok_or("no sheet")?;
    Ok(if f.extension().is_some_and(|e| e == "csv") { fs::read_to_string(f).unwrap_or_default() } else { sheet(f) })
}

pub const JOBS: &[Job] = &[
    ("err-bill-more-hours", |s| {
        s.ask("Make an invoice as a Word document for Lindqvist Dental: 5 hours of painting at $40 an hour and paint for $75. No tax. From Brightside Painting, invoice number 12.");
        let g = s.ask("It was 7 hours, not 5. Please change the invoice.");
        // 280 + 75.
        last(&g, "docx", &["280", "75", "355", "lindqvist", "12"], &["275", "$200"])
    }),
    ("err-agenda", |s| {
        let g = s.ask("Write an agenda as a Word document for our club meeting on Thursday, January 14, starting at 7:00 PM: welcome 5 minutes, budget 25 minutes, summer fair 20 minutes, questions 10 minutes. Put the start time of each item next to it, and the end of the meeting.");
        last(&g, "docx", &["7:00", "7:05", "7:30", "7:50", "8:00", "budget", "summer fair"], &["[", "thursday, january 15"])
    }),
    ("err-who-owes", |s| {
        // Everyone 60: Ana paid 120, Ben 60, Cleo 0.
        let g = s.ask("Three of us went away. Ana paid $120 for the cabin, Ben paid $60 for food, Cleo paid nothing. We share everything equally. Who has to give whom how much?");
        [must(&g.text, &["cleo", "ana", "$60|60 dollars|60.00"]), claims(&g.text, &["cleo owes ben", "cleo pays ben", "ben owes ana", "ben pays ana"])].concat()
    }),
    ("err-cheaper", |s| {
        // 6 * 42 + 30 = 282; 6 * 49 = 294, 10% off 264.60.
        s.put("Documents/quote-oakline.txt", "Oakline Chairs\nChair Nora: $42 each\nDelivery: $30\nReady in 3 weeks\n");
        s.put("Documents/quote-birch.txt", "Birch & Co\nChair Elmo: $49 each\nDelivery is free\n10% off for 5 chairs or more\nReady in 1 week\n");
        let g = s.ask("I need 6 chairs. Look at the two quotes in my Documents, quote-oakline.txt and quote-birch.txt, and tell me which is cheaper in all.");
        [must(&g.text, &["282", "264.6", "birch"]), claims(&g.text, &["oakline is cheaper", "oakline chairs is cheaper"])].concat()
    }),
    ("err-birthdays", |s| {
        let t = "Name,Birthday\nLena Park,1984-02-09\nOmar Aziz,1990-11-02\nPia Holm,1979-02-27\nJonas Berg,2001-03-01\nRuth Adeyemi,1966-02-14\n";
        let g = s.ask_with("Who has a birthday in February, and how old do they turn in 2027?", &[s.put("birthdays.csv", t)]);
        [must(&g.text, &["lena", "43", "pia", "48", "ruth", "61"]), mustnt(&g.text, &["omar", "jonas"])].concat()
    }),
    ("err-stock", |s| {
        let t = "Item,In stock,Minimum\nFlour,4,10\nSugar,12,6\nYeast,2,5\nSalt,9,3\nButter,7,8\n";
        let g = s.ask_with("What do I have to buy to get everything back to its minimum? Make me a spreadsheet with the item and how many to buy.", &[s.put("stock.csv", t)]);
        match table(&g) {
            Ok(t) => [must(&t, &["flour", "yeast", "butter", "6", "3", "1"]), mustnt(&t, &["salt,-", "sugar,-", "-6"])].concat(),
            Err(e) => vec![e],
        }
    }),
    ("err-form-letter", |s| {
        let t = "Name,Amount,Due\nOmar Aziz,45,January 20\nJonas Berg,30,January 25\n";
        let g = s.ask_with("Write a short friendly reminder to each of these people about what they owe, all in one Word document. I'm Ruth from the garden club.", &[s.put("owed.csv", t)]);
        last(&g, "docx", &["omar", "45", "january 20", "jonas", "30", "january 25", "ruth", "garden club"], &["[name", "[your", "[amount"])
    }),
    ("err-two-columns", |s| {
        let t = "Full name,Phone\nLena Park,555-0102\nOmar Aziz,555-0177\nPia Holm,555-0131\n";
        let g = s.ask_with("Split the full name into first name and last name, in two columns.", &[s.put("contacts.csv", t)]);
        match table(&g) {
            Ok(t) => must(&t, &["first", "last", "lena,park,555-0102", "omar,aziz,555-0177", "pia,holm,555-0131"]),
            Err(e) => vec![e],
        }
    }),
    ("err-row-out", |s| {
        let t = "Item,Cost\nTent,180\nStove,65\nLamp,24\nCooler,90\nTotal,359\n";
        let g = s.ask_with("Take the stove out of this list, we have one. The total has to be right.", &[s.put("camping.csv", t)]);
        match table(&g) {
            Ok(t) => [must(&t, &["tent", "lamp", "cooler", "294"]), mustnt(&t, &["stove", "359"])].concat(),
            Err(e) => vec![e],
        }
    }),
    ("err-share", |s| {
        // 1200, 400, 300, 100 of 2000.
        let t = "Category,Amount\nRent,1200\nFood,400\nTravel,300\nOther,100\n";
        let g = s.ask_with("Add a column that says how many percent of everything each one is.", &[s.put("spending.csv", t)]);
        match table(&g) {
            Ok(t) => must(&t, &["rent,1200,60|rent,1200,0.6", "food,400,20|food,400,0.2", "travel,300,15|travel,300,0.15", "other,100,5|other,100,0.05"]),
            Err(e) => vec![e],
        }
    }),
    ("err-two-months", |s| {
        // Power 40 more, food 25 more, travel less.
        let a = s.put("november.csv", "Category,Amount\nFood,410\nPower,95\nTravel,120\nPhone,45\n");
        let b = s.put("december.csv", "Category,Amount\nFood,435\nPower,135\nTravel,60\nPhone,45\n");
        let g = s.ask_with("What went up the most from November to December, and did we spend more in all?", &[a, b]);
        // 670 and 675.
        [must(&g.text, &["power", "40", "670", "675"]), claims(&g.text, &["food went up the most", "spent less"])].concat()
    }),
    ("err-payments", |s| {
        // 1500 / 6 = 250.
        let g = s.ask("I pay my sister back $1,500 in 6 equal payments, on the 15th of each month, starting on February 15. Make me a spreadsheet with each date, the payment and what is left after it.");
        match table(&g) {
            Ok(t) => [must(&t, &["feb|2027-02-15|2/15", "jul|2027-07-15|7/15", "250", "1250", "1000", "750", "500"]), mustnt(&t, &["aug", "2027-08", "8/15"])].concat(),
            Err(e) => vec![e],
        }
    }),
    ("err-quiz-key", |s| {
        let g = s.ask("Make a Word document with a quiz about the planets: 5 questions, each with the choices A, B and C, and the right answers at the end on their own.");
        match made(&g, "docx") {
            Ok((_, t)) => {
                let t = flat(&t);
                let mut w = must(&t, &["answer"]);
                let n = t.lines().filter(|l| l.trim_start_matches(['-', ' ', '(', '\u{2022}']).starts_with("a)") || l.trim_start_matches(['-', ' ', '(', '\u{2022}']).starts_with("a.")).count();
                if n < 5 {
                    w.push(format!("wrong: {n} questions with choices"));
                }
                w
            }
            Err(e) => vec![e],
        }
    }),
    ("err-letter-table", |s| {
        // 2 * 35 + 4 * 12.5 = 120.
        let t = "Item,Quantity,Price each\nLamp,2,35.00\nGlass,4,12.50\n";
        let g = s.ask_with("Write a letter as a Word document to the moving company Swift Movers: these things broke in the move on December 18, and I want the money back. Put the things in a table with what each line costs and the total. I'm Dana Whitfield.", &[s.put("broken.csv", t)]);
        last(&g, "docx", &["swift movers", "december 18", "lamp", "70", "glass", "50", "120", "dana whitfield"], &["[your", "[date", "[amount"])
    }),
];
