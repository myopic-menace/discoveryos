//! Looking at a page Local AI made, before the person does (build 5.137):
//! the web browser that is on the computer opens it without a window, with
//! no way out to the internet, and says what went wrong: a script that
//! stopped, a button that does nothing but fail, text wider than a phone,
//! words that can't be read against what's behind them. The model gets that
//! list and puts it right. The same way of opening a page also turns it into
//! a picture (infographics) or a PDF (documents, with no office app needed).
//!
//! It speaks WebDriver BiDi, the browser's own way of being driven, over a
//! plain connection to this computer only. Zen comes with every DiscoveryOS;
//! Firefox and LibreWolf work the same. Each run has a settings folder of its
//! own that goes afterwards, so the person's browser is never touched.

use crate::util;
use serde_json::{json, Value};
use std::fs;
use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// Longest one look may take, starting the browser included.
const LIMIT: Duration = Duration::from_secs(60);

/// What the look at a page found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    /// In plain words, for the model to put right.
    pub problems: Vec<String>,
    /// How it looks (a PNG): the whole of a sheet, sharp enough to print or
    /// zoom into; the first screenful of a page to use.
    pub picture: Vec<u8>,
    /// The same, small, for a model that sees.
    pub small: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Size {
    /// A page to use: checked at a phone's size too, with every button pressed.
    Screen,
    /// The same, made for a phone only.
    Phone,
    /// A drawing of a set width, such as an infographic.
    Sheet(u32),
}

#[derive(Debug, Clone, PartialEq)]
enum App {
    Program(String),
    Flatpak(&'static str),
}

const FLATPAKS: [&str; 3] = ["app.zen_browser.zen", "org.mozilla.firefox", "io.gitlab.librewolf-community"];

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(PathBuf::from).filter(|h| h.is_dir())
}

fn browser() -> Option<App> {
    // Browsers refuse to start as root in someone else's home.
    use std::os::unix::fs::MetadataExt;
    // SAFETY: geteuid only reads who this is.
    if unsafe { libc::geteuid() } == 0 && home().and_then(|h| fs::metadata(h).ok()).is_some_and(|m| m.uid() != 0) {
        return None;
    }
    if let Some(p) = std::env::var_os("DISCOVERY_PAGE_BROWSER") {
        return Some(App::Program(p.to_string_lossy().into_owned())).filter(|_| !p.is_empty());
    }
    let h = home()?;
    if util::have("flatpak") {
        if let Some(id) = FLATPAKS.into_iter().find(|id| util::flatpak_app_installed(Path::new("/"), Some(&h), id)) {
            return Some(App::Flatpak(id));
        }
    }
    ["zen-browser", "firefox", "librewolf"].into_iter().find(|p| util::have(p)).map(|p| App::Program(p.into()))
}

/// Is there a browser that can look at pages?
pub fn available() -> bool {
    browser().is_some()
}

/// The browser's settings for a look: nothing asked, nothing fetched, no way
/// to the internet (every address goes to a proxy that isn't there).
const PREFS: &str = r#"user_pref("network.proxy.type", 1);
user_pref("network.proxy.http", "127.0.0.1");
user_pref("network.proxy.http_port", 9);
user_pref("network.proxy.ssl", "127.0.0.1");
user_pref("network.proxy.ssl_port", 9);
user_pref("network.proxy.socks", "127.0.0.1");
user_pref("network.proxy.socks_port", 9);
user_pref("network.proxy.socks_remote_dns", true);
user_pref("network.proxy.no_proxies_on", "");
user_pref("network.proxy.allow_hijacking_localhost", true);
user_pref("network.dns.disabled", true);
user_pref("media.peerconnection.enabled", false);
user_pref("network.captive-portal-service.enabled", false);
user_pref("network.connectivity-service.enabled", false);
user_pref("app.update.enabled", false);
user_pref("app.normandy.enabled", false);
user_pref("extensions.update.enabled", false);
user_pref("datareporting.policy.dataSubmissionEnabled", false);
user_pref("toolkit.telemetry.enabled", false);
user_pref("browser.shell.checkDefaultBrowser", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("browser.startup.page", 0);
user_pref("browser.aboutwelcome.enabled", false);
user_pref("zen.welcome-screen.seen", true);
user_pref("termsofuse.bypassNotification", true);
user_pref("remote.active-protocols", 1);
user_pref("media.autoplay.default", 0);
user_pref("media.autoplay.blocking_policy", 0);
"#;

/// A browser with no window, being driven. Everything goes when it's dropped.
struct Session {
    child: Child,
    flatpak: Option<&'static str>,
    work: PathBuf,
    ws: Ws,
    n: u64,
    context: String,
    /// Script errors the page has had, in the browser's words, and the line
    /// of the page each came from (counted from 0).
    errors: Vec<(String, Option<usize>)>,
    until: Instant,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.ws.send(&json!({ "id": 999_999, "method": "browser.close", "params": {} }).to_string());
        let end = Instant::now() + Duration::from_secs(4);
        while Instant::now() < end && matches!(self.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(50));
        }
        stop(&mut self.child, self.flatpak);
        let _ = fs::remove_dir_all(&self.work);
    }
}

