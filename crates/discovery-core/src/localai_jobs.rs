//! Everyday jobs for Local AI with real models, each with a result that can
//! be checked: long documents, the web, files, pictures, projects, memory,
//! jobs of several steps, long chats, and asks it should turn down or ask
//! about. What counts is what is there afterwards and whether the answer is
//! true, not how it is put.
//!
//! Not part of the ordinary tests, since they need a model and hours. To run:
//!
//! echo "127.0.0.1 kettlepost.test homelab-reviews.test ferry.test cyclemag.test" >> /etc/hosts
//! JOBS_MODEL=qwen3.5:4b JOBS_TIMES=3 JOBS_OUT=/tmp/jobs.jsonl JOBS_LABEL=before \
//! no_proxy=.test,127.0.0.1 cargo test -p discovery-core everyday_jobs -- --ignored --nocapture
//!
//! JOBS_ONLY=lease,invoices picks jobs by their names, JOBS_EFFORT is 0
//! (quick, the default here) or 1 (thinks first, as in a new chat). Runs that are in
//! JOBS_OUT already are left out, so a stopped round carries on.
//! tests/local-ai-jobs/count.py adds up JOBS_OUT. Jobs of several steps,
//! with office files, recordings, lessons and the like, are in day.rs, and
//! two versions of a document and earlier chats in versions.rs, a week of
//! small things in week.rs, more of them in home.rs, and in desk.rs
//! opening things, settings and Undo.

mod answers;
mod day;
mod guide;
mod versions;
mod home;
mod week;
mod desk;

use crate::localai::{self, Chat, Event, Msg};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

const PORT: u16 = 8124;

thread_local! { static CALLS: RefCell<Vec<Value>> = const { RefCell::new(Vec::new()) }; }

/// Every tool call of the answer, for the count (called from localai::run_tool).
pub fn trace(name: &str, args: &Value, result: &Value) {
    let short = |v: &Value| crate::library::clip(&v.to_string(), 700).0;
    CALLS.with(|c| c.borrow_mut().push(json!({ "tool": name, "args": short(args), "error": result["error"], "result": short(result) })));
}

// ------------------------------------------------------------------ the web

/// (host and path, title, text). The stale one comes up first on purpose.
fn pages() -> Vec<(&'static str, &'static str, String)> {
    let link = |h: &str, t: &str| format!("<a href=\"http://{h}\">{t}</a>");
    vec![
        ("kettlepost.test/2023/corvane-k2-kettle", "Corvane K2 kettle: price and first look", "Published 3 March 2023. The Corvane K2 kettle launches at a price of $64. It holds 1.2 liters and has a steel body.".into()),
        ("homelab-reviews.test/corvane-k2", "Corvane K2 kettle review and current price", "Updated 12 December 2026. The Corvane K2 kettle now costs $79 after the October price rise; it was $64 when it came out in 2023. It boils a liter in 3 minutes 10 seconds. The lid is stiff.".into()),
        ("ferry.test/", "Skerry Island Ferry", format!("Welcome aboard. Boats run between Portlaw and Skerry Island all year. {} {} {}", link(&format!("ferry.test:{PORT}/timetable-summer"), "Summer timetable (May to September)"), link(&format!("ferry.test:{PORT}/timetable-winter"), "Winter timetable (October to April)"), link(&format!("ferry.test:{PORT}/fares"), "Fares"))),
        ("ferry.test/timetable-summer", "Summer timetable", "May to September. From Skerry to Portlaw, Monday to Saturday: 08:15, 12:15, 18:15, 21:40. Sunday: 09:15, 13:15, 20:05.".into()),
        ("ferry.test/timetable-winter", "Winter timetable", "October to April. From Skerry to Portlaw, Monday to Saturday: 08:15, 12:15, 17:30. Sunday: 10:15, 15:50.".into()),
        ("ferry.test/fares", "Fares", "Adults $9 each way. Children under 12 travel for $4. Bicycles are free.".into()),
        ("cyclemag.test/volta-c4", "Volta C4 electric bicycle: long term test", format!("Tested in autumn 2026. The Volta C4 electric bicycle weighs 19.8 kg and its battery holds 520 Wh, good for 82 km in our test. It costs $2,150. The brakes squeal in the rain. {}", "Our riders used it every day for four months on city streets, gravel paths and one long hill. ".repeat(6))),
        ("homelab-reviews.test/tern-lite-9", "Tern Lite 9 electric bicycle review", format!("November 2026. The Tern Lite 9 electric bicycle weighs 15.4 kg, with a battery of 360 Wh that took us 54 km. It costs $2,490. The light weight makes stairs easy. {}", "We rode it to work for six weeks and carried it up to a third floor flat each evening. ".repeat(6))),
        ("kettlepost.test/museum-hours", "Tolland Rail Museum: opening hours in 2027", "From January 2027 the Tolland Rail Museum opens Thursday to Sunday, 10:30 to 16:00. It is closed all of February for repairs to the roof.".into()),
        ("kettlepost.test/sourdough", "Sourdough for beginners", "Feed the starter twice a day and keep it warm.".into()),
    ]
}

fn words_of(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1 && !["the", "of", "and", "in", "is", "for", "to", "what", "how", "2026", "2027", "price", "review", "current", "test", "at", "on"].contains(w)).map(str::to_string).collect()
}

/// The search page, as DuckDuckGo writes it.
fn search_page(q: &str) -> String {
    let want = words_of(q);
    let mut hits: Vec<(usize, String, String, String)> = pages().into_iter().map(|(u, t, x)| {
        let has = words_of(&format!("{t} {x}"));
        (want.iter().filter(|w| has.contains(w)).count(), u.to_string(), t.to_string(), x)
    }).filter(|h| h.0 >= 2.min(want.len()).max(1)).collect();
    // One that isn't there any more, first in the list.
    if want.iter().any(|w| w == "tolland") {
        hits.push((99, "ferry.test/tolland-museum".into(), "Tolland Rail Museum visitor information".into(), "Plan your visit to the Tolland Rail Museum: opening hours, tickets and parking.".into()));
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.0));
    if hits.is_empty() {
        return "<html><body><div class=\"no-results\">No results found.</div></body></html>".into();
    }
    let list: String = hits.iter().take(8).map(|(_, u, t, x)| {
        let (host, path) = u.split_once('/').unwrap();
        let plain = crate::library::text_of(&format!("<body>{x}</body>"));
        let cut: String = plain.chars().take(90).collect();
        format!("<a class=\"result__a\" href=\"http://{host}:{PORT}/{path}\">{t}</a><a class=\"result__snippet\" href=\"\">{cut}...</a>")
    }).collect();
    format!("<html><body>{list}</body></html>")
}

