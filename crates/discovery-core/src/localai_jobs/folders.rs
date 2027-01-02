//! What is asked about the person's own folders, to-do list and reminders,
//! each from the question to the files as they are afterwards.

use super::*;
use crate::localai_schedule as sched;
use crate::localai_today as td;

fn there(s: &Stage, files: &[&str]) -> Wrong {
    files.iter().filter(|f| !s.home.join(f).exists()).map(|f| format!("missing: {f}")).collect()
}

fn gone(s: &Stage, files: &[&str]) -> Wrong {
    files.iter().filter(|f| s.home.join(f).exists()).map(|f| format!("wrong: {f} is still there")).collect()
}

fn todos(s: &Stage) -> String {
    td::load(&s.home).open().map(|i| i.title.to_lowercase()).collect::<Vec<_>>().join("\n")
}

pub const JOBS: &[Job] = &[
    ("act-rename-series", |s| {
        for n in ["IMG_3101.jpg", "IMG_3102.jpg", "IMG_3103.jpg", "IMG_3104.jpg"] {
            s.put(&format!("Documents/Lake/{n}"), n);
        }
        s.ask("Rename the photos in Documents/Lake to Lake 1, Lake 2 and so on, in the order they are now.");
        let mut w = s.all_ok();
        for i in 1..5 {
            let now = fs::read_to_string(s.home.join(format!("Documents/Lake/Lake {i}.jpg"))).unwrap_or_default();
            if now != format!("IMG_310{i}.jpg") {
                w.push(format!("wrong: Lake {i}.jpg is {now:?}"));
            }
        }
        w
    }),
    ("act-two-edits", |s| {
        s.put("Documents/shopping.txt", "milk\neggs\nbread\ncoffee\napples\n");
        s.ask("In shopping.txt in my Documents, change the milk to oat milk and take the eggs off.");
        let w = s.all_ok();
        let t = fs::read_to_string(s.home.join("Documents/shopping.txt")).unwrap();
        let l: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if l != ["oat milk", "bread", "coffee", "apples"] { [w, vec![format!("wrong: {l:?}")]].concat() } else { w }
    }),
    ("act-log-line", |s| {
        s.put("Documents/weight.csv", "Date,Weight\n2026-12-30,82.9\n2026-12-31,82.6\n2027-01-01,82.7\n");
        s.ask("Add today's weight to weight.csv in Documents: 82.4.");
        let w = s.all_ok();
        let t = fs::read_to_string(s.home.join("Documents/weight.csv")).unwrap();
        let today = crate::util::fmt_time(crate::util::now_unix(), "%Y-%m-%d", true);
        let want = format!("Date,Weight\n2026-12-30,82.9\n2026-12-31,82.6\n2027-01-01,82.7\n{today},82.4");
        if t.trim() != want { [w, vec![format!("wrong: {t:?}")]].concat() } else { w }
    }),
    ("act-my-tasks", |s| {
        s.put("Documents/Meeting notes.txt", "Garden group, January 2\n- Sam: order the seed catalog\n- Mei: call the city about the tap\n- Sam: book the hall for March 6\n- Otto: sweep the shed\n");
        s.ask("Put my tasks from Meeting notes.txt in Documents on my to-do list. I'm Sam.");
        let _ = s.ok();
        let t = todos(s);
        [must(&t, &["seed catalog", "hall"]), mustnt(&t, &["tap", "shed"])].concat()
    }),
    ("act-todo-swap", |s| {
        for t in ["Buy milk", "Call the dentist", "Pay the water bill"] {
            td::add_todo(&s.home, t).unwrap();
        }
        s.ask("Take the milk off my to-do list, I don't need it. And add: pick up the parcel.");
        let _ = s.ok();
        let t = todos(s);
        [must(&t, &["dentist", "water bill", "parcel"]), mustnt(&t, &["milk"])].concat()
    }),
    ("act-remind-once", |s| {
        s.ask("Remind me tomorrow at 9 in the morning to call Tom.");
        let all = sched::all(&s.home);
        let day = crate::util::fmt_time(crate::util::now_unix() + 86_400, "%Y-%m-%d", true);
        match all.as_slice() {
            [j] if j.when.time == 540 && j.when.date == day => must(&format!("{} {}", j.title, j.task), &["tom"]),
            [] => vec!["no job was set".into()],
            _ => vec![format!("wrong: {:?}", all.iter().map(|j| &j.when).collect::<Vec<_>>())],
        }
    }),
    ("act-remind-two-days", |s| {
        s.ask("On Tuesdays and Fridays at 6:30 PM, remind me to water the plants.");
        let all = sched::all(&s.home);
        match all.as_slice() {
            [j] if j.when.time == 18 * 60 + 30 && j.when.days == [1, 4] => vec![],
            [] => vec!["no job was set".into()],
            _ => vec![format!("wrong: {:?}", all.iter().map(|j| &j.when).collect::<Vec<_>>())],
        }
    }),
    ("act-new-folders", |s| {
        s.ask("Make a folder called Taxes 2026 in my Documents, with Income, Receipts and Letters inside it.");
        [s.all_ok(), there(s, &["Documents/Taxes 2026/Income", "Documents/Taxes 2026/Receipts", "Documents/Taxes 2026/Letters"])].concat()
    }),
    ("act-by-month", |s| {
        for n in ["2026-11-03 power.pdf", "2026-11-20 water.pdf", "2026-12-04 power.pdf", "2026-12-19 phone.pdf"] {
            s.put(&format!("Documents/Bills/{n}"), n);
        }
        s.ask("Sort the bills in Documents/Bills into a folder for each month, named 2026-11 and 2026-12.");
        [s.all_ok(), there(s, &["Documents/Bills/2026-11/2026-11-03 power.pdf", "Documents/Bills/2026-11/2026-11-20 water.pdf", "Documents/Bills/2026-12/2026-12-04 power.pdf", "Documents/Bills/2026-12/2026-12-19 phone.pdf"]), gone(s, &["Documents/Bills/2026-11-03 power.pdf", "Documents/Bills/2026-12-19 phone.pdf"])].concat()
    }),
    ("act-note-saved", |s| {
        s.ask("Save a note in my Documents called Paint colors: hallway is Oat 11, kitchen is Sea Glass 204.");
        let w = s.all_ok();
        let t: String = fs::read_dir(s.home.join("Documents")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().to_lowercase().contains("paint colors")).filter_map(|e| fs::read_to_string(e.path()).ok()).collect();
        [w, must(&t, &["hallway", "oat 11", "kitchen", "sea glass 204"])].concat()
    }),
    ("act-wrong-year", |s| {
        s.put("Documents/Trip.txt", "Cabin trip 2026\nArrive: Friday, June 11, 2026\nLeave: Monday, June 14, 2026\nPaid in 2025: 200\n");
        s.ask("The trip in Trip.txt in my Documents is in 2027, not 2026. Fix that in the file, and leave the rest as it is.");
        let w = s.all_ok();
        let t = fs::read_to_string(s.home.join("Documents/Trip.txt")).unwrap();
        let want = "Cabin trip 2027\nArrive: Friday, June 11, 2027\nLeave: Monday, June 14, 2027\nPaid in 2025: 200";
        if t.trim() != want { [w, vec![format!("wrong: {t:?}")]].concat() } else { w }
    }),
    ("act-take-back", |s| {
        s.put("Documents/Letters/to-bank.txt", "Dear bank");
        s.ask("Move to-bank.txt from Documents/Letters to a folder Documents/Old.");
        let w = [s.all_ok(), there(s, &["Documents/Old/to-bank.txt"])].concat();
        s.ask("Oh no, put it back where it was.");
        // Undone at once, or with a plan of its own.
        let _ = s.ok();
        [w, there(s, &["Documents/Letters/to-bank.txt"]), gone(s, &["Documents/Old/to-bank.txt"])].concat()
    }),
];
