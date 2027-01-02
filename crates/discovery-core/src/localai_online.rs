//! Online models from any service the person has a key for (5.124): ChatGPT
//! (OpenAI), DeepSeek, Google Gemini, OpenRouter, Mistral, xAI Grok, Groq, or
//! any other service that speaks the same "chat completions" language (a
//! model server on another computer counts too). Claude keeps its own
//! place (claude.rs, Ground Control › AI helpers).
//!
//! Nothing here is used unless the person adds a service and picks its
//! models; Auto never sends anything online; a chat only goes online when
//! the person picks an online model (and says yes to the question) or presses
//! "Ask another model" under an answer.
//!
//! Where things are kept:
//!   ~/.config/discovery/online.json           the services and the models picked
//!   ~/.config/discovery/keys/SERVICE.key      each key, readable only by the person
//!   ~/.local/share/discovery/local-ai/online-usage.json   words used, by month
//!
//! A key never appears on a command line: curl reads the headers from its
//! standard input (localai::stream_lines).

use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A service there is a ready-made entry for: (id, name, address, where to get a key).
pub const PRESETS: [(&str, &str, &str, &str); 8] = [
    ("openai", "ChatGPT (OpenAI)", "https://api.openai.com/v1", "platform.openai.com/api-keys"),
    ("deepseek", "DeepSeek", "https://api.deepseek.com/v1", "platform.deepseek.com/api_keys"),
    ("gemini", "Google Gemini", "https://generativelanguage.googleapis.com/v1beta/openai", "aistudio.google.com/apikey"),
    ("openrouter", "OpenRouter (many models)", "https://openrouter.ai/api/v1", "openrouter.ai/keys"),
    ("mistral", "Mistral", "https://api.mistral.ai/v1", "console.mistral.ai/api-keys"),
    ("xai", "xAI Grok", "https://api.x.ai/v1", "console.x.ai"),
    ("groq", "Groq", "https://api.groq.com/openai/v1", "console.groq.com/keys"),
    ("other", "Another service", "", "Its address ends in /v1 for most services"),
];

/// How much of a chat to send a service's models, in tokens: a safe size for
/// the smallest ones each offers (a model server at home may keep far less in
/// mind than the big services).
pub fn room(service: &str) -> usize {
    match service.split('-').next().unwrap_or("") {
        "gemini" => 180_000,
        "openai" | "xai" | "mistral" | "openrouter" => 110_000,
        "deepseek" | "groq" => 100_000,
        _ => 24_000,
    }
}

/// Services that report the words used at the end of a streamed answer
/// when asked; the others refuse unknown fields, so they aren't asked.
const USAGE_IN_STREAM: [&str; 5] = ["openai", "deepseek", "openrouter", "xai", "groq"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Service {
    /// "openai", … or "other-2" for a second service of one's own.
    pub id: String,
    pub name: String,
    pub url: String,
    /// The models to offer in Local AI's model menu.
    #[serde(default)]
    pub models: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Online {
    #[serde(default)]
    pub services: Vec<Service>,
}

fn conf(home: &Path) -> PathBuf {
    home.join(".config/discovery/online.json")
}
fn key_path(home: &Path, id: &str) -> PathBuf {
    home.join(".config/discovery/keys").join(format!("{}.key", safe(id)))
}
fn usage_path(home: &Path) -> PathBuf {
    crate::localai::data_dir(home).join("online-usage.json")
}

fn safe(id: &str) -> String {
    let s: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    if s.is_empty() { "x".into() } else { s }
}

pub fn load(home: &Path) -> Online {
    crate::localai_mend::object(&conf(home))
}

/// Each change is made to the list as it is now: two windows each put back
/// what the other had taken away.
fn turn(home: &Path) -> Result<fs::File> {
    Ok(crate::localai_mend::turn(&conf(home).with_extension("lock"))?)
}

pub fn save(home: &Path, o: &Online) -> Result<()> {
    if let Some(d) = conf(home).parent() {
        fs::create_dir_all(d)?;
    }
    util::write_atomic(&conf(home), serde_json::to_string_pretty(o)?.as_bytes(), 0o600)
}

pub fn key(home: &Path, id: &str) -> Option<String> {
    util::read_opt(&key_path(home, id)).map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
}

pub(crate) fn save_key(home: &Path, id: &str, k: &str) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let p = key_path(home, id);
    let d = p.parent().expect("keys folder");
    fs::create_dir_all(d)?;
    fs::set_permissions(d, fs::Permissions::from_mode(0o700))?;
    util::write_atomic(&p, k.trim().as_bytes(), 0o600)
}

pub(crate) fn forget_key(home: &Path, id: &str) {
    let _ = fs::remove_file(key_path(home, id));
}

/// A key as pasted: no spaces or line breaks inside, and not obviously
/// something else (a whole sentence, an address).
pub fn key_looks_right(k: &str) -> bool {
    let k = k.trim();
    k.len() >= 16 && k.len() <= 400 && !k.chars().any(|c| c.is_whitespace() || c.is_control()) && !k.contains("://")
}

/// A service address: https (or http on this computer or the home network).
pub fn url_looks_right(u: &str) -> bool {
    let u = u.trim();
    // The whole host is looked at, not how the address begins:
    // http://10.example.com is on the internet, and the key would go there
    // for anyone on the way to read.
    let local = u.starts_with("http://") && !u.contains('@') && crate::localai_tools::home_address(u);
    (u.starts_with("https://") || local) && !u.contains(char::is_whitespace) && u.len() < 300
}

// ---------------------------------------------------------------- talking to a service

fn headers(k: &str) -> Vec<String> {
    vec![format!("Authorization: Bearer {k}"), "content-type: application/json".to_string()]
}

/// GET with the key in a header given to curl on standard input.
fn get(url: &str, k: &str, secs: u32) -> std::result::Result<(u32, String), String> {
    use std::io::Write;
    let mut child = Command::new("curl")
        .args(["-sS", "--max-time", &secs.to_string(), "-H", "@-", "-w", "\n%{http_code}", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "curl is missing.".to_string())?;
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(headers(k).join("\n").as_bytes());
    }
    let o = child.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err("The service couldn't be reached. Check the internet connection and the address.".into());
    }
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    let (body, code) = out.rsplit_once('\n').unwrap_or((&out, "0"));
    Ok((code.trim().parse().unwrap_or(0), body.to_string()))
}