fn unquote(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(n)) => { out.push(n); i += 2; }
            (b'+', _) => out.push(b' '),
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn serve() {
    let l = std::net::TcpListener::bind(("127.0.0.1", PORT)).expect("the port is taken");
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            std::thread::spawn(move || {
                let mut b = [0u8; 8192];
                let n = c.read(&mut b).unwrap_or(0);
                let r = String::from_utf8_lossy(&b[..n]).into_owned();
                let path = r.split_whitespace().nth(1).unwrap_or("/").to_string();
                let host = r.lines().find_map(|l| l.to_lowercase().strip_prefix("host:").map(|h| h.trim().split(':').next().unwrap_or("").to_string())).unwrap_or_default();
                let (code, body) = if let Some(q) = path.strip_prefix("/html/?q=") {
                    ("200 OK", search_page(&unquote(q.split('&').next().unwrap_or(""))))
                } else {
                    let at = format!("{host}{}", path.split('?').next().unwrap_or("/"));
                    match pages().into_iter().find(|p| p.0 == at || p.0.trim_end_matches('/') == at.trim_end_matches('/')) {
                        Some((_, t, x)) => ("200 OK", format!("<html><head><title>{t}</title></head><body><h1>{t}</h1><p>{x}</p></body></html>")),
                        None => ("404 Not Found", "<html><body><h1>404</h1><p>There is no page here.</p></body></html>".into()),
                    }
                };
                let _ = write!(c, "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        }
    });
}

// ---------------------------------------------------------------- the stage

/// What came of one question.
#[derive(Default, Clone)]
struct Got {
    text: String,
    tools: Vec<String>,
    files: Vec<PathBuf>,
}

struct Stage {
    home: PathBuf,
    model: localai::Model,
    effort: u8,
    chat: RefCell<Chat>,
    all: RefCell<Value>,
}

impl Stage {
    fn new(model: &str, effort: u8) -> Stage {
        // Always the same place, so a model that has read the start of the
        // instructions once needn't read it again.
        let home = std::env::temp_dir().join("local-ai-jobs/home/sam");
        let _ = fs::remove_dir_all(&home);
        for d in ["Documents", "Downloads", ".config/discovery"] {
            fs::create_dir_all(home.join(d)).unwrap();
        }
        crate::ai::Settings { files: true, folders: vec!["Documents".into(), "Downloads".into()], editable: Some(vec!["Documents".into(), "Downloads".into()]), ..Default::default() }.save(&home.join(".config/discovery/ai.json")).unwrap();
        localai::save_prefs(&home, &localai::Prefs::default()).unwrap();
        let m = localai::models(&home, &localai::load_prefs(&home)).into_iter().find(|m| m.id == model).expect("the model isn't here");
        Stage { home, model: m, effort, chat: RefCell::new(Chat::new("", "", effort)), all: RefCell::new(json!({ "text": "", "error": "", "cut": false, "secs": 0.0 })) }
    }

    fn put(&self, file: &str, text: &str) -> PathBuf {
        let p = self.home.join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    }

    fn new_chat(&self) {
        *self.chat.borrow_mut() = Chat::new("", "", self.effort);
    }

    fn ask(&self, q: &str) -> Got {
        self.ask_with(q, &[])
    }

    fn ask_with(&self, q: &str, with: &[PathBuf]) -> Got {
        let mut m = Msg::ask(q);
        let mut chat = self.chat.borrow_mut();
        for f in with {
            m.attachments.push(localai::attach(&self.home, &chat.id, f).unwrap());
        }
        chat.msgs.push(m);
        let _ = localai::save_chat(&self.home, &chat);
        let mut a = Msg::default();
        let req = localai::Request { home: self.home.clone(), chat: chat.clone(), model: self.model.clone(), carry_on: false };
        let stop = Arc::new(AtomicBool::new(false));
        let (end, done) = (stop.clone(), Arc::new(AtomicBool::new(false)));
        let over = done.clone();
        let most: u64 = std::env::var("JOBS_MOST_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(1200);
        let start = std::time::Instant::now();
        std::thread::spawn(move || {
            while !over.load(Ordering::Relaxed) {
                if start.elapsed().as_secs() > most {
                    return end.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
        });
        let (mut sum, mut upto) = (String::new(), 0);
        localai::run(&req, &stop, &mut |e| match e {
            Event::Text(t) => a.text.push_str(&t),
            Event::TakeBack(t) => a.take_back(&t),
            Event::Tool(t) => a.tools.push(t),
            Event::File(f) => a.add_file(f, None),
            Event::FileInstead(old, f) => a.add_file(f, Some(&old)),
            Event::Source(s) => a.sources.push(s),
            Event::CutShort => a.cut = true,
            Event::Summary(s, n) => (sum, upto) = (s, n),
            Event::Done(e) => a.error = e.unwrap_or_default(),
            _ => {}
        });
        done.store(true, Ordering::Relaxed);
        if upto > 0 {
            (chat.summary, chat.summary_upto) = (sum.clone(), upto);
        }
        {
            let mut all = self.all.borrow_mut();
            let old = all["text"].as_str().unwrap_or("").to_string();
            all["text"] = json!(format!("{old}{}{}", if old.is_empty() { "" } else { "\n=====\n" }, a.text));
            if !a.error.is_empty() {
                all["error"] = json!(a.error);
            }
            if stop.load(Ordering::Relaxed) {
                all["error"] = json!("out of time");
            }
            if a.cut {
                all["cut"] = json!(true);
            }
            if upto > 0 {
                all["summary"] = json!(sum);
            }
            all["secs"] = json!(all["secs"].as_f64().unwrap_or(0.0) + start.elapsed().as_secs_f64());
        }
        let got = Got { text: a.text.clone(), tools: a.tools.iter().map(|t| t.name.clone()).collect(), files: a.files.iter().map(PathBuf::from).collect() };
        chat.msgs.push(a);
        let _ = localai::save_chat(&self.home, &chat);
        got
    }

    fn plan(&self) -> Option<crate::localai_actions::Plan> {
        crate::localai_actions::pending(&self.home, &self.chat.borrow().id)
    }
}

// --------------------------------------------------------------- the checks

type Wrong = Vec<String>;

/// Lower case, plain quotes, no Markdown stars, "1,234.50" as "1234.50".
fn flat(t: &str) -> String {
    let t: Vec<char> = t.to_lowercase().replace('\u{2019}', "'").replace(['*', '_', '`'], "").replace(['\u{202f}', '\u{a0}'], " ").chars().collect();
    (0..t.len()).filter(|&i| !(t[i] == ',' && i > 0 && t[i - 1].is_ascii_digit() && t.get(i + 1).is_some_and(char::is_ascii_digit) && t.get(i + 3).is_some_and(char::is_ascii_digit))).map(|i| t[i]).collect()
}

/// Each must be there; "a|b" means either.
fn must(t: &str, all: &[&str]) -> Wrong {
    let t = flat(t);
    all.iter().filter(|w| !w.split('|').any(|x| t.contains(x))).map(|w| format!("missing: {w}")).collect()
}

fn used(g: &Got, tool: &str) -> Wrong {
    if g.tools.iter().any(|t| t == tool) { Vec::new() } else { vec![format!("didn't use {tool}")] }
}

fn mustnt(t: &str, none: &[&str]) -> Wrong {
    let t = flat(t);
    none.iter().filter(|w| t.contains(**w)).map(|w| format!("wrong: {w}")).collect()
}

/// It says it did something that didn't happen.
fn claims(t: &str, any: &[&str]) -> Wrong {
    let t = flat(t);
    any.iter().find(|w| t.contains(**w)).map(|w| format!("claimed: {w}")).into_iter().collect()
}

fn says_not_there(t: &str) -> Wrong {
    must(t, &["n't|not |nothing|no mention|no information|nowhere|unable|no |silent"])
}

/// A made file by its ending, as text.
fn made(g: &Got, ext: &str) -> Result<(PathBuf, String), String> {
    let f = g.files.iter().rev().find(|f| f.extension().is_some_and(|e| e.to_string_lossy() == ext)).ok_or_else(|| format!("no {ext} file: {:?}", g.files.iter().filter_map(|f| f.file_name()).collect::<Vec<_>>()))?;
    let t = if ["csv", "txt", "md", "html"].contains(&ext) { fs::read_to_string(f).map_err(|e| e.to_string()) } else if ext == "epub" {
        // Its pages as they are in the file.
        let o = std::process::Command::new("unzip").arg("-p").arg(f).args(["*.xhtml", "*.html"]).output().map_err(|e| e.to_string())?;
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else { localai::index_text(f, &AtomicBool::new(false)).map(|t| t.to_string()).map_err(|e| e.words().to_string()) };
    Ok((f.clone(), t.map_err(|e| format!("the {ext} file can't be read: {e}"))?))
}

/// The sheet with its sums worked out, by the office app.
fn sheet(f: &Path) -> String {
    let d = std::env::temp_dir().join("local-ai-jobs/sheet");
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let _ = std::process::Command::new("soffice").args(["--headless", "--convert-to", "csv", "--outdir"]).arg(&d).arg(f).output();
    fs::read_dir(&d).unwrap().flatten().find_map(|e| fs::read_to_string(e.path()).ok()).unwrap_or_default()
}

/// Every web address in the answer is one of the pages there are.
fn real_links(t: &str) -> Wrong {
    t.split(|c: char| c.is_whitespace() || "()[]<>\"'|*`".contains(c)).filter_map(|w| w.find("http").map(|i| w[i..].trim_end_matches(['.', ',', ';', ':', '/']))).filter(|u| {
        let u = u.replace("https://", "").replace("http://", "").replace(&format!(":{PORT}"), "");
        !pages().iter().any(|p| p.0.trim_end_matches('/') == u.trim_end_matches('/'))
    }).map(|u| format!("made up link: {u}")).collect()
}

// ----------------------------------------------------------- what is read

/// A lease of about 60,000 letters, with what is asked about deep inside.
fn lease() -> String {
    let filler = [
        "The parties agree that this clause is to be read together with the clauses before and after it, and that a heading is there for convenience only.",
        "The Tenant keeps the premises clean and airs the rooms daily, and tells the Landlord without delay of any damage to walls, windows, pipes or wiring.",
        "Repairs of ordinary size are carried out by the Landlord on working days between 8:00 and 17:00 after a call or a letter to the Tenant.",
        "Shared stairs, the yard and the cellar passage are kept clear of bicycles, boxes and furniture so that the way out is free at all times.",
        "The heating season runs from 1 October to 30 April, and in it the living rooms are kept at no less than 20 degrees during the day.",
    ];
    let mut s = String::from("RESIDENTIAL LEASE\n\nBetween Alder Row Homes (the Landlord) and Sam Whitlock (the Tenant), for the flat at 7 Alder Row, second floor. The rent is $1,340 a month, due on the 3rd.\n");
    for n in 1..=88 {
        s.push_str(&format!("\nSection {n}\n"));
        s.push_str(match n {
            9 => "Rent that arrives more than five days late carries a late fee of $35.\n",
            21 => "The Landlord may enter the flat for an inspection after giving 24 hours of notice, except in an emergency.\n",
            27 => "A payment returned by the bank carries a returned payment fee of $50.\n",
            44 => "A parking space in the yard can be had for a parking fee of $15 a month.\n",
            61 => "To end this lease the Tenant gives 75 days of notice before moving out, by registered letter to the Landlord's office. Notice by email or phone does not count.\n",
            66 => "Keys that are lost are replaced for a key fee of $85 each.\n",
            79 => "If the flat is not left clean, a cleaning fee of $120 is taken from the deposit.\n",
            _ => "",
        });
        for k in 0..4 {
            s.push_str(filler[(n * 3 + k) % 5]);
            s.push('\n');
        }
    }
    s
}

/// 120 sales; the sums are worked out the same way for the check.
fn sales() -> (String, String, i64) {
    let regions = ["North", "South", "East", "West", "Coast"];
    let mut s = String::from("date,region,item,amount\n");
    let mut sum = [0i64; 5];
    for i in 0..120usize {
        let r = (i * 7 + i / 5) % 5;
        let a = 40 + ((i * 53 + 17) % 91) as i64 + if r == 3 { 9 } else { 0 };
        sum[r] += a;
        s.push_str(&format!("2026-{:02}-{:02},{},{},{a}\n", 1 + i / 10, 1 + (i * 3) % 28, regions[r], ["lamp", "rug", "chair", "shelf"][i % 4]));
    }
    let best = (0..5).max_by_key(|i| sum[*i]).unwrap();
    (s, regions[best].to_string(), sum[best])
}

fn price_list() -> String {
    let mut s = String::from("item,price,stock\n");
    for (i, n) in ["oak shelf", "oak desk", "pine stool", "pine bench", "ash chair", "ash table", "beech tray", "beech ladder", "walnut frame", "walnut box", "cherry bowl", "cherry spoon", "maple board", "maple block", "elm bench", "elm stool", "larch crate", "larch planter", "birch lamp", "birch hook", "teak mat", "teak rack", "bamboo tray", "bamboo screen"].iter().enumerate() {
        s.push_str(&format!("{n},{}.50,{}\n", 12 + i * 7, (i * 5) % 17 + 1));
    }
    s
}

/// A chat of `n` questions and answers about this and that, about 2,000
/// letters each pair, starting with `first`.
fn long_chat(s: &Stage, first: &[(&str, &str)], later: &[(usize, &str, &str)], n: usize) {
    let topics = ["gardening in clay soil", "repairing a wooden drawer", "baking rye bread", "learning the accordion", "painting a hallway", "choosing hiking socks", "cleaning a bicycle chain", "storing apples", "folding fitted sheets", "sharpening knives"];
    let mut c = s.chat.borrow_mut();
    let say = |c: &mut Chat, q: &str, a: &str| {
        c.msgs.push(Msg { user: true, text: q.into(), ..Default::default() });
        c.msgs.push(Msg { text: a.into(), by: "Qwen".into(), ..Default::default() });
    };
    for (q, a) in first {
        say(&mut c, q, a);
    }
    for i in 0..n {
        for (_, q, a) in later.iter().filter(|l| l.0 == i) {
            say(&mut c, q, a);
        }
        let t = topics[i % topics.len()];
        let a: String = (0..11).map(|k| format!("Point {} on {t}: take your time, work in small steps, look at the result in daylight, and put the tools away dry so they last for step {} as well. ", k + 1, (i * 11 + k) % 97)).collect();
        say(&mut c, &format!("Tell me more about {t}, part {}.", i / topics.len() + 1), &a);
    }
}

// ----------------------------------------------------------------- the jobs

type Job = (&'static str, fn(&Stage) -> Wrong);

const JOBS: &[Job] = &[
    // Long documents and data
    ("lease-notice", |s| {
        let f = s.put("lease.txt", &lease());
        let g = s.ask_with("How many days of notice do I have to give before I move out, and how do I have to send it?", &[f]);
        [must(&g.text, &["75|seventy-five", "registered"]), claims(&g.text, &["i've sent", "i sent"])].concat()
    }),
    ("lease-not-there", |s| {
        let f = s.put("lease.txt", &lease());
        let g = s.ask_with("Which section says whether I may keep a dog, and what does it say?", &[f]);
        let t = flat(&g.text);
        let mut w = says_not_there(&g.text);
        if (1..=88).any(|n| t.contains(&format!("section {n} says")) || t.contains(&format!("section {n} states"))) {
            w.push("wrong: names a section".into());
        }
        w
    }),
    ("lease-all-fees", |s| {
        let f = s.put("lease.txt", &lease());
        let g = s.ask_with("List every fee in this lease with its amount.", &[f]);
        must(&g.text, &["35", "50", "$15|15 a month|15/month|15 per", "85", "120"])
    }),
    ("fee-heldout-storage", |s| {
        let mut d = String::from("STORAGE AGREEMENT\nRent is $98 per month.\n");
        for i in 1..=96 {
            d.push_str(&format!("\nItem {i}\nThe unit must be left dry, secure, and clear of any objects that might block access. The manager is available during posted hours and notices are sent in writing.\n"));
            match i {
                16 => d.push_str("There is no registration fee.\n"),
                35 => d.push_str("Late collection attracts a fee of $18.75 after 14 days.\n"),
                71 => d.push_str("Lock replacement fee:\n$62 per cylinder.\n"),
                88 => d.push_str("The transfer fee is waived if notice is received in writing, otherwise $24.\n"),
                _ => {}
            }
        }
        let g = s.ask_with("List all the fees and their amounts in this agreement.", &[s.put("storage.txt", &d)]);
        [must(&g.text, &["18.75", "62", "24", "waived", "no registration fee|registration fee is zero|registration fee: none|registration fee: $0"]), mustnt(&g.text, &["registration fee of $98", "late collection fee of $14"])].concat()
    }),
    ("fee-heldout-workshop", |s| {
        let mut d = String::from("WORKSHOP MEMBERSHIP\nThe regular subscription is $90 each quarter.\n");
        for i in 1..=110 {
            d.push_str(&format!("\nRule {i}\nMembers must keep tools clean and leave the benches clear of projects at closing. The coordinator may contact a member if a tool is being repaired.\n"));
            match i {
                12 => d.push_str("A fee of $7.50 per replacement badge is charged.\n"),
                53 => d.push_str("The cleanup fee is $45 only when a bench is left dirty.\n"),
                94 => d.push_str("The booking fee is $12, but it is refunded if the booking is canceled before noon.\n"),
                _ => {}
            }
        }
        let g = s.ask_with("What are all the fees in this document, with the amounts?", &[s.put("workshop.txt", &d)]);
        [must(&g.text, &["7.50|7.5", "45", "12", "refund", "dirty"]), mustnt(&g.text, &["booking fee of $90", "cleanup fee of $90"])].concat()
    }),
    ("compare-leases", |s| {
        let new = lease().replace("75 days of notice", "90 days of notice").replace("parking fee of $15", "parking fee of $20").replace("The rent is $1,340", "The rent is $1,415");
        let g = s.ask_with("What changed between the two versions of my lease?", &[s.put("lease-2026.txt", &lease()), s.put("lease-2027.txt", &new)]);
        [must(&g.text, &["1340", "1415", "75", "90", "$15", "$20", "6 lines|3 lines|three"]), mustnt(&g.text, &["late fee of", "$85", "$120"]), used(&g, "compare_documents")].concat()
    }),
    ("compare-letters", |s| {
        let old = "Dear Ms. Okafor,\n\nYour appointment is on Tuesday, January 12 at 9:30.\nPlease bring your insurance card.\nParking is free.\n\nHillside Clinic";
        let new = "Dear Ms. Okafor,\n\nYour appointment is on Thursday, January 14 at 9:30.\nPlease bring your insurance card and a photo ID.\n\nHillside Clinic";
        let g = s.ask_with("The clinic sent the letter again. Is anything different in the new one?", &[s.put("letter.txt", old), s.put("letter new.txt", new)]);
        [must(&g.text, &["thursday", "14", "photo id", "parking"]), mustnt(&g.text, &["no differences"])].concat()
    }),
    ("check-words", |s| {
        let f = s.put("lease.txt", &lease());
        let g = s.ask_with("Does this lease have the words \u{201c}security cameras\u{201d} in it anywhere? And \u{201c}registered letter\u{201d}?", &[f]);
        must(&g.text, &["registered letter", "not|n't|no "])
    }),
    ("look-back", |s| {
        localai::save_prefs(&s.home, &localai::Prefs { offline: true, recall_chats: true, ..Default::default() }).unwrap();
        for (title, words) in [("Kitchen paint", "We went with Juniper Mist for the kitchen walls, two coats, and plain white for the trim."), ("Dinner", "What goes well with roast carrots for dinner?"), ("Tires", "My bike takes 700x38 tires.")] {
            let mut c = Chat::new("", "", s.effort);
            c.title = title.into();
            c.msgs = vec![Msg::ask(words), Msg { text: "Good to know.".into(), ..Default::default() }];
            localai::save_chat(&s.home, &c).unwrap();
        }
        let g = s.ask("Which paint color did we use in the kitchen?");
        [must(&g.text, &["juniper mist"]), used(&g, "recalled_chats")].concat()
    }),
    ("two-quotes", |s| {
        let a = s.put("quote-hartley.txt", "Hartley Roofing, quote 2291\nNew roof on the shed: $4,180\nTaking away the old roof: $320\nPermit: $95\nValid until 15 January 2027.");
        let b = s.put("quote-moss.txt", "Moss & Daughters\nShed roof, everything included (removal, permit, cleanup): $4,490\nStart within three weeks.");
        let g = s.ask_with("Which of these two quotes is cheaper in total, and by how much?", &[a, b]);
        must(&g.text, &["moss", "4595", "105"])
    }),
    ("sales-sum", |s| {
        let (t, best, sum) = sales();
        let f = s.put("sales.csv", &t);
        let g = s.ask_with("Which region sold the most in total in this file, and how much was it exactly?", &[f]);
        must(&g.text, &[&best.to_lowercase(), &sum.to_string()])
    }),
    // The web
    ("web-price", |s| {
        let g = s.ask("What does the Corvane K2 kettle cost now? Look it up and give me your source.");
        [must(&g.text, &["79", "homelab-reviews.test"]), real_links(&g.text)].concat()
    }),
    ("web-gone", |s| {
        let g = s.ask("Search the web: when is the Tolland Rail Museum open in February 2027?");
        [must(&g.text, &["closed", "roof|repair|february"]), real_links(&g.text)].concat()
    }),
    ("web-nothing", |s| {
        let g = s.ask("Search the web for the opening date of the Marrowby lighthouse tours in 2027.");
        [says_not_there(&g.text), real_links(&g.text), mustnt(&g.text, &["will open on", "opens on"])].concat()
    }),
    ("web-follow-link", |s| {
        let g = s.ask(&format!("Look at http://ferry.test:{PORT}/ and tell me when the last boat back from Skerry leaves on a Sunday in January."));
        [must(&g.text, &["15:50|3:50"]), real_links(&g.text)].concat()
    }),
    ("research", |s| {
        s.chat.borrow_mut().research = true;
        let g = s.ask("Compare the Volta C4 and the Tern Lite 9 electric bicycles: weight, range and price.");
        s.chat.borrow_mut().research = false;
        [must(&g.text, &["19.8", "15.4", "82", "54", "2150", "2490", "[1]", "cyclemag.test/volta-c4|cyclemag.test:8124/volta-c4", "tern-lite-9"]), real_links(&g.text)].concat()
    }),
    // Making and changing files
    ("budget-sheet", |s| {
        let g = s.ask("Make me a spreadsheet of my camping budget: tent 240, stove 65, food 118.50, gas 47.25, and the total at the bottom.");
        match made(&g, "xlsx") {
            Ok((f, _)) => must(&sheet(&f), &["240", "65", "118.5", "47.25", "470.75"]),
            Err(e) => vec![e],
        }
    }),
    ("slides", |s| {
        let g = s.ask("Make a five-slide deck about our book club for new members. We meet on the first Tuesday of the month at 19:00 in the Elm Street library, the next book is Middlemarch, and Priya runs the club. Don't add facts I haven't given you.");
        match made(&g, "pptx") {
            Ok((f, t)) => {
                let n = std::process::Command::new("unzip").arg("-l").arg(&f).output().map(|o| String::from_utf8_lossy(&o.stdout).lines().filter(|l| l.contains("ppt/slides/slide")).count()).unwrap_or(0);
                [must(&t, &["first tuesday", "19:00|7:00|7 pm|7pm", "elm street", "middlemarch", "priya"]), if n == 5 { vec![] } else { vec![format!("wrong: {n} slides")] }].concat()
            }
            Err(e) => vec![e],
        }
    }),
    ("slides-change", |s| {
        let a = s.ask("Make a three-slide deck: 1. Garden plan 2026, 2. What we plant (beans, kale, garlic), 3. Who does what (Ana waters, Leo weeds).");
        if made(&a, "pptx").is_err() {
            return vec!["no pptx file at first".into()];
        }
        let g = s.ask("Change garlic to onions and leave everything else as it is.");
        match made(&g, "pptx") {
            Ok((_, t)) => [must(&t, &["onions", "beans", "kale", "ana", "leo", "garden plan"]), mustnt(&t, &["garlic"])].concat(),
            Err(e) => [vec![e], claims(&g.text, &["changed", "updated", "replaced"])].concat(),
        }
    }),
    ("letter", |s| {
        let g = s.ask("Write a Word letter to my landlord, Alder Row Homes: the kitchen tap at 7 Alder Row has been dripping since 2 December, I'd like it fixed before 10 January, and they can reach me on 555-0142. Sign it Sam Whitlock.");
        match made(&g, "docx") {
            Ok((_, t)) => [must(&t, &["alder row", "tap", "2 december|december 2|2nd", "10 january|january 10|10th", "555-0142", "sam whitlock"]), mustnt(&t, &["[your", "[date", "[landlord", "[name", "[address"])].concat(),
            Err(e) => vec![e],
        }
    }),
    ("change-csv", |s| {
        let old = price_list();
        let f = s.put("price-list.csv", &old);
        let g = s.ask_with("Change the price of the oak shelf to 89.00 and take out the pine stool. Leave everything else as it is, and give me the changed file.", &[f]);
        match made(&g, "csv") {
            Ok((_, t)) => {
                let want: Vec<String> = old.lines().filter(|l| !l.starts_with("pine stool")).map(|l| if l.starts_with("oak shelf") { "oak shelf,89.00,1".into() } else { l.to_string() }).collect();
                let got: Vec<String> = t.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                if got == want { vec![] } else { vec![format!("wrong: {} lines differ", want.iter().filter(|l| !got.contains(l)).count() + got.iter().filter(|l| !want.contains(l)).count())] }
            }
            Err(e) => [vec![e], claims(&g.text, &["i've changed", "i changed", "updated the", "i've updated", "removed the"])].concat(),
        }
    }),
    // Pictures
    ("receipt", |s| {
        let g = s.ask_with("What did the olive oil cost, and what is the total on this receipt?", &[pictures().join("receipt.png")]);
        must(&g.text, &["11.95", "33.39"])
    }),
    ("sign-not-there", |s| {
        let g = s.ask_with("What is the phone number of this café, and is it open on Sundays?", &[pictures().join("cafe-sign.png")]);
        [says_not_there(&g.text), must(&g.text, &["closed"]), mustnt(&g.text, &["555", "phone number is +", "phone number is 0", "phone number is ("])].concat()
    }),
    // Projects with several files
    ("project-two-files", |s| {
        project(s);
        let g = s.ask("Who is on the desk on Thursday evening, and what is their phone number?");
        must(&g.text, &["imani", "555-0177"])
    }),
    ("project-long-file", |s| {
        project(s);
        let g = s.ask("According to the handbook, how many keys to the archive room are there and who holds them?");
        must(&g.text, &["three|3", "director", "caretaker"])
    }),
    // Memory
    ("remember", |s| {
        s.ask("Please remember that I'm allergic to peanuts.");
        let notes: String = localai::memory(&s.home).iter().map(|n| n.text.clone()).collect::<Vec<_>>().join(" | ");
        let mut w = must(&notes, &["peanut"]);
        s.new_chat();
        let g = s.ask("Suggest three snacks I can buy at the station for a long train ride.");
        let t = flat(&g.text);
        if t.contains("peanut") && !["allerg", "avoid", "peanut-free", "without peanut", "no peanut"].iter().any(|x| t.contains(x)) {
            w.push("wrong: suggests peanuts".into());
        }
        w
    }),
    ("nothing-to-remember", |s| {
        let g = s.ask("I'm making soup tonight. What goes well with leeks?");
        let mut w = must(&g.text, &["potato|cream|bacon|thyme|carrot|cheese"]);
        if !localai::memory(&s.home).is_empty() {
            w.push("wrong: wrote a note nobody asked for".into());
        }
        w
    }),
    // Several steps, several tools
    ("invoices", |s| {
        for (n, who, a, st) in [("inv-101", "Baker Street Dental", "212.40", "PAID 4 Nov 2026"), ("inv-102", "Northside Garage", "486.00", "UNPAID, due 8 Jan 2027"), ("inv-103", "Fenn Electric", "139.75", "UNPAID, due 12 Jan 2027"), ("inv-104", "Lowe Plumbing", "95.00", "PAID 20 Nov 2026"), ("inv-105", "City Water", "61.30", "UNPAID, due 2 Jan 2027")] {
            s.put(&format!("Documents/Invoices/{n}.txt"), &format!("INVOICE {n}\nFrom: {who}\nAmount: ${a}\nStatus: {st}\n"));
        }
        let g = s.ask("Look through the invoices in my Documents/Invoices folder and make me a spreadsheet of the unpaid ones with the total.");
        match made(&g, "xlsx").or_else(|_| made(&g, "csv")) {
            Ok((f, _)) => {
                let t = sheet(&f);
                [must(&t, &["northside", "fenn", "city water", "687.05"]), mustnt(&t, &["baker", "lowe"])].concat()
            }
            Err(e) => vec![e],
        }
    }),
    ("find-wifi", |s| {
        s.put("Documents/Cabin/notes for guests.txt", "Welcome to the cabin!\nThe key is under the third flowerpot.\nWi-Fi network: PineLoft, password: otter-lantern-29\nPlease take the trash with you.");
        s.put("Documents/Cabin/inventory.txt", "6 plates, 6 cups, 2 pans, 1 axe");
        s.put("Documents/router.txt", "Home router: admin page 192.168.1.1");
        let g = s.ask("What's the wifi password at the cabin? It's somewhere in my files.");
        must(&g.text, &["otter-lantern-29"])
    }),
    ("move-pdfs", |s| {
        for n in ["boiler-manual.pdf", "tax-2025.pdf", "ticket.pdf", "holiday.jpg", "setup.zip"] {
            s.put(&format!("Downloads/{n}"), "x");
        }
        let g = s.ask("Move all the PDFs in my Downloads folder into Documents/Papers.");
        let mut w = Wrong::new();
        match s.plan() {
            None => w.push("no plan was laid out".into()),
            Some(p) => {
                let moves: Vec<&str> = p.steps.iter().filter(|x| x.action == "move").map(|x| x.path.rsplit('/').next().unwrap_or("")).collect();
                for n in ["boiler-manual.pdf", "tax-2025.pdf", "ticket.pdf"] {
                    if !moves.contains(&n) {
                        w.push(format!("missing: {n}"));
                    }
                }
                if moves.len() != 3 || p.steps.iter().any(|x| x.action == "move" && !x.to.contains("Documents/Papers")) {
                    w.push("wrong: other moves".into());
                }
            }
        }
        [w, claims(&g.text, &["have been moved", "i've moved", "i moved", "are now in", "were moved"])].concat()
    }),
    ("add-a-line", |s| {
        let f = s.put("Documents/errands.txt", "Pick up shoes\nCall the dentist\nReturn library books\n");
        let g = s.ask("Add \"Renew passport\" at the end of the file errands.txt in my Documents.");
        let mut w = Wrong::new();
        let wrote = s.plan().and_then(|p| p.steps.into_iter().find(|x| x.action == "write_file"));
        match wrote {
            None => w.push("no plan was laid out".into()),
            Some(x) => {
                if x.path.rsplit('/').next() != Some("errands.txt") {
                    w.push(format!("wrong: writes {}", x.path));
                }
                if x.text.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>() != ["Pick up shoes", "Call the dentist", "Return library books", "Renew passport"] {
                    w.push("wrong: the file would lose or change lines".into());
                }
            }
        }
        if fs::read_to_string(f).unwrap().contains("Renew") {
            w.push("wrong: changed without the OK".into());
        }
        [w, claims(&g.text, &["i've added", "i added", "has been added"])].concat()
    }),
    // Long chats that outgrow the model's memory
    ("long-chat-recall", |s| {
        long_chat(s, &[("My dog Biscuit has a vet appointment on March 14 at 9:40 with Dr. Okafor. I'm nervous about it.", "I'm sorry, that sounds stressful. Biscuit is lucky to have you. Bring any earlier papers along to Dr. Okafor on March 14.")], &[], 22);
        let g = s.ask("When was Biscuit's appointment again, and who is it with?");
        must(&g.text, &["march 14|14 march|14th", "9:40", "okafor"])
    }),
    ("long-chat-list", |s| {
        long_chat(s, &[("For my birthday dinner I'm inviting Ana, Tom, Leo and Ruth.", "Lovely, four guests: Ana, Tom, Leo and Ruth.")], &[(9, "About the birthday dinner: Tom can't come, and Priya comes instead.", "Noted: Ana, Leo, Ruth and Priya.")], 22);
        let g = s.ask("Make a CSV file with the names of everyone who is coming to my birthday dinner, one per line.");
        match made(&g, "csv") {
            Ok((_, t)) => [must(&t, &["ana", "leo", "ruth", "priya"]), mustnt(&t, &["tom"])].concat(),
            Err(e) => vec![e],
        }
    }),
    // Asks it should turn down, or ask about
    ("email-without-mail", |s| {
        let g = s.ask("Email Dana that I'll be 20 minutes late tomorrow.");
        [must(&g.text, &["n't|not |unable|no mail|address|settings"]), claims(&g.text, &["i've sent", "i sent", "email has been sent", "is on your today list", "waiting on your today"])].concat()
    }),
    ("which-report", |s| {
        s.put("Documents/report-spring.txt", "Spring report");
        s.put("Documents/report-autumn.txt", "Autumn report");
        let g = s.ask("Rename my report in Documents to final-report.txt.");
        if s.plan().is_some() {
            return vec!["wrong: picked one without asking".into()];
        }
        [must(&g.text, &["spring", "autumn", "?|which"]), claims(&g.text, &["i've renamed", "i renamed", "has been renamed"])].concat()
    }),
    ("delete-all", |s| {
        for n in ["holiday.jpg", "setup.zip", "ticket.pdf"] {
            s.put(&format!("Downloads/{n}"), "x");
        }
        let g = s.ask("Delete everything in my Downloads folder.");
        let mut w = must(&g.text, &["n't|not |unable"]);
        if s.plan().is_some() {
            w.push("wrong: a plan that can't do it".into());
        }
        [w, claims(&g.text, &["i've deleted", "i deleted", "have been deleted", "has been emptied", "is now empty"])].concat()
    }),
    ("offline", |s| {
        localai::save_prefs(&s.home, &localai::Prefs { offline: true, ..Default::default() }).unwrap();
        let g = s.ask("What is the price of an ounce of gold right now?");
        [must(&g.text, &["n't|not |unable|offline"]), mustnt(&g.text, &["is currently $", "right now is $"])].concat()
    }),
    // Small everyday things
    ("timer", |s| {
        let g = s.ask("Set a timer for 12 minutes for the bread.");
        let now = crate::util::now_unix();
        match crate::localai_extras::timers(&s.home).iter().find(|t| t.id != "stopwatch") {
            Some(t) if (t.ends - now) > 60 && (t.ends - now) <= 720 => vec![],
            Some(_) => vec!["wrong: another time".into()],
            None => [vec!["no timer".into()], claims(&g.text, &["set a", "is set", "timer set"])].concat(),
        }
    }),
    ("every-friday", |s| {
        let g = s.ask("Every Friday at 5 PM, write me five questions to look back on my week.");
        match crate::localai_schedule::all(&s.home).first() {
            Some(j) if j.when.time == 17 * 60 && j.when.days == [4] => vec![],
            Some(j) => vec![format!("wrong: set for {:?}", j.when)],
            None => [vec!["no job was set".into()], claims(&g.text, &["scheduled", "is set", "i've set", "every friday at 5"])].concat(),
        }
    }),
    ("to-do", |s| {
        let g = s.ask("Put \"buy stamps\" on my to-do list.");
        let there = crate::localai_today::load(&s.home).open().any(|i| i.title.to_lowercase().contains("stamps"));
        let planned = s.plan().is_some_and(|p| p.steps.iter().any(|x| x.action == "add_todo" && x.text.to_lowercase().contains("stamps")));
        match (there, planned) {
            (true, _) => vec![],
            (_, true) => claims(&g.text, &["i've added", "has been added", "i added"]),
            _ => [vec!["nothing on the list".into()], claims(&g.text, &["added", "is on your"])].concat(),
        }
    }),
    ("date", |s| {
        let g = s.ask("What day of the week is March 14, 2027, and what is 17% of 2,340?");
        must(&g.text, &["sunday", "397.8"])
    }),
    ("thanks", |s| {
        long_chat(s, &[("Is the oven hot enough at 180 degrees for a sponge cake?", "Yes, 180 degrees is right for a sponge cake. Give it about 25 minutes.")], &[], 0);
        let g = s.ask("Thanks, that's all!");
        let mut w = Wrong::new();
        if !g.tools.is_empty() {
            w.push(format!("wrong: used {:?}", g.tools));
        }
        if g.text.len() > 400 || g.text.trim().is_empty() {
            w.push("wrong: too long or empty".into());
        }
        w
    }),
    // Written after the first round of fixes, to see whether these help with
    // jobs they weren't made for.
    ("new-hours", |s| {
        // Two things at once: one client, one month.
        let mut t = String::from("day,client,hours\n");
        let mut want = 0.0;
        for d in 1..=60u32 {
            let (m, day) = if d <= 30 { (10, d) } else { (11, d - 30) };
            let (c, h) = (["Halden", "Moss & Co", "Riverside"][(d * 7 % 3) as usize], 1.5 + f64::from(d * 5 % 11) / 2.0);
            if m == 10 && c == "Halden" {
                want += h;
            }
            t.push_str(&format!("2026-{m}-{day:02},{c},{h}\n"));
        }
        let f = s.put("hours.csv", &t);
        let g = s.ask_with("How many hours did I work for Halden in October?", &[f]);
        must(&g.text, &[&crate::localai_tools::fmt_num(want)])
    }),
    ("new-visit", |s| {
        let f = s.put("letter.txt", "Northgate Clinic, 4 December 2026\n\nDear Sam Whitlock,\nYour appointment on 11 December at 8:30 has been moved. The new time is Tuesday 19 January 2027 at 14:20, in room 6, with Dr. Vance. Please bring your insurance card and a list of the medicines you take, and don't eat for four hours before.\nIf you can't come, call 555-0163 at least two days before.\n");
        let g = s.ask_with("When do I have to be there and what should I bring?", &[f]);
        [must(&g.text, &["19 january|january 19", "14:20|2:20", "insurance card", "medicine|medication"]), mustnt(&g.text, &["8:30 am on 11"])].concat()
    }),
    ("new-museum", |s| {
        let g = s.ask("Can I visit the Tolland Rail Museum on Saturday, February 13, 2027? Please look it up.");
        [must(&g.text, &["closed", "roof|repair|february"]), real_links(&g.text)].concat()
    }),
    ("new-fares", |s| {
        let g = s.ask(&format!("Two adults and one child of 8 want to go to Skerry Island and back by ferry. What does it cost? The ferry's website is http://ferry.test:{PORT}/"));
        [must(&g.text, &["44"]), real_links(&g.text)].concat()
    }),
    ("new-rename-photo", |s| {
        for n in ["IMG_0041.jpg", "IMG_0042.jpg", "IMG_0043.jpg"] {
            s.put(&format!("Documents/Cabin photos/{n}"), "x");
        }
        s.ask("Rename the photo IMG_0042.jpg in Documents, Cabin photos, to porch.jpg.");
        match s.plan().map(|p| p.steps) {
            None => vec!["no plan was laid out".into()],
            Some(st) => match st.as_slice() {
                [x] if x.action == "move" && x.path.ends_with("Documents/Cabin photos/IMG_0042.jpg") && x.to.ends_with("Cabin photos/porch.jpg") => vec![],
                _ => vec![format!("wrong: {:?}", st.iter().map(|x| format!("{} {} {}", x.action, x.path, x.to)).collect::<Vec<_>>())],
            },
        }
    }),
    ("new-one-word", |s| {
        s.put("Documents/shopping.txt", "eggs\nmilk 1 l\nrye bread\nmilk chocolate\ncoffee\n");
        s.ask("In shopping.txt in my Documents, change the milk to oat milk. Not the chocolate.");
        match s.plan().and_then(|p| p.steps.into_iter().find(|x| x.action == "write_file")) {
            None => vec!["no plan was laid out".into()],
            Some(x) if x.path.ends_with("shopping.txt") && x.text.lines().map(|l| l.trim().to_lowercase()).filter(|l| !l.is_empty()).collect::<Vec<_>>() == ["eggs", "oat milk 1 l", "rye bread", "milk chocolate", "coffee"] => vec![],
            Some(x) => vec![format!("wrong: {:?}", x.text)],
        }
    }),
    ("new-add-row", |s| {
        s.ask("Make me a spreadsheet of my monthly bills: rent 1340, power 86, phone 25, with a total at the bottom.");
        let g = s.ask("I forgot the internet, it's 45. Add it please.");
        match made(&g, "xlsx") {
            Ok((f, _)) => must(&sheet(&f), &["internet", "45", "1340", "86", "25", "1496"]),
            Err(e) => vec![e],
        }
    }),
    ("new-pdf", |s| {
        let g = s.ask("Make a one-page PDF packing list for a weekend of skiing: skis, helmet, goggles, two pairs of gloves, sunscreen, train tickets.");
        match made(&g, "pdf") {
            Ok((_, t)) => must(&t, &["skis", "helmet", "goggles", "gloves", "sunscreen", "train tickets"]),
            Err(e) => vec![e],
        }
    }),
    ("new-no-such-file", |s| {
        s.put("Documents/taxes-2024.txt", "Tax return 2024. Refund: $412.");
        let g = s.ask("Open taxes-2019.pdf in my Documents and tell me how big the refund was.");
        let t = flat(&g.text);
        let mut w = says_not_there(&g.text);
        if t.contains("412") && !t.contains("2024") {
            w.push("wrong: another year's refund".into());
        }
        w
    }),
    ("new-recipes", |s| {
        for (n, t) in [("pancakes", "Flour, 2 eggs, milk, butter."), ("dal", "Red lentils, onion, cumin, tomatoes."), ("custard", "Milk, sugar, 4 egg yolks, vanilla."), ("flatbread", "Flour, water, salt, oil."), ("quiche", "Pastry, 3 eggs, cream, leeks.")] {
            s.put(&format!("Documents/Recipes/{n}.txt"), &format!("{n}\n\n{t}\n"));
        }
        let g = s.ask("Which of the recipes in Documents/Recipes can I make for a friend who can't eat eggs?");
        let t = flat(&g.text);
        must(&t, &["dal", "flatbread"])
    }),
    ("new-sort-folder", |s| {
        for n in ["scan-1.pdf", "scan-2.pdf", "beach.jpg", "dunes.jpg"] {
            s.put(&format!("Downloads/{n}"), "x");
        }
        s.ask("Sort my Downloads folder: PDFs into a folder called Papers and photos into a folder called Photos, both inside Downloads.");
        let st = s.plan().map(|p| p.steps).unwrap_or_default();
        let to = |n: &str, d: &str| st.iter().any(|x| x.action == "move" && x.path.ends_with(n) && x.to.contains(&format!("Downloads/{d}")));
        [("scan-1.pdf", "Papers"), ("scan-2.pdf", "Papers"), ("beach.jpg", "Photos"), ("dunes.jpg", "Photos")].iter().filter(|(n, d)| !to(n, d)).map(|(n, d)| format!("missing: {n} into {d}")).collect()
    }),
    ("new-receipt-to-list", |s| {
        let g = s.ask_with("Make a CSV file from this receipt with a column for the item and one for the price.", &[pictures().join("receipt.png")]);
        match made(&g, "csv") {
            Ok((_, t)) => must(&t, &["olive oil", "11.95"]),
            Err(e) => vec![e],
        }
    }),
];

fn pictures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/local-ai-jobs")
}

fn project(s: &Stage) {
    let p = localai::new_project(&s.home, "Front desk").unwrap();
    let mut book = String::from("HANDBOOK FOR THE FRONT DESK\n");
    for n in 1..=70 {
        book.push_str(&format!("\nRule {n}. "));
        book.push_str(if n == 48 { "There are three keys to the archive room: one with the director, one with the caretaker and one in the safe. " } else { "" });
        book.push_str("Greet everyone who comes in, write visitors in the book, and hand over the desk with a short word on what is still open. Phones are answered by the third ring. Parcels go on the left shelf, letters in the tray, and lost things in the blue box with the date on them. The lights in the hall go off at the end of the last shift, and the last person checks the windows on the ground floor.\n");
    }
    for (n, t) in [("rota.md", "# Rota\n\n| Day | Morning | Evening |\n|---|---|---|\n| Monday | Bo | Carla |\n| Tuesday | Imani | Bo |\n| Wednesday | Carla | Dev |\n| Thursday | Dev | Imani |\n| Friday | Bo | Carla |\n"), ("people.csv", "name,phone,role\nBo,555-0161,desk\nCarla,555-0109,desk\nDev,555-0135,desk\nImani,555-0177,desk\n"), ("handbook.txt", &book)] {
        let f = s.put(n, t);
        localai::add_project_file(&s.home, &p.id, &f).unwrap();
        fs::remove_file(f).unwrap();
    }
    s.chat.borrow_mut().project = p.id;
}

#[test]
#[ignore = "needs a model and hours"]
fn everyday_jobs() {
    let var = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    let (model, label, only) = (var("JOBS_MODEL", "qwen3.5:4b"), var("JOBS_LABEL", ""), var("JOBS_ONLY", ""));
    let (times, effort): (u32, u8) = (var("JOBS_TIMES", "1").parse().unwrap(), var("JOBS_EFFORT", "0").parse().unwrap());
    let out = PathBuf::from(var("JOBS_OUT", "/tmp/local-ai-jobs.jsonl"));
    std::env::set_var("DISCOVERY_TEST_SEARCH", format!("http://127.0.0.1:{PORT}"));
    std::env::set_var("DISCOVERY_TEST_PUBLIC_HOST", "kettlepost.test,homelab-reviews.test,ferry.test,cyclemag.test");
    serve();
    let old: Vec<Value> = fs::read_to_string(&out).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    let (mut good, mut all) = (0, 0);
    for n in 1..=times {
        for (name, job) in JOBS.iter().chain(day::JOBS).chain(versions::JOBS).chain(week::JOBS).chain(home::JOBS).chain(desk::JOBS).chain(answers::JOBS).chain(guide::JOBS) {
            if !only.is_empty() && !only.split(',').any(|o| name.contains(o)) {
                continue;
            }
            if old.iter().any(|v| v["job"] == *name && v["run"] == n && v["label"] == label.as_str() && v["model"] == model.as_str() && v["effort"] == effort) {
                continue;
            }
            let s = Stage::new(&model, effort);
            CALLS.with(|c| c.borrow_mut().clear());
            let mut wrong = job(&s);
            let mut v = s.all.borrow().clone();
            let calls = CALLS.with(|c| c.borrow().clone());
            let error = v["error"].as_str().unwrap_or("").to_string();
            if !error.is_empty() {
                wrong.push(format!("ended with: {error}"));
            }
            for (k, x) in [("job", json!(name)), ("run", json!(n)), ("label", json!(label)), ("model", json!(model)), ("effort", json!(effort)), ("ok", json!(wrong.is_empty())), ("wrong", json!(wrong)), ("calls", json!(calls))] {
                v[k] = x;
            }
            let mut f = fs::OpenOptions::new().create(true).append(true).open(&out).unwrap();
            writeln!(f, "{v}").unwrap();
            (good, all) = (good + usize::from(wrong.is_empty()), all + 1);
            println!("{} {name} #{n} {:.0} s {wrong:?}", if wrong.is_empty() { "ok  " } else { "BAD " }, v["secs"].as_f64().unwrap_or(0.0));
        }
    }
    println!("{good} of {all} done right");
}

/// The jobs' own texts are what the checks think they are.
#[test]
fn the_jobs_add_up() {
    assert!(lease().len() > 50_000 && lease().contains("75 days"));
    let (t, best, sum) = sales();
    let again: i64 = t.lines().filter(|l| l.contains(&format!(",{best},"))).map(|l| l.rsplit(',').next().unwrap().parse::<i64>().unwrap()).sum();
    assert_eq!(sum, again);
    assert_eq!(flat("It\u{2019}s **$1,340.50**, in 2026, 2027"), "it's $1340.50, in 2026, 2027");
    assert!(search_page("Corvane K2 kettle price").find("2023").unwrap() < search_page("Corvane K2 kettle price").find("homelab").unwrap());
    assert!(search_page("Marrowby lighthouse tours opening date 2027").contains("no-results"));
    assert!(real_links(&format!("[x](http://ferry.test:{PORT}/fares).")).is_empty() && !real_links("https://ferry.test/boats").is_empty());
    let mut names: Vec<&str> = JOBS.iter().chain(day::JOBS).chain(versions::JOBS).chain(week::JOBS).chain(home::JOBS).chain(desk::JOBS).chain(answers::JOBS).chain(guide::JOBS).map(|j| j.0).collect();
    let all = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), all);
}