/// End a browser this module started, with everything it started itself. The
/// browser runs in a process group of its own, so the person's isn't touched.
fn stop(child: &mut Child, _flatpak: Option<&str>) {
    if matches!(child.try_wait(), Ok(None)) {
        // SAFETY: the child was started as the head of its own group.
        unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// A folder an app store app can be given (it can't see the computer's /tmp).
fn scratch() -> std::io::Result<PathBuf> {
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let base = match home() {
        Some(h) => h.join(".cache/discovery/pages"),
        None => util::runtime_dir().join("discovery-pages"),
    };
    fs::create_dir_all(&base)?;
    // Folders a stopped program left behind (older than an hour) go.
    if let Ok(rd) = fs::read_dir(&base) {
        for e in rd.flatten() {
            if e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a > Duration::from_secs(3600)) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
    let d = base.join(format!("{}-{}-{}", std::process::id(), util::now_unix(), SEQ.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir_all(d.join("profile"))?;
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(&base, fs::Permissions::from_mode(0o700));
    Ok(d)
}

impl Session {
    fn start(html: &str) -> Result<Session, String> {
        use std::os::unix::process::CommandExt;
        let app = browser().ok_or("there's no browser to look at it with")?;
        let work = scratch().map_err(|e| e.to_string())?;
        let profile = work.join("profile");
        let put = fs::write(profile.join("user.js"), PREFS).and_then(|_| fs::write(work.join("page.html"), html));
        if let Err(e) = put {
            let _ = fs::remove_dir_all(&work);
            return Err(e.to_string());
        }
        let (mut c, flatpak) = match &app {
            App::Program(p) => (Command::new(p), None),
            App::Flatpak(id) => {
                let mut c = Command::new("flatpak");
                c.args(["run", "--die-with-parent"]).arg(format!("--filesystem={}", work.display())).arg(id);
                (c, Some(*id))
            }
        };
        c.args(["--headless", "--no-remote", "--new-instance", "--profile"]).arg(&profile).args(["--remote-debugging-port", "0", "about:blank"]);
        c.env("MOZ_HEADLESS", "1").env("MOZ_CRASHREPORTER_DISABLE", "1");
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
        // Nobody would ever close it otherwise, and it can't be seen.
        if flatpak.is_none() {
            util::die_with_us(&mut c);
        }
        let mut child = match c.spawn() {
            Ok(c) => c,
            Err(e) => {
                let _ = fs::remove_dir_all(&work);
                return Err(e.to_string());
            }
        };
        let until = Instant::now() + LIMIT;
        // The browser writes where it listens into its settings folder.
        let port_file = profile.join("WebDriverBiDiServer.json");
        let ws = loop {
            let port = fs::read(&port_file).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v["ws_port"].as_u64());
            if let Some(ws) = port.and_then(|p| Ws::connect(p as u16, "/session").ok()) {
                break ws;
            }
            let gone = !matches!(child.try_wait(), Ok(None));
            if gone || Instant::now() + Duration::from_secs(20) > until {
                stop(&mut child, flatpak);
                let _ = fs::remove_dir_all(&work);
                return Err("the browser didn't start".into());
            }
            std::thread::sleep(Duration::from_millis(80));
        };
        let mut s = Session { child, flatpak, work, ws, n: 0, context: String::new(), errors: Vec::new(), until };
        s.call("session.new", json!({ "capabilities": {} }))?;
        s.call("session.subscribe", json!({ "events": ["log.entryAdded"] }))?;
        let t = s.call("browsingContext.getTree", json!({}))?;
        s.context = t["contexts"][0]["context"].as_str().ok_or("the browser has no page")?.to_string();
        // Boxes that wait for an answer would hold everything up.
        s.call("script.addPreloadScript", json!({ "functionDeclaration": "() => { window.alert = () => {}; window.confirm = () => true; window.prompt = (q, d) => d || '1'; window.print = () => {}; window.open = () => null; }" }))?;
        Ok(s)
    }

    /// Ask the browser for something and wait for its answer.
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.n += 1;
        let id = self.n;
        self.ws.send(&json!({ "id": id, "method": method, "params": params }).to_string()).map_err(|e| e.to_string())?;
        loop {
            let left = self.until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("took too long".into());
            }
            let v: Value = match self.ws.read(left) {
                Ok(t) => serde_json::from_str(&t).unwrap_or(Value::Null),
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => return Err("took too long".into()),
                Err(e) => return Err(format!("{method}: {e}")),
            };
            if v["method"] == "log.entryAdded" && v["params"]["type"] == "javascript" && v["params"]["level"] == "error" {
                let p = &v["params"];
                let line = p["stackTrace"]["callFrames"][0]["lineNumber"].as_u64().map(|l| l as usize);
                let e = (p["text"].as_str().unwrap_or("a script error").to_string(), line);
                if !self.errors.contains(&e) {
                    self.errors.push(e);
                }
            }
            if v["id"].as_u64() == Some(id) {
                return if v["type"] == "error" { Err(v["message"].as_str().unwrap_or("the browser refused").to_string()) } else { Ok(v["result"].clone()) };
            }
        }
    }

    fn view(&mut self, w: u32, h: u32, scale: f32) -> Result<(), String> {
        let c = self.context.clone();
        self.call("browsingContext.setViewport", json!({ "context": c, "viewport": { "width": w, "height": h }, "devicePixelRatio": scale })).map(|_| ())
    }

    fn open(&mut self) -> Result<(), String> {
        let url = crate::office::file_url(&self.work.join("page.html"));
        let c = self.context.clone();
        self.call("browsingContext.navigate", json!({ "context": c, "url": url, "wait": "complete" }))?;
        // Things that draw themselves in just after opening.
        std::thread::sleep(Duration::from_millis(700));
        Ok(())
    }

    /// Run a script in the page that gives back a list of sentences.
    fn list(&mut self, js: &str) -> Result<Vec<String>, String> {
        let c = self.context.clone();
        let v = self.call("script.evaluate", json!({ "expression": js, "target": { "context": c }, "awaitPromise": true }))?;
        let t = v["result"]["value"].as_str().unwrap_or("[]");
        Ok(serde_json::from_str(t).unwrap_or_default())
    }

    fn shot(&mut self, whole: bool) -> Result<Vec<u8>, String> {
        let c = self.context.clone();
        let v = self.call("browsingContext.captureScreenshot", json!({ "context": c, "origin": if whole { "document" } else { "viewport" } }))?;
        unbase64(v["data"].as_str().unwrap_or("")).filter(|b| !b.is_empty()).ok_or_else(|| "no picture came back".into())
    }
}

/// Clipped words, words that can't be read, an empty page.
const READ: &str = r#"(() => {
  const out = [];
  const seen = e => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return (!e.checkVisibility || e.checkVisibility()) && r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && +s.opacity > 0.1; };
  const say = e => '“' + e.textContent.trim().replace(/\s+/g, ' ').slice(0, 40) + '”';
  const rgb = c => { const m = c.match(/[\d.]+/g); return m ? m.map(Number) : [0, 0, 0, 0]; };
  const lum = c => { const f = v => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); }; return 0.2126 * f(c[0]) + 0.7152 * f(c[1]) + 0.0722 * f(c[2]); };
  const behind = e => { for (let p = e; p; p = p.parentElement) { const s = getComputedStyle(p); if (s.backgroundImage !== 'none' || s.position === 'absolute' && p !== e) return null; const c = rgb(s.backgroundColor); if (c.length < 4 || c[3] > 0.95) return c; if (c[3] > 0) return null; } return [255, 255, 255]; };
  if (!document.body || (document.body.innerText.trim() === '' && !document.querySelector('canvas,svg,img,input,button,video'))) return JSON.stringify(['The page is empty: nothing shows on it.']);
  if (window.noPicture?.size) { out.push('There is no picture called ' + [...window.noPicture].map(n => '“' + n + '”').join(', ') + ': every one of those shows the same stand-in. Take a name from the list of icon(\'name\'), or words.'); window.noPicture.clear(); }
  let pale = 0, cut = 0;
  const boxes = [];
  for (const e of document.querySelectorAll('body *')) {
    if (e.closest('svg') || !seen(e)) continue;
    const words = [...e.childNodes].some(n => n.nodeType === 3 && n.textContent.trim().length > 1);
    if (!words) continue;
    const s = getComputedStyle(e);
    // Where the words themselves are, not their box.
    let stuck = false;
    for (let p = e; p; p = p.parentElement) if (/fixed|sticky/.test(getComputedStyle(p).position)) stuck = true;
    if (!stuck && boxes.length < 300) for (const n of e.childNodes) if (n.nodeType === 3 && n.textContent.trim().length > 1) {
      const g = document.createRange(); g.selectNodeContents(n);
      for (const r of g.getClientRects()) if (r.width > 8 && r.height > 6) boxes.push([e, r]);
    }
    if (cut < 3 && (s.overflowX === 'hidden' || s.overflowX === 'clip') && s.textOverflow !== 'ellipsis' && e.scrollWidth > e.clientWidth + 3 && e.clientWidth > 20) { cut++; out.push('The text ' + say(e) + ' is cut off: it is wider than its box.'); }
    const fill = rgb(s.webkitTextFillColor || s.color), b = behind(e);
    // Half see-through words are as pale as what shows through them; words
    // that aren't painted at all have a picture or a gradient in them.
    if (pale < 4 && b && !(fill.length > 3 && fill[3] === 0)) {
      const o = fill.length > 3 ? fill[3] : 1, x = lum([0, 1, 2].map(i => fill[i] * o + b[i] * (1 - o))), y = lum(b), c = (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
      if (c < 2.2) { pale++; out.push('The text ' + say(e) + ' can hardly be read: its color is too close to its background.'); }
    }
  }
  const pairs = new Set();
  for (let i = 0; i < boxes.length && pairs.size < 3; i++) for (let j = i + 1; j < boxes.length && pairs.size < 3; j++) {
    const [a, p] = boxes[i], [b, q] = boxes[j];
    if (a === b || a.contains(b) || b.contains(a)) continue;
    const w = Math.min(p.right, q.right) - Math.max(p.left, q.left), h = Math.min(p.bottom, q.bottom) - Math.max(p.top, q.top);
    if (w < 8 || h < 5 || w * h < 0.2 * Math.min(p.width * p.height, q.width * q.height)) continue;
    // Words hidden under a card aren't seen on top of each other.
    const top = document.elementFromPoint((Math.max(p.left, q.left) + w / 2), (Math.max(p.top, q.top) + h / 2));
    if (top && top !== a && top !== b && !top.contains(a) && !top.contains(b)) continue;
    pairs.add('The text ' + say(a) + ' and the text ' + say(b) + ' are on top of each other. Give each its own place.');
  }
  out.push(...pairs);
  for (const i of document.images) if (i.complete && i.naturalWidth === 0 && out.length < 9) out.push('A picture does not show: ' + (i.getAttribute('src') || '').slice(0, 60) + '. Draw it with SVG or CSS in the page instead.');
  return JSON.stringify(out);
})()"#;