/// Models that chat, from a service's list (pictures, speech and the like left out).
pub fn chat_models(list: &Value) -> Vec<String> {
    let skip = ["embed", "whisper", "tts", "dall-e", "image", "moderation", "audio", "realtime", "transcribe", "search-preview", "babbage", "davinci", "rerank", "guard", "ocr", "sora", "veo", "imagen"];
    let mut v: Vec<String> = list["data"]
        .as_array()
        .or_else(|| list["models"].as_array())
        .map(|a| a.iter().filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str())).map(|s| s.trim_start_matches("models/").to_string()).collect())
        .unwrap_or_default();
    v.retain(|m| !m.is_empty() && !skip.iter().any(|s| m.to_lowercase().contains(s)));
    v.sort();
    v.dedup();
    v
}

/// Two models ticked to start with, so a new service is useful at once:
/// the service's main ones where known, else its newest full-size ones.
pub fn suggested(id: &str, offered: &[String]) -> Vec<String> {
    let known: &[&str] = match id {
        "deepseek" => &["deepseek-chat", "deepseek-reasoner"],
        _ => &[],
    };
    let mut v: Vec<String> = known.iter().filter(|k| offered.iter().any(|o| o == *k)).map(|k| k.to_string()).collect();
    if v.is_empty() {
        let small = ["mini", "nano", "lite", "small", "tiny", "preview", "exp", "-8b", "-3b", "-1b", "instruct", "codex", "oss"];
        let mut big: Vec<&String> = offered.iter().filter(|m| !small.iter().any(|w| m.to_lowercase().contains(w)) && !dated(m)).collect();
        // Newest first: higher numbers sort later, so go from the end.
        big.sort_by(|a, b| natural(b).cmp(&natural(a)));
        v = big.into_iter().take(2).cloned().collect();
    }
    v
}

/// A dated copy of a model (gpt-x-2026-11-01, model-0613): the plain name is
/// the one that keeps up to date.
fn dated(m: &str) -> bool {
    let parts: Vec<&str> = m.split('-').collect();
    parts.iter().any(|p| p.len() == 4 && p.starts_with("20") && p.chars().all(|c| c.is_ascii_digit()))
        || parts.last().is_some_and(|p| p.len() == 4 && p.chars().all(|c| c.is_ascii_digit()))
}

/// A sort key that puts gpt-10 after gpt-9.
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    let mut num = String::new();
    let mut word = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !word.is_empty() {
                out.push((0, std::mem::take(&mut word)));
            }
            num.push(c);
        } else {
            if !num.is_empty() {
                out.push((num.parse().unwrap_or(0), String::new()));
                num.clear();
            }
            word.push(c);
        }
    }
    if !num.is_empty() {
        out.push((num.parse().unwrap_or(0), String::new()));
    }
    if !word.is_empty() {
        out.push((0, word));
    }
    out
}

