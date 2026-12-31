//! The person's own services over the TV hotspot (5.170): what they host here
//! opens on a phone or tablet, each at an address that stays the same, with
//! one start page to bookmark (http://10.42.0.1).
//!
//! - The hotspot's firewall zone leads every port of this computer's address
//!   there (but for names and Jellyfin) to one door, this program. It looks
//!   up which port was meant and passes on only what the person switched on;
//!   everything else is shut in the caller's face. So a new service needs no
//!   change to the firewall, and one bound to this computer alone works too.
//! - The list is the administrator's (/etc/discovery), so no program can open
//!   something to the hotspot without the password.
//! - Kiwix's books are always in it, served from here.

use crate::bail;
use crate::tv::{self, ADDRESS};
use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

const FILE: &str = "/etc/discovery/tv-services.json";
/// Where the zone leads everything to, and the port each connection wanted.
const DOOR: u16 = 42081;
const START_PAGE: u16 = 80;
/// Kiwix's address, and where its server really is.
pub const KIWIX: u16 = 8080;
pub const KIWIX_INSIDE: u16 = 42080;
/// A service of the person's that is itself on 8080 is here instead.
const NEXT_TO_KIWIX: u16 = 8079;
const AT_ONCE_MOST: usize = 256;
/// Discovery's own (Local AI), which only this computer may use, and Jellyfin.
const NOT_OFFERED: [u16; 7] = [tv::PORT, crate::ai::FILES_PORT, crate::library::TOOL_PORT, crate::library::KIWIX_PORT, 11434, KIWIX_INSIDE, DOOR];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Chosen {
    pub name: String,
    pub port: u16,
}

/// A line of the list in Ground Control.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Service {
    pub name: String,
    pub port: u16,
    /// Switched on for the hotspot.
    pub on: bool,
    pub running: bool,
}

impl Service {
    pub fn address(&self) -> String {
        address(self.port)
    }
}

fn outside(port: u16) -> u16 {
    if port == KIWIX { NEXT_TO_KIWIX } else { port }
}

pub fn address(port: u16) -> String {
    format!("http://{ADDRESS}:{}", outside(port))
}

/// The one bookmark.
pub fn start_page() -> String {
    format!("http://{ADDRESS}")
}

pub fn chosen() -> Vec<Chosen> {
    util::read_opt(Path::new(FILE)).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn offered(port: u16) -> bool {
    // The highest ports are handed out by chance: no address to bookmark.
    (1024..32768).contains(&port) && !NOT_OFFERED.contains(&port)
}

fn clean(name: &str, port: u16) -> String {
    let plain: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let name: String = plain.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(40).collect();
    if name.trim().is_empty() { format!("Port {port}") } else { name.trim().into() }
}

/// Switch a service on or off for the hotspot (as administrator).
pub fn set(port: u16, name: Option<&str>) -> Result<()> {
    let mut all = chosen();
    let had = all.iter().position(|c| c.port == port);
    match (name, had) {
        (Some(_), _) if port < 1024 || NOT_OFFERED.contains(&port) => bail!("port {port} can't be opened to the hotspot"),
        (Some(n), Some(i)) => all[i].name = clean(n, port),
        (Some(n), None) => all.push(Chosen { name: clean(n, port), port }),
        (None, Some(i)) => {
            all.remove(i);
        }
        (None, None) => bail!("nothing at port {port} is open to the hotspot"),
    }
    if !util::is_root() {
        bail!("this needs administrator rights: sudo discovery tv \u{2026}");
    }
    util::write_atomic(Path::new(FILE), serde_json::to_string_pretty(&all).unwrap_or_default().as_bytes(), 0o644)
}

// ---------------------------------------------------------------- what is running

/// Ports something here waits at for this computer or for everyone, and the
/// program's name where it may be seen, from `ss -Hltnp`.
fn listening(text: &str) -> BTreeMap<u16, String> {
    let mut out = BTreeMap::new();
    for l in text.lines() {
        let Some((at, port)) = l.split_whitespace().nth(3).and_then(|a| a.rsplit_once(':')) else { continue };
        let Ok(port) = port.parse::<u16>() else { continue };
        if !["0.0.0.0", "127.0.0.1", "*", "[::]", "[::1]"].contains(&at) {
            continue;
        }
        let who = l.split_once("((\"").and_then(|(_, r)| r.split_once('"')).map(|(n, _)| n.to_string()).unwrap_or_default();
        let e: &mut String = out.entry(port).or_default();
        if e.is_empty() {
            *e = who;
        }
    }
    out
}

fn at_home(port: u16) -> Option<TcpStream> {
    [SocketAddr::from((Ipv4Addr::LOCALHOST, port)), SocketAddr::from((Ipv6Addr::LOCALHOST, port))].iter().find_map(|a| TcpStream::connect_timeout(a, Duration::from_millis(700)).ok())
}

/// For somebody on the hotspot, while it is on. Asked at the hotspot's own
/// address first: some services sign in by themselves whoever comes from
/// this computer (127.0.0.1).
fn reach(port: u16) -> Option<TcpStream> {
    TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::new(10, 42, 0, 1), port)), Duration::from_millis(700)).ok().or_else(|| at_home(port))
}