/// How a problem with the page's code starts.
pub const ERROR: &str = "Script error:";

/// Scripts the browser can't read at all, and where. What it counts lines in
/// has two of its own in front.
const SYNTAX: &str = r#"(() => {
  const out = [];
  for (const s of document.scripts) {
    if (s.src || (s.type && !/javascript/.test(s.type))) continue;
    try { new Function(s.textContent); } catch (e) {
      const l = s.textContent.split('\n')[e.lineNumber - 3];
      const at = l === undefined ? '' : ' at “' + l.slice(Math.max(0, e.columnNumber - 25), e.columnNumber + 5).trim() + '” in this line: ' + l.trim().slice(0, 240);
      out.push('Script error: ' + e.message + at + '. Until this is put right, none of this script runs.');
    }
  }
  return JSON.stringify(out);
})()"#;

/// Is the screen a quiet one? It counts what there is at once: bright
/// buttons, buttons on a line, boxes, sentences the app itself wrote, words
/// said twice (docs/QUIET-SCREENS.md). Where the kit puts it right by itself
/// there is nothing to tell.
const QUIET: &str = r#"(() => {
  const out = [], D = document, main = D.getElementById('screen') || D.body;
  const seen = e => { const r = e.getBoundingClientRect(), s = getComputedStyle(e); return (!e.checkVisibility || e.checkVisibility()) && r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && +s.opacity > 0.1; };
  const words = e => (e.innerText || e.getAttribute('aria-label') || e.value || '').trim().replace(/\s+/g, ' '), q = s => '“' + (s.length > 60 ? s.slice(0, 58) + '…' : s) + '”';
  const all = (s, of) => [...(of || main).querySelectorAll(s)].filter(seen), some = l => [...new Set(l)].slice(0, 6).map(q).join(', ');
  const kit = !!window.addScreen; if (!kit && (all('input,select,textarea,button', D.body).length < 4 || words(D.body).split(' ').length > 400)) return '[]'; const out1 = (kitWay, other) => kit ? kitWay : other;
  const inside = '.item,li,tr,.list,.chips,.fold,nav,header,footer,[role=alert],.empty,.field,fieldset,dialog', code = [...D.scripts].filter(s => !s.src).map(s => s.textContent).join('\n');
  const bright = [...new Set(all('.btn.main').filter(b => !b.closest('.empty,dialog')).map(words))];
  if (bright.length > 1) out.push(bright.length + ' bright buttons at once (' + some(bright) + '). Keep \'main\' for the one that matters most, the others plain.');
  const loose = all('button,[role=button],a.button,a.btn,input[type=button]').filter(b => !b.closest(inside) && words(b).length > 2).map(words);
  if (new Set(loose).size > 5) out.push(loose.length + ' buttons at once (' + some(loose) + '). Keep the ones used every day, ' + out1('the others go in a menu([...]) in actions, or in a fold(...).', 'the others go behind one button with three dots, or in a <details>.'));
  for (const r of all('.item,li,tr')) { const b = all('button,a.btn,input[type=button]', r).filter(b => b.closest('.item,li,tr') === r && !b.matches('.why,.dots,.item')); if (b.length > 2) { out.push(b.length + ' buttons on one line (' + some(b.map(b => b.getAttribute('aria-label') || words(b))) + '). Keep one, the others go in ' + out1('more:[...].', 'a menu behind three dots.')); break; } }
  const cards = all('.card,.stats,section,article').filter(c => !c.parentElement.closest('.card,section,article') && !c.querySelector('canvas,img,video'));
  if (cards.length > 4) out.push(cards.length + ' boxes on one screen (' + some(cards.map(c => words(c.querySelector('h2,h3') || c).slice(0, 30))) + '). Show what matters now; ' + out1('put the others in one list, a fold(...) for each.', 'put the others in one list, a <details> for each.'));
  // Long sentences that stand in the code: explanations, not what the person wrote.
  const flat = code.replace(/\s+/g, ' '), told = [];
  for (const e of all('p,div,span,small,li,label,h2,h3')) {
    if (e.closest('[role=alert],.wrong,dialog,details,article') || [...e.children].some(c => !/^(B|I|EM|STRONG|A|CODE|SPAN|BR)$/.test(c.tagName))) continue;
    const t = words(e), w = t.split(' '); if (w.length < 13 || told.some(x => x.includes(t) || t.includes(x))) continue;
    if (w.some((_, i) => i + 7 <= w.length && flat.includes(w.slice(i, i + 7).join(' ')))) told.push(t);
  }
  if (told.length) out.push('An explanation stands on the screen: ' + some(told) + '. Leave it out, use a clearer name, or ' + out1('put it in info(...).', 'put it behind a small i.') + ' A warning about losing something may stay.');
  const heads = all('h1,h2,h3', D.body).filter(h => !h.closest('dialog')).map(words), twice = heads.filter((h, i) => h && heads.findIndex(x => x.toLowerCase() === h.toLowerCase()) < i);
  if (twice.length) out.push('Said twice: ' + some(twice) + '. Once is enough.');
  const boxes = all('input,select,textarea').filter(e => !e.closest('.rows,table') && !['checkbox', 'radio', 'range'].includes(e.type)); if (kit && boxes.length > 6) out.push(boxes.length + ' boxes to fill in stand on the screen. Ask in a form(...) that opens from a button.');
  if (!kit) {
    if (boxes.length > 6) out.push(boxes.length + ' boxes to fill in at once (' + some(boxes.map(b => (b.labels && b.labels[0] ? words(b.labels[0]) : b.name || b.id || '').slice(0, 30)).filter(Boolean)) + '). Keep the ones that differ each time; the others, with their usual value filled in, go in a <details> named \u201cMore details\u201d.');
    const long = all('label').map(l => words(l)).filter(t => t.split(' ').length > 8); if (long.length) out.push('A label that explains: ' + some(long) + '. Only a name and its unit, like \u201cWindows\u201d; the usual value stands in the box already.');
    const face = all('h1,h2,h3,button,label,th', D.body).map(words).filter(t => /\p{Extended_Pictographic}/u.test(t) && /\p{L}/u.test(t)); if (face.length) out.push('Emoji beside words: ' + some(face) + '. The words are enough.');
  }
  return JSON.stringify(out.slice(0, 3));
})()"#;

