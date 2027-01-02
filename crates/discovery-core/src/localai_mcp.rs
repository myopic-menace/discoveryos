//! MCP tool servers in Local AI (5.126): the ready-made tools that Claude,
//! ChatGPT and most AI apps now share. A server is either a program on this
//! computer (it talks over its standard input and output) or a web address
//! (MCP's "streamable HTTP"). Its list of tools is asked for once, when it is
//! added or refreshed, and kept, so nothing starts up for each question; a
//! program is started only when the model uses one of its tools.

use crate::util;
use serde_json::{json, Value};
use std::io::Write;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const PROTOCOL: &str = "2025-06-18";
const CALL_SECS: u64 = 90;

/// Ready-made servers offered in Settings: (name, what it does, command, what it needs).
pub const READY: [(&str, &str, &str, &str); 4] = [
    ("Web pages", "Reads a whole web page as text when the model wants more than a search result", "uvx mcp-server-fetch", "uv"),
    ("Time zones", "Times and dates anywhere, and converting between time zones", "uvx mcp-server-time", "uv"),
    ("Git", "Looks through the history of a code folder you name", "uvx mcp-server-git", "uv"),
    ("Sequential thinking", "Lets a model write its reasoning out step by step for hard problems", "npx -y @modelcontextprotocol/server-sequential-thinking", "npm"),
];

/// What a ready-made server needs that isn't there yet: the Arch package.
pub fn missing(command: &str) -> Option<&'static str> {
    let prog = words(command).into_iter().next()?;
    let (bin, pkg) = match prog.as_str() {
        "uvx" | "uv" => ("uvx", "uv"),
        "npx" | "npm" => ("npx", "npm"),
        _ => return None,
    };
    (!["/usr/bin", "/usr/local/bin"].iter().any(|d| Path::new(d).join(bin).exists())).then_some(pkg)
}

fn cache_dir(home: &Path) -> PathBuf {
    home.join(".cache/discovery/mcp")
}
fn cache_file(home: &Path, slug: &str) -> PathBuf {
    cache_dir(home).join(format!("{slug}.json"))
}

pub fn is_web(target: &str) -> bool {
    // Plain http only on this computer or the home network, judged by the
    // whole host: the token travels with every request.
    target.starts_with("https://") || (target.starts_with("http://") && !target.contains('@') && crate::localai_tools::home_address(target))
}

/// A command line split into words, with "quoted parts" kept together.
pub fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in s.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if !cur.is_empty() || any {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            (None, c) => cur.push(c),
        }
    }
    if !cur.is_empty() || any {
        out.push(cur);
    }
    out
}