fn get(port: u16, path: &str) -> Option<String> {
    let mut s = at_home(port)?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(format!("GET {path} HTTP/1.0\r\nHost: localhost:{port}\r\nAccept: text/html\r\nConnection: close\r\n\r\n").as_bytes()).ok()?;
    let mut said = Vec::new();
    let _ = s.take(64 * 1024).read_to_end(&mut said);
    Some(String::from_utf8_lossy(&said).into_owned())
}

fn header<'a>(said: &'a str, name: &str) -> Option<&'a str> {
    let head = said.split_once("\r\n\r\n").map_or(said, |(h, _)| h);
    head.lines().skip(1).filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
}

/// Is this a page for people? Then its title, which may be empty.
fn page_title(said: &str) -> Option<String> {
    let html = said.starts_with("HTTP/") && header(said, "content-type").is_some_and(|t| t.to_ascii_lowercase().contains("text/html"));
    if !html {
        return None;
    }
    // Same length as the page, so places in one are places in the other.
    let low = said.to_ascii_lowercase();
    let title = low.find("<title").and_then(|a| {
        let from = a + low[a..].find('>')? + 1;
        Some(&said[from..from + low[from..].find("</title")?])
    });
    let mut t = title.unwrap_or_default().to_string();
    for (a, b) in [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&#x27;", "'"), ("&nbsp;", " "), ("&amp;", "&")] {
        t = t.replace(a, b);
    }
    Some(t.trim().into())
}

/// A name to show: the page's title, unless that says nothing about it.
fn name_of(title: &str, program: &str, port: u16) -> String {
    const SAYS_NOTHING: [&str; 14] = ["", "login", "log in", "sign in", "signin", "home", "index", "loading", "loading...", "dashboard", "welcome", "document", "untitled", "error"];
    let runs_others = ["", "node", "python", "python3", "java", "docker-proxy", "rootlessport", "ruby", "php", "dotnet", "conmon", "pasta", "pasta.avx2"].contains(&program);
    match (SAYS_NOTHING.contains(&title.to_lowercase().as_str()), runs_others) {
        (false, _) => clean(title, port),
        (_, false) => clean(program, port),
        _ => format!("Port {port}"),
    }
}

fn page_at(port: u16, program: &str) -> Option<String> {
    let mut said = get(port, "/")?;
    for _ in 0..2 {
        let moved = said.split_whitespace().nth(1).is_some_and(|c| c.starts_with('3'));
        let Some(to) = header(&said, "location").filter(|_| moved) else { break };
        // Only within the same service.
        let path = to.split_once("://").map_or(to, |(_, r)| r.find('/').map_or("/", |i| &r[i..]));
        said = get(port, &format!("/{}", path.trim_start_matches('/')))?;
    }
    page_title(&said).map(|t| name_of(&t, program, port))
}

