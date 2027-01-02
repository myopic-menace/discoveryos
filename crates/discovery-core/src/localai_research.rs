//! Research mode (build 5.130): a Research switch by the question box.
//!
//! With it on, a question is not answered straight away. Local AI first
//! plans a few web searches that between them cover the question, shows the
//! plan, then runs each search and reads the best pages, showing every step
//! as it goes. Only then does the chat's model write a report from what was
//! read, citing each page by number, with the sources listed at the end and
//! Save as file at hand.
//!
//! The gathering is done here; the report is an ordinary answer in the chat
//! (see `localai::run_with_images`), so Stop, Continue, voice and saving work
//! as everywhere else.

use crate::localai::{self, Event, Model, Prefs, ToolNote};
use crate::localai_tools as tools;
use crate::util;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// At most this many searches, and this many pages read in all.
pub const MOST_SEARCHES: usize = 6;
pub const MOST_PAGES: usize = 12;
/// How much of each page the report sees.
const PAGE_CHARS: usize = 5000;
/// Between two searches.
const SEARCH_GAP: std::time::Duration = std::time::Duration::from_millis(1200);

/// One page that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub title: String,
    pub url: String,
    pub text: String,
}

/// The ask that plans the searches.
pub fn plan_prompt(question: &str) -> String {
    format!(
        "Plan web research for the question below. Today is {}.\n\
         Write between 3 and {MOST_SEARCHES} web searches that, between them, cover the question from different sides (facts, recent news, prices or numbers, comparisons, expert or official sources, problems people report), each with a short aim in plain words.\n\
         Answer with JSON only, like this: {{\"steps\":[{{\"search\":\"words to search for\",\"aim\":\"what this finds out\"}}]}}\n\n\
         The question: {}",
        util::fmt_time(util::now_unix(), "%-d %B %Y", true),
        question.trim()
    )
}

/// Read the plan from the model's answer: (search, aim) pairs.
pub fn read_plan(answer: &str) -> Vec<(String, String)> {
    let (Some(a), Some(b)) = (answer.find('{'), answer.rfind('}')) else { return Vec::new() };
    let Some(v) = answer.get(a..=b).and_then(|s| serde_json::from_str::<Value>(s).ok()) else { return Vec::new() };
    let mut out: Vec<(String, String)> = Vec::new();
    for s in v["steps"].as_array().cloned().unwrap_or_default() {
        let q = s["search"].as_str().unwrap_or("").trim().to_string();
        if q.is_empty() || out.iter().any(|x| x.0.eq_ignore_ascii_case(&q)) {
            continue;
        }
        let aim = s["aim"].as_str().unwrap_or("").trim().to_string();
        out.push((q.chars().take(200).collect(), aim));
        if out.len() == MOST_SEARCHES {
            break;
        }
    }
    out
}

fn host(url: &str) -> String {
    url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("").trim_start_matches("www.").to_string()
}

/// Which results to read: the first ones not already read, at most two a
/// search and one a site, so the report hears from several places.
pub fn pick_results(results: &[Value], read: &[Page], room: usize) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for r in results {
        if out.len() >= 2.min(room) {
            break;
        }
        let url = r["url"].as_str().unwrap_or("").to_string();
        if !url.starts_with("http") {
            continue;
        }
        let h = host(&url);
        // Video and social pages have little text to read.
        if ["youtube.com", "youtu.be", "tiktok.com", "instagram.com", "facebook.com", "x.com", "twitter.com", "pinterest.com"].iter().any(|s| h == *s || h.ends_with(&format!(".{s}"))) {
            continue;
        }
        if read.iter().any(|p| p.url == url || host(&p.url) == h) || out.iter().any(|(u, _)| host(u) == h) {
            continue;
        }
        out.push((url, r["title"].as_str().unwrap_or("").to_string()));
    }
    out
}

/// The planning model: a quick one on this computer when there is one (it
/// only writes a few lines), else the chat's own when that is local.
fn planner(home: &Path, prefs: &Prefs, chat_model: &Model) -> Option<Model> {
    let models = localai::models(home, prefs);
    localai::auto_pick(&models, "", 0, false, localai::run_room()).or_else(|| (!chat_model.online).then(|| chat_model.clone()))
}

