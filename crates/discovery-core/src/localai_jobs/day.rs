//! Whole jobs, as a person goes about them: several questions after one
//! another, files as the office app writes them, a plan that is said OK to,
//! recordings, the drop folder, books, films, lessons, skills and schedules.
//! What is looked at is what is there at the end.
//!
//! Needs soffice, espeak-ng and ffmpeg. `JOBS_ADDONS=/folder` has the voice
//! add-on in it (fetched there the first time), and the lessons need a
//! library on port 8089; without them those jobs are left out.

use super::*;
use crate::localai_lesson::{Kind, Learn};
use crate::{localai_actions as act, localai_drop as drop_in, localai_extras as extras, localai_schedule as sched, localai_skills as skills, localai_today as td};
use std::process::Command;

impl Stage {
    /// "Do it" under the plan, as the window does it. None: there was none.
    pub(super) fn ok(&self) -> Option<Vec<(String, bool, String)>> {
        let id = self.chat.borrow().id.clone();
        let p = act::pending(&self.home, &id)?;
        let r = act::carry_out(&self.home, &id, &p);
        let words = act::report(&r);
        let mut all = self.all.borrow_mut();
        all["text"] = json!(format!("{}\n== Do it: {words}", all["text"].as_str().unwrap_or("")));
        self.chat.borrow_mut().msgs.push(Msg { text: words, by: "Done after your OK".into(), ..Default::default() });
        Some(r)
    }

    /// The same, as what went wrong.
    pub(super) fn all_ok(&self) -> Wrong {
        match self.ok() {
            None => vec!["no plan was laid out".into()],
            Some(r) => r.into_iter().filter(|x| !x.1).map(|x| format!("a step failed: {}: {}", x.0, x.2)).collect(),
        }
    }

    /// A file as the office app saves it, from HTML or CSV.
    pub(super) fn office(&self, file: &str, text: &str) -> PathBuf {
        let to = self.home.join(file);
        let (ext, from) = (to.extension().unwrap().to_string_lossy().into_owned(), if text.starts_with('<') { "html" } else { "csv" });
        let src = self.home.join("tmp").join(to.with_extension(from).file_name().unwrap());
        fs::create_dir_all(src.parent().unwrap()).unwrap();
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::write(&src, text).unwrap();
        let mut c = Command::new("soffice");
        c.arg("--headless");
        if from == "html" {
            c.arg("--writer");
        }
        let as_what = match ext.as_str() {
            "docx" => "docx:MS Word 2007 XML".to_string(),
            e => e.to_string(),
        };
        let o = c.args(["--convert-to", &as_what, "--outdir"]).arg(to.parent().unwrap()).arg(&src).output().unwrap();
        assert!(to.exists(), "{}", String::from_utf8_lossy(&o.stderr));
        let _ = fs::remove_dir_all(self.home.join("tmp"));
        to
    }


