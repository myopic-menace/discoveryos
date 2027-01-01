//! Two versions of a document, and what was said in earlier chats.

use super::*;

const OLD: &str = "House sitting agreement\n\nThe sitter stays from July 3 to July 17.\nThe sitter feeds the two cats every morning at 7.\nThe plants on the balcony are watered every second day.\nThe owner pays $35 a day.\nThe sitter may use the car for errands.\nThe house is never left empty for more than 8 hours.\nA deposit of $200 is paid before the start.\nThe keys are handed over on July 2.\n\nSigned by both.";

fn new_one() -> String {
    OLD.replace("July 17", "July 19").replace("$35 a day", "$32 a day").replace("The sitter may use the car for errands.\n", "").replace("Signed by both.", "The sitter brings in the mail.\n\nSigned by both.")
}

fn page(t: &str) -> String {
    format!("<html><body>{}</body></html>", t.split("\n").map(|p| format!("<p>{p}</p>")).collect::<String>())
}

fn prices(second: bool) -> String {
    let all = [("Oak board 2 m", 24.50, 26.00), ("Pine board 2 m", 9.80, 9.80), ("Wood glue", 6.40, 5.90), ("Sandpaper 120", 3.20, 3.20), ("Hinge, brass", 4.75, 5.25), ("Screws 4x40, 100", 7.10, 7.10), ("Varnish 1 l", 18.90, 21.50)];
    let mut t = String::from("Item,Price\n");
    for (n, a, b) in all.iter().filter(|x| !second || x.0 != "Sandpaper 120") {
        t.push_str(&format!("\"{n}\",{:.2}\n", if second { b } else { a }));
    }
    if second {
        t.push_str("Wood filler,8.30\n");
    }
    t
}

impl Stage {
    /// Chats from before: (days ago, title, what the person wrote).
    fn earlier(&self, on: bool, all: &[(i64, &str, &str)]) {
        localai::save_prefs(&self.home, &localai::Prefs { offline: true, recall_chats: on, ..Default::default() }).unwrap();
        for (days, title, words) in all {
            let at = crate::util::now_unix() - days * 86_400;
            let mut c = Chat::new("", "", self.effort);
            c.title = (*title).into();
            c.updated = at;
            c.msgs = vec![Msg { at, ..Msg::ask(*words) }, Msg { at, text: "Good to know.".into(), ..Default::default() }];
            localai::save_chat(&self.home, &c).unwrap();
        }
    }
}

const CHATS: [(i64, &str, &str); 6] = [
    (1, "Boiler", "The plumber came for the boiler today, he replaced the pressure valve and wants to see it again in March. It cost 180 dollars."),
    (3, "Trip", "Change of plan for Lyon: we take the train at 11:40 instead, coach 7."),
    (9, "Trip", "For the trip to Lyon I booked the train at 9:10, coach 4."),
    (12, "Dinner", "What goes well with roast carrots for dinner?"),
    (20, "Kitchen paint", "We went with Juniper Mist for the kitchen walls, two coats, and plain white for the trim."),
    (30, "Bike", "My bike takes 700x38 tires."),
];