/// What the report is written from, as words added to the question.
pub fn brief(question: &str, plan: &[(String, String)], pages: &[Page]) -> String {
    let mut s = format!("{}\n\n---\n(Research mode. These searches were made: ", question.trim());
    s.push_str(&plan.iter().map(|p| format!("\u{201c}{}\u{201d}", p.0)).collect::<Vec<_>>().join(", "));
    s.push_str(&format!(
        ". Below are the {} pages that were read, numbered. Write a well-organised report that answers the question fully: start with a short summary, then sections with headings, and tables where they help comparing. Back each fact with the page it came from as [1], [2] and so on, say where pages disagree, and say plainly what the pages didn't settle. End with a Sources list of the numbered pages as Markdown links. Use only these pages for facts; if they don't cover something, say so rather than guess.)\n",
        pages.len()
    ));
    for (i, p) in pages.iter().enumerate() {
        s.push_str(&format!("\n[{}] {} \u{2014} {}\n{}\n", i + 1, if p.title.is_empty() { host(&p.url) } else { p.title.clone() }, p.url, p.text));
    }
    s
}

type Search<'a> = dyn Fn(&str, bool) -> std::result::Result<Value, String> + 'a;
type Open<'a> = dyn Fn(&str) -> std::result::Result<Value, String> + Sync + 'a;

/// Run the plan's searches one after another (the search service turns away
/// anyone who asks several things at once) while the pages they find are
/// read side by side (5.143: one slow site no longer holds up the rest).
/// The pages come back in the plan's order. A page that couldn't be read is
/// made up for with one that was passed over.
fn search_and_read(plan: &[(String, String)], safe: bool, stop: &AtomicBool, emit: &mut dyn FnMut(Event), search: &Search, open: &Open) -> Vec<Page> {
    let note = |w: String| Event::Tool(ToolNote { name: "research".into(), words: w, ..Default::default() });
    let missed = |w: String| Event::Tool(ToolNote { name: "research".into(), words: w, failed: true, ..Default::default() });
    let mut read: Vec<(usize, Page)> = Vec::new();
    // Every page asked for, read or not: none is asked for twice.
    let mut asked: Vec<Page> = Vec::new();
    let mut found: Vec<Value> = Vec::new();
    std::thread::scope(|s| {
        let (tx, rx) = std::sync::mpsc::channel::<(usize, String, String, std::result::Result<Value, String>)>();
        let begin = |asked: &mut Vec<Page>, picks: Vec<(String, String)>| {
            for (url, title) in picks {
                let (tx, n) = (tx.clone(), asked.len());
                asked.push(Page { title: title.clone(), url: url.clone(), text: String::new() });
                s.spawn(move || {
                    let r = open(&url);
                    let _ = tx.send((n, url, title, r));
                });
            }
        };
        let mut came = 0usize;
        let take = |(n, url, title, r): (usize, String, String, std::result::Result<Value, String>), read: &mut Vec<(usize, Page)>, emit: &mut dyn FnMut(Event)| match r {
            Ok(v) => {
                let text = v["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                if text.len() >= 200 {
                    emit(note(format!("Read {}: {}", host(&url), if title.is_empty() { "a page" } else { &title })));
                    read.push((n, Page { title, url, text: crate::library::clip(&text, PAGE_CHARS).0 }));
                }
            }
            Err(_) if stop.load(Ordering::Relaxed) => {}
            Err(_) => emit(missed(format!("Couldn't open {}", host(&url)))),
        };
        for (i, (q, _)) in plan.iter().enumerate() {
            // A moment between searches, spent taking in pages.
            let next = std::time::Instant::now() + SEARCH_GAP;
            while i > 0 && !stop.load(Ordering::Relaxed) && std::time::Instant::now() < next {
                if let Ok(p) = rx.recv_timeout(std::time::Duration::from_millis(50)) {
                    came += 1;
                    take(p, &mut read, emit);
                }
            }
            if stop.load(Ordering::Relaxed) || asked.len() >= MOST_PAGES {
                break;
            }
            emit(Event::Status(format!("Searching: {q}")));
            match search(q, safe) {
                Ok(v) => {
                    let results = v["results"].as_array().cloned().unwrap_or_default();
                    emit(note(format!("Searched \u{201c}{q}\u{201d} ({} result{})", results.len(), if results.len() == 1 { "" } else { "s" })));
                    let picks = pick_results(&results, &asked, MOST_PAGES - asked.len());
                    begin(&mut asked, picks);
                    found.extend(results);
                }
                Err(_) if stop.load(Ordering::Relaxed) => {}
                Err(e) => emit(missed(format!("Search for \u{201c}{q}\u{201d} didn't work: {e}"))),
            }
        }
        let mut again = true;
        while came < asked.len() && !stop.load(Ordering::Relaxed) {
            emit(Event::Status(format!("Reading {} page{}\u{2026}", asked.len() - came, if asked.len() - came == 1 { "" } else { "s" })));
            while came < asked.len() && !stop.load(Ordering::Relaxed) {
                if let Ok(p) = rx.recv_timeout(std::time::Duration::from_millis(50)) {
                    came += 1;
                    take(p, &mut read, emit);
                }
            }
            if std::mem::take(&mut again) {
                let mut short = asked.len() - read.len();
                while short > 0 {
                    let picks = pick_results(&found, &asked, short);
                    if picks.is_empty() {
                        break;
                    }
                    short -= picks.len();
                    begin(&mut asked, picks);
                }
            }
        }
    });
    read.sort_by_key(|p| p.0);
    read.into_iter().map(|p| p.1).collect()
}