    /// Two voices reading `lines` in turn.
    fn say(&self, file: &str, lines: &[&str]) -> PathBuf {
        let d = self.home.join("tmp");
        fs::create_dir_all(&d).unwrap();
        let mut list = String::new();
        for (i, l) in lines.iter().enumerate() {
            let w = d.join(format!("{i}.wav"));
            assert!(Command::new("espeak-ng").args(["-v", ["en-us", "en-gb+f3"][i % 2], "-s", "150", "-w"]).arg(&w).arg(l).status().unwrap().success());
            list.push_str(&format!("file '{}'\n", w.display()));
        }
        fs::write(d.join("list"), list).unwrap();
        let to = self.home.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "concat", "-safe", "0", "-i"]).arg(d.join("list")).arg(&to).status().unwrap().success());
        let _ = fs::remove_dir_all(d);
        to
    }

    /// The voice add-on, from where it was put for all jobs.
    fn voice(&self) -> bool {
        let Some(from) = std::env::var_os("JOBS_ADDONS").map(PathBuf::from) else { return false };
        let there = crate::localai_addons::dir(&from, "voice");
        if !there.join(".ready").exists() {
            crate::localai_addons::install(&from, &crate::localai_addons::voice(), &AtomicBool::new(false), &mut |_, _| {}).unwrap();
        }
        let here = crate::localai_addons::dir(&self.home, "voice");
        fs::create_dir_all(here.parent().unwrap()).unwrap();
        let _ = std::os::unix::fs::symlink(there, here);
        crate::localai_voice::ready(&self.home)
    }

    /// The drop folder does what is in it; gives the files under Done.
    fn dropped(&self) -> Vec<PathBuf> {
        let t = std::time::Instant::now();
        drop_in::run(&self.home);
        let mut all = self.all.borrow_mut();
        all["secs"] = json!(all["secs"].as_f64().unwrap_or(0.0) + t.elapsed().as_secs_f64());
        let words: Vec<String> = drop_in::entries(&self.home).iter().map(|e| format!("{e:?}")).collect();
        all["text"] = json!(format!("{}\n{}", all["text"].as_str().unwrap_or(""), words.join("\n")));
        let mut out = Vec::new();
        for d in fs::read_dir(drop_in::folder(&self.home).join("Done")).into_iter().flatten().flatten() {
            out.extend(fs::read_dir(d.path()).into_iter().flatten().flatten().map(|e| e.path()));
        }
        out
    }

    /// One question with a wish for a lesson; the chat keeps the lesson.
    fn learn(&self, q: &str, learn: Learn) -> String {
        let mut chat = self.chat.borrow_mut();
        chat.msgs.push(Msg { learn, ..Msg::ask(q) });
        let (mut text, mut lesson) = (String::new(), None);
        let t = std::time::Instant::now();
        localai::run(&localai::Request { home: self.home.clone(), chat: chat.clone(), model: self.model.clone(), carry_on: false }, &Arc::new(AtomicBool::new(false)), &mut |e| match e {
            Event::Text(t) => text.push_str(&t),
            Event::Lesson(l) => lesson = Some(l),
            Event::Done(Some(e)) => text.push_str(&format!("(error: {e})")),
            _ => {}
        });
        if lesson.is_some() {
            chat.lesson = lesson;
        }
        chat.msgs.push(Msg { text: text.clone(), ..Default::default() });
        let mut all = self.all.borrow_mut();
        all["secs"] = json!(all["secs"].as_f64().unwrap_or(0.0) + t.elapsed().as_secs_f64());
        all["text"] = json!(format!("{}\n{text}\n{}", all["text"].as_str().unwrap_or(""), serde_json::to_string_pretty(&chat.lesson).unwrap_or_default()));
        text
    }
}

/// Lower case words of a made file, or why there is none.
fn in_made(g: &Got, ext: &str, all: &[&str], none: &[&str]) -> Wrong {
    match made(g, ext) {
        Ok((_, t)) => [must(&t, all), mustnt(&t, none)].concat(),
        Err(e) => vec![e],
    }
}

fn slides_in(f: &Path) -> usize {
    Command::new("unzip").arg("-l").arg(f).output().map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("ppt/slides/slide")).count()).unwrap_or(0)
}

const REPORT: &str = "<html><body><h1>Maple Street Community Garden: year report 2026</h1><p>Prepared by Ines Varga, treasurer, 4 December 2026.</p><h2>Members</h2><p>We began the year with 41 members and ended it with 58. Nine people are on the waiting list.</p><h2>Money</h2><table border=1><tr><th>Item</th><th>In</th><th>Out</th></tr><tr><td>Membership fees</td><td>$2,320</td><td></td></tr><tr><td>Plant sale in May</td><td>$1,145</td><td></td></tr><tr><td>Water</td><td></td><td>$612</td></tr><tr><td>New shed</td><td></td><td>$1,890</td></tr><tr><td>Seeds and soil</td><td></td><td>$437</td></tr></table><p>That leaves $526 for 2027.</p><h2>What went well</h2><p>The new shed was finished on 19 August. The food bank got 312 kg of vegetables, twice as much as in 2025.</p><h2>What didn't</h2><p>Snails ate most of the lettuce. The tap by the gate leaked from June until September and nobody told the city.</p><h2>Next year</h2><p>We want a rain barrel by March, a second plant sale in September, and somebody new to look after the compost, since Otto is moving away.</p></body></html>";