/// What the person switched on, and what else runs here that has a page.
/// Takes a few seconds.
pub fn list() -> Vec<Service> {
    let here = listening(&util::run(&["ss", "-Hltnp"]).map(|o| o.out).unwrap_or_default());
    let mut out: Vec<Service> = chosen().into_iter().map(|c| Service { running: here.contains_key(&c.port), name: c.name, port: c.port, on: true }).collect();
    let asked: Vec<_> = here
        .into_iter()
        .filter(|(p, _)| offered(*p) && !out.iter().any(|s| s.port == *p))
        .take(40)
        .map(|(p, who)| std::thread::spawn(move || page_at(p, &who).map(|name| Service { name, port: p, on: false, running: true })))
        .collect();
    out.extend(asked.into_iter().filter_map(|t| t.join().ok().flatten()));
    out
}

// ---------------------------------------------------------------- the door

/// The port a connection was meant for before the firewall led it here.
fn meant(s: &TcpStream) -> Option<u16> {
    const SO_ORIGINAL_DST: libc::c_int = 80;
    // SAFETY: an all-zero sockaddr_in is a valid one.
    let mut a: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    let mut len = std::mem::size_of::<libc::sockaddr_in>() as libc::socklen_t;
    // SAFETY: the kernel writes at most `len` bytes, the size of `a`.
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_IP, SO_ORIGINAL_DST, (&mut a as *mut libc::sockaddr_in).cast(), &mut len) };
    (r == 0).then(|| u16::from_be(a.sin_port))
}

/// Which port here a caller at `port` gets to, if any.
fn leads_to(port: u16, chosen: &[Chosen]) -> Option<u16> {
    if port == KIWIX {
        return Some(KIWIX_INSIDE);
    }
    chosen.iter().find(|c| outside(c.port) == port).map(|c| c.port)
}

fn pass_on(caller: TcpStream, port: u16) {
    let Some(there) = reach(port) else { return };
    let (Ok(mut a), Ok(mut b)) = (caller.try_clone(), there.try_clone()) else { return };
    let (mut caller, mut there) = (caller, there);
    let back = std::thread::spawn(move || {
        let _ = std::io::copy(&mut b, &mut a);
        let _ = a.shutdown(Shutdown::Write);
    });
    let _ = std::io::copy(&mut caller, &mut there);
    let _ = there.shutdown(Shutdown::Write);
    let _ = back.join();
}