/// The tools a server offers, as kept: (name, description, input schema).
pub fn tools(home: &Path, slug: &str) -> Vec<(String, String, Value)> {
    let v: Value = util::read_opt(&cache_file(home, slug)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    list_of(&v)
}

/// For each tool of a server, by its own name: does it say that it only
/// reads? None when it doesn't say.
pub fn only_reads(home: &Path, slug: &str) -> Vec<(String, Option<bool>)> {
    let v: Value = util::read_opt(&cache_file(home, slug)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    v["tools"].as_array().into_iter().flatten().filter_map(|t| Some((t["name"].as_str()?.to_string(), t["annotations"]["readOnlyHint"].as_bool()))).collect()
}

fn list_of(v: &Value) -> Vec<(String, String, Value)> {
    v["tools"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|t| {
                    let name = t["name"].as_str()?.to_string();
                    let schema = if t["inputSchema"].is_object() { t["inputSchema"].clone() } else { json!({ "type": "object", "properties": {} }) };
                    Some((name, t["description"].as_str().unwrap_or("").to_string(), schema))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Ask a server for its tools and keep the list. Returns how many.
pub fn refresh(home: &Path, slug: &str, target: &str, token: &str) -> std::result::Result<usize, String> {
    let list = session(target, token, &[("tools/list", json!({}))], &AtomicBool::new(false))?.pop().unwrap_or(Value::Null);
    let n = list_of(&list).len();
    if n == 0 {
        return Err("It answered, but offers no tools.".into());
    }
    let dir = cache_dir(home);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    util::write_atomic(&cache_file(home, slug), list.to_string().as_bytes(), 0o600).map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn forget(home: &Path, slug: &str) {
    let _ = std::fs::remove_file(cache_file(home, slug));
}

/// Use one tool: its result as the model should see it.
pub fn call(target: &str, token: &str, tool: &str, args: &Value, stop: &AtomicBool) -> Value {
    match session(target, token, &[("tools/call", json!({ "name": tool, "arguments": args }))], stop) {
        Ok(mut r) => result_of(&r.pop().unwrap_or(Value::Null)),
        // Asked, and no answer: a second try could do it twice.
        Err(e) if e.starts_with("It didn't answer") || e.starts_with("It stopped") => json!({ "error": format!("{e} It may have done it all the same: look first, or tell the person, before doing it again.") }),
        Err(e) => json!({ "error": e }),
    }
}

/// An MCP tool result in plain terms: its text, pictures left out.
pub fn result_of(r: &Value) -> Value {
    let text: Vec<String> = r["content"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|c| match c["type"].as_str() {
                    Some("text") => c["text"].as_str().map(str::to_string),
                    Some("resource") => c["resource"]["text"].as_str().map(str::to_string),
                    Some("image") => Some("(a picture, not shown)".into()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let body = crate::library::clip(&text.join("\n"), 20_000).0;
    if r["isError"].as_bool() == Some(true) {
        json!({ "error": body })
    } else if !r["structuredContent"].is_null() && text.is_empty() {
        r["structuredContent"].clone()
    } else {
        json!({ "result": body })
    }
}

/// Start, say hello, ask each thing in turn, finish: the answers' results.
/// A list that comes in parts (nextCursor) is put together.
fn session(target: &str, token: &str, asks: &[(&str, Value)], stop: &AtomicBool) -> std::result::Result<Vec<Value>, String> {
    if is_web(target) {
        web_session(target, token, asks, stop)
    } else {
        program_session(target, asks, stop)
    }
}

/// Ask, and when the answer is only the first part of a list of tools, ask
/// for the rest of it too (some servers give ten or twenty at a time).
fn whole(method: &str, params: &Value, ask: &mut dyn FnMut(&Value) -> std::result::Result<Value, String>) -> std::result::Result<Value, String> {
    let mut all = ask(params)?;
    if method == "tools/list" {
        for _ in 0..20 {
            let Some(next) = all["nextCursor"].as_str().filter(|c| !c.is_empty()).map(str::to_string) else { break };
            let mut more = ask(&json!({ "cursor": next }))?;
            all["nextCursor"] = more["nextCursor"].take();
            if let (Some(a), Some(b)) = (all["tools"].as_array_mut(), more["tools"].as_array_mut()) {
                a.append(b);
            }
        }
    }
    Ok(all)
}

fn hello() -> Value {
    json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": { "name": "discovery-local-ai", "version": env!("CARGO_PKG_VERSION") } } })
}

fn program_session(command: &str, asks: &[(&str, Value)], stop: &AtomicBool) -> std::result::Result<Vec<Value>, String> {
    let w = words(command);
    let Some(prog) = w.first() else { return Err("There's no command.".into()) };
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
    let mut child = Command::new(prog)
        .args(&w[1..])
        .current_dir(home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| match missing(command) {
            Some(pkg) => format!("It needs {pkg}: sudo pacman -S {pkg}"),
            None => format!("{prog} couldn't be started."),
        })?;
    let mut input = child.stdin.take().ok_or("no input")?;
    let out = child.stdout.take().ok_or("no output")?;
    let err = child.stderr.take();
    let (tx, rx) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        for line in util::lines_of(out) {
            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let errors = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    if let Some(e) = err {
        let errs = errors.clone();
        std::thread::spawn(move || {
            for line in util::lines_of(e) {
                if let Ok(mut g) = errs.lock() {
                    if g.len() < 2000 {
                        g.push_str(&line);
                        g.push('\n');
                    }
                }
            }
        });
    }
    let deadline = Instant::now() + Duration::from_secs(CALL_SECS);
    let mut send = |v: Value| writeln!(input, "{v}").and_then(|_| input.flush()).map_err(|_| "It stopped while starting. Check the command, and try it in a terminal to see what it says.".to_string());
    let wait = |id: u64| -> std::result::Result<Value, String> {
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err("Stopped.".into());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left.min(Duration::from_millis(100))) {
                Err(mpsc::RecvTimeoutError::Timeout) if !left.is_zero() => continue,
                Ok(v) if v["id"].as_u64() == Some(id) && v.get("method").is_none() => {
                    return match v.get("error") {
                        Some(e) if !e.is_null() => Err(e["message"].as_str().unwrap_or("It refused.").to_string()),
                        _ => Ok(v["result"].clone()),
                    };
                }
                // A question from the server (a request of its own) or a notice: not ours.
                Ok(_) => continue,
                Err(mpsc::RecvTimeoutError::Timeout) => return Err(format!("It didn't answer within {CALL_SECS} seconds.")),
                Err(_) => {
                    let said = errors.lock().map(|g| g.trim().to_string()).unwrap_or_default();
                    return Err(if said.is_empty() { "It stopped without answering.".into() } else { format!("It stopped: {}", crate::library::clip(&said, 400).0) });
                }
            }
        }
    };
    let result = (|| {
        send(hello())?;
        wait(0)?;
        send(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        let mut out = Vec::new();
        let mut id = 0u64;
        for (method, params) in asks {
            out.push(whole(method, params, &mut |params| {
                id += 1;
                send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
                wait(id)
            })?);
        }
        Ok(out)
    })();
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// One POST to a web server: (status, session header, body).
fn post(url: &str, token: &str, session: &str, body: &Value, stop: &AtomicBool) -> std::result::Result<(u32, String, String), String> {
    let mut headers = vec!["Content-Type: application/json".to_string(), "Accept: application/json, text/event-stream".to_string(), format!("MCP-Protocol-Version: {PROTOCOL}")];
    if !token.is_empty() {
        headers.push(format!("Authorization: Bearer {}", token.trim()));
    }
    if !session.is_empty() {
        headers.push(format!("Mcp-Session-Id: {session}"));
    }
    let dir = util::runtime_dir().join(crate::localai::new_id("discovery-mcp-"));
    std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| e.to_string())?;
    let head = dir.join("head");
    // The request goes through a file only this person can read: a command
    // line has a length limit and shows in the list of programs.
    let ask = dir.join("ask");
    if let Err(e) = util::write_atomic(&ask, body.to_string().as_bytes(), 0o600) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e.to_string());
    }
    let mut ch = Command::new("curl")
        .args(["-sS", "--connect-timeout", "20", "--max-time", &CALL_SECS.to_string(), "--proto", "=http,https", "-X", "POST", "-H", "@-", "-D"])
        .arg(&head)
        .args(["--data-binary", &format!("@{}", ask.display()), "-w", "\n%{http_code}", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "curl is missing.".to_string())?;
    if let Some(mut i) = ch.stdin.take() {
        let _ = i.write_all(headers.join("\n").as_bytes());
    }
    let o = crate::localai_tools::output_or_stop(ch, stop, Duration::from_secs(CALL_SECS + 5)).map_err(|_| if stop.load(Ordering::Relaxed) { "Stopped.".to_string() } else { format!("It didn't answer within {CALL_SECS} seconds.") });
    let heads = std::fs::read_to_string(&head).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    let o = o?;
    if !o.status.success() {
        // Reached, and then silent or cut off.
        if matches!(o.status.code(), Some(28 | 52 | 56)) {
            return Err("It didn't answer in time.".into());
        }
        return Err("It couldn't be reached. Check the address and the internet connection.".into());
    }
    let out = String::from_utf8_lossy(&o.stdout).into_owned();
    let (text, code) = out.rsplit_once('\n').unwrap_or((&out, "0"));
    let sid = heads.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("mcp-session-id")).map(|(_, v)| v.trim().to_string())).unwrap_or_default();
    Ok((code.trim().parse().unwrap_or(0), sid, text.to_string()))
}

/// The answer with this id, from a JSON body or an event stream.
pub fn answer_in(body: &str, id: u64) -> Option<Value> {
    let pick = |v: Value| -> Option<Value> { (v["id"].as_u64() == Some(id) && v.get("method").is_none()).then_some(v) };
    if let Ok(v) = serde_json::from_str::<Value>(body.trim()) {
        return match v {
            Value::Array(a) => a.into_iter().find_map(pick),
            v => pick(v),
        };
    }
    body.lines().filter_map(|l| l.strip_prefix("data:")).filter_map(|d| serde_json::from_str::<Value>(d.trim()).ok()).find_map(pick)
}

fn web_session(url: &str, token: &str, asks: &[(&str, Value)], stop: &AtomicBool) -> std::result::Result<Vec<Value>, String> {
    let (code, sid, body) = post(url, token, "", &hello(), stop)?;
    match code {
        200 => {}
        401 | 403 => return Err("It refused the key. Check the token.".into()),
        404 | 405 => return Err("Nothing there speaks MCP. Check the address (it often ends in /mcp).".into()),
        c => return Err(format!("It answered with an error ({c}).")),
    }
    answer_in(&body, 0).ok_or("It didn't answer the hello.")?;
    let _ = post(url, token, &sid, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }), stop);
    let mut out = Vec::new();
    let mut id = 0u64;
    for (method, params) in asks {
        out.push(whole(method, params, &mut |params| {
            id += 1;
            let (code, _, body) = post(url, token, &sid, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }), stop)?;
            let v = answer_in(&body, id).ok_or_else(|| format!("It didn't answer ({code})."))?;
            match v.get("error").filter(|e| !e.is_null()) {
                Some(e) => Err(e["message"].as_str().unwrap_or("It refused.").to_string()),
                None => Ok(v["result"].clone()),
            }
        })?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    #[test]
    fn command_lines_split_like_a_shell() {
        assert_eq!(words("npx -y @x/server \"/home/me/My Notes\" ''"), vec!["npx", "-y", "@x/server", "/home/me/My Notes", ""]);
        assert_eq!(words("  uvx   mcp-server-time "), vec!["uvx", "mcp-server-time"]);
        assert!(is_web("https://example.com/mcp") && is_web("http://127.0.0.1:8000/mcp") && !is_web("http://127.0.0.1.example.com/mcp") && !is_web("http://localhost.example.com/mcp") && !is_web("http://example.com/mcp") && !is_web("uvx x"));
    }

    #[test]
    fn a_program_that_prints_an_odd_letter_is_still_heard() {
        let at = std::env::temp_dir().join(format!("discovery-mcp-odd-{}.sh", std::process::id()));
        std::fs::write(&at, r#"printf 'caf\351 is up\n'; printf 'caf\351\n' >&2
while read -r l; do case $l in
*initialize\"*) echo '{"id":0,"result":{}}';;
*tools/list*) echo '{"id":1,"result":{"tools":[{"name":"a"}]}}';;
esac; done"#).unwrap();
        let r = session(&format!("sh {}", at.display()), "", &[("tools/list", json!({}))], &AtomicBool::new(false));
        let _ = std::fs::remove_file(&at);
        assert_eq!(r.unwrap()[0]["tools"][0]["name"], "a");
    }

    #[test]
    fn answers_are_found_in_json_or_an_event_stream() {
        assert_eq!(answer_in("{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"ok\":1}}", 1).unwrap()["result"]["ok"], 1);
        let sse = "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\ndata: {\"jsonrpc\":\"2.0\",\"id\":2,\"result\":{\"tools\":[]}}\n\n";
        assert!(answer_in(sse, 2).unwrap()["result"]["tools"].is_array());
        assert!(answer_in(sse, 3).is_none());
    }

    #[test]
    fn tool_results_read_plainly() {
        let r = json!({ "content": [{ "type": "text", "text": "12:00 in Tokyo" }, { "type": "image", "data": "..." }] });
        assert_eq!(result_of(&r)["result"], "12:00 in Tokyo\n(a picture, not shown)");
        assert_eq!(result_of(&json!({ "content": [{ "type": "text", "text": "no such zone" }], "isError": true }))["error"], "no such zone");
    }

    #[test]
    fn a_call_without_an_answer_is_not_called_unreached() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/mcp", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut r = BufReader::new(s);
                let (mut head, mut long) = (String::new(), 0);
                while r.read_line(&mut head).unwrap_or(0) > 2 {
                    let h = head.to_lowercase();
                    long = h.strip_prefix("content-length:").and_then(|n| n.trim().parse().ok()).unwrap_or(long);
                    head.clear();
                }
                let mut body = vec![0; long];
                let _ = std::io::Read::read_exact(&mut r, &mut body);
                let v: Value = serde_json::from_slice(&body).unwrap_or_default();
                // It does the job, and the connection ends before the answer.
                if v["method"] == "tools/call" {
                    continue;
                }
                let a = json!({ "jsonrpc": "2.0", "id": v["id"], "result": {} }).to_string();
                let _ = write!(r.get_mut(), "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{a}", a.len());
            }
        });
        let e = call(&url, "", "book", &json!({}), &AtomicBool::new(false));
        assert!(e["error"].as_str().unwrap().contains("may have done it"), "{e}");
        let e = call("http://127.0.0.1:1/mcp", "", "book", &json!({}), &AtomicBool::new(false));
        assert!(e["error"].as_str().unwrap().contains("couldn't be reached"), "{e}");
    }

    /// A stand-in server program: says hello, lists one tool, answers a call.
    #[test]
    fn a_program_server_is_listed_and_used() {
        let dir = std::env::temp_dir().join(format!("discovery-mcp-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("server.py");
        std::fs::write(&script, r#"import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" not in m: continue
    if m["method"] == "initialize": r = {"protocolVersion": "2025-06-18", "capabilities": {"tools": {}}, "serverInfo": {"name": "t"}}
    elif m["method"] == "tools/list" and "cursor" in m.get("params", {}): r = {"tools": [{"name": "whisper"}]}
    elif m["method"] == "tools/list": r = {"nextCursor": "2", "tools": [{"name": "shout", "description": "Says it loudly", "inputSchema": {"type": "object", "properties": {"words": {"type": "string"}}}}]}
    elif m["method"] == "tools/call": r = {"content": [{"type": "text", "text": m["params"]["arguments"]["words"].upper()}]}
    print(json.dumps({"log": "noise"}), flush=True)
    print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": r}), flush=True)
"#).unwrap();
        let cmd = format!("python3 -I {}", script.display());
        let home = dir.join("home");
        assert_eq!(refresh(&home, "shouter", &cmd, ""), Ok(2), "both parts of the list");
        let t = tools(&home, "shouter");
        assert_eq!(t[0].0, "shout");
        assert_eq!(call(&cmd, "", "shout", &json!({ "words": "hello" }), &AtomicBool::new(false))["result"], "HELLO");
        assert!(call("/nonexistent/server", "", "x", &json!({}), &AtomicBool::new(false))["error"].as_str().unwrap().contains("couldn't be started"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