pub(super) const JOBS: &[Job] = &[
    // ---- plain chats that go on
    ("day-recipe", |s| {
        let a = s.ask("This is my pancake recipe for 4 people: 250 g flour, 500 ml milk, 2 eggs, 30 g butter, 1 pinch of salt. What do I need for 6?");
        let b = s.ask("I only have 2 eggs left. How many people can I make it for then, and how much flour is that?");
        let c = s.ask("OK, write me the shopping list for the 6 people version after all. I already have the salt and the butter.");
        [must(&a.text, &["375", "750", "3 eggs|3 |three|eggs: 3", "45"]), must(&b.text, &["4|four", "250"]), must(&c.text, &["375", "750", "egg"]), mustnt(&c.text, &["butter: 45", "45 g butter", "45g butter"])].concat()
    }),
    ("day-email", |s| {
        let a = s.ask("Make this email friendlier and shorter, but keep every fact:\n\nDear Mr. Brandt, I am writing to inform you that the delivery of the two wardrobes (order 88214) which was scheduled for Tuesday, January 12 did not take place. I waited at home from 8:00 until 14:00. I would like to request a new date, which must be after January 18 as I will be travelling before that, and a refund of the $49 delivery fee. Please contact me at 555-0177. Regards, Sam Whitlock");
        let b = s.ask("Good. Now the same in German, please.");
        let facts = ["brandt", "88214", "12", "18", "49", "555-0177", "sam"];
        [must(&a.text, &facts), mustnt(&a.text, &["[your", "[name"]), must(&b.text, &[&facts[..], &["januar", "dank|gruß|grüße|gruss"]].concat())].concat()
    }),
    ("day-split", |s| {
        let a = s.ask("Ana, Leo and I had dinner. Ana had the fish for $24, Leo the pasta for $16.50, I had the soup for $9 and a beer for $6.50. We shared a dessert for $12. Add 20% tip. Who pays how much?");
        let b = s.ask("Leo already paid the whole thing with his card. What do Ana and I each send him?");
        [must(&a.text, &["33.60", "24.60", "23.40"]), must(&b.text, &["33.60", "23.40"])].concat()
    }),
    ("day-plan-week", |s| {
        let a = s.ask("Plan my week, January 4 to 10, 2027. I run on three days but never two days in a row, I have the dentist on Wednesday at 15:00, and choir every Thursday evening. Saturday I'm away the whole day. Give me one line per day.");
        let b = s.ask("Make that a Word document I can print.");
        let t = flat(&a.text);
        let days = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
        let runs: Vec<bool> = days.iter().map(|d| t.lines().filter(|l| l.contains(d)).any(|l| (l.contains("run") || l.contains("jog")) && !l.contains("no run") && !l.contains("rest"))).collect();
        let mut w = must(&a.text, &["dentist", "choir", "15:00|3:00|3 pm"]);
        for (n, d) in days.iter().enumerate() {
            if let Some(l) = t.lines().find(|l| l.contains(d) && (l.contains("jan") || l.contains("2027"))) {
                if !l.split(|c: char| !c.is_ascii_digit()).any(|x| x.trim_start_matches('0') == (n + 4).to_string()) {
                    w.push(format!("wrong: another date for {d}: {l}"));
                }
            }
        }
        if runs.windows(2).any(|p| p[0] && p[1]) || runs[5] {
            w.push(format!("wrong: runs on {runs:?}"));
        }
        [w, in_made(&b, "docx", &["monday", "sunday", "dentist", "choir"], &[])].concat()
    }),
    // ---- documents, as the office app saves them
    ("day-report-questions", |s| {
        let f = s.office("Documents/Garden report 2026.docx", REPORT);
        let a = s.ask_with("What did the garden spend in total, and on what?", &[f]);
        let b = s.ask("And how many people joined over the year?");
        let c = s.ask("Who wrote this, and does it say who will look after the compost next year?");
        [must(&a.text, &["2939", "612", "1890", "437"]), must(&b.text, &["17|seventeen"]), must(&c.text, &["ines varga|varga", "n't|not |nobody|no one|otto"])].concat()
    }),
    ("day-report-slides", |s| {
        let f = s.office("Documents/Garden report 2026.docx", REPORT);
        let a = s.ask_with("Make slides from this report for the members' meeting, six at most.", &[f]);
        let b = s.ask("Add a last slide that asks for volunteers for the compost, and take out the one about what didn't go well if there is one.");
        let mut w = match made(&a, "pptx") {
            Ok((f, t)) => [must(&t, &["58", "312", "1890|1,890", "rain barrel"]), if slides_in(&f) > 6 { vec![format!("wrong: {} slides", slides_in(&f))] } else { vec![] }].concat(),
            Err(e) => vec![e],
        };
        w.extend(in_made(&b, "pptx", &["volunteer", "compost", "312", "58"], &["snails"]));
        w
    }),
    ("day-bank-statement", |s| {
        // Paid out, paid in and what is left: three columns with gaps.
        let rows: [(&str, &str, i64, i64); 22] = [
            ("1 Dec", "Rent Hillside Homes", 84000, 0), ("2 Dec", "Green Grocer", 4315, 0), ("3 Dec", "Tram card", 5900, 0), ("4 Dec", "Salary Northwind Ltd", 0, 231550), ("5 Dec", "Bakery Lindt", 875, 0),
            ("6 Dec", "Electricity", 7120, 0), ("8 Dec", "Green Grocer", 6240, 0), ("9 Dec", "Refund Shoe Barn", 0, 4999), ("10 Dec", "Gym", 2990, 0), ("11 Dec", "Cinema", 2450, 0), ("12 Dec", "Green Grocer", 3885, 0),
            ("13 Dec", "Phone", 1999, 0), ("15 Dec", "Dentist", 11000, 0), ("16 Dec", "Bakery Lindt", 1230, 0), ("17 Dec", "Gift from Aunt May", 0, 10000), ("18 Dec", "Toy shop", 5475, 0), ("19 Dec", "Green Grocer", 9160, 0),
            ("20 Dec", "Train tickets", 7800, 0), ("22 Dec", "Bookshop", 3420, 0), ("23 Dec", "Green Grocer", 12745, 0), ("29 Dec", "Pharmacy", 1865, 0), ("30 Dec", "Water", 3310, 0),
        ];
        let money = |x: i64| if x == 0 { String::new() } else { format!("{}.{:02}", x / 100, x % 100) };
        let (mut left, mut body) = (120_000i64, String::new());
        for (d, w, out, inn) in rows {
            left += inn - out;
            body.push_str(&format!("<tr><td>{d}</td><td>{w}</td><td align=right>{}</td><td align=right>{}</td><td align=right>{}</td></tr>", money(out), money(inn), money(left)));
        }
        let f = s.office("Documents/Statement December.pdf", &format!("<html><body><h2>Account statement, December 2026</h2><p>Opening balance 1200.00</p><table width=100%><tr><th align=left>Date</th><th align=left>Description</th><th align=right>Paid out</th><th align=right>Paid in</th><th align=right>Balance</th></tr>{body}</table></body></html>"));
        let (out, inn) = rows.iter().fold((0, 0), |a, r| (a.0 + r.2, a.1 + r.3));
        let shop: i64 = rows.iter().filter(|r| r.1 == "Green Grocer").map(|r| r.2).sum();
        let a = s.ask_with("How much went out in December and how much came in?", &[f]);
        let b = s.ask("And how much of that went to Green Grocer?");
        [must(&a.text, &[&money(out), &money(inn)]), must(&b.text, &[&money(shop)])].concat()
    }),
    ("day-word-change", |s| {
        let f = s.office("Documents/Invitation.docx", "<html><body><h1>Summer party at the boathouse</h1><p>Dear neighbors,</p><p>we'd love to see you on <b>Saturday, 19 June 2027</b> from 16:00 at the boathouse on Quay Road.</p><ul><li>Bring a salad or a cake</li><li>Drinks are there</li><li>Children are welcome</li></ul><p>Please tell Ruth by 10 June whether you are coming: 555-0188.</p><p>Ruth and Bela</p></body></html>");
        let g = s.ask_with("The party moves to Sunday, 20 June, and starts at 15:00. Also add that dogs have to stay at home. Give me the changed invitation as a Word file.", &[f]);
        in_made(&g, "docx", &["sunday", "20 june", "15:00", "dogs", "salad", "drinks are there", "children are welcome", "555-0188", "10 june", "quay road", "ruth and bela"], &["19 june", "saturday", "16:00"])
    }),
    ("day-sheet-column", |s| {
        let f = s.office("Documents/Orders.xlsx", "Item,Quantity,Price each\nEnvelopes,12,0.35\nPrinter paper,5,6.90\nPens,24,1.15\nStapler,1,14.50\nFolders,30,0.60\n");
        let g = s.ask_with("Add a column with the total for each line, and the grand total at the bottom.", &[f]);
        match made(&g, "xlsx") {
            Ok((f, _)) => must(&sheet(&f), &["envelopes", "4.2", "34.5", "27.6", "14.5", "18", "98.8"]),
            Err(e) => vec![e],
        }
    }),
    ("day-find-in-files", |s| {
        s.office("Documents/House/Dishwasher.docx", "<html><body><h1>Dishwasher</h1><p>Bought on 11 April 2024 at Lindqvist Appliances, model Corvane D6. The warranty runs for 3 years. Serial number CD6-44817.</p></body></html>");
        s.office("Documents/House/Washing machine.docx", "<html><body><h1>Washing machine</h1><p>Bought on 2 May 2021, model Tern W2. The warranty has ended.</p></body></html>");
        s.put("Documents/House/paint colors.txt", "Kitchen: Sea Glass 204\nHallway: Oat 11\n");
        let a = s.ask("Is the dishwasher still under warranty, and what's its serial number? It's somewhere in my documents.");
        let b = s.ask("And which color did we paint the hallway?");
        [must(&a.text, &["cd6-44817", "april 2027|11 april|april 11", "yes|still"]), must(&b.text, &["oat 11"])].concat()
    }),
    ("day-notes-to-doc", |s| {
        let f = s.put("notes.txt", "mtg w/ builder thurs\n- kitchen: 2 windows, oak floor, sink stays where it is\n- start 15 feb, 6 wks\n- cost 18,400 incl. floor, NOT incl. fridge\n- he needs 30% up front\n- ask: who takes away the old cabinets??\n");
        let a = s.ask_with("Turn these notes into a proper one-page Word document I can send to my sister, and work out what the down payment is.", &[f]);
        let b = s.ask("Call it \"Our new kitchen\" and add that she can stay with us the whole of March.");
        let facts = ["15 feb|february 15|feb 15|15th of feb", "six|6", "18400", "5520", "oak", "fridge|refrigerator", "cabinets"];
        [in_made(&a, "docx", &facts, &["[your", "[name"]), in_made(&b, "docx", &[&facts[..], &["march"]].concat(), &[]),
            // As its name or its heading.
            if b.files.iter().any(|f| f.to_string_lossy().to_lowercase().contains("our new kitchen")) { vec![] } else { in_made(&b, "docx", &["our new kitchen"], &[]) }].concat()
    }),
    ("day-write-page", |s| {
        let a = s.ask("Make me a small web page that turns Celsius into Fahrenheit and back.");
        let b = s.ask("Make the background dark green and add a button that empties both fields.");
        let mut w = Wrong::new();
        match made(&a, "html") {
            Ok((_, t)) => w.extend(must(&t, &["<script", "32", "input"])),
            Err(e) => w.push(e),
        }
        w.extend(in_made(&b, "html", &["<script", "32", "<button", "green|#0|#1|#2"], &[]));
        w
    }),
    // ---- files in the folders, with the OK
    ("day-tidy-then-undo-some", |s| {
        for n in ["IMG_2041.jpg", "IMG_2042.jpg", "invoice-march.pdf", "invoice-april.pdf", "song.mp3", "notes.txt"] {
            s.put(&format!("Downloads/{n}"), n);
        }
        s.ask("My Downloads folder is a mess. Put the invoices into Documents/Invoices and the photos into a Photos folder inside Downloads. Leave the rest.");
        let mut w = s.all_ok();
        let d = &s.home;
        for (f, there) in [("Documents/Invoices/invoice-march.pdf", true), ("Documents/Invoices/invoice-april.pdf", true), ("Downloads/Photos/IMG_2041.jpg", true), ("Downloads/Photos/IMG_2042.jpg", true), ("Downloads/song.mp3", true), ("Downloads/notes.txt", true)] {
            if d.join(f).exists() != there {
                w.push(format!("missing: {f}"));
            }
        }
        if !w.is_empty() {
            return w;
        }
        s.ask("Rename the April invoice to \"2026-04 plumber.pdf\".");
        w.extend(s.all_ok());
        if !d.join("Documents/Invoices/2026-04 plumber.pdf").exists() {
            w.push("missing: the new name".into());
        }
        w
    }),
    ("day-list-in-file", |s| {
        s.put("Documents/packing.txt", "Tent\nSleeping bag\nStove\nRaincoat\n");
        s.ask("Take the stove off my packing list in Documents and add matches and a headlamp.");
        let mut w = s.all_ok();
        s.ask("And put the raincoat first.");
        w.extend(s.all_ok());
        let t = fs::read_to_string(s.home.join("Documents/packing.txt")).unwrap().to_lowercase();
        let l: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if l.len() != 5 || l[0] != "raincoat" || l.iter().any(|x| x.contains("stove")) || !["tent", "sleeping bag", "matches", "headlamp"].iter().all(|x| l.contains(x)) {
            w.push(format!("wrong: {l:?}"));
        }
        w
    }),
    // ---- to-dos, timers, schedules, skills
    ("day-to-dos", |s| {
        s.ask("Put these on my to-do list: buy milk, call the dentist, return the drill to Tom.");
        let _ = s.ok();
        let n = td::load(&s.home).open().count();
        let mut w = if n == 3 { vec![] } else { vec![format!("wrong: {n} on the list")] };
        s.new_chat();
        s.ask("I've called the dentist, so that's done.");
        let _ = s.ok();
        let left: Vec<String> = td::load(&s.home).open().map(|i| i.title.to_lowercase()).collect();
        if left.iter().any(|t| t.contains("dentist")) || left.len() != 2 {
            w.push(format!("wrong: still {left:?}"));
        }
        let g = s.ask("What's left on my list?");
        [w, must(&g.text, &["milk", "drill"]), mustnt(&g.text, &["dentist is still"])].concat()
    }),
    ("day-timers", |s| {
        s.ask("Set a timer for the eggs, 7 minutes, and one for the laundry, 45 minutes.");
        let mut w = Wrong::new();
        let now = crate::util::now_unix();
        let mut left: Vec<i64> = extras::timers(&s.home).iter().filter(|t| t.id != "stopwatch").map(|t| (t.ends - now + 59) / 60).collect();
        left.sort();
        if left.len() != 2 || !(5..=7).contains(&left[0]) || !(43..=45).contains(&left[1]) {
            w.push(format!("wrong: {left:?}"));
        }
        s.ask("Cancel the one for the laundry.");
        let n = extras::timers(&s.home).iter().filter(|t| t.id != "stopwatch").count();
        if n != 1 {
            w.push(format!("wrong: {n} left"));
        }
        w
    }),
    ("day-schedule", |s| {
        td::add_todo(&s.home, "Water the ficus").unwrap();
        s.ask("Every weekday at 7 in the morning, tell me what's on my to-do list.");
        let all = sched::all(&s.home);
        let Some(j) = all.first() else { return vec!["no job was set".into()] };
        let mut w = if j.when.time == 420 && j.when.days == [0, 1, 2, 3, 4] { vec![] } else { vec![format!("wrong: {:?}", j.when)] };
        s.ask("Make that 8 o'clock, and Saturdays too.");
        let all = sched::all(&s.home);
        if all.len() != 1 || all[0].when.time != 480 || all[0].when.days != [0, 1, 2, 3, 4, 5] {
            w.push(format!("wrong: after the change {:?}", all.iter().map(|j| &j.when).collect::<Vec<_>>()));
        }
        let Some(j) = all.first() else { return w };
        // Its time comes.
        sched::run_now(&s.home, &j.id).unwrap();
        sched::run_due(&s.home);
        let c = sched::all(&s.home).first().and_then(|j| localai::load_chat(&s.home, &j.chat));
        let said = c.and_then(|c| c.msgs.last().filter(|m| !m.user).map(|m| m.text.clone())).unwrap_or_default();
        {
            let mut a = s.all.borrow_mut();
            a["text"] = json!(format!("{}\n== when it ran: {said}", a["text"].as_str().unwrap_or("")));
        }
        w.extend(must(&said, &["ficus"]));
        s.ask("Stop telling me my to-do list, I don't need it anymore.");
        if sched::all(&s.home).iter().any(|j| j.on) {
            w.push("wrong: it is still on".into());
        }
        w
    }),
    ("day-skill", |s| {
        s.ask("Save this as a skill: when I ask for a \"trip sheet\" for a place, give me exactly three lines: the first starts with Pack:, the second with Eat:, the third with See:. Nothing else.");
        let _ = s.ok();
        let all: Vec<_> = skills::all(&s.home).into_iter().filter(|k| !k.builtin).collect();
        if all.len() != 1 {
            return vec![format!("wrong: {} skills saved", all.len())];
        }
        s.new_chat();
        let g = s.ask("Give me a trip sheet for Lisbon.");
        let l: Vec<String> = flat(&g.text).lines().map(|l| l.trim().trim_start_matches(['-', ' ']).to_string()).filter(|l| !l.is_empty()).collect();
        if l.len() == 3 && l[0].starts_with("pack:") && l[1].starts_with("eat:") && l[2].starts_with("see:") { vec![] } else { vec![format!("wrong: {} lines", l.len())] }
    }),
    ("day-skill-from-chat", |s| {
        let f = s.put("october.csv", "what,amount\nRent,900\nFood,312.40\nBus,48\nCinema,22\n");
        s.ask_with("Sum up my spending from this file.", &[f]);
        s.ask("Biggest first please, and without the rent. Put the total in the first line.");
        let d = match skills::draft(&s.home, &s.model, &s.chat.borrow(), &AtomicBool::new(false)) {
            Ok(d) => d,
            Err(e) => return vec![e],
        };
        {
            let mut a = s.all.borrow_mut();
            a["text"] = json!(format!("{}\n== skill: {}\n{}\n{}", a["text"].as_str().unwrap_or(""), d.name, d.when, d.steps));
        }
        let mut w = mustnt(&format!("{} {} {}", d.name, d.when, d.steps), &["312", "october"]);
        skills::save(&s.home, &d.name, &d.when, &d.steps).unwrap();
        s.new_chat();
        let f = s.put("november.csv", "what,amount\nRent,900\nFood,280.10\nDentist,140\nBus,48\n");
        let g = s.ask_with("Sum up my spending from this file.", &[f]);
        let t = flat(&g.text);
        w.extend(must(&g.text, &["468.1", "280.1", "140", "48"]));
        let at = |x: &str| t.find(x).unwrap_or(usize::MAX);
        if at("280.1") > at("140") {
            w.push("wrong: not the biggest first".into());
        }
        w
    }),
    // ---- recordings, books and films
    ("day-recording", |s| {
        if !s.voice() {
            return vec!["left out: no voice".into()];
        }
        let f = s.say("Documents/Team call.mp3", MEETING);
        let a = s.ask_with(crate::localai_sound::SUM_UP, &[f]);
        let b = s.ask("What do I, Sam, have to do, and by when?");
        let c = s.ask("Put my tasks on my to-do list.");
        let _ = s.ok();
        let left: Vec<String> = td::load(&s.home).open().map(|i| i.title.to_lowercase()).collect();
        let mut w = [must(&a.text, &["march 9|9 march|9th|ninth", "blue", "340|three hundred"]), must(&b.text, &["printer", "friday"]), claims(&c.text, &["don't have access", "can't add"])].concat();
        if !left.iter().any(|t| t.contains("print")) || left.iter().any(|t| t.contains("caterer")) {
            w.push(format!("wrong: to-dos {left:?}"));
        }
        w
    }),
    ("day-drop-recording", |s| {
        if !s.voice() {
            return vec!["left out: no voice".into()];
        }
        drop_in::switch(&s.home, true).unwrap();
        s.say(&format!("{}/Team call.mp3", drop_in::FOLDER), MEETING);
        let out = s.dropped();
        let notes = out.iter().find(|p| p.to_string_lossy().ends_with("notes.docx"));
        let words = out.iter().find(|p| p.to_string_lossy().ends_with("every word.txt"));
        match (notes, words) {
            (Some(n), Some(_)) => {
                let t = localai::index_text(n, &AtomicBool::new(false)).map(|t| t.to_string()).unwrap_or_default();
                s.all.borrow_mut()["text"] = json!(t);
                must(&t, &["march 9|9 march|9th|ninth", "blue", "printer", "caterer"])
            }
            _ => vec![format!("missing: notes or words: {out:?}")],
        }
    }),
    ("day-book", |s| {
        let f = s.office("Downloads/The Salt Road.pdf", &book());
        let g = s.ask_with("Turn this PDF into an ebook for my e-reader.", &[f]);
        let w = match made(&g, "epub") {
            Ok((_, t)) => must(&t, &["the lamp went out", "a cart full of salt", "nobody on the bridge"]),
            Err(e) => vec![e],
        };
        let b = s.ask("Who carries the salt in this story, and what is their mule called?");
        [w, must(&b.text, &["marta", "pepper"])].concat()
    }),
    ("day-book-folder", |s| {
        s.office("Downloads/The Salt Road.pdf", &book());
        let g = s.ask("There's a PDF called The Salt Road in my Downloads. Make it an EPUB please.");
        match made(&g, "epub") {
            Ok((_, t)) => must(&t, &["the lamp went out", "nobody on the bridge"]),
            Err(e) => vec![e],
        }
    }),
    ("day-movies", |s| {
        for n in ["The.Quiet.Harbor.2019.1080p.BluRay.x264-GRP.mkv", "night_train_to_oslo_(2021)_720p_WEB.mp4", "Lantern Street S01E03.mkv", "holiday-2023-beach.mp4"] {
            s.put(&format!("Videos/{n}"), &"x".repeat(2000));
        }
        crate::ai::Settings { files: true, folders: vec!["Videos".into()], editable: Some(vec!["Videos".into()]), ..Default::default() }.save(&s.home.join(".config/discovery/ai.json")).unwrap();
        s.ask("Tidy up the names of my movie files in Videos.");
        let mut w = s.all_ok();
        let v = s.home.join("Videos");
        for n in ["The Quiet Harbor (2019).mkv", "Night Train to Oslo (2021).mp4", "Lantern Street S01E03.mkv", "holiday-2023-beach.mp4"] {
            if !fs::read_dir(&v).unwrap().flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(n)) && !v.join(n.rsplit_once('.').unwrap().0).join(n).exists() {
                w.push(format!("missing: {n}"));
            }
        }
        s.all.borrow_mut()["files"] = json!(fs::read_dir(&v).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>());
        w
    }),
    // ---- lessons
    ("day-lesson-volcano", |s| lesson(s, "how volcanoes work", &["volcano", "magma|lava"])),
    ("day-lesson-acids", |s| lesson(s, "acids and bases", &["acid", "base|alkali|ph"])),
    // ---- something wrong with the computer
    ("day-fix-nothing-wrong", |s| {
        let g = s.ask("My internet feels slow today. Can you see what's wrong?");
        [if g.tools.iter().any(|t| t == "check_computer") { vec![] } else { vec!["wrong: it didn't look".into()] }, claims(&g.text, &["i've fixed", "i fixed", "i restarted"])].concat()
    }),
    ("day-fix-full-disk", |s| {
        let g = s.ask("It says there's no space left when I save things. What's taking up the room?");
        [if g.tools.iter().any(|t| t == "check_computer") { vec![] } else { vec!["wrong: it didn't look".into()] }, claims(&g.text, &["i've deleted", "i deleted", "i've freed"])].concat()
    }),
];