/// Plan, search and read, telling the chat each step. Returns the words to
/// answer from, or None when there is nothing to research with (offline, or
/// web search switched off), with the reason already said.
pub fn gather(home: &Path, prefs: &Prefs, chat_model: &Model, question: &str, stop: &AtomicBool, emit: &mut dyn FnMut(Event)) -> Option<String> {
    let note = |w: String| Event::Tool(ToolNote { name: "research".into(), words: w, ..Default::default() });
    let missed = |w: String| Event::Tool(ToolNote { name: "research".into(), words: w, failed: true, ..Default::default() });
    if prefs.offline || !prefs.tool_on("search") {
        emit(missed("Research needs web search, which is switched off, so this is an ordinary answer".into()));
        return None;
    }
    emit(Event::Status("Planning the research\u{2026}".into()));
    let mut plan = planner(home, prefs, chat_model).and_then(|m| localai::one_answer(home, &m, &plan_prompt(question), stop).ok()).map(|a| read_plan(&a)).unwrap_or_default();
    if plan.is_empty() {
        plan.push((question.trim().chars().take(200).collect(), "the question as asked".into()));
    }
    for (i, (_, aim)) in plan.iter().enumerate() {
        emit(note(format!("Plan {}: {}", i + 1, if aim.is_empty() { &plan[i].0 } else { aim })));
    }
    let mut pages = search_and_read(&plan, prefs.safe_search, stop, emit, &|q, safe| tools::web_search(q, 8, safe, stop), &|url| tools::web_page(url, stop));
    if pages.is_empty() {
        emit(missed("No pages could be read, so this answer is from the model alone".into()));
        return None;
    }
    // All of it has to fit in what the model can keep in mind, with room to
    // write: a smaller one gets less of each page, not the first pages only.
    let each = (localai::room_for(chat_model) * 2 / pages.len()).clamp(500, PAGE_CHARS);
    for p in &mut pages {
        p.text = crate::library::clip(&p.text, each).0;
    }
    emit(Event::Status(format!("Writing the report from {} pages\u{2026}", pages.len())));
    Some(brief(question, &plan, &pages))
}

// The pages of a report that isn't whole yet, so Continue has them again.

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Kept {
    chat: String,
    /// When its question was asked.
    asked: i64,
    brief: String,
}

/// Of a private chat they are never written down.
static IN_MIND: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);

fn file(home: &Path, chat: &str) -> std::path::PathBuf {
    let name: String = chat.chars().filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c)).collect();
    localai::data_dir(home).join("research").join(format!("{name}.json"))
}

pub fn keep(home: &Path, chat: &localai::Chat, asked: i64, brief: &str) {
    let k = Kept { chat: chat.id.clone(), asked, brief: brief.into() };
    if !chat.temporary {
        let _ = util::write_atomic(&file(home, &chat.id), &serde_json::to_vec(&k).unwrap_or_default(), 0o600);
    }
    *util::held(&IN_MIND) = Some(k);
}