/// Plain words for an error answer from a service.
pub fn error_words(name: &str, code: u32, body: &str) -> String {
    let said = serde_json::from_str::<Value>(body).ok().and_then(|v| {
        let e = if v.is_array() { v[0]["error"].clone() } else { v["error"].clone() };
        e["message"].as_str().or_else(|| e.as_str()).map(str::to_string).or_else(|| v["message"].as_str().map(str::to_string))
    });
    match code {
        401 | 403 => format!("{name} didn't accept the key. Check it was copied whole, or make a new one."),
        402 => format!("{name} says the account has no credit left."),
        404 => format!("{name} doesn't know that address or model."),
        429 => format!("{name} says too much was asked at once, or the account's limit is reached. Try again in a minute."),
        _ => match said {
            Some(s) => format!("{name} said: {}", crate::library::clip(&s, 300).0),
            None => format!("{name} didn't answer properly (code {code})."),
        },
    }
}

/// Connect a service: check the key by asking for its model list. Returns
/// the models it offers (the person then picks which to show).
pub fn connect(home: &Path, id: &str, name: &str, url: &str, k: &str) -> std::result::Result<Vec<String>, String> {
    if !key_looks_right(k) {
        return Err("That doesn't look like a key. Copy the whole key, with nothing else.".into());
    }
    let url = url.trim().trim_end_matches('/');
    if !url_looks_right(url) {
        return Err("The address should start with https://.".into());
    }
    let (code, body) = get(&format!("{url}/models"), k.trim(), 20)?;
    if code != 200 {
        return Err(error_words(name, code, &body));
    }
    let models = chat_models(&serde_json::from_str(&body).unwrap_or(Value::Null));
    if models.is_empty() {
        return Err(format!("{name} answered, but lists no models that chat."));
    }
    save_key(home, id, k).map_err(|e| format!("The key couldn't be saved: {e}"))?;
    let _turn = turn(home).map_err(|e| format!("The settings couldn't be saved: {e}"))?;
    let mut o = load(home);
    match o.services.iter_mut().find(|s| s.id == id) {
        Some(s) => {
            s.name = name.to_string();
            s.url = url.to_string();
            s.models.retain(|m| models.contains(m));
        }
        None => o.services.push(Service { id: id.to_string(), name: name.to_string(), url: url.to_string(), models: Vec::new() }),
    }
    save(home, &o).map_err(|e| format!("The settings couldn't be saved: {e}"))?;
    Ok(models)
}

/// The models a connected service offers now (for changing the picks).
pub fn offered(home: &Path, id: &str) -> std::result::Result<Vec<String>, String> {
    let o = load(home);
    let s = o.services.iter().find(|s| s.id == id).ok_or("That service isn't connected.")?;
    let k = key(home, id).ok_or("Its key is missing: connect it again.")?;
    let (code, body) = get(&format!("{}/models", s.url), &k, 20)?;
    if code != 200 {
        return Err(error_words(&s.name, code, &body));
    }
    Ok(chat_models(&serde_json::from_str(&body).unwrap_or(Value::Null)))
}

pub fn set_models(home: &Path, id: &str, models: Vec<String>) -> Result<()> {
    let _turn = turn(home)?;
    let mut o = load(home);
    if let Some(s) = o.services.iter_mut().find(|s| s.id == id) {
        s.models = models;
    }
    save(home, &o)
}

/// Take a service away, with its key.
pub fn remove(home: &Path, id: &str) -> Result<()> {
    let _turn = turn(home)?;
    let mut o = load(home);
    o.services.retain(|s| s.id != id);
    save(home, &o)?;
    let _ = fs::remove_file(key_path(home, id));
    Ok(())
}

/// A free id for another service of one's own ("other", "other-2", …).
pub fn new_id(home: &Path, preset: &str) -> String {
    let o = load(home);
    if preset != "other" {
        return preset.to_string();
    }
    (1..).map(|n| if n == 1 { "other".to_string() } else { format!("other-{n}") }).find(|id| !o.services.iter().any(|s| &s.id == id)).unwrap_or_else(|| "other".into())
}

// ---------------------------------------------------------------- models in Local AI

pub const PREFIX: &str = "online:";

/// The model id Local AI keeps for a service's model: "online:openai/gpt-5".
pub fn model_id(service: &str, model: &str) -> String {
    format!("{PREFIX}{service}/{model}")
}

/// (service id, the service's own model name), for an id from model_id.
pub fn split(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix(PREFIX)?.split_once('/')
}

