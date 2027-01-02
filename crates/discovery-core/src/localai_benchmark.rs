//! A deliberate, small capability check for one installed text model.
//! Canned inputs only. Tool calls are graded, never executed. This does not
//! read chat history, documents, preferences, account keys or online services.

use crate::{localai, localai_tools, util};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const VERSION: u32 = 1;
const CASE_TIMEOUT: u64 = 90;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    pub name: String,
    pub digest: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseResult {
    pub name: String,
    pub category: String,
    /// None means that the installed model does not advertise tool support.
    pub passed: Option<bool>,
    pub millis: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub version: u32,
    pub model: String,
    pub digest: String,
    pub at: i64,
    pub cases: Vec<CaseResult>,
}

impl Report {
    pub fn words(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for category in ["Documents", "Finding information", "Instructions", "Code reasoning", "Tool use"] {
            let cases = self.cases.iter().filter(|c| c.category == category);
            let (mut good, mut total, mut ms) = (0, 0, 0u64);
            for c in cases {
                if let Some(passed) = c.passed {
                    good += usize::from(passed);
                    total += 1;
                    ms = ms.saturating_add(c.millis);
                }
            }
            lines.push(if total == 0 {
                format!("{category}: not tested (no tool support)")
            } else {
                format!("{category}: {good}/{total} correct ({:.1}s total)", ms as f64 / 1000.0)
            });
        }
        lines
    }
}