/// How a screen is laid out, in a few words: for everything that is made
/// without the ready parts of Forge (docs/QUIET-SCREENS.md).
pub const CALM: &str = "Keep its screens quiet. One line for each thing, its name on the left and one short value on the right; things of a kind in one list, no card for each. One bright button on a screen and at most one button on a line; edit, delete and other rare things behind three dots. No sentences that explain the app, and nothing said twice. Details, history and settings are lines that open when pressed. A form asks for at most 5 things, the others wait under \u{201c}More details\u{201d}. What is late, missing or wrong is never hidden. Names of 1 to 3 words; an empty screen is one line and one button.";

/// What a quiet screen would do differently begins so, after the screen's name.
pub const TOO_MUCH: &str = "Too much at once: ";

/// Wider than a phone's screen?
const PHONE: &str = r#"(() => {
  const w = document.documentElement.clientWidth;
  if (document.documentElement.scrollWidth <= w + 4) return '[]';
  let worst = null, far = w + 4;
  for (const e of document.querySelectorAll('body *')) { const r = e.getBoundingClientRect(); if (r.right > far && r.width > 0 && getComputedStyle(e).position !== 'fixed') { far = r.right; worst = e; } }
  const name = worst ? worst.tagName.toLowerCase() + (worst.id ? '#' + worst.id : worst.classList.length ? '.' + worst.classList[0] : '') : 'something';
  return JSON.stringify(['On a phone the page is wider than the screen, so it scrolls sideways (' + name + ' sticks out). Make it fit 390 pixels.']);
})()"#;