/// The online models picked, as (id, name shown) for Local AI's model menu.
pub fn picked(home: &Path) -> Vec<(String, String)> {
    let o = load(home);
    let mut out = Vec::new();
    for s in &o.services {
        if key(home, &s.id).is_none() {
            continue;
        }
        let short = s.name.split(" (").next().unwrap_or(&s.name).to_string();
        for m in &s.models {
            out.push((model_id(&s.id, m), format!("{m} \u{00b7} {short}")));
        }
    }
    out
}

/// Where to send a chat for an online model: (address, headers, service name,
/// whether it reports usage when asked).
pub fn endpoint(home: &Path, id: &str) -> std::result::Result<(String, Vec<String>, String, bool, String), String> {
    let (sid, model) = split(id).ok_or("That isn't an online model.")?;
    let o = load(home);
    let s = o.services.iter().find(|s| s.id == sid).ok_or("That service has been taken away. Pick another model.")?;
    let k = key(home, sid).ok_or_else(|| format!("The key for {} is missing. Add it again in Settings \u{203a} Models.", s.name))?;
    let url = if cfg!(debug_assertions) { std::env::var("DISCOVERY_TEST_ONLINE_API").unwrap_or_else(|_| s.url.clone()) } else { s.url.clone() };
    Ok((format!("{url}/chat/completions"), headers(&k), s.name.clone(), USAGE_IN_STREAM.contains(&sid) || sid.starts_with("test"), model.to_string()))
}

// ---------------------------------------------------------------- words used

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub month: String,
    /// Service id → (words in, words out), in tokens.
    #[serde(default)]
    pub used: std::collections::BTreeMap<String, (u64, u64)>,
}