#[derive(Clone, Copy)]
enum Expected {
    Text(&'static str),
    Json(fn() -> Value),
    Tool(&'static str, fn() -> Value),
}

struct Case {
    name: &'static str,
    category: &'static str,
    prompt: &'static str,
    expected: Expected,
}

fn cases() -> Vec<Case> {
    use Expected::*;
    vec![
        Case { name: "Table", category: "Documents", prompt: "A fictional library's inventory:\nItem | Count | On loan\nBlue atlas | 16 | 3\nRed atlas | 9 | 2\nGreen atlas | 13 | 5\nHow many green atlases are available? Give only the integer.", expected: Text("8") },
        Case { name: "Exception", category: "Documents", prompt: "A fictional museum is open 10–18 Tuesday through Sunday, except the third Saturday of each month, when it opens at 12. No other exceptions. It is now the third Saturday at 11:30. Reply with OPEN or CLOSED only.", expected: Text("CLOSED") },
        Case { name: "Latest decision", category: "Finding information", prompt: "These are synthetic project notes in no particular order.\n[April 9] Lily room: yellow.\n[April 3] Orchid room: beige.\n[April 7] Orchid room: green.\n[April 1] Orchid room: blue.\nWhat color was chosen most recently for the Orchid room? Reply with the color only, in lowercase.", expected: Text("green") },
        Case { name: "Relevant note", category: "Finding information", prompt: "Synthetic records: Kay orders ink from Wren. Eli orders paper from Fox. Ed orders ink from Sparrow. Kay orders paper from Finch. Which supplier does Kay use for paper? Reply only with the supplier's name.", expected: Text("Finch") },
        Case { name: "Extraction", category: "Instructions", prompt: "Fictional event: Amber Bazaar, Saturday, 12 stalls, ticket price 4. Output only a JSON object with keys event and stalls. event must be the event name; stalls must be a JSON integer. Do not include other keys.", expected: Json(|| json!({"event":"Amber Bazaar","stalls":12})) },
        Case { name: "Selection", category: "Instructions", prompt: "Sort these words alphabetically: pearl, fern, ash, clay. Keep only words with four letters. Output those words joined by a comma and a single space, with no punctuation at the end.", expected: Text("clay, fern") },
        Case { name: "Trace", category: "Code reasoning", prompt: "What integer does this Python code print? Reply with the integer only.\nnums = [1, 4, 7, 8]\ns = 0\nfor n in nums:\n    if n % 2 == 0:\n        s += n // 2\n    else:\n        s += n\nprint(s)", expected: Text("14") },
        Case { name: "Boundary case", category: "Code reasoning", prompt: "Consider this Python function:\ndef allowed(n):\n    return 0 < n < 5\nWhich intended valid input is wrongly rejected if the requirement is integers from 1 to 5 inclusive? Reply with the integer only.", expected: Text("5") },
        Case { name: "Calculation arguments", category: "Tool use", prompt: "Call the evaluate tool exactly once to calculate 21 plus 37. Use the expression 21+37 as its argument.", expected: Tool("evaluate", || json!({"expression":"21+37"})) },
        Case { name: "Lookup arguments", category: "Tool use", prompt: "Call the inventory_lookup tool exactly once for the item named 'amber mug', quantity 3.", expected: Tool("inventory_lookup", || json!({"item":"amber mug","quantity":3})) },
    ]
}

fn remote(v: &Value) -> bool {
    ["remote_model", "remote_host"].iter().any(|k| v[*k].as_str().is_some_and(|v| !v.is_empty()))
}

fn digest(s: &str) -> Option<String> {
    let s = s.strip_prefix("sha256:").unwrap_or(s);
    (s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_ascii_lowercase())
}

fn installed(v: &Value) -> Vec<Installed> {
    v["models"].as_array().into_iter().flatten().filter_map(|m| {
        let name = m["name"].as_str()?;
        // Reject cloud aliases and metadata for remote models; the size
        // requirement also rejects older Ollama cloud placeholders.
        if remote(m) || name.to_lowercase().contains("cloud") || name.starts_with("online:")
            || m["size"].as_u64().unwrap_or(0) < 1_048_576
            || name.is_empty() || name.chars().any(char::is_control)
            || m["capabilities"].as_array().is_some_and(|c| !c.is_empty() && !c.iter().any(|c| c == "completion"))
        {
            return None;
        }
        Some(Installed { name: name.into(), digest: digest(m["digest"].as_str()?)? })
    }).collect()
}

/// Only the three hard-coded loopback endpoints; never inherit a proxy or
/// curlrc, never follow redirects and never send a key or personal data.
fn call(path: &str, body: Option<&Value>, secs: u64, stop: &AtomicBool) -> Result<Value, String> {
    if stop.load(Ordering::Relaxed) {
        return Err("Check stopped.".into());
    }
    let mut c = Command::new("curl");
    c.args(["-q", "--noproxy", "*", "--silent", "--show-error", "--fail", "--connect-timeout", "4",
        "--max-time", &secs.to_string(), "--max-filesize", "4194304"]);
    if body.is_some() {
        c.args(["-H", "Content-Type: application/json", "--data-binary", "@-"]);
    }
    c.arg(format!("{}{path}", localai::OLLAMA))
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().map_err(|_| "Couldn't open the Local AI engine.".to_string())?;
    if let (Some(body), Some(mut input)) = (body, child.stdin.take()) {
        if input.write_all(body.to_string().as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Couldn't send a check to Local AI.".into());
        }
    } else {
        drop(child.stdin.take());
    }
    let out = localai_tools::output_or_stop(child, stop, Duration::from_secs(secs + 1))
        .map_err(|_| if stop.load(Ordering::Relaxed) { "Check stopped.".into() } else { "A check took too long or the engine stopped.".to_string() })?;
    if !out.status.success() {
        return Err("The Local AI engine couldn't complete the check. It may be busy or short of memory.".into());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|_| "The engine sent an unreadable answer.".to_string())?;
    if !v["error"].is_null() || remote(&v) {
        return Err("The engine did not give a local answer.".into());
    }
    Ok(v)
}

pub fn list(stop: &AtomicBool) -> Result<Vec<Installed>, String> {
    let tags = call("/api/tags", None, 5, stop)?;
    if !tags["models"].is_array() {
        return Err("The list of installed models could not be read.".into());
    }
    Ok(installed(&tags))
}

fn model_in(list: &[Installed], name: &str) -> Option<Installed> {
    list.iter().find(|m| m.name == name).or_else(|| {
        (!name.contains(':')).then(|| format!("{name}:latest")).and_then(|wanted| list.iter().find(|m| m.name == wanted))
    }).cloned()
}

fn tool_schema(name: &str) -> Value {
    let (description, parameters) = match name {
        "evaluate" => ("Evaluate a simple arithmetic expression.", json!({"type":"object","properties":{"expression":{"type":"string"}},"required":["expression"],"additionalProperties":false})),
        "inventory_lookup" => ("Look up the requested quantity of an item.", json!({"type":"object","properties":{"item":{"type":"string"},"quantity":{"type":"integer"}},"required":["item","quantity"],"additionalProperties":false})),
        _ => unreachable!(),
    };
    json!({"type":"function","function":{"name":name,"description":description,"parameters":parameters}})
}

fn body(case: &Case, model: &str, thinking: bool) -> Value {
    let mut request = json!({"model": model, "stream": false,
        "options":{"temperature": 0, "seed": 7, "num_predict": 192},
        "messages":[{"role":"user","content":case.prompt}]});
    if thinking { request["think"] = json!(false); }
    if let Expected::Tool(name, _) = case.expected {
        request["tools"] = json!([tool_schema(name)]);
    }
    // Don't give the answer schema for prose/JSON extraction: we want to
    // measure following the request, not force it to be well formed.
    request
}

fn grade(case: &Case, response: &Value) -> bool {
    if response["done"] != true || response["done_reason"] == "length" {
        return false;
    }
    let m = &response["message"];
    let text = m["content"].as_str().unwrap_or("").trim();
    let calls = m["tool_calls"].as_array();
    match case.expected {
        Expected::Text(want) => calls.is_none_or(|c| c.is_empty()) && text == want,
        Expected::Json(want) => calls.is_none_or(|c| c.is_empty()) && serde_json::from_str::<Value>(text).is_ok_and(|v| v == want()),
        Expected::Tool(name, args) => {
            let Some(calls) = calls.filter(|c| c.len() == 1) else { return false };
            let f = &calls[0]["function"];
            let got = f["arguments"].as_str().and_then(|v| serde_json::from_str::<Value>(v).ok()).unwrap_or_else(|| f["arguments"].clone());
            f["name"] == name && got == args()
        }
    }
}

pub fn run(model: &str, stop: &AtomicBool, progress: &mut dyn FnMut(usize, usize)) -> Result<Report, String> {
    let model = model_in(&list(stop)?, model).ok_or("Choose a model already downloaded to this computer, not an online model.")?;
    let show = call("/api/show", Some(&json!({"model":model.name})), 10, stop)?;
    if remote(&show) { return Err("That model runs remotely. Choose one downloaded to this computer.".into()); }
    let caps = show["capabilities"].as_array().ok_or("The engine couldn't confirm that this model runs locally.")?;
    if !caps.iter().any(|x| x == "completion") {
        return Err("This model doesn't answer text questions.".into());
    }
    let tools = caps.iter().any(|x| x == "tools");
    let thinking = caps.iter().any(|x| x == "thinking");
    let cases = cases();
    let total = cases.len();
    let mut report = Report { version: VERSION, model: model.name.clone(), digest: model.digest.clone(), at: util::now_unix(), cases: Vec::new() };
    progress(0, total);
    for case in cases {
        if stop.load(Ordering::Relaxed) {
            return Err("Check stopped.".into());
        }
        let (passed, millis) = if !tools && matches!(case.expected, Expected::Tool(..)) {
            (None, 0)
        } else {
            let start = Instant::now();
            let response = call("/api/chat", Some(&body(&case, &model.name, thinking)), CASE_TIMEOUT, stop)?;
            (Some(grade(&case, &response)), start.elapsed().as_millis().min(u64::MAX as u128) as u64)
        };
        report.cases.push(CaseResult { name: case.name.into(), category: case.category.into(), passed, millis });
        progress(report.cases.len(), total);
    }
    if stop.load(Ordering::Relaxed) {
        return Err("Check stopped.".into());
    }
    if model_in(&list(stop)?, &model.name).as_ref() != Some(&model) {
        return Err("That model changed during the check. Run it again to get comparable results.".into());
    }
    Ok(report)
}

fn report_path(home: &Path, id: &str) -> Option<PathBuf> {
    Some(localai::data_dir(home).join("model-checks").join(format!("{}.json", digest(id)?)))
}

/// Only complete checks are persisted; one result per model's content digest.
pub fn save(home: &Path, report: &Report) -> util::Result<()> {
    let path = report_path(home, &report.digest).ok_or_else(|| util::Error("The model identity wasn't valid.".into()))?;
    util::write_atomic(&path, &serde_json::to_vec_pretty(report)?, 0o600)
}

pub fn read(home: &Path, id: &str) -> Option<Report> {
    let r: Report = serde_json::from_slice(&std::fs::read(report_path(home, id)?).ok()?).ok()?;
    (r.version == VERSION && r.digest == digest(id)? && r.cases.len() == cases().len()).then_some(r)
}

/// Resolve the current local model digest on demand; a renamed/replaced tag
/// must never make an old check look like it belongs to different weights.
pub fn saved(home: &Path, model: &str, stop: &AtomicBool) -> Option<Report> {
    let m = model_in(&list(stop).ok()?, model)?;
    let mut report = read(home, &m.digest)?;
    report.model = m.name;
    Some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_downloaded_local_model_identifiers_are_accepted() {
        let id = "a".repeat(64);
        let models = installed(&json!({"models":[
            {"name":"small:latest","digest":id,"size":900000000},
            {"name":"alias:latest","digest":id,"size":900000000,"remote_host":"https://example.org"},
            {"name":"small:cloud","digest":id,"size":900000000},
            {"name":"another:latest","digest":id,"size":500},
            {"name":"embed:latest","digest":id,"size":900000000,"capabilities":["embedding"]},
            {"name":"bad","digest":"../bad","size":900000000}
        ]}));
        assert_eq!(models.len(), 1);
        assert_eq!(model_in(&models, "small").unwrap().name, "small:latest");
        assert!(model_in(&models, "small:cloud").is_none());
    }

    #[test]
    fn exact_answers_and_tool_arguments_are_graded_not_just_received() {
        let c = cases();
        let reply = |t: &str| json!({"done":true,"message":{"content":t}});
        assert!(grade(&c[0], &reply("8\n")));
        assert!(!grade(&c[0], &reply("16 minus 3 equals 13")));
        assert!(grade(&c[4], &reply(r#"{"stalls":12,"event":"Amber Bazaar"}"#)));
        assert!(!grade(&c[4], &reply(r#"{"event":"Amber Bazaar","stalls":"12"}"#)));
        assert!(!grade(&c[6], &json!({"done":true,"done_reason":"length","message":{"content":"14"}})));
        let call = |args: Value| json!({"done":true,"message":{"tool_calls":[{"function":{"name":"evaluate","arguments":args}}]}});
        assert!(grade(&c[8], &call(json!({"expression":"21+37"}))));
        assert!(grade(&c[8], &call(json!(r#"{"expression":"21+37"}"#))));
        assert!(!grade(&c[8], &call(json!({"expression":"21+73"}))));
        assert!(!grade(&c[8], &reply("58")));
        assert!(body(&c[0], "m", false)["tools"].is_null());
        assert!(body(&c[0], "m", false).get("think").is_none());
        assert_eq!(body(&c[0], "m", true)["think"], false);
        assert_eq!(body(&c[8], "m", false)["tools"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn persisted_score_reports_skip_unsupported_tools_and_are_versioned() {
        let home = std::env::temp_dir().join(localai::new_id("benchmark-test-"));
        let report = Report { version: VERSION, model: "small".into(), digest: "a".repeat(64), at: 1,
            cases: cases().into_iter().map(|c| CaseResult { name: c.name.into(), category: c.category.into(), passed: if matches!(c.expected, Expected::Tool(..)) { None } else { Some(true) }, millis: 11 }).collect() };
        save(&home, &report).unwrap();
        assert_eq!(read(&home, &report.digest), Some(report.clone()));
        assert!(read(&home, "../bad").is_none());
        assert!(report.words().iter().any(|l| l.contains("not tested")));
        use std::os::unix::fs::PermissionsExt;
        let p = report_path(&home, &report.digest).unwrap();
        assert_eq!(std::fs::metadata(p).unwrap().permissions().mode() & 0o777, 0o600);
        let mut old = report.clone();
        old.version += 1;
        save(&home, &old).unwrap();
        assert!(read(&home, &report.digest).is_none());
        std::fs::remove_dir_all(home).unwrap();
    }
}