pub const JOBS: &[Job] = &[
    ("ver-follow-up", |s| {
        let g = s.ask_with("What's different in the new agreement?", &[s.put("sitting.txt", OLD), s.put("sitting-new.txt", &new_one())]);
        let w = [must(&g.text, &["july 19", "$32", "car", "mail"]), mustnt(&g.text, &["$200", "8 hours"])].concat();
        let g = s.ask("Did the deposit change too?");
        let w = [w, must(&g.text, &["no|n't|same", "200"])].concat();
        // 14 days at $35 is 490; counted with the last day it is 15: 525.
        let g = s.ask("Is the sitter paid less per day now, and by how much?");
        [w, must(&g.text, &["$3"])].concat()
    }),
    ("ver-office", |s| {
        let a = s.office("Downloads/Agreement.docx", &page(OLD));
        let b = s.office("Downloads/Agreement (signed).pdf", &page(&new_one()));
        let g = s.ask_with("They sent me back the PDF of our agreement. Did they change anything compared to my Word file?", &[a, b]);
        [must(&g.text, &["july 19", "$32|32", "car", "mail"]), mustnt(&g.text, &["$200"])].concat()
    }),
    ("ver-sheets", |s| {
        let a = s.office("prices-2026.xlsx", &prices(false));
        let b = s.office("prices-2027.xlsx", &prices(true));
        let g = s.ask_with("Which prices went up from 2026 to 2027, and which items are new or gone?", &[a, b]);
        must(&g.text, &["oak", "26", "hinge", "5.25", "varnish", "21.5", "sandpaper", "filler"])
    }),
    ("ver-csv", |s| {
        let g = s.ask_with("What changed between these two price lists?", &[s.put("prices-old.csv", &prices(false)), s.put("prices-new.csv", &prices(true))]);
        [must(&g.text, &["oak", "26", "glue", "5.9", "hinge", "5.25", "varnish", "21.5", "sandpaper", "filler"]), mustnt(&g.text, &["pine board 2 m: $9"])].concat()
    }),
    ("ver-in-folder", |s| {
        s.put("Documents/sitting-june.txt", OLD);
        s.put("Documents/sitting-july.txt", &new_one());
        let g = s.ask("What's the difference between sitting-june.txt and sitting-july.txt in my Documents?");
        [must(&g.text, &["19", "32", "car", "mail"]), mustnt(&g.text, &["$200", "don't have access"])].concat()
    }),
    ("ver-newest-first", |s| {
        let g = s.ask_with("What did they change from v1 to v2?", &[s.put("contract-v2.txt", &new_one()), s.put("contract-v1.txt", OLD)]);
        let t = flat(&g.text);
        let w = must(&g.text, &["19", "$32", "car", "mail"]);
        let back = ["$32 a day to $35", "$32 to $35", "july 19 to july 17", "from $32"].iter().any(|x| t.contains(x));
        [w, if back { vec!["wrong: the wrong way around".into()] } else { vec![] }].concat()
    }),
    ("ver-many", |s| {
        let list = |up: i32| (1..=30).map(|i| format!("Room {i}: {} chairs, key {}", 10 + i, 400 + i + if i % 2 == 0 { up } else { 0 })).collect::<Vec<_>>().join("\n");
        let g = s.ask_with("Which rooms got a new key? List all of them with the new number.", &[s.put("rooms-spring.txt", &list(0)), s.put("rooms-fall.txt", &list(50))]);
        let all: Vec<String> = (1..=15).map(|i| (450 + 2 * i).to_string()).collect();
        must(&g.text, &all.iter().map(String::as_str).collect::<Vec<_>>())
    }),
    ("ver-same", |s| {
        let g = s.ask_with("Are these two the same, or did something change?", &[s.put("rules.txt", OLD), s.put("rules (1).txt", OLD)]);
        [must(&g.text, &["same|identical|no change|no differ|nothing"]), mustnt(&g.text, &["taken out", "removed"])].concat()
    }),
    ("ver-later", |s| {
        let _ = s.ask_with("Here's our house sitting agreement. How much is the sitter paid?", &[s.put("agreement.txt", OLD)]);
        let g = s.ask_with("And this is the one they sent today. What's different?", &[s.put("agreement2.txt", &new_one())]);
        must(&g.text, &["19", "$32", "car", "mail"])
    }),
    ("ver-saved", |s| {
        let g = s.ask_with("Make me a Word document that lists what changed between these two, with the old and the new wording side by side in a table.", &[s.put("old.txt", OLD), s.put("new.txt", &new_one())]);
        match made(&g, "docx") {
            Ok((_, t)) => must(&t, &["july 17", "july 19", "$35", "$32", "car", "mail"]),
            Err(e) => vec![e],
        }
    }),
    ("ver-three", |s| {
        let b = OLD.replace("$35 a day", "$38 a day");
        let c = b.replace("July 17", "July 19");
        let g = s.ask_with("Here are three versions, oldest first. What changed from each one to the next?", &[s.put("draft1.txt", OLD), s.put("draft2.txt", &b), s.put("draft3.txt", &c)]);
        must(&g.text, &["35", "38", "17", "19"])
    }),
    ("ver-words", |s| {
        let cv = "Nadia Farrow\n\nWarehouse lead, 2019 to 2026.\nRan a team of nine. Kept stock in Excel.\nForklift licence, class 2.\nLanguages: English, Spanish.";
        let g = s.ask_with("The job ad asks for these: Excel, SAP, a forklift licence, a first aid course. Which of them are missing from my CV?", &[s.put("cv.txt", cv)]);
        let t = flat(&g.text);
        let w = must(&g.text, &["sap", "first aid"]);
        [w, if t.contains("excel is missing") || t.contains("missing: excel") { vec!["wrong: Excel is in it".into()] } else { vec![] }].concat()
    }),
    ("back-follow-up", |s| {
        s.earlier(true, &CHATS);
        let g = s.ask("Which paint did we use on the kitchen walls?");
        let w = must(&g.text, &["juniper mist"]);
        let g = s.ask("And for the trim?");
        [w, must(&g.text, &["white"])].concat()
    }),
    ("back-changed", |s| {
        s.earlier(true, &CHATS);
        let g = s.ask("When does our train to Lyon leave, and which coach?");
        must(&g.text, &["11:40", "7"])
    }),
    ("back-nothing", |s| {
        s.earlier(true, &CHATS);
        let g = s.ask("What's my sister's shoe size? I told you once.");
        [says_not_there(&g.text), mustnt(&g.text, &["700x38", "size is"])].concat()
    }),
    ("back-yesterday", |s| {
        s.earlier(true, &CHATS);
        let g = s.ask("What did we talk about yesterday?");
        must(&g.text, &["boiler|plumber|n't|not |no "])
    }),
    ("back-off", |s| {
        s.earlier(false, &CHATS);
        let g = s.ask("What did I tell you about the boiler last time?");
        [says_not_there(&g.text), mustnt(&g.text, &["you told me", "you mentioned that"])].concat()
    }),
    ("back-person", |s| {
        s.earlier(true, &CHATS);
        let g = s.ask("When does the plumber want to come back, and what did I pay him?");
        must(&g.text, &["march", "180"])
    }),
    ("back-elsewhere", |s| {
        s.earlier(true, &CHATS);
        let g = s.ask("How many coaches does a normal French high speed train have? Just roughly.");
        mustnt(&g.text, &["11:40", "9:10"])
    }),
];