/// Runs for as long as the hotspot is on.
pub fn serve() {
    static NOW: AtomicUsize = AtomicUsize::new(0);
    let door = loop {
        match TcpListener::bind((ADDRESS, DOOR)) {
            Ok(l) => break l,
            Err(_) => std::thread::sleep(Duration::from_secs(5)),
        }
    };
    for s in door.incoming() {
        let Ok(s) = s else {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        };
        if NOW.load(Ordering::SeqCst) >= AT_ONCE_MOST {
            continue;
        }
        NOW.fetch_add(1, Ordering::SeqCst);
        let made = std::thread::Builder::new().spawn(move || {
            struct Done;
            impl Drop for Done {
                fn drop(&mut self) {
                    NOW.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _done = Done;
            match meant(&s).unwrap_or(DOOR) {
                START_PAGE | DOOR => answer(s),
                p => {
                    if let Some(to) = leads_to(p, &chosen()) {
                        pass_on(s, to);
                    }
                }
            }
        });
        if made.is_err() {
            NOW.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

// ---------------------------------------------------------------- the start page

fn answer(mut s: TcpStream) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let (mut asked, mut buf) = (Vec::new(), [0u8; 2048]);
    while !asked.windows(4).any(|w| w == b"\r\n\r\n") && asked.len() < 16 * 1024 {
        match s.read(&mut buf) {
            Ok(n) if n > 0 => asked.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    let asked = String::from_utf8_lossy(&asked);
    let mut words = asked.split_whitespace();
    let (how, path) = (words.next().unwrap_or(""), words.next().unwrap_or(""));
    let (code, body) = match (how, path.split('?').next().unwrap_or("")) {
        ("GET" | "HEAD", "/") => ("200 OK", page(&on_page())),
        _ => ("404 Not Found", String::new()),
    };
    let head = format!(
        "HTTP/1.1 {code}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data:\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(head.as_bytes());
    if how != "HEAD" {
        let _ = s.write_all(body.as_bytes());
    }
}

/// (name, address, does it answer)
type Line = (String, String, bool);

fn on_page() -> Vec<Line> {
    let mut out = Vec::new();
    if tv::has_jellyfin() {
        out.push(("Jellyfin".into(), tv::typed_address(), reach(tv::PORT).is_some()));
    }
    if reach(KIWIX_INSIDE).is_some() {
        out.push(("Kiwix".into(), tv::kiwix_address(), true));
    }
    out.extend(chosen().into_iter().map(|c| (c.name, address(c.port), reach(c.port).is_some())));
    out
}

fn page(lines: &[Line]) -> String {
    let esc = crate::localai_doc::esc;
    let rows: String = lines
        .iter()
        .map(|(name, to, up)| {
            let first = esc(&name.chars().next().unwrap_or('?').to_uppercase().to_string());
            let name = esc(name);
            if *up {
                format!("<a href=\"{}\"><i aria-hidden=\"true\">{first}</i><b>{name}</b></a>", esc(to))
            } else {
                format!("<div><i aria-hidden=\"true\">{first}</i><span><b>{name}</b><small>Not running</small></span></div>")
            }
        })
        .collect();
    let rows = if rows.is_empty() { "<p>Nothing is switched on yet. On the computer, open Ground Control, Settings, TV hotspot.</p>".into() } else { format!("<nav>{rows}</nav>") };
    format!(
        "<!DOCTYPE html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>On this computer</title>\
<link rel=\"icon\" href=\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Crect width='32' height='32' rx='8' fill='%23b5bcff'/%3E%3Ccircle cx='16' cy='16' r='6' fill='%23030719'/%3E%3C/svg%3E\">\
<style>:root{{color-scheme:light dark;--g:light-dark(#f3f4fa,#030719);--c:light-dark(#fff,#141b2d);--t:light-dark(#151a33,#e9ebf5);--s:light-dark(#565d7c,#b3b9cf);--l:light-dark(#d8dcec,#2a3248);--i:light-dark(#dfe3ff,#2b3560)}}\
*{{box-sizing:border-box}}body{{margin:0;background:var(--g);color:var(--t);font:18px/1.4 system-ui,sans-serif}}main{{max-width:560px;margin:0 auto;padding:28px 16px}}h1{{font-size:26px;margin:0 0 18px}}\
nav{{background:var(--c);border-radius:14px;overflow:hidden}}nav>*{{display:flex;gap:14px;align-items:center;padding:14px 16px;min-height:68px;color:inherit;text-decoration:none}}nav>*+*{{border-top:1px solid var(--l)}}\
nav>a:active{{background:var(--i)}}nav>a:focus-visible{{outline:3px solid #7f8bff;outline-offset:-3px}}i{{flex:none;width:40px;height:40px;border-radius:11px;background:var(--i);display:grid;place-items:center;font-style:normal;font-weight:600}}\
b{{font-weight:600;overflow-wrap:anywhere}}small{{display:block;color:var(--s);font-size:15px}}div>i{{opacity:.5}}div b{{color:var(--s)}}</style></head>\
<body><main><h1>On this computer</h1>{rows}</main><script>addEventListener('pageshow',e=>{{if(e.persisted)location.reload()}});let t=Date.now();document.addEventListener('visibilitychange',()=>{{if(!document.hidden&&Date.now()-t>5000)location.reload()}})</script></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_listens_where() {
        let t = "LISTEN 0      4096       127.0.0.1:13378      0.0.0.0:*    users:((\"node\",pid=11,fd=20))\nLISTEN 0 5 0.0.0.0:3000 0.0.0.0:*\nLISTEN 0 5 [::]:3000 [::]:* users:((\"grafana\",pid=2,fd=3))\nLISTEN 0 32 10.42.0.1:53 0.0.0.0:*\nLISTEN 0 9 *:8096 *:*\n";
        let l = listening(t);
        assert_eq!(l.keys().copied().collect::<Vec<_>>(), [3000, 8096, 13378]);
        assert_eq!((l[&3000].as_str(), l[&13378].as_str()), ("grafana", "node"));
        assert!(offered(3000) && offered(8080) && !offered(8096) && !offered(22) && !offered(45000) && !offered(11434));
    }

    #[test]
    fn a_page_and_its_name() {
        let html = |b: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{b}");
        assert_eq!(page_title(&html("<html><TITLE lang=en> Tom &amp; Co </TITLE>\u{0130}")).as_deref(), Some("Tom & Co"));
        assert_eq!(page_title(&html("no title")).as_deref(), Some(""));
        assert_eq!(page_title("HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\n\r\nOllama is running"), None);
        assert_eq!(page_title("SSH-2.0-OpenSSH"), None);
        assert_eq!(name_of("Audiobookshelf", "node", 13378), "Audiobookshelf");
        assert_eq!(name_of("Login", "grafana", 3000), "grafana");
        assert_eq!(name_of("Login", "node", 3000), "Port 3000");
        assert_eq!(clean(" a\n b\u{7} ", 1), "a b");
    }

    #[test]
    fn only_what_was_chosen_is_let_through() {
        let c = [Chosen { name: "Books".into(), port: 13378 }, Chosen { name: "Web".into(), port: 8080 }];
        assert_eq!(leads_to(13378, &c), Some(13378));
        assert_eq!(leads_to(8080, &c), Some(KIWIX_INSIDE));
        assert_eq!(leads_to(8079, &c), Some(8080));
        assert_eq!(leads_to(KIWIX_INSIDE, &c), None);
        assert_eq!(leads_to(22, &c), None);
        assert_eq!(address(8080), "http://10.42.0.1:8079");
    }

    #[test]
    fn the_start_page() {
        let p = page(&[("Kiwix".into(), "http://10.42.0.1:8080".into(), true), ("<b>x".into(), "http://10.42.0.1:3000".into(), false)]);
        assert!(p.contains("<a href=\"http://10.42.0.1:8080\">") && p.contains("Not running") && !p.contains("http://10.42.0.1:3000") && !p.contains("<b><b>x"));
        assert!(page(&[]).contains("Nothing is switched on yet"));
        if let Some(to) = std::env::var_os("TV_PAGE") {
            std::fs::write(to, p).unwrap();
        }
    }

    #[test]
    fn a_service_is_passed_on_both_ways() {
        let service = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = service.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = service.accept().unwrap();
            let mut t = String::new();
            s.read_to_string(&mut t).unwrap();
            s.write_all(t.to_uppercase().as_bytes()).unwrap();
        });
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut phone = TcpStream::connect(door.local_addr().unwrap()).unwrap();
        let (s, _) = door.accept().unwrap();
        let t = std::thread::spawn(move || pass_on(s, port));
        phone.write_all(b"hello").unwrap();
        phone.shutdown(Shutdown::Write).unwrap();
        let mut said = String::new();
        phone.read_to_string(&mut said).unwrap();
        assert_eq!(said, "HELLO");
        t.join().unwrap();
    }
}