/// Press every button once: what they set off shows up as script errors.
const PRESS: &str = r#"(async () => {
  addEventListener('submit', e => e.preventDefault(), true);
  addEventListener('click', e => { const a = e.target.closest && e.target.closest('a[href]'); if (a && !a.getAttribute('href').startsWith('#')) e.preventDefault(); }, true);
  let n = 0;
  for (const b of [...document.querySelectorAll('button,[onclick],input[type=button],input[type=submit],[role=button]')].slice(0, 60)) {
    if (!b.isConnected || b.disabled) continue;
    b.click();
    if (++n % 10 === 0) await new Promise(r => setTimeout(r, 30));
  }
  await new Promise(r => setTimeout(r, 400));
  return '[]';
})()"#;

/// What the page asks the internet for. It must work without: it's made to
/// be used offline.
pub fn from_outside(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let low = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(i) = low[at..].find("//").map(|i| i + at) {
        at = i + 2;
        let before = &low[..i];
        let before = before.strip_suffix("https:").or(before.strip_suffix("http:")).unwrap_or(before);
        let before = before.trim_end_matches(['"', '\'', ' ']);
        let tag_at = before.rfind('<').unwrap_or(0);
        let tag = &before[tag_at..];
        let loads = before.ends_with("url(")
            || before.ends_with("@import")
            || (before.ends_with("src=") && !tag.starts_with("<a"))
            || (before.ends_with("href=") && tag.starts_with("<link") && !tag.contains("canonical"))
            || before.ends_with("fetch(")
            || (tag.starts_with("<script") && before.ends_with("from"));
        if loads {
            let end = html[i..].find(['"', '\'', ')', ' ', '>', '\n']).map(|n| n + i).unwrap_or(html.len());
            let host = html[i + 2..end].split('/').next().unwrap_or("").to_string();
            if !host.is_empty() && !out.contains(&host) {
                out.push(host);
            }
        }
    }
    out
}

/// Look at a page: what's wrong with it, and how it looks.
pub fn look(html: &str, size: Size) -> Result<Look, String> {
    let mut s = Session::start(html)?;
    let mut l = Look::default();
    match size {
        Size::Sheet(w) => {
            s.view(w, 600, 2.0)?;
            s.open()?;
            l.problems = s.list(READ)?;
            l.picture = s.shot(true)?;
            s.view(w, 600, 0.7)?;
            l.small = s.shot(true).unwrap_or_default();
        }
        Size::Screen | Size::Phone => {
            if size == Size::Phone { s.view(412, 860, 1.0)? } else { s.view(1200, 800, 0.7)? }
            s.open()?;
            l.problems = s.list(READ)?;
            l.small = s.shot(false).unwrap_or_default();
            l.picture = l.small.clone();
            let much = s.list(QUIET).unwrap_or_default();
            s.view(390, 780, 1.0)?;
            std::thread::sleep(Duration::from_millis(150));
            l.problems.extend(s.list(PHONE)?);
            l.problems.extend(much.into_iter().map(|x| format!("{TOO_MUCH}{x}")));
            // A button that never comes back would hold this up to the limit.
            s.until = s.until.min(Instant::now() + Duration::from_secs(12));
            if matches!(s.list(PRESS), Err(e) if e == "took too long") {
                l.problems.push("Pressing one of the buttons makes the page stop responding (a loop that never ends).".into());
            }
        }
    }
    // The browser doesn't say where a script can't be read, and no model finds
    // one stray brace in a long page without being told.
    let mut errs = s.list(SYNTAX).unwrap_or_default();
    let found = !errs.is_empty();
    errs.extend(s.errors.iter().filter(|e| !(found && e.0.starts_with("SyntaxError"))).map(|(e, line)| {
        let code: String = line.and_then(|l| html.lines().nth(l)).unwrap_or("").trim().chars().take(140).collect();
        if code.is_empty() { format!("{ERROR} {e}") } else { format!("{ERROR} {e}, in this line: {code}") }
    }));
    errs.truncate(5);
    l.problems.splice(0..0, errs);
    Ok(l)
}

/// The name of the check in which an app is used in no order at all.
pub const AT_RANDOM: &str = "used at random";

/// What came of trying an app out (see `try_out`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tried {
    /// Script errors, and the line of the page each came from (from 0).
    pub errors: Vec<(String, Option<usize>)>,
    /// Scripts that can't be read at all: the script's name, and why.
    pub unread: Vec<String>,
    /// Tests that didn't pass: the test, why, and lines of the page it came by.
    pub failed: Vec<(String, String, Vec<usize>)>,
    pub passed: Vec<String>,
    /// What a person would trip over, in plain words.
    pub looks: Vec<String>,
    /// Each main screen (a PNG), as it is after the last test.
    pub pictures: Vec<Vec<u8>>,
    /// A button that never comes back, or a page that stopped answering.
    pub stuck: Option<String>,
}

