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

/// Plan, search and read, telling the chat each step. Returns the words to
/// answer from, or None when there is nothing to research with (offline, or
/// web search switched off), with the reason already said.
pub fn gather(home: &Path, prefs: &Prefs, chat_model: &Model, question: &str, stop: &AtomicBool, emit: &mut dyn FnMut(Event)) -> Option<String> {
    let note = |w: String| Event::Tool(ToolNote { name: "research".into(), words: w });
    if prefs.offline || !prefs.tool_on("search") {
        emit(note("Research needs web search, which is switched off, so this is an ordinary answer".into()));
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
    let mut pages: Vec<Page> = Vec::new();
    for (q, _) in &plan {
        if stop.load(Ordering::Relaxed) || pages.len() >= MOST_PAGES {
            break;
        }
        emit(Event::Status(format!("Searching: {q}")));
        let results = match tools::web_search_with(q, 8, prefs.safe_search) {
            Ok(v) => v["results"].as_array().cloned().unwrap_or_default(),
            Err(e) => {
                emit(note(format!("Search for \u{201c}{q}\u{201d} didn't work: {e}")));
                continue;
            }
        };
        emit(note(format!("Searched \u{201c}{q}\u{201d} ({} result{})", results.len(), if results.len() == 1 { "" } else { "s" })));
        for (url, title) in pick_results(&results, &pages, MOST_PAGES - pages.len()) {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            emit(Event::Status(format!("Reading {}", host(&url))));
            match tools::web_page(&url, stop) {
                Ok(v) => {
                    let text = v["text"].as_str().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
                    if text.len() < 200 {
                        continue;
                    }
                    emit(note(format!("Read {}: {}", host(&url), if title.is_empty() { "a page" } else { &title })));
                    pages.push(Page { title, url, text: crate::library::clip(&text, PAGE_CHARS).0 });
                }
                Err(_) => emit(note(format!("Couldn't open {}", host(&url)))),
            }
        }
    }
    if pages.is_empty() {
        emit(note("No pages could be read, so this answer is from the model alone".into()));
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