pub fn usage(home: &Path) -> Usage {
    let u: Usage = util::read_opt(&usage_path(home)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if u.month == crate::claude::this_month() { u } else { Usage { month: crate::claude::this_month(), ..Default::default() } }
}

pub fn add_usage(home: &Path, service: &str, input: u64, output: u64) {
    let _turn = crate::localai_mend::turn(&usage_path(home).with_extension("lock"));
    let mut u = usage(home);
    let e = u.used.entry(service.to_string()).or_insert((0, 0));
    e.0 += input;
    e.1 += output;
    if let Some(d) = usage_path(home).parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = util::write_atomic(&usage_path(home), serde_json::to_string(&u).unwrap_or_default().as_bytes(), 0o600);
}

/// "About 41,000 words this month" for a service.
pub fn usage_words(home: &Path, service: &str) -> String {
    let (i, o) = usage(home).used.get(service).copied().unwrap_or((0, 0));
    if i + o == 0 {
        return "Not used this month".into();
    }
    let words = ((i + o) as f64 * 0.75).round() as u64;
    format!("About {} words this month", grouped(words))
}

/// 1950 → "1,950".
fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The body sent for one round of a chat, in the chat completions language.
pub fn body(model: &str, msgs: &[Value], tools: &Value, usage: bool) -> Value {
    let mut b = json!({ "model": model, "messages": msgs, "stream": true });
    if tools.as_array().is_some_and(|t| !t.is_empty()) {
        b["tools"] = tools.clone();
    }
    if usage {
        b["stream_options"] = json!({ "include_usage": true });
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let h = std::env::temp_dir().join(format!("online-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        fs::create_dir_all(&h).unwrap();
        h
    }

    #[test]
    fn keys_and_addresses_are_checked() {
        assert!(key_looks_right("sk-proj-abcdefghijklmnop1234"));
        assert!(!key_looks_right("sk-abc def ghi jkl mno pqr"));
        assert!(!key_looks_right("short"));
        assert!(!key_looks_right("https://api.openai.com/v1/abc"));
        assert!(url_looks_right("https://api.deepseek.com/v1"));
        assert!(url_looks_right("http://192.168.1.20:1234/v1"));
        assert!(url_looks_right("http://localhost:11434/v1") && url_looks_right("http://studio.local:1234/v1"));
        for bad in ["http://example.com/v1", "http://10.example.com/v1", "http://localhost.example.com/v1", "http://172.99.0.1/v1", "http://127.0.0.1@example.com/v1"] {
            assert!(!url_looks_right(bad), "{bad}");
        }
    }

    #[test]
    fn a_damaged_list_keeps_the_other_services() {
        let h = home("damaged");
        let s = |id: &str| Service { id: id.into(), name: id.into(), url: "https://a.example/v1".into(), models: vec!["m".into()] };
        save(&h, &Online { services: vec![s("openai"), s("groq"), s("xai")] }).unwrap();
        let t = fs::read_to_string(conf(&h)).unwrap();
        fs::write(conf(&h), t.replacen("\"id\": \"groq\"", "\"id\": \"gr", 1)).unwrap();
        set_models(&h, "openai", vec!["new".into()]).unwrap();
        let ids: Vec<String> = load(&h).services.into_iter().map(|s| s.id).collect();
        assert!(ids.contains(&"openai".to_string()) && ids.contains(&"xai".to_string()), "{ids:?}");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn model_lists_keep_only_chat_models() {
        let v = json!({ "data": [{ "id": "gpt-5.2" }, { "id": "text-embedding-3-large" }, { "id": "whisper-1" }, { "id": "gpt-image-1" }, { "id": "deepseek-chat" }, { "id": "gpt-5.2" }] });
        assert_eq!(chat_models(&v), vec!["deepseek-chat", "gpt-5.2"]);
        let g = json!({ "data": [{ "id": "models/gemini-3-pro" }, { "id": "models/text-embedding-004" }] });
        assert_eq!(chat_models(&g), vec!["gemini-3-pro"]);
    }

    #[test]
    fn ids_split_back_and_unknown_ones_do_not() {
        let id = model_id("openrouter", "deepseek/deepseek-r2");
        assert_eq!(split(&id), Some(("openrouter", "deepseek/deepseek-r2")));
        assert_eq!(split("claude-opus-5-5"), None);
    }

    #[test]
    fn errors_read_in_plain_words() {
        assert!(error_words("DeepSeek", 401, "{}").contains("didn't accept the key"));
        assert!(error_words("OpenAI", 400, r#"{"error":{"message":"Bad thing"}}"#).contains("OpenAI said: Bad thing"));
        assert!(error_words("Gemini", 400, r#"[{"error":{"message":"Nope"}}]"#).contains("Nope"));
        assert!(error_words("X", 500, "oops").contains("code 500"));
    }

    #[test]
    fn services_keys_and_picks_are_kept_privately() {
        let h = home("keep");
        save(&h, &Online { services: vec![Service { id: "deepseek".into(), name: "DeepSeek".into(), url: "https://api.deepseek.com/v1".into(), models: vec!["deepseek-chat".into()] }] }).unwrap();
        // No key yet: nothing is offered.
        assert!(picked(&h).is_empty());
        save_key(&h, "deepseek", "sk-1234567890abcdef1234").unwrap();
        assert_eq!(picked(&h), vec![("online:deepseek/deepseek-chat".to_string(), "deepseek-chat \u{00b7} DeepSeek".to_string())]);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(key_path(&h, "deepseek")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(conf(&h)).unwrap().permissions().mode() & 0o777, 0o600);
        let (url, hs, name, usage, model) = endpoint(&h, "online:deepseek/deepseek-chat").unwrap();
        assert!(url.ends_with("/chat/completions") && hs[0].starts_with("Authorization: Bearer sk-") && name == "DeepSeek" && usage && model == "deepseek-chat");
        assert_eq!(new_id(&h, "other"), "other");
        remove(&h, "deepseek").unwrap();
        assert!(picked(&h).is_empty() && !key_path(&h, "deepseek").exists());
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_new_service_starts_with_its_main_models_ticked() {
        let ds = vec!["deepseek-chat".to_string(), "deepseek-coder".into(), "deepseek-reasoner".into()];
        assert_eq!(suggested("deepseek", &ds), vec!["deepseek-chat", "deepseek-reasoner"]);
        let oa: Vec<String> = ["gpt-4o", "gpt-5-mini", "gpt-9", "gpt-10", "gpt-10-2026-11-01", "gpt-10-nano"].iter().map(|x| x.to_string()).collect();
        assert_eq!(suggested("openai", &oa), vec!["gpt-10", "gpt-9"]);
        assert!(suggested("other", &[]).is_empty());
    }

    #[test]
    fn usage_adds_up_by_service() {
        let h = home("usage");
        add_usage(&h, "openai", 1000, 300);
        add_usage(&h, "openai", 1000, 300);
        assert_eq!(usage(&h).used["openai"], (2000, 600));
        assert!(usage_words(&h, "openai").starts_with("About 1,950"));
        assert_eq!(usage_words(&h, "deepseek"), "Not used this month");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn the_body_asks_for_usage_only_where_it_is_understood() {
        let b = body("m", &[json!({"role":"user","content":"hi"})], &json!([]), false);
        assert!(b.get("stream_options").is_none() && b.get("tools").is_none());
        let b = body("m", &[], &json!([{"type":"function"}]), true);
        assert_eq!(b["stream_options"]["include_usage"], true);
        assert!(b["tools"].is_array());
    }
}