/// Which scripts can't be read, by the name in data-file.
const UNREAD: &str = r#"(() => {
  const out = [];
  for (const s of document.scripts) {
    if (s.src || (s.type && !/javascript/.test(s.type))) continue;
    try { new Function(s.textContent); } catch (e) {
      const l = s.textContent.split('\n')[e.lineNumber - 3];
      // A browser stops at what comes after `await` and names a bracket.
      const why = /\bawait\s/.test(l || '') && !/\basync\b/.test(l) ? "`await` stands in a function that isn't async: write `async` in front of that function" : e.message;
      out.push((s.dataset.file || 'a script') + ', line ' + Math.max(1, e.lineNumber - 3) + ': ' + why + (l === undefined ? '' : ', at ' + l.trim().slice(0, 200)));
    }
  }
  return JSON.stringify(out);
})()"#;

/// Go to the next main screen of an app made with the kit: its name.
fn to_screen(n: usize) -> String {
    format!("(() => {{ for (const d of document.querySelectorAll('dialog[open]')) d.close(); const b = document.querySelectorAll('#nav button')[{n}]; if (!b) return '[]'; b.click(); return JSON.stringify([b.innerText.trim()]); }})()")
}

/// Only open a page: scripts that can't be read, errors, or nothing on it.
pub fn opens(html: &str) -> Result<Tried, String> {
    let mut s = Session::start(html)?;
    s.view(412, 860, 1.0)?;
    s.open()?;
    let mut t = Tried { unread: s.list(UNREAD)?, ..Default::default() };
    if t.unread.is_empty() {
        t.errors = std::mem::take(&mut s.errors);
        // A font that lies in a file of its own isn't here.
        t.errors.retain(|e| !e.0.starts_with("downloadable font"));
        let empty = "JSON.stringify(document.body && (document.body.innerText.trim() || document.querySelector('canvas,input,button,video')) ? [] : ['The page is empty: nothing shows on it.'])";
        t.stuck = s.list(empty)?.pop();
    }
    Ok(t)
}

/// Try an app out the way a person would: every test on a fresh page with
/// nothing kept, then opened again with what the last test left, then a look
/// at every main screen on a wide window and on a phone, then every button.
pub fn try_out(html: &str, phone: bool, stop: &std::sync::atomic::AtomicBool) -> Result<Tried, String> {
    let mut s = Session::start(html)?;
    s.until = Instant::now() + Duration::from_secs(40);
    let mut t = Tried::default();
    let wide = |s: &mut Session| if phone { s.view(412, 860, 1.0) } else { s.view(1200, 800, 0.8) };
    wide(&mut s)?;
    s.open()?;
    t.unread = s.list(UNREAD)?;
    if !t.unread.is_empty() {
        return Ok(t);
    }
    t.errors = std::mem::take(&mut s.errors);
    if !t.errors.is_empty() {
        return Ok(t);
    }
    let clear = "(async () => { localStorage.clear(); await new Promise(y => { const r = indexedDB.deleteDatabase('files'); r.onsuccess = r.onerror = r.onblocked = y; }); return '[]'; })()";
    let names = s.list("window.TRY ? TRY.names() : '[]'")?;
    for (i, name) in names.iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        s.until = Instant::now() + Duration::from_secs(20);
        s.list(clear)?;
        s.open()?;
        match s.list(&format!("TRY.run({i})")) {
            Ok(f) if f.len() == 3 => {
                let lines = f[2].split(' ').filter_map(|l| l.parse::<usize>().ok()).map(|l| l.saturating_sub(1)).collect();
                t.failed.push((name.clone(), f[1].clone(), lines));
            }
            Ok(_) => t.passed.push(name.clone()),
            Err(e) if e == "took too long" => {
                t.stuck = Some(format!("During the test \u{201c}{name}\u{201d} the page stopped answering (a loop that never ends)."));
                return Ok(t);
            }
            Err(e) => return Err(e),
        }
        // Errors a test itself reported aren't told twice.
        let mut errs = std::mem::take(&mut s.errors);
        errs.retain(|e| !t.failed.iter().any(|f| e.0.contains(&f.1) || f.1.contains(&e.0)) && !t.errors.contains(e));
        t.errors.extend(errs);
    }
    // Opened again with what was kept: what breaks only the second time.
    s.until = Instant::now() + Duration::from_secs(45);
    s.open()?;
    let mut again = std::mem::take(&mut s.errors);
    again.retain(|e| !t.errors.contains(e));
    t.errors.extend(again.into_iter().map(|(e, l)| (format!("{e} (when the app is opened again with entries kept)"), l)));
    let mut n = 0;
    loop {
        let name = s.list(&to_screen(n))?;
        if name.is_empty() && n > 0 || n > 7 {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
        let on = name.first().map(|x| format!("On the screen \u{201c}{x}\u{201d}: ")).unwrap_or_default();
        let mut l = s.list(READ)?;
        l.extend(s.list(QUIET)?.into_iter().map(|x| format!("{TOO_MUCH}{x}")));
        t.pictures.push(s.shot(false).unwrap_or_default());
        s.view(390, 780, 1.0)?;
        std::thread::sleep(Duration::from_millis(120));
        l.extend(s.list(PHONE)?);
        wide(&mut s)?;
        t.looks.extend(l.into_iter().map(|p| format!("{on}{p}")));
        if name.is_empty() {
            break;
        }
        n += 1;
    }
    if t.errors.is_empty() {
        for seed in [7, 1234] {
            if stop.load(Ordering::Relaxed) {
                return Err("stopped".into());
            }
            s.until = Instant::now() + Duration::from_secs(20);
            s.list(clear)?;
            s.open()?;
            match s.list(&format!("window.TRY ? TRY.play({seed}, 2500) : '[]'")) {
                Ok(f) if f.len() == 3 => {
                    let lines = f[2].split(' ').filter_map(|l| l.parse::<usize>().ok()).map(|l| l.saturating_sub(1)).collect();
                    t.failed.push((AT_RANDOM.into(), f[1].clone(), lines));
                    break;
                }
                Ok(_) => {}
                Err(e) if e == "took too long" => {
                    t.stuck = Some("When it was used at random for a while, the page stopped answering (a loop that never ends).".into());
                    return Ok(t);
                }
                Err(e) => return Err(e),
            }
        }
        s.errors.clear();
    }
    for k in 0..n.max(1) {
        s.until = Instant::now() + Duration::from_secs(12);
        s.list(&to_screen(k))?;
        if matches!(s.list(PRESS), Err(e) if e == "took too long") {
            t.stuck = Some("Pressing one of the buttons makes the page stop answering (a loop that never ends).".into());
            break;
        }
    }
    let late = std::mem::take(&mut s.errors);
    t.errors.extend(late.into_iter().filter(|e| !e.0.contains("showModal")).map(|(e, l)| (format!("{e} (when every button is pressed in turn)"), l)));
    Ok(t)
}