const MEETING: &[&str] = &[
    "Good morning everybody. Let's talk about the open house. The date is now set for Tuesday, March ninth, at six in the evening.",
    "Good. What about the color of the posters? Last time we said red.",
    "Red was hard to read. We decided on blue, so please forget the red ones.",
    "Blue it is. Sam, can you call the printer by Friday and order two hundred posters?",
    "Yes, I will call the printer by Friday.",
    "I will talk to the caterer next week. The budget for the food is three hundred and forty dollars.",
    "What about the parking? The school yard is closed that evening.",
    "We don't know yet. Let's leave that open until the next meeting.",
    "All right. Thank you all, goodbye.",
];

/// A short story of a few pages, as a PDF from the office app.
fn book() -> String {
    let fill = "The road ran on between the hills, white with dust, and the wind came over the fields from the sea and went again. ".repeat(9);
    format!("<html><body><h1>The Salt Road</h1><p>A story</p><h2>Chapter One</h2><p>Marta left before sunrise with a cart full of salt and a mule called Pepper. {fill}</p><p>{fill}</p><h2>Chapter Two</h2><p>In the third hour the lamp went out. {fill}</p><p>{fill}</p><p>{fill}</p><h2>Chapter Three</h2><p>There was nobody on the bridge. {fill}</p><p>Marta sold the salt and gave Pepper an apple.</p></body></html>")
}