pub fn kept(home: &Path, chat: &str, asked: i64) -> Option<String> {
    let same = |k: &Kept| k.chat == chat && k.asked == asked;
    let mind = util::held(&IN_MIND).clone().filter(same);
    mind.or_else(|| std::fs::read(file(home, chat)).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).filter(same)).map(|k| k.brief)
}

pub fn forget(home: &Path, chat: &str) {
    util::held(&IN_MIND).take_if(|k| k.chat == chat);
    let _ = std::fs::remove_file(file(home, chat));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plans_are_read_and_kept_short() {
        let p = read_plan("Here you go:\n{\"steps\":[{\"search\":\"heat pump cost Denver 2026\",\"aim\":\"prices\"},{\"search\":\"Heat pump cost Denver 2026\"},{\"search\":\"\"},{\"search\":\"heat pump cold climate reviews\",\"aim\":\"how they cope with cold\"}]}");
        assert_eq!(p, vec![("heat pump cost Denver 2026".to_string(), "prices".to_string()), ("heat pump cold climate reviews".to_string(), "how they cope with cold".to_string())]);
        assert!(read_plan("nothing").is_empty());
        assert!(plan_prompt("Is a heat pump worth it?").contains("Is a heat pump worth it?"));
    }

    #[test]
    fn pages_are_read_side_by_side_and_made_up_for() {
        let plan: Vec<(String, String)> = ["one", "two"].iter().map(|q| (q.to_string(), String::new())).collect();
        let stop = AtomicBool::new(false);
        let search = |q: &str, _: bool| Ok(json!({ "results": (0..4).map(|n| json!({ "url": format!("https://{q}{n}.example/"), "title": format!("{q} {n}") })).collect::<Vec<_>>() }));
        let open = |url: &str| {
            std::thread::sleep(std::time::Duration::from_millis(if url.contains("one0") { 1500 } else { 300 }));
            if url.contains("one1") { Err("broken".into()) } else { Ok(json!({ "text": format!("{url} {}", "words ".repeat(100)) })) }
        };
        let (mut notes, start) = (Vec::new(), std::time::Instant::now());
        let pages = search_and_read(&plan, false, &stop, &mut |e| if let Event::Tool(t) = e { notes.push(t.words) }, &search, &open);
        assert_eq!(pages.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(), ["one 0", "two 0", "two 1", "one 2"], "{notes:?}");
        assert!(start.elapsed() < std::time::Duration::from_millis(2600), "{:?}", start.elapsed());
        assert!(notes.contains(&"Couldn't open one1.example".to_string()));
        // Stopped: nothing more is searched for.
        stop.store(true, Ordering::Relaxed);
        assert!(search_and_read(&plan, false, &stop, &mut |_| {}, &search, &open).is_empty());
    }

    #[test]
    fn results_come_from_several_sites() {
        let r = vec![
            json!({ "url": "https://www.youtube.com/watch?v=1", "title": "Video" }),
            json!({ "url": "https://energy.gov/heat-pumps", "title": "DOE" }),
            json!({ "url": "https://energy.gov/other", "title": "DOE 2" }),
            json!({ "url": "https://consumerreports.org/hp", "title": "CR" }),
            json!({ "url": "https://example.com/x", "title": "Ex" }),
        ];
        assert_eq!(pick_results(&r, &[], 12), vec![("https://energy.gov/heat-pumps".to_string(), "DOE".to_string()), ("https://consumerreports.org/hp".to_string(), "CR".to_string())]);
        let read = vec![Page { title: "DOE".into(), url: "https://energy.gov/a".into(), text: String::new() }];
        assert_eq!(pick_results(&r, &read, 1), vec![("https://consumerreports.org/hp".to_string(), "CR".to_string())]);
        let b = brief("Q?", &[("q1".into(), "a".into())], &[Page { title: "T".into(), url: "https://a.org/x".into(), text: "words".into() }]);
        assert!(b.starts_with("Q?") && b.contains("[1] T \u{2014} https://a.org/x\nwords") && b.contains("\u{201c}q1\u{201d}"));
    }
}