/// A square of a page, for an icon (a PNG twice as many dots across).
pub fn icon(html: &str, width: u32) -> Result<Vec<u8>, String> {
    let mut s = Session::start(html)?;
    s.view(width, width, 2.0)?;
    s.open()?;
    s.shot(false)
}

/// The page as a PDF. `whole`: one page as big as the page itself (an
/// infographic); else sheets of paper.
pub fn pdf(html: &str, whole: Option<u32>) -> Result<Vec<u8>, String> {
    print(html, whole, false)
}

/// One sheet lying down, to its very edges.
pub fn pdf_lying(html: &str) -> Result<Vec<u8>, String> {
    print(html, None, true)
}

fn print(html: &str, whole: Option<u32>, lying: bool) -> Result<Vec<u8>, String> {
    let mut s = Session::start(html)?;
    s.view(whole.unwrap_or(900), 800, 1.0)?;
    s.open()?;
    let cm = |px: f64| px * 2.54 / 96.0;
    let (w, h, m) = match whole {
        Some(w) => {
            let tall = s.list("JSON.stringify([String(Math.ceil(document.documentElement.scrollHeight))])")?.first().and_then(|t| t.parse::<f64>().ok()).unwrap_or(1080.0);
            (cm(w as f64), cm(tall + 2.0), 0.0)
        }
        None if letter_paper() => (21.59, 27.94, 2.0),
        None => (21.0, 29.7, 2.0),
    };
    let (w, h, m) = if lying { (h, w, 0.0) } else { (w, h, m) };
    let c = s.context.clone();
    let v = s.call("browsingContext.print", json!({ "context": c, "background": true, "shrinkToFit": whole.is_none(), "page": { "width": w, "height": h }, "margin": { "top": m, "bottom": m, "left": m, "right": m } }))?;
    unbase64(v["data"].as_str().unwrap_or("")).filter(|b| b.starts_with(b"%PDF")).ok_or_else(|| "no PDF came back".into())
}

/// Letter paper (North America and a few more), else A4.
pub fn letter_paper() -> bool {
    let l = ["LC_ALL", "LC_PAPER", "LANG"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty())).unwrap_or_default();
    ["_US", "_CA", "_MX", "_PH", "_CO", "_CL", "_PR"].iter().any(|c| l.contains(c))
}

pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for b in s.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

// ---------------------------------------------------------------- the connection

/// Read, again when a signal (another program ending) cuts in.
fn read_some(s: &mut impl std::io::Read, to: &mut [u8]) -> std::io::Result<usize> {
    loop {
        match s.read(to) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            r => return r,
        }
    }
}

/// A WebSocket to this computer: just enough of one to talk to the browser.
struct Ws {
    s: TcpStream,
    buf: Vec<u8>,
}

/// More than any page's picture; beyond it something is wrong.
const MOST: usize = 256 << 20;