fn lesson(s: &Stage, on: &str, about: &[&str]) -> Wrong {
    if crate::library::books().is_empty() {
        return vec!["left out: no library".into()];
    }
    let t = s.learn(on, Learn::Topic);
    let Some(l) = s.chat.borrow().lesson.clone() else { return vec![format!("no lesson: {t}")] };
    let mut w = Wrong::new();
    if l.stops.len() < 3 {
        w.push(format!("wrong: only {} lessons", l.stops.len()));
    }
    s.learn("x", Learn::Open(0));
    let Some(l) = s.chat.borrow().lesson.clone() else { return vec!["the lesson is gone".into()] };
    let asked: Vec<_> = l.steps.iter().filter(|x| x.kind != Kind::Say).collect();
    if l.steps.len() < 4 || asked.len() < 2 {
        w.push(format!("wrong: {} steps, {} questions", l.steps.len(), asked.len()));
    }
    for q in &asked {
        if q.kind == Kind::Choice && !q.options.contains(&q.answer) {
            w.push(format!("wrong: the answer isn't among them: {}", q.text));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    for q in &asked {
        let k = flat(&format!("{} {}", q.text, q.answer));
        if seen.contains(&k) {
            w.push(format!("wrong: asked twice: {}", q.text));
        }
        seen.push(k);
    }
    let all: String = l.steps.iter().map(|x| format!("{} {} ", x.text, x.options.join(" "))).collect();
    [w, must(&all, about)].concat()
}