impl Ws {
    fn connect(port: u16, path: &str) -> std::io::Result<Ws> {
        let mut s = TcpStream::connect(("127.0.0.1", port))?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        s.set_write_timeout(Some(Duration::from_secs(10)))?;
        let _ = s.set_nodelay(true);
        write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ZGlzY292ZXJ5b3MtcGFnZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n")?;
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        let head = loop {
            if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                break i + 4;
            }
            let n = read_some(&mut s, &mut chunk)?;
            if n == 0 || buf.len() > 65_536 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            buf.extend_from_slice(&chunk[..n]);
        };
        if !buf.starts_with(b"HTTP/1.1 101") {
            return Err(std::io::ErrorKind::ConnectionRefused.into());
        }
        buf.drain(..head);
        Ok(Ws { s, buf })
    }

    fn frame(&mut self, op: u8, data: &[u8]) -> std::io::Result<()> {
        let mut f = vec![0x80 | op];
        match data.len() {
            n if n < 126 => f.push(0x80 | n as u8),
            n if n < 65_536 => {
                f.push(0x80 | 126);
                f.extend((n as u16).to_be_bytes());
            }
            n => {
                f.push(0x80 | 127);
                f.extend((n as u64).to_be_bytes());
            }
        }
        // Browsers refuse a message without a mask. It only matters to proxies
        // in between, and there are none here, so any will do.
        const MASK: [u8; 4] = [0x37, 0xfa, 0x21, 0x3d];
        f.extend(MASK);
        f.extend(data.iter().enumerate().map(|(i, b)| b ^ MASK[i % 4]));
        self.s.write_all(&f)
    }

    fn send(&mut self, t: &str) -> std::io::Result<()> {
        self.frame(1, t.as_bytes())
    }

    /// The next whole message.
    fn read(&mut self, wait: Duration) -> std::io::Result<String> {
        let until = Instant::now() + wait;
        let mut whole = Vec::new();
        loop {
            let (op, last, data) = self.next_frame(until)?;
            match op {
                0..=2 => {
                    whole.extend(data);
                    if whole.len() > MOST {
                        return Err(std::io::ErrorKind::InvalidData.into());
                    }
                    if last {
                        return Ok(String::from_utf8_lossy(&whole).into_owned());
                    }
                }
                8 => return Err(std::io::ErrorKind::ConnectionAborted.into()),
                9 => self.frame(10, &data)?,
                _ => {}
            }
        }
    }

    fn next_frame(&mut self, until: Instant) -> std::io::Result<(u8, bool, Vec<u8>)> {
        self.fill(2, until)?;
        let (op, last) = (self.buf[0] & 15, self.buf[0] & 0x80 != 0);
        let (head, len) = match self.buf[1] & 127 {
            126 => {
                self.fill(4, until)?;
                (4, u16::from_be_bytes([self.buf[2], self.buf[3]]) as usize)
            }
            127 => {
                self.fill(10, until)?;
                (10, u64::from_be_bytes(self.buf[2..10].try_into().expect("eight bytes")) as usize)
            }
            n => (2, n as usize),
        };
        if len > MOST {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        self.fill(head + len, until)?;
        let data = self.buf[head..head + len].to_vec();
        self.buf.drain(..head + len);
        Ok((op, last, data))
    }

    fn fill(&mut self, n: usize, until: Instant) -> std::io::Result<()> {
        let mut chunk = vec![0u8; 65_536];
        while self.buf.len() < n {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            self.s.set_read_timeout(Some(left))?;
            let got = read_some(&mut self.s, &mut chunk)?;
            if got == 0 {
                return Err(std::io::ErrorKind::UnexpectedEof.into());
            }
            self.buf.extend_from_slice(&chunk[..got]);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_back_to_bytes() {
        assert_eq!(unbase64("aGVsbG8=").unwrap(), b"hello");
        assert_eq!(unbase64("aGVsbG8h").unwrap(), b"hello!");
        assert!(unbase64("a*b").is_none());
    }

    #[test]
    fn what_a_page_fetches_is_found_and_links_are_not() {
        let h = r#"<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Inter"><script src='//cdn.jsdelivr.net/npm/chart.js'></script>
            <a href="https://example.org/">a link</a> // a comment
            <style>b{background:url(https://img.example.com/x.png)}</style><svg xmlns="http://www.w3.org/2000/svg"></svg>"#;
        assert_eq!(from_outside(h), ["fonts.googleapis.com", "cdn.jsdelivr.net", "img.example.com"]);
    }

    /// What's wrong with pages you name: DISCOVERY_LOOK_AT="a.html b.html"
    #[test]
    #[ignore = "looks at pages you name"]
    fn pages_you_name() {
        for f in std::env::var("DISCOVERY_LOOK_AT").expect("DISCOVERY_LOOK_AT").split_whitespace() {
            eprintln!("{f}: {:#?}", look(&std::fs::read_to_string(f).unwrap(), Size::Phone).unwrap().problems);
        }
    }

    /// With a real browser (DISCOVERY_PAGE_BROWSER, or the one installed):
    /// skipped where there is none.
    #[test]
    fn a_page_is_looked_at_for_real() {
        if !available() {
            eprintln!("skipped: no browser here");
            return;
        }
        let bad = "<!doctype html><meta name=viewport content='width=device-width'><body style='background:#fff'><p style='color:#fefefe'>Ghost words</p><div style='width:900px'>wide</div><button onclick='nope()'>Go</button><script>localStorage.x=1</script>";
        let l = look(bad, Size::Screen).unwrap();
        let all = l.problems.join("\n");
        assert!(all.contains("nope"), "{all}");
        assert!(all.contains("Ghost words") && all.contains("wider than the screen"), "{all}");
        assert!(l.picture.starts_with(b"\x89PNG"));
        let l = look("<!doctype html><h1>Hi</h1><script>\nfunction a() { return 1; }\nfunction b(c) { return c.replace(/x/g, d => d}); }\n</script>", Size::Screen).unwrap();
        assert!(l.problems[0].contains("function b(c)") && l.problems.len() == 1, "{:?}", l.problems);
        let l = look("<!doctype html><h1>Hi</h1><script>\nlet a = 1;\n  gone.x = a;\n</script>", Size::Screen).unwrap();
        assert!(l.problems[0].ends_with("in this line: gone.x = a;"), "{:?}", l.problems);
        let l = look("<!doctype html><h1>Hi</h1><p style='margin:0'>Seven days</p><p style='margin:-1.1em 0 0'>Eight glasses</p>", Size::Phone).unwrap();
        assert!(l.problems[0].contains("on top of each other") && l.problems.len() == 1, "{:?}", l.problems);
        let good = "<!doctype html><meta name=viewport content='width=device-width'><h1>Hi</h1><button onclick=\"document.querySelector('h1').textContent='Bye';alert(1)\">Go</button>";
        assert_eq!(look(good, Size::Screen).unwrap().problems, Vec::<String>::new());
        let stuck = "<!doctype html><h1>Hi</h1><button onclick='for(;;){}'>Go</button>";
        assert!(look(stuck, Size::Screen).unwrap().problems.iter().any(|p| p.contains("stop responding")));
        let sheet = look("<body style='margin:0'><div style='height:1500px;background:teal;color:#fff'>Tall</div>", Size::Sheet(1080)).unwrap();
        assert_eq!(crate::localai_doc::picture_size(&sheet.picture), Some((2160, 3000)));
        assert!(!sheet.small.is_empty() && sheet.small.len() < sheet.picture.len());
        assert!(pdf("<h1>Paper</h1>", None).unwrap().starts_with(b"%PDF"));
        assert!(pdf("<h1>Tall</h1>", Some(1080)).unwrap().starts_with(b"%PDF"));
    }
}
