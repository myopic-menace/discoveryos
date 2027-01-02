//! Local AI's helper that checks in (build 5.128).
//!
//! Every three hours while the computer is on (only when switched on in
//! Settings › Check-ins), Local AI looks at new mail and the calendar and
//! fills a Today list: what needs the person, replies drafted for them to
//! Send, Edit or Skip, what's on today and tomorrow, and their own to-dos.
//! A notice on the desktop says when something new needs them.
//!
//! - Mail is read with IMAP, read-only (EXAMINE and BODY.PEEK: nothing is
//!   marked as read, moved or deleted), over `openssl s_client` for the
//!   encryption, because curl drops the message text of a custom FETCH.
//!   A reply goes out only when Send is pressed, through curl's SMTP.
//! - The calendar is the private iCal address that Google Calendar, iCloud,
//!   Fastmail and others give out: read-only, no sign-in.
//! - The sign-in is kept in ~/.config/discovery/keys/mail.json, readable
//!   only by the person. Nothing goes anywhere but their own mail server and
//!   their own computer's model.
//! - It is light on purpose: no model runs unless new mail came, the list is
//!   written only when it changes, and the check waits its turn behind a
//!   long job instead of competing for the graphics card.

use crate::localai::{self, Model};
use crate::util;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

// ---------------------------------------------------------------- the account

/// A mail service whose settings are known.
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub imap: &'static str,
    pub smtp: &'static str,
    /// Where an app password is made.
    pub password_at: &'static str,
    /// Where the calendar's private address is found.
    pub calendar_at: &'static str,
}

pub const PRESETS: [Preset; 6] = [
    Preset { id: "proton", name: "Proton Mail", imap: "127.0.0.1:1143", smtp: "127.0.0.1:1025", password_at: "Proton Mail needs Proton's Bridge app, which comes with paid plans. Get it below, sign in and leave it running. Then copy the address and password Bridge shows (not your Proton password), and its IMAP and SMTP ports if they differ from these.", calendar_at: "Proton Calendar on the web \u{203a} Settings \u{203a} Calendars \u{203a} your calendar \u{203a} Share with anyone \u{203a} Create link with Full view \u{203a} Copy link (paid plans). Changes can take a few hours to show." },
    Preset { id: "gmail", name: "Gmail", imap: "imap.gmail.com:993", smtp: "smtp.gmail.com:465", password_at: "Make an app password at myaccount.google.com/apppasswords (it needs 2-Step Verification on). Use it here instead of your Google password.", calendar_at: "Google Calendar on the web \u{203a} Settings \u{203a} your calendar \u{203a} Secret address in iCal format." },
    Preset { id: "icloud", name: "iCloud Mail", imap: "imap.mail.me.com:993", smtp: "smtp.mail.me.com:587", password_at: "Make an app-specific password at account.apple.com \u{203a} Sign-In and Security. Your address is your full iCloud address.", calendar_at: "Calendar on iCloud.com \u{203a} share the calendar as a Public Calendar \u{203a} copy its link." },
    Preset { id: "fastmail", name: "Fastmail", imap: "imap.fastmail.com:993", smtp: "smtp.fastmail.com:465", password_at: "Make an app password in Fastmail \u{203a} Settings \u{203a} Privacy & Security \u{203a} Manage app passwords.", calendar_at: "Fastmail \u{203a} Settings \u{203a} Calendars \u{203a} your calendar \u{203a} Export or share \u{203a} the read-only iCal link." },
    Preset { id: "yahoo", name: "Yahoo Mail", imap: "imap.mail.yahoo.com:993", smtp: "smtp.mail.yahoo.com:465", password_at: "Make an app password at login.yahoo.com \u{203a} Account security \u{203a} Generate app password.", calendar_at: "Yahoo Calendar \u{203a} the calendar's \u{22ee} menu \u{203a} Share \u{203a} the link to import into calendar apps (.ics)." },
    Preset { id: "other", name: "Another service", imap: "", smtp: "", password_at: "Your mail service's IMAP and SMTP servers are in its help pages. Outlook.com and Hotmail no longer let other apps sign in with a password, so they can't be used here.", calendar_at: "Most calendars can give a private address ending in .ics: paste it here." },
];

pub fn preset(id: &str) -> &'static Preset {
    PRESETS.iter().find(|p| p.id == id).unwrap_or(&PRESETS[PRESETS.len() - 1])
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Account {
    #[serde(default)]
    pub preset: String,
    /// The mail address ("" = calendar only).
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub password: String,
    /// host:port
    #[serde(default)]
    pub imap: String,
    #[serde(default)]
    pub smtp: String,
    /// The name replies are signed with and sent from.
    #[serde(default)]
    pub name: String,
    /// Private iCal addresses.
    #[serde(default)]
    pub calendars: Vec<String>,
}

impl Account {
    pub fn has_mail(&self) -> bool {
        !self.address.is_empty() && !self.password.is_empty() && !self.imap.is_empty()
    }
    pub fn set_up(&self) -> bool {
        self.has_mail() || !self.calendars.is_empty()
    }
}

fn account_file(home: &Path) -> PathBuf {
    home.join(".config/discovery/keys/mail.json")
}

pub fn account(home: &Path) -> Account {
    fs::read(account_file(home)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_account(home: &Path, a: &Account) -> util::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let p = account_file(home);
    let d = p.parent().expect("keys folder");
    fs::create_dir_all(d)?;
    let _ = fs::set_permissions(d, fs::Permissions::from_mode(0o700));
    util::write_atomic(&p, serde_json::to_string_pretty(a).unwrap_or_default().as_bytes(), 0o600)
}

/// Forget the mail sign-in (the calendars stay).
pub fn forget_mail(home: &Path) -> util::Result<()> {
    let mut a = account(home);
    let cals = std::mem::take(&mut a.calendars);
    a = Account { calendars: cals, ..Default::default() };
    if a.set_up() {
        save_account(home, &a)
    } else {
        let _ = fs::remove_file(account_file(home));
        Ok(())
    }
}

/// A calendar address as pasted: webcal:// is https://.
pub fn calendar_url(s: &str) -> Option<String> {
    let s = s.trim();
    let s = if let Some(r) = s.strip_prefix("webcal://") { format!("https://{r}") } else { s.to_string() };
    (s.starts_with("https://") && !s.chars().any(|c| c.is_whitespace() || c.is_control()) && s.len() > 12).then_some(s)
}

/// "host:port" with the port the service usually uses.
fn host_port(s: &str, default: u16) -> (String, u16) {
    let s = s.trim().trim_start_matches("imaps://").trim_start_matches("smtps://").trim_start_matches("imap://").trim_start_matches("smtp://").trim_end_matches('/');
    match s.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse().unwrap_or(default)),
        None => (s.to_string(), default),
    }
}

/// This computer itself (Proton's Bridge): its certificate is its own, made
/// on this computer, and nothing leaves the machine, so it isn't checked.
pub fn on_this_computer(h: &str) -> bool {
    h == "127.0.0.1" || h == "localhost" || h == "::1"
}

/// Is Proton's Bridge installed?
pub fn bridge_installed() -> bool {
    util::have("protonmail-bridge") || util::have("protonmail-bridge-core") || util::have("proton-mail-bridge")
}

fn valid_host(h: &str) -> bool {
    !h.is_empty() && h.len() < 254 && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

// ---------------------------------------------------------------- reading mail (IMAP)

/// One untagged reply from the server: its words, with each literal's bytes kept apart.
#[derive(Debug, Default)]
struct Reply {
    text: String,
    literals: Vec<Vec<u8>>,
}

struct Imap {
    r: BufReader<Box<dyn Read + Send>>,
    w: Box<dyn Write + Send>,
    n: u32,
    child: Option<std::process::Child>,
    done: Arc<AtomicBool>,
}

impl Drop for Imap {
    fn drop(&mut self) {
        self.done.store(true, Ordering::Relaxed);
        if let Some(c) = self.child.as_mut() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// How long one visit to the mail server may take.
const MAIL_SECONDS: u64 = 90;

fn fail_words(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("authenticat") || l.contains("invalid credentials") || l.contains("login") && (l.contains("fail") || l.contains("denied") || l.contains("no ")) || l.contains("password") {
        "The mail server didn't accept the address and app password. Check them in Settings \u{203a} Check-ins (for Gmail, iCloud and Yahoo it must be an app password, not your usual one).".into()
    } else if l.contains("connect") || l.contains("resolve") || l.contains("unreach") || l.contains("closed") || l.contains("timed out") {
        "Couldn't reach the mail server. Is the computer online?".into()
    } else if l.contains("verif") || l.contains("certificate") {
        "The mail server's identity couldn't be checked, so Local AI didn't sign in.".into()
    } else {
        format!("The mail server said: {}", e.trim())
    }
}

impl Imap {
    fn open(acc: &Account) -> Result<Imap, String> {
        let (host, port) = host_port(&acc.imap, 993);
        if !valid_host(&host) {
            return Err("That mail server's name doesn't look right.".into());
        }
        let done = Arc::new(AtomicBool::new(false));
        let mut greeted = true;
        let (r, w, child): (Box<dyn Read + Send>, Box<dyn Write + Send>, _) = if cfg!(test) && host == "127.0.0.1" {
            let s = std::net::TcpStream::connect((host.as_str(), port)).map_err(|e| e.to_string())?;
            s.set_read_timeout(Some(std::time::Duration::from_secs(20))).ok();
            (Box::new(s.try_clone().map_err(|e| e.to_string())?), Box::new(s), None)
        } else {
            let mut c = Command::new("openssl");
            c.args(["s_client", "-quiet", "-nocommands", "-connect", &format!("{host}:{port}")]);
            if !on_this_computer(&host) {
                c.args(["-verify_return_error", "-verify_hostname", &host, "-servername", &host]);
            }
            if port != 993 {
                // The plain port: encryption is switched on first (STARTTLS); s_client reads the greeting.
                c.args(["-starttls", "imap"]);
                greeted = false;
            }
            let mut ch = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| "Couldn't start the encryption program (openssl).".to_string())?;
            let pid = ch.id() as i32;
            let d = done.clone();
            std::thread::spawn(move || {
                let end = std::time::Instant::now() + std::time::Duration::from_secs(MAIL_SECONDS);
                while std::time::Instant::now() < end {
                    if d.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
                // SAFETY: the pid is our own child's, which is waited for in Drop.
                unsafe { libc::kill(pid, libc::SIGKILL) };
            });
            let out = ch.stdout.take().expect("piped");
            let inp = ch.stdin.take().expect("piped");
            (Box::new(out), Box::new(inp), Some(ch))
        };
        let mut m = Imap { r: BufReader::new(r), w, n: 0, child, done };
        if greeted {
            let mut first = Vec::new();
            m.r.read_until(b'\n', &mut first).map_err(|e| e.to_string())?;
            let g = String::from_utf8_lossy(&first);
            if !g.starts_with("* OK") && !g.starts_with("* PREAUTH") {
                return Err(if g.trim().is_empty() { "Couldn't reach the mail server. Is the computer online?".into() } else { fail_words(&g) });
            }
        }
        Ok(m)
    }

    /// Send one command; the untagged replies, or the server's words when it says no.
    fn cmd(&mut self, c: &str) -> Result<Vec<Reply>, String> {
        self.n += 1;
        let tag = format!("a{}", self.n);
        // Pieces after a {size} go out when the server says it's ready for them ("+").
        let full = format!("{tag} {c}\r\n");
        let mut pieces: std::collections::VecDeque<&str> = std::collections::VecDeque::new();
        let mut rest = full.as_str();
        while let Some(i) = rest.find("}\r\n") {
            pieces.push_back(&rest[..i + 3]);
            rest = &rest[i + 3..];
        }
        if !rest.is_empty() {
            pieces.push_back(rest);
        }
        let mut say = |w: &mut Box<dyn Write + Send>| -> Result<(), String> { w.write_all(pieces.pop_front().unwrap_or("\r\n").as_bytes()).and_then(|_| w.flush()).map_err(|_| "The mail server closed the connection.".to_string()) };
        say(&mut self.w)?;
        let more = c.contains("}\r\n");
        let mut out: Vec<Reply> = Vec::new();
        let mut cur: Option<Reply> = None;
        loop {
            let mut line = Vec::new();
            let n = self.r.read_until(b'\n', &mut line).map_err(|_| "The mail server took too long to answer.".to_string())?;
            if n == 0 {
                return Err("The mail server closed the connection.".into());
            }
            let s = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_string();
            // A literal: {size} at the end of the line, then that many bytes.
            let lit = s.strip_suffix('}').and_then(|x| x.rsplit_once('{')).and_then(|(_, n)| n.parse::<usize>().ok());
            let continuing = cur.is_some();
            if !continuing {
                if let Some(rest) = s.strip_prefix(&format!("{tag} ")) {
                    return if rest.starts_with("OK") { Ok(out) } else { Err(rest.splitn(2, ' ').nth(1).unwrap_or(rest).to_string()) };
                }
                if s.starts_with('+') && more {
                    say(&mut self.w)?;
                    continue;
                }
                if s.starts_with('+') {
                    return Err("The mail server asked for something unexpected.".into());
                }
                cur = Some(Reply::default());
            }
            let r = cur.as_mut().expect("set above");
            r.text.push_str(&s);
            if let Some(size) = lit {
                if size > 2_000_000 {
                    return Err("A message was too big to read.".into());
                }
                let mut buf = vec![0u8; size];
                self.r.read_exact(&mut buf).map_err(|_| "The mail server took too long to answer.".to_string())?;
                r.literals.push(buf);
                // The reply carries on after the literal.
                continue;
            }
            out.push(cur.take().expect("set above"));
        }
    }

    fn login(&mut self, acc: &Account) -> Result<(), String> {
        if acc.password.chars().any(|c| c.is_control()) || acc.address.chars().any(|c| c.is_control()) {
            return Err("The address or password has a character that can't be sent.".into());
        }
        // The server's own "no" is about the sign-in; a lost connection isn't.
        self.cmd(&format!("LOGIN {} {}", quoted(&acc.address), quoted(&acc.password))).map(|_| ()).map_err(|e| if e.starts_with("The mail server") { e } else { fail_words(&format!("login failed: {e}")) })
    }

    fn logout(&mut self) {
        let _ = self.cmd("LOGOUT");
    }
}

fn quoted(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// One email, as much as the helper needs.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Mail {
    pub uid: u64,
    pub from: String,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub reply_to: String,
    pub subject: String,
    pub date: String,
    #[serde(default)]
    pub message_id: String,
    #[serde(default)]
    pub references: String,
    #[serde(default)]
    pub text: String,
    /// A newsletter or other mail sent to many (it has List-Unsubscribe or Precedence: bulk).
    #[serde(default)]
    pub bulk: bool,
    /// Already opened elsewhere.
    #[serde(default)]
    pub seen: bool,
}

/// "Ana Silva <ana@example.com>" → "ana@example.com".
pub fn address_of(s: &str) -> String {
    match (s.rfind('<'), s.rfind('>')) {
        (Some(a), Some(b)) if b > a => s[a + 1..b].trim().to_string(),
        _ => s.trim().trim_matches('"').to_string(),
    }
}

/// "Ana Silva <ana@example.com>" → "Ana Silva".
pub fn name_of(s: &str) -> String {
    match s.rfind('<') {
        Some(a) if a > 0 => s[..a].trim().trim_matches('"').trim().to_string(),
        _ => address_of(s),
    }
}

/// Who a message goes to, with the address always in sight: a name alone
/// could be anyone's ("Mum <someone.else@example.com>").
pub fn who(s: &str) -> String {
    let (n, a) = (name_of(s), address_of(s));
    if n.is_empty() || n == a { a } else { format!("{n} ({a})") }
}

fn imap_date(unix: i64) -> String {
    util::fmt_time(unix, "%d-%b-%Y", false)
}

/// The mailbox's id and the UIDs of new mail: after `after`, or from the
/// last day on the first look. At most `most`, newest kept.
fn new_uids(m: &mut Imap, after: u64, validity: u64, most: usize) -> Result<(u64, Vec<u64>), String> {
    let sel = m.cmd("EXAMINE INBOX")?;
    let v = sel.iter().find_map(|r| r.text.split("[UIDVALIDITY ").nth(1).and_then(|x| x.split(']').next()).and_then(|x| x.trim().parse::<u64>().ok())).unwrap_or(0);
    let fresh = after == 0 || (v != 0 && v != validity);
    let q = if fresh { format!("UID SEARCH SINCE {}", imap_date(util::now_unix() - 86400)) } else { format!("UID SEARCH UID {}:*", after + 1) };
    let found = m.cmd(&q)?;
    let mut uids: Vec<u64> = found.iter().filter(|r| r.text.starts_with("* SEARCH")).flat_map(|r| r.text.split_whitespace().skip(2).filter_map(|x| x.parse().ok()).collect::<Vec<u64>>()).filter(|u| fresh || *u > after).collect();
    uids.sort_unstable();
    uids.dedup();
    if uids.len() > most {
        uids.drain(..uids.len() - most);
    }
    Ok((v, uids))
}

fn fetch(m: &mut Imap, uids: &[u64]) -> Result<Vec<Mail>, String> {
    if uids.is_empty() {
        return Ok(Vec::new());
    }
    let set: Vec<String> = uids.iter().map(|u| u.to_string()).collect();
    // BODY.PEEK: reading doesn't mark it as read. The first 60 kB is plenty.
    let rs = m.cmd(&format!("UID FETCH {} (UID FLAGS BODY.PEEK[]<0.60000>)", set.join(",")))?;
    let mut out = Vec::new();
    for r in rs {
        if !r.text.contains("FETCH") {
            continue;
        }
        let uid = r.text.split("UID ").nth(1).and_then(|x| x.split(|c: char| !c.is_ascii_digit()).next()).and_then(|x| x.parse().ok()).unwrap_or(0);
        let Some(raw) = r.literals.first() else { continue };
        let mut mail = parse_mail(raw);
        mail.uid = uid;
        mail.seen = r.text.contains("\\Seen");
        out.push(mail);
    }
    out.sort_by_key(|x| x.uid);
    Ok(out)
}

/// With Proton, a server that can't be reached is Bridge not running.
fn bridge_words(acc: &Account, e: String) -> String {
    let (host, _) = host_port(&acc.imap, 993);
    if on_this_computer(&host) && !cfg!(test) && (e.contains("reach") || e.contains("closed") || e.contains("too long")) {
        if bridge_installed() {
            "Proton's Bridge isn't answering. Open Proton Mail Bridge, make sure you're signed in there, and leave it running (it can start by itself when you sign in to the computer: Bridge \u{203a} Settings \u{203a} Open on startup).".into()
        } else {
            "Proton Mail needs Proton's Bridge app on this computer. Get it in Local AI \u{203a} Settings \u{203a} Check-ins.".into()
        }
    } else {
        e
    }
}

/// Sign in and out once: are the address and password right?
pub fn test_mail(acc: &Account) -> Result<(), String> {
    (|| {
        let mut m = Imap::open(acc)?;
        m.login(acc)?;
        m.cmd("EXAMINE INBOX").map_err(|e| fail_words(&e))?;
        m.logout();
        Ok(())
    })()
    .map_err(|e| bridge_words(acc, e))
}

/// Mail with these words in the last `days` days, newest first (for the chat).
pub fn search_mail(acc: &Account, words: &str, days: u32) -> Result<Vec<Mail>, String> {
    let mut m = Imap::open(acc)?;
    m.login(acc)?;
    let since = imap_date(util::now_unix() - i64::from(days.clamp(1, 365)) * 86400);
    let words: String = words.chars().filter(|c| !c.is_control() && *c != '"' && *c != '\\').collect();
    // Each word on its own: all of them in the message, in any order.
    // Words with letters outside English need the server's UTF-8 search, and
    // may only be sent as a counted piece ({size}), not in quotes.
    let mut q = format!("UID SEARCH{} SINCE {since}", if words.is_ascii() { "" } else { " CHARSET UTF-8" });
    for w in words.split_whitespace().take(8) {
        q.push_str(" TEXT ");
        q.push_str(&if w.is_ascii() { quoted(w) } else { format!("{{{}}}\r\n{w}", w.len()) });
    }
    let mut mails: Vec<Mail> = Vec::new();
    // The inbox first; then, while there is room, mail that was put away and
    // mail that was sent.
    let mut boxes = vec!["INBOX".to_string()];
    let mut at = 0;
    while at < boxes.len() && mails.len() < MOST_FOUND {
        let first = at == 0;
        let look = m.cmd(&format!("EXAMINE {}", boxes[at])).and_then(|_| m.cmd(&q)).and_then(|found| {
            let mut uids: Vec<u64> = found.iter().filter(|r| r.text.starts_with("* SEARCH")).flat_map(|r| r.text.split_whitespace().skip(2).filter_map(|x| x.parse().ok()).collect::<Vec<u64>>()).collect();
            uids.sort_unstable();
            uids.dedup();
            fetch(&mut m, &uids.into_iter().rev().take(MOST_FOUND - mails.len()).collect::<Vec<u64>>())
        });
        match look {
            Ok(more) => {
                let new: Vec<Mail> = more.into_iter().rev().filter(|x| x.message_id.is_empty() || !mails.iter().any(|y| y.message_id == x.message_id)).collect();
                mails.extend(new);
            }
            Err(e) if first => return Err(e),
            // A folder that can't be searched doesn't take away what was found.
            Err(_) => break,
        }
        if first && !words.trim().is_empty() && mails.len() < MOST_FOUND {
            boxes.extend(other_boxes(&m.cmd("LIST \"\" \"*\"").unwrap_or_default()));
        }
        at += 1;
    }
    m.logout();
    Ok(mails)
}

/// Most emails a search gives back.
const MOST_FOUND: usize = 6;

/// Where mail goes that isn't in the inbox any more, from the server's list
/// of folders: the archive (all mail, with Gmail) and what was sent. Never
/// "All Mail" elsewhere, which can hold spam and deleted mail too.
fn other_boxes(list: &[Reply]) -> Vec<String> {
    let mut found: [Option<String>; 2] = [None, None];
    for r in list {
        let Some((flags, rest)) = r.text.strip_prefix("* LIST (").and_then(|t| t.split_once(") ")) else { continue };
        // The mark between folder names ("/", or NIL), then the name as the server wants it back.
        let Some((_, name)) = rest.split_once(' ') else { continue };
        let flags = flags.to_lowercase();
        if name.is_empty() || name.ends_with('}') || flags.contains("\\noselect") {
            continue;
        }
        let plain = name.trim_matches('"').to_lowercase();
        let kind = if flags.contains("\\archive") || plain == "archive" || flags.contains("\\all") && plain.starts_with("[g") { 0 } else if flags.contains("\\sent") || plain == "sent" { 1 } else { continue };
        found[kind].get_or_insert(name.to_string());
    }
    found.into_iter().flatten().collect()
}

// ---------------------------------------------------------------- reading a message (MIME)

fn headers_of(raw: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let end = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|i| (i, i + 4)).or_else(|| raw.windows(2).position(|w| w == b"\n\n").map(|i| (i, i + 2))).unwrap_or((raw.len(), raw.len()));
    let head = String::from_utf8_lossy(&raw[..end.0]).replace("\r\n", "\n");
    let mut hs: Vec<(String, String)> = Vec::new();
    for line in head.split('\n') {
        if (line.starts_with(' ') || line.starts_with('\t')) && !hs.is_empty() {
            let last = hs.last_mut().expect("checked");
            last.1.push(' ');
            last.1.push_str(line.trim());
        } else if let Some((k, v)) = line.split_once(':') {
            hs.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    (hs, &raw[end.1.min(raw.len())..])
}

fn header<'a>(hs: &'a [(String, String)], name: &str) -> Option<&'a str> {
    hs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

/// A header's parameter, such as charset or boundary. A long one may come in
/// numbered pieces (name*0="..."; name*1="..."), with letters written as %3D.
fn param(v: &str, name: &str) -> Option<String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in v.chars() {
        match c {
            '"' => quoted = !quoted,
            ';' if !quoted => parts.push(String::new()),
            c => parts.last_mut().expect("never empty").push(c),
        }
    }
    let mut pieces: Vec<(u32, String)> = Vec::new();
    for part in parts.iter().skip(1) {
        let Some((k, x)) = part.split_once('=') else { continue };
        let (k, x) = (k.trim().to_ascii_lowercase(), x.trim());
        if k == name {
            return Some(x.to_string());
        }
        let Some(rest) = k.strip_prefix(name).and_then(|r| r.strip_prefix('*')) else { continue };
        let number = rest.trim_end_matches('*');
        let Ok(n) = (if number.is_empty() { Ok(0) } else { number.parse::<u32>() }) else { continue };
        if !rest.is_empty() && !rest.ends_with('*') {
            pieces.push((n, x.to_string()));
            continue;
        }
        // The first piece starts with its letters' name and a language: us-ascii''
        let x = if n == 0 { x.splitn(3, '\'').nth(2).unwrap_or(x) } else { x };
        pieces.push((n, String::from_utf8_lossy(&qp_decode(x.replace('%', "=").as_bytes(), false)).into_owned()));
    }
    pieces.sort_by_key(|p| p.0);
    (!pieces.is_empty()).then(|| pieces.into_iter().map(|p| p.1).collect())
}

/// The parts of a message between its separating lines. The last one may have
/// no line after it: only the start of a long message is fetched.
fn parts_of<'a>(body: &'a [u8], boundary: &str) -> Vec<&'a [u8]> {
    let marker = format!("--{boundary}");
    let mut parts = Vec::new();
    let mut from: Option<usize> = None;
    let mut at = 0;
    for line in body.split_inclusive(|c| *c == b'\n') {
        let start = at;
        at += line.len();
        // Another separator can begin with the same letters, so the whole line counts.
        let Some(after) = line.strip_prefix(marker.as_bytes()) else { continue };
        let after = after.trim_ascii();
        if !after.is_empty() && after != b"--" {
            continue;
        }
        if let Some(f) = from.take() {
            parts.push(&body[f..start]);
        }
        if !after.is_empty() {
            return parts;
        }
        from = Some(at);
    }
    parts.extend(from.map(|f| &body[f..]));
    parts
}

pub fn base64_decode(s: &[u8]) -> Vec<u8> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in s {
        if c == b'=' {
            break;
        }
        let Some(v) = val(c) else { continue };
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    out
}

fn qp_decode(s: &[u8], header: bool) -> Vec<u8> {
    let hex = |c: u8| (c as char).to_digit(16);
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b'=' {
            if s.get(i + 1) == Some(&b'\r') && s.get(i + 2) == Some(&b'\n') {
                i += 3;
                continue;
            }
            if s.get(i + 1) == Some(&b'\n') {
                i += 2;
                continue;
            }
            if let (Some(a), Some(b)) = (s.get(i + 1).and_then(|&x| hex(x)), s.get(i + 2).and_then(|&x| hex(x))) {
                out.push((a * 16 + b) as u8);
                i += 3;
                continue;
            }
        }
        out.push(if header && c == b'_' { b' ' } else { c });
        i += 1;
    }
    out
}

fn decode_charset(b: &[u8], charset: &str) -> String {
    crate::localai_letters::decode(b, charset).unwrap_or_else(|| crate::localai_letters::text(b))
}

/// Words in a header, with =?charset?B?...?= parts decoded.
pub fn decode_words(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    let mut last_was_word = false;
    while let Some(start) = rest.find("=?") {
        let before = &rest[..start];
        let after = &rest[start + 2..];
        let parts: Vec<&str> = after.splitn(3, '?').collect();
        let end = parts.get(2).and_then(|x| x.find("?="));
        match (parts.len(), end) {
            (3, Some(e)) => {
                if !(last_was_word && before.trim().is_empty()) {
                    out.push_str(before);
                }
                let data = &parts[2][..e];
                let bytes = if parts[1].eq_ignore_ascii_case("b") { base64_decode(data.as_bytes()) } else { qp_decode(data.as_bytes(), true) };
                out.push_str(&decode_charset(&bytes, parts[0]));
                let used = 2 + parts[0].len() + 1 + parts[1].len() + 1 + e + 2;
                rest = &rest[start + used..];
                last_was_word = true;
            }
            _ => {
                out.push_str(&rest[..start + 2]);
                rest = &rest[start + 2..];
                last_was_word = false;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The readable text of a message part: plain text first, else the page's words.
fn part_text(hs: &[(String, String)], body: &[u8], depth: u8) -> Option<(String, bool)> {
    let ct = header(hs, "content-type").unwrap_or("text/plain");
    let kind = ct.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if kind.starts_with("multipart/") && depth < 6 {
        let b = param(ct, "boundary")?;
        let mut html: Option<(String, bool)> = None;
        for p in parts_of(body, &b) {
            // A part may have no headers of its own: then it starts with an empty line.
            let bare = p.strip_prefix(b"\r\n").or_else(|| p.strip_prefix(b"\n"));
            let (h, b) = bare.map(|b| (Vec::new(), b)).unwrap_or_else(|| headers_of(p));
            if header(&h, "content-disposition").is_some_and(|d| d.to_ascii_lowercase().starts_with("attachment")) {
                continue;
            }
            match part_text(&h, b, depth + 1) {
                Some((t, false)) if !t.trim().is_empty() => return Some((t, false)),
                Some((t, true)) if html.is_none() => html = Some((t, true)),
                _ => {}
            }
        }
        return html;
    }
    if !kind.starts_with("text/") && !kind.is_empty() {
        return None;
    }
    let enc = header(hs, "content-transfer-encoding").unwrap_or("").to_ascii_lowercase();
    let bytes = if enc.contains("base64") { base64_decode(body) } else if enc.contains("quoted") { qp_decode(body, false) } else { body.to_vec() };
    let t = decode_charset(&bytes, &param(ct, "charset").unwrap_or_else(|| "utf-8".into()));
    if kind == "text/html" {
        Some((crate::library::text_of(&t), true))
    } else {
        Some((t, false))
    }
}

/// The parts of a raw message the helper uses.
pub fn parse_mail(raw: &[u8]) -> Mail {
    let (hs, body) = headers_of(raw);
    let h = |n: &str| header(&hs, n).map(decode_words).unwrap_or_default();
    let text = part_text(&hs, body, 0).map(|x| x.0).unwrap_or_default();
    // Quoted earlier messages add nothing for sorting.
    let mut kept = Vec::new();
    for l in text.replace("\r\n", "\n").lines() {
        let t = l.trim_end();
        if t.starts_with('>') {
            continue;
        }
        if (t.starts_with("On ") && t.ends_with("wrote:")) || t.starts_with("-----Original Message") {
            break;
        }
        kept.push(t.to_string());
    }
    let mut text = kept.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    Mail {
        uid: 0,
        from: h("from"),
        to: h("to"),
        reply_to: h("reply-to"),
        subject: h("subject"),
        date: h("date"),
        message_id: h("message-id"),
        references: h("references"),
        text: crate::library::clip(text.trim(), 4000).0,
        bulk: header(&hs, "list-unsubscribe").is_some() || header(&hs, "precedence").is_some_and(|p| p.eq_ignore_ascii_case("bulk") || p.eq_ignore_ascii_case("list")),
        seen: false,
    }
}

// ---------------------------------------------------------------- sending a reply (SMTP)

fn encode_header(s: &str) -> String {
    if s.is_ascii() {
        s.to_string()
    } else {
        format!("=?UTF-8?B?{}?=", localai::base64_pub(s.as_bytes()))
    }
}

/// The message as sent: plain text, UTF-8, with the reply's threading headers.
pub fn message(acc: &Account, d: &Draft) -> String {
    // A line break in a subject or an address would start a header of its own.
    let one_line = |s: &str| s.split(|c: char| c.is_control()).collect::<Vec<_>>().join(" ").trim().to_string();
    let person = |shown: &str, address: &str| {
        let shown = one_line(shown);
        if shown.is_empty() || shown == address {
            address.to_string()
        } else if shown.is_ascii() && shown.chars().any(|c| "()<>[]:;@\\,.\"".contains(c)) {
            format!("{} <{address}>", quoted(&shown))
        } else {
            format!("{} <{address}>", encode_header(&shown))
        }
    };
    let from = person(&acc.name, &acc.address);
    let domain = acc.address.rsplit('@').next().unwrap_or("localhost");
    let mut m = String::new();
    m.push_str(&format!("Date: {}\r\n", util::fmt_time(util::now_unix(), "%a, %d %b %Y %H:%M:%S %z", true)));
    m.push_str(&format!("From: {from}\r\nTo: {}\r\nSubject: {}\r\n", person(&name_of(&d.to), &one_line(&address_of(&d.to))), encode_header(&one_line(&d.subject))));
    m.push_str(&format!("Message-ID: <{}@{}>\r\n", localai::new_id("m"), domain));
    if !d.in_reply_to.is_empty() {
        // One to a line: a long conversation has many, and some servers
        // refuse a message with a line over 998 letters.
        let earlier = one_line(&format!("{} {}", d.references, d.in_reply_to));
        let earlier: Vec<&str> = earlier.split_whitespace().collect();
        m.push_str(&format!("In-Reply-To: {}\r\nReferences: {}\r\n", one_line(&d.in_reply_to), earlier.join("\r\n ")));
    }
    m.push_str("MIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\n");
    // Mail lines may be 998 letters at most, and some servers still turn
    // plain accents into question marks: then the text goes packed as base64.
    if !d.body.is_ascii() || d.body.lines().any(|l| l.len() > 900) {
        m.push_str("Content-Transfer-Encoding: base64\r\n\r\n");
        let packed = localai::base64_pub(d.body.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes());
        for l in packed.as_bytes().chunks(76) {
            m.push_str(&String::from_utf8_lossy(l));
            m.push_str("\r\n");
        }
        return m;
    }
    m.push_str("Content-Transfer-Encoding: 7bit\r\n\r\n");
    for l in d.body.replace("\r\n", "\n").lines() {
        m.push_str(l);
        m.push_str("\r\n");
    }
    m
}

fn curl_cfg(pairs: &[(&str, &str)]) -> String {
    pairs.iter().map(|(k, v)| format!("{k} = \"{}\"\n", v.replace('\\', "\\\\").replace('"', "\\\""))).collect()
}

/// Send one reply. Only ever called when Send is pressed.
pub fn send(acc: &Account, d: &Draft) -> Result<(), String> {
    if !acc.has_mail() {
        return Err("Connect your mail in Settings \u{203a} Check-ins first.".into());
    }
    let to = address_of(&d.to);
    if !to.contains('@') || to.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"') {
        return Err("The To address doesn't look right.".into());
    }
    let (host, port) = host_port(if acc.smtp.is_empty() { &acc.imap } else { &acc.smtp }, 465);
    if !valid_host(&host) {
        return Err("That mail server's name doesn't look right.".into());
    }
    let plain = cfg!(test) && host == "127.0.0.1";
    // The address's path is the name the computer greets the server with (and keeps curl from adding the file's name).
    let url = if plain || port != 465 { format!("smtp://{host}:{port}/localhost") } else { format!("smtps://{host}:{port}/localhost") };
    // The message goes through a file in memory (the runtime folder), not the drive.
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(std::env::temp_dir);
    let file = dir.join(format!("discovery-mail-{}.eml", localai::new_id("s")));
    util::write_atomic(&file, message(acc, d).as_bytes(), 0o600).map_err(|e| e.to_string())?;
    let user = format!("{}:{}", acc.address, acc.password);
    let mut cfg = curl_cfg(&[("url", &url), ("user", &user), ("mail-from", &acc.address), ("mail-rcpt", &to), ("upload-file", &file.to_string_lossy()), ("max-time", if cfg!(test) { "2" } else { "60" }), ("write-out", "%{stderr}@ %{exitcode} %{response_code} %{size_upload}\\n")]);
    let whole = fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    if !plain && url.starts_with("smtp://") {
        cfg.push_str("ssl-reqd\n");
    }
    if !plain && on_this_computer(&host) {
        cfg.push_str("insecure\n");
    }
    // How it went is known before curl says goodbye to the server, which one
    // that has gone quiet can hold up for minutes: that isn't waited for.
    let out = Command::new("curl").args(["-sS", "-K", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().and_then(|mut c| {
        let asked = c.stdin.take().expect("piped").write_all(cfg.as_bytes());
        let (mut said, mut end) = (String::new(), Vec::new());
        for l in BufReader::new(c.stderr.take().expect("piped")).split(b'\n').map_while(Result::ok) {
            let l = String::from_utf8_lossy(&l).into_owned();
            if let Some(e) = l.strip_prefix("@ ") {
                end = e.split_whitespace().map(|n| n.parse::<u64>().unwrap_or(0)).collect();
                break;
            }
            said.push_str(&l);
        }
        let _ = c.kill();
        let _ = c.wait();
        asked.map(|()| (said, end))
    });
    let _ = fs::remove_file(&file);
    let (why, end) = out.map_err(|e| e.to_string())?;
    let end = |i: usize| end.get(i).copied();
    if end(0) == Some(0) {
        return Ok(());
    }
    // All of it went, and the last thing heard was "go ahead" (354): the
    // server may have taken it without its yes coming back.
    if end(1) == Some(354) && end(2) >= Some(whole) {
        return Err("The mail server took the message but didn't say if it went out. Look in your Sent mail before you send it again.".into());
    }
    Err(match end(0) {
        Some(67) => "The mail server didn't accept the address and app password, so nothing was sent.".into(),
        Some(6) | Some(7) | Some(28) => "Couldn't reach the mail server, so nothing was sent. Is the computer online?".into(),
        Some(55) => "The mail server turned the message down, so nothing was sent.".into(),
        _ => format!("Nothing was sent: {}", why.trim().trim_start_matches("curl: ")),
    })
}

// ---------------------------------------------------------------- the calendar (iCal)

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CalEvent {
    pub title: String,
    pub start: i64,
    pub end: i64,
    #[serde(default)]
    pub all_day: bool,
    #[serde(default)]
    pub place: String,
}

/// Days since 1970-01-01 for a date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Monday = 0 .. Sunday = 6.
pub(crate) fn weekday(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32
}

pub(crate) fn days_in_month(y: i64, m: u32) -> u32 {
    let next = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) };
    (next - days_from_civil(y, m, 1)) as u32
}

#[derive(Debug, Clone, PartialEq)]
enum Zone {
    Utc,
    Local,
    Named(String),
}

/// Wall-clock time in a zone to seconds since 1970.
struct Clock {
    local_name: String,
    cache: HashMap<(String, i64), i64>,
}

impl Clock {
    fn new() -> Clock {
        let local_name = std::env::var("TZ").ok().map(|s| s.trim_start_matches(':').to_string()).filter(|s| !s.is_empty()).or_else(|| fs::read_link("/etc/localtime").ok().and_then(|p| p.to_string_lossy().split("zoneinfo/").nth(1).map(|s| s.to_string()))).unwrap_or_default();
        Clock { local_name, cache: HashMap::new() }
    }

    fn unix(&mut self, days: i64, secs: i64, zone: &Zone) -> i64 {
        let naive = days * 86400 + secs;
        match zone {
            Zone::Utc => naive,
            Zone::Named(n) if n != &self.local_name && valid_zone(n) => {
                if let Some(v) = self.cache.get(&(n.clone(), naive)) {
                    return *v;
                }
                let (y, m, d) = civil_from_days(days);
                let spec = format!("TZ=\"{n}\" {y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60);
                let v = Command::new("date").args(["-d", &spec, "+%s"]).env("LC_ALL", "C").output().ok().and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or_else(|| local_unix(naive));
                self.cache.insert((n.clone(), naive), v);
                v
            }
            _ => local_unix(naive),
        }
    }
}

fn valid_zone(n: &str) -> bool {
    !n.is_empty() && !n.contains("..") && n.chars().all(|c| c.is_ascii_alphanumeric() || "/_+-".contains(c)) && Path::new("/usr/share/zoneinfo").join(n).is_file()
}

/// Wall-clock seconds (as if UTC) in this computer's own zone to real seconds.
pub(crate) fn local_unix(naive: i64) -> i64 {
    let (y, m, d) = civil_from_days(naive.div_euclid(86400));
    let s = naive.rem_euclid(86400);
    // SAFETY: mktime fills a tm that this function owns.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        tm.tm_year = (y - 1900) as i32;
        tm.tm_mon = m as i32 - 1;
        tm.tm_mday = d as i32;
        tm.tm_hour = (s / 3600) as i32;
        tm.tm_min = (s / 60 % 60) as i32;
        tm.tm_sec = (s % 60) as i32;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm) as i64
    }
}

/// The local date (days since 1970) of a moment.
pub(crate) fn local_days(unix: i64) -> i64 {
    let y: i64 = util::fmt_time(unix, "%Y", true).parse().unwrap_or(1970);
    let m: u32 = util::fmt_time(unix, "%m", true).parse().unwrap_or(1);
    let d: u32 = util::fmt_time(unix, "%d", true).parse().unwrap_or(1);
    days_from_civil(y, m, d)
}

/// Midnight today, here.
pub fn start_of_today() -> i64 {
    local_unix(local_days(util::now_unix()) * 86400)
}

/// An iCal time: (days, seconds into the day, zone, all day).
fn ical_time(value: &str, params: &str) -> Option<(i64, i64, Zone, bool)> {
    let v = value.trim();
    // Check ASCII digits before slicing at byte offsets. Invalid dates
    // would otherwise roll into another month during date conversion.
    let date = v.get(..8)?;
    if !date.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (y, m, d) = (date[0..4].parse().ok()?, date[4..6].parse().ok()?, date[6..8].parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=days_in_month(y, m)).contains(&d) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    if v.len() == 8 {
        return Some((days, 0, Zone::Local, true));
    }
    let time = v.get(8..)?.strip_prefix(['T', 't'])?;
    let utc = time.strip_suffix(['Z', 'z']);
    let t = utc.unwrap_or(time);
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, min, sec) = (t[..2].parse::<i64>().ok()?, t[2..4].parse::<i64>().ok()?, t[4..].parse::<i64>().ok()?);
    if h > 23 || min > 59 || sec > 60 {
        return None;
    }
    let secs = h * 3600 + min * 60 + sec;
    let zone = if utc.is_some() {
        Zone::Utc
    } else if let Some(z) = params.split(';').find_map(|p| p.strip_prefix("TZID=")) {
        match zone_name(z).as_str() {
            "UTC" | "Etc/UTC" | "GMT" => Zone::Utc,
            z => Zone::Named(z.to_string()),
        }
    } else {
        Zone::Local
    };
    Some((days, secs, zone, false))
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match (c, if c == '\\' { it.next() } else { None }) {
            ('\\', Some('n' | 'N')) => out.push('\n'),
            ('\\', Some(x)) => out.push(x),
            _ => out.push(c),
        }
    }
    out
}

/// The name (with its parameters) and the value of a calendar line. A
/// parameter in quotes may hold a colon: Outlook writes
/// TZID="(UTC-05:00) Eastern Time (US & Canada)".
fn split_property(l: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = l.char_indices().find(|(_, c)| {
        quoted ^= *c == '"';
        *c == ':' && !quoted
    })?;
    Some((&l[..at.0], &l[at.0 + 1..]))
}

/// The name this computer knows a time zone by. Outlook and Exchange use
/// Windows' names, and some programs put their own path in front.
fn zone_name(n: &str) -> String {
    let n = n.trim_matches('"').trim();
    let known = [
        ("Eastern Standard Time", "Eastern Time", "America/New_York"),
        ("Central Standard Time", "Central Time", "America/Chicago"),
        ("Mountain Standard Time", "Mountain Time", "America/Denver"),
        ("Pacific Standard Time", "Pacific Time", "America/Los_Angeles"),
        ("US Mountain Standard Time", "Arizona", "America/Phoenix"),
        ("Alaskan Standard Time", "Alaska", "America/Anchorage"),
        ("Hawaiian Standard Time", "Hawaii", "Pacific/Honolulu"),
        ("Atlantic Standard Time", "Atlantic Time", "America/Halifax"),
        ("GMT Standard Time", "Dublin, Edinburgh, Lisbon, London", "Europe/London"),
        ("Greenwich Standard Time", "Monrovia, Reykjavik", "Atlantic/Reykjavik"),
        ("W. Europe Standard Time", "Amsterdam, Berlin", "Europe/Berlin"),
        ("Central Europe Standard Time", "Belgrade, Bratislava", "Europe/Budapest"),
        ("Romance Standard Time", "Brussels, Copenhagen", "Europe/Paris"),
        ("Central European Standard Time", "Sarajevo, Skopje", "Europe/Warsaw"),
        ("GTB Standard Time", "Athens, Bucharest", "Europe/Bucharest"),
        ("FLE Standard Time", "Helsinki, Kyiv", "Europe/Kiev"),
        ("Israel Standard Time", "Jerusalem", "Asia/Jerusalem"),
        ("Russian Standard Time", "Moscow", "Europe/Moscow"),
        ("Arabian Standard Time", "Abu Dhabi", "Asia/Dubai"),
        ("India Standard Time", "Chennai, Kolkata", "Asia/Kolkata"),
        ("SE Asia Standard Time", "Bangkok, Hanoi", "Asia/Bangkok"),
        ("China Standard Time", "Beijing", "Asia/Shanghai"),
        ("Singapore Standard Time", "Kuala Lumpur, Singapore", "Asia/Singapore"),
        ("Tokyo Standard Time", "Osaka, Sapporo, Tokyo", "Asia/Tokyo"),
        ("Korea Standard Time", "Seoul", "Asia/Seoul"),
        ("AUS Eastern Standard Time", "Canberra, Melbourne", "Australia/Sydney"),
        ("New Zealand Standard Time", "Auckland, Wellington", "Pacific/Auckland"),
        ("E. South America Standard Time", "Brasilia", "America/Sao_Paulo"),
        ("Central Standard Time (Mexico)", "Guadalajara, Mexico City", "America/Mexico_City"),
    ];
    // "(UTC-05:00) Eastern Time (US & Canada)": the words after the offset.
    let words = n.strip_prefix('(').and_then(|r| r.split_once(") ")).map(|x| x.1);
    if let Some(k) = known.iter().find(|k| k.0.eq_ignore_ascii_case(n) || words.is_some_and(|w| w.starts_with(k.1))) {
        return k.2.into();
    }
    // "/freeassociation.sourceforge.net/America/New_York"
    let parts: Vec<&str> = n.split('/').collect();
    for i in 1..parts.len() {
        let tail = parts[i..].join("/");
        if !valid_zone(n) && tail.contains('/') && valid_zone(&tail) {
            return tail;
        }
    }
    n.to_string()
}

#[derive(Debug, Default)]
struct Rule {
    freq: String,
    interval: i64,
    count: Option<u32>,
    until: Option<i64>,
    byday: Vec<(i32, u32)>,
    bymonthday: Vec<i32>,
    bymonth: Vec<u32>,
    /// Which of a month's matching days: 2 with BYDAY=TU is the second
    /// Tuesday (Outlook's way), -1 with Monday to Friday the last working day.
    bysetpos: Vec<i32>,
    /// The day weeks start on, which matters for "every other week".
    week_start: u32,
}

fn rule(s: &str, clock: &mut Clock, zone: &Zone) -> Rule {
    let mut r = Rule { interval: 1, ..Default::default() };
    for part in s.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k {
            "FREQ" => r.freq = v.to_string(),
            "INTERVAL" => r.interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => r.count = v.parse().ok(),
            // A bare date means to the end of that day, where the event is.
            "UNTIL" => r.until = ical_time(v, "").map(|(d, s, z, day)| if day { clock.unix(d, 86399, zone) } else { clock.unix(d, s, &z) }),
            "BYMONTHDAY" => r.bymonthday = v.split(',').filter_map(|x| x.parse().ok()).collect(),
            "BYMONTH" => r.bymonth = v.split(',').filter_map(|x| x.parse().ok()).collect(),
            "BYSETPOS" => r.bysetpos = v.split(',').filter_map(|x| x.parse().ok()).filter(|x| *x != 0).collect(),
            "WKST" => r.week_start = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| *x == v).unwrap_or(0) as u32,
            "BYDAY" => {
                for d in v.split(',') {
                    let Some((n, w)) = d.split_at_checked(d.len().saturating_sub(2)) else { continue };
                    let wd = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| *x == w);
                    if let Some(wd) = wd {
                        let ordinal = if n.is_empty() { 0 } else {
                            let Ok(value @ (-53..=-1 | 1..=53)) = n.parse::<i32>() else { continue };
                            value
                        };
                        r.byday.push((ordinal, wd as u32));
                    }
                }
            }
            _ => {}
        }
    }
    r
}

fn rule_hits(r: &Rule, start: i64, day: i64) -> bool {
    if !day_hits(r, start, day) {
        return false;
    }
    if r.bysetpos.is_empty() || !matches!(r.freq.as_str(), "MONTHLY" | "YEARLY") {
        return true;
    }
    // Its place among the month's days that fit, counted from either end.
    let (y, m, d) = civil_from_days(day);
    let first = day - d as i64 + 1;
    let fit: Vec<i64> = (first..first + days_in_month(y, m) as i64).filter(|x| day_hits(r, start, *x)).collect();
    let at = fit.iter().position(|x| *x == day).unwrap_or(0) as i32;
    r.bysetpos.iter().any(|&p| if p > 0 { at + 1 == p } else { at - fit.len() as i32 == p })
}

fn day_hits(r: &Rule, start: i64, day: i64) -> bool {
    let (sy, sm, sd) = civil_from_days(start);
    let (y, m, d) = civil_from_days(day);
    let wd = weekday(day);
    let in_month = |nth: i32| -> bool {
        if nth == 0 {
            return true;
        }
        if nth > 0 {
            (d as i32 - 1) / 7 + 1 == nth
        } else {
            (days_in_month(y, m) as i32 - d as i32) / 7 + 1 == -nth
        }
    };
    if !r.bymonth.is_empty() && !r.bymonth.contains(&m) {
        return false;
    }
    let on_date = r.bymonthday.iter().any(|&x| x == d as i32 || (x < 0 && days_in_month(y, m) as i32 + x + 1 == d as i32));
    // "BYDAY=TU;BYMONTHDAY=8,9,10,11,12,13,14" is one Tuesday, not every one.
    if matches!(r.freq.as_str(), "MONTHLY" | "YEARLY") && !r.byday.is_empty() && !r.bymonthday.is_empty() && !on_date {
        return false;
    }
    match r.freq.as_str() {
        "DAILY" => (day - start) % r.interval == 0 && (r.byday.is_empty() || r.byday.iter().any(|x| x.1 == wd)),
        "WEEKLY" => {
            let week = |x: i64| x - (weekday(x) + 7 - r.week_start) as i64 % 7;
            let weeks = (week(day) - week(start)) / 7;
            weeks % r.interval == 0 && if r.byday.is_empty() { wd == weekday(start) } else { r.byday.iter().any(|x| x.1 == wd) }
        }
        "MONTHLY" => {
            let months = (y * 12 + m as i64) - (sy * 12 + sm as i64);
            months % r.interval == 0
                && if !r.byday.is_empty() {
                    r.byday.iter().any(|x| x.1 == wd && in_month(x.0))
                } else if !r.bymonthday.is_empty() {
                    on_date
                } else {
                    d == sd
                }
        }
        "YEARLY" => {
            (y - sy) % r.interval == 0
                && (if r.bymonth.is_empty() { m == sm } else { true })
                && if !r.byday.is_empty() {
                    r.byday.iter().any(|x| x.1 == wd && in_month(x.0))
                } else if !r.bymonthday.is_empty() {
                    on_date
                } else {
                    d == sd
                }
        }
        _ => day == start,
    }
}

/// The events of an iCal file that touch the time from `from` to `to`, by start.
pub fn events_in(ics: &str, from: i64, to: i64) -> Vec<CalEvent> {
    let mut clock = Clock::new();
    // Lines that carry on start with a space or a tab.
    let mut lines: Vec<String> = Vec::new();
    for l in ics.replace("\r\n", "\n").split('\n') {
        if (l.starts_with(' ') || l.starts_with('\t')) && !lines.is_empty() {
            lines.last_mut().expect("checked").push_str(&l[1..]);
        } else {
            lines.push(l.to_string());
        }
    }
    type Props = Vec<(String, String, String)>;
    let mut events: Vec<Props> = Vec::new();
    let mut cur: Option<Props> = None;
    let mut depth = 0;
    for l in lines {
        if l == "BEGIN:VEVENT" {
            cur = Some(Vec::new());
            depth = 0;
            continue;
        }
        if l == "END:VEVENT" {
            if let Some(c) = cur.take() {
                events.push(c);
            }
            continue;
        }
        let Some(c) = cur.as_mut() else { continue };
        // Alarms inside an event have their own words.
        if l.starts_with("BEGIN:") {
            depth += 1;
        } else if l.starts_with("END:") {
            depth -= 1;
        } else if depth == 0 {
            if let Some((k, v)) = split_property(&l) {
                let (name, params) = k.split_once(';').unwrap_or((k, ""));
                c.push((name.to_ascii_uppercase(), params.to_string(), v.to_string()));
            }
        }
    }
    let get = |e: &Props, n: &str| e.iter().find(|p| p.0 == n).cloned();
    // Changed single occurrences of a repeating event: (uid, the time they replace).
    let mut moved: Vec<(String, i64)> = Vec::new();
    for e in &events {
        if let (Some(uid), Some(rid)) = (get(e, "UID"), get(e, "RECURRENCE-ID")) {
            if let Some((d, s, z, _)) = ical_time(&rid.2, &rid.1) {
                moved.push((uid.2, clock.unix(d, s, &z)));
            }
        }
    }
    let mut out = Vec::new();
    for e in &events {
        if get(e, "STATUS").is_some_and(|s| s.2.eq_ignore_ascii_case("CANCELLED")) {
            continue;
        }
        let Some(st) = get(e, "DTSTART") else { continue };
        let Some((sday, ssec, zone, all_day)) = ical_time(&st.2, &st.1) else { continue };
        // A calendar can hold years of events, and working out a moment in
        // another time zone is slow: pass over the ones far from the window.
        let ends = get(e, "DTEND").and_then(|x| ical_time(&x.2, &x.1)).map_or(sday + 400, |x| x.0);
        if get(e, "RRULE").is_none() && ((ends + 2) * 86400 < from || (sday - 2) * 86400 > to) {
            continue;
        }
        let length = match get(e, "DTEND").and_then(|x| ical_time(&x.2, &x.1)) {
            // Dates count calendar days. Timed endpoints can be in
            // different zones or on opposite sides of a clock change.
            Some((d, _, _, _)) if all_day => (d - sday) * 86400,
            Some((d, s, z, _)) => clock.unix(d, s, &z) - clock.unix(sday, ssec, &zone),
            None => get(e, "DURATION").map(|x| duration(&x.2)).unwrap_or(if all_day { 86400 } else { 0 }),
        }
        .max(0);
        let title = get(e, "SUMMARY").map(|x| unescape(&x.2)).unwrap_or_else(|| "(No title)".into());
        let place = get(e, "LOCATION").map(|x| unescape(&x.2)).unwrap_or_default();
        let uid = get(e, "UID").map(|x| x.2).unwrap_or_default();
        let push = |day: i64, start: i64, out: &mut Vec<CalEvent>| {
            let end = if all_day { local_unix(day * 86400 + length) } else { start + length };
            if start < to && (end > from || (end == start && start >= from)) {
                out.push(CalEvent { title: title.clone(), start, end, all_day, place: place.clone() });
            }
        };
        let Some(rr) = get(e, "RRULE") else {
            push(sday, clock.unix(sday, ssec, &zone), &mut out);
            continue;
        };
        if get(e, "RECURRENCE-ID").is_some() {
            push(sday, clock.unix(sday, ssec, &zone), &mut out);
            continue;
        }
        let r = rule(&rr.2, &mut clock, &zone);
        let mut skip: Vec<i64> = Vec::new();
        for x in e.iter().filter(|p| p.0 == "EXDATE") {
            for v in x.2.split(',') {
                if let Some((d, s, z, _)) = ical_time(v, &x.1) {
                    skip.push(clock.unix(d, s, &z));
                }
            }
        }
        // Walk day by day from the first one to the end of the window (at most 40 years).
        let last_day = r.until.unwrap_or(to).min(to).div_euclid(86400) + 2;
        let mut n = 0u32;
        let mut day = sday.max(last_day - 40 * 366);
        if r.count.is_some() {
            day = sday;
        }
        while day <= last_day {
            if rule_hits(&r, sday, day) {
                n += 1;
                if r.count.is_some_and(|c| n > c) {
                    break;
                }
                if day * 86400 + ssec + length + 2 * 86400 >= from {
                    let start = clock.unix(day, ssec, &zone);
                    // UNTIL is inclusive and often UTC even for a local meeting.
                    if r.until.is_some_and(|u| start > u) {
                        break;
                    }
                    if !skip.contains(&start) && !moved.iter().any(|(u, t)| u == &uid && *t == start) {
                        push(day, start, &mut out);
                    }
                }
            }
            day += 1;
        }
    }
    out.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    out.dedup();
    out
}

/// "PT1H30M" → seconds.
fn duration(s: &str) -> i64 {
    let mut total = 0;
    let mut num = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            num.push(c);
            continue;
        }
        let n: i64 = num.parse().unwrap_or(0).min(100_000_000);
        num.clear();
        total += n * match c {
            'W' => 7 * 86400,
            'D' => 86400,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => 0,
        };
    }
    if s.starts_with('-') {
        -total
    } else {
        total
    }
}

/// A calendar's words with its long lines joined again. Some calendars break
/// a line in the middle of an accented letter, so this comes before UTF-8.
fn calendar_text(raw: &[u8]) -> String {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let eol = if raw[i..].starts_with(b"\r\n") { 2 } else { (raw[i] == b'\n') as usize };
        if eol > 0 && matches!(raw.get(i + eol), Some(b' ' | b'\t')) {
            i += eol + 1;
            continue;
        }
        out.push(raw[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn fetch_calendar(url: &str) -> Result<String, String> {
    let o = Command::new("curl")
        .args(["-sSL", "--compressed", "--max-time", "40", "--max-filesize", "20000000", "--proto", "=https", "-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            // The address is private, so it goes in on stdin, not the command line.
            c.stdin.take().expect("piped").write_all(curl_cfg(&[("url", url)]).as_bytes())?;
            c.wait_with_output()
        })
        .map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(if matches!(o.status.code(), Some(6) | Some(7) | Some(28)) { "Couldn't reach the calendar. Is the computer online?".into() } else { "Couldn't read the calendar from that address.".into() });
    }
    let t = calendar_text(&o.stdout);
    if !t.contains("BEGIN:VCALENDAR") {
        return Err("That address didn't give a calendar. Use the private iCal address (it ends in .ics).".into());
    }
    Ok(t)
}

/// End a calendar query at the same local time, including on 23- and 25-hour days.
fn calendar_end(from: i64, days: u32) -> i64 {
    let t: libc::time_t = from;
    // SAFETY: both calls use a local tm and a valid time_t.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&t, &mut tm).is_null() {
            return from;
        }
        tm.tm_mday += days.clamp(1, 31) as i32;
        tm.tm_isdst = -1;
        libc::mktime(&mut tm)
    }
}

/// Everything on the calendars from `from`, for `days` days.
pub fn calendar(acc: &Account, from: i64, days: u32) -> (Vec<CalEvent>, Vec<String>) {
    let to = calendar_end(from, days);
    let mut all = Vec::new();
    let mut errors = Vec::new();
    for u in &acc.calendars {
        match fetch_calendar(u) {
            Ok(t) => all.extend(events_in(&t, from, to)),
            Err(e) => errors.push(e),
        }
    }
    all.sort_by(|a, b| (a.start, &a.title).cmp(&(b.start, &b.title)));
    all.dedup();
    (all, errors)
}

/// "Today 3:00 PM", "Tomorrow, all day".
pub fn when_words(e: &CalEvent, now: i64) -> String {
    let today = local_days(now);
    let d = local_days(e.start);
    let day = match d - today {
        0 => "Today".to_string(),
        1 => "Tomorrow".to_string(),
        -1 => "Yesterday".to_string(),
        _ => util::fmt_time(e.start, "%A, %B %-d,", true),
    };
    if e.all_day {
        format!("{day}, all day")
    } else {
        format!("{day} {}", util::fmt_time(e.start, "%-I:%M %p", true))
    }
}

// ---------------------------------------------------------------- the Today list

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub to: String,
    pub subject: String,
    pub body: String,
    #[serde(default)]
    pub in_reply_to: String,
    #[serde(default)]
    pub references: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    /// "mail" (something that needs the person) or "todo" (their own).
    pub kind: String,
    pub title: String,
    #[serde(default)]
    pub why: String,
    /// Who it's from, for mail.
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub made: i64,
    /// When it was done, sent or skipped (0 = still open).
    #[serde(default)]
    pub done: i64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outcome: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<Draft>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Today {
    /// When mail and calendars were last looked at.
    #[serde(default)]
    pub checked: i64,
    #[serde(default)]
    pub last_uid: u64,
    #[serde(default)]
    pub uid_validity: u64,
    /// What went wrong at the last check, in plain words.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
    /// New mail at the last check that didn't need the person, in a sentence.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quiet: String,
    #[serde(default)]
    pub items: Vec<Item>,
    /// Today's and tomorrow's events, as of the last check.
    #[serde(default)]
    pub events: Vec<CalEvent>,
}

impl Today {
    pub fn open(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| i.done == 0)
    }
    /// Things that need the person (open items).
    pub fn waiting(&self) -> usize {
        self.open().count()
    }
}

fn today_file(home: &Path) -> PathBuf {
    localai::data_dir(home).join("today.json")
}

pub fn load(home: &Path) -> Today {
    crate::localai_mend::object(&today_file(home))
}

/// Serialize only the read/modify/write, never a network request or model run.
/// An inaccessible list must not become an empty one on the next edit, and
/// of a damaged one everything that can be read stays (5.161).
fn edit_list(home: &Path, edit: impl FnOnce(&mut Today)) -> util::Result<()> {
    let _writer = util::Lock::take_wait(&localai::data_dir(home).join("today-write.lock"), 2)?;
    let path = today_file(home);
    let old = match fs::read(&path) {
        Ok(bytes) => Some(bytes),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let mut t = match &old {
        Some(_) => crate::localai_mend::read_object::<Today>(&path)?.0,
        None => Today::default(),
    };
    edit(&mut t);
    tidy(&mut t, util::now_unix());
    let bytes = serde_json::to_vec_pretty(&t)?;
    if old.as_ref() != Some(&bytes) {
        util::write_atomic(&path, &bytes, 0o600)?;
    }
    Ok(())
}

/// Done things go the next day; mail nobody acted on goes after a week.
fn tidy(t: &mut Today, now: i64) {
    let today = start_of_today().min(now);
    t.items.retain(|i| if i.done > 0 { i.done >= today } else { i.kind != "mail" || i.made > now - 7 * 86400 });
    t.events.retain(|e| e.end.max(e.start) >= today);
}

pub fn add_todo(home: &Path, text: &str) -> util::Result<Item> {
    let i = Item { id: localai::new_id("t"), kind: "todo".into(), title: text.trim().chars().take(200).collect(), made: util::now_unix(), ..Default::default() };
    edit_list(home, |t| t.items.push(i.clone()))?;
    Ok(i)
}

/// Take a to-do off again: Undo, after Local AI added it.
pub(crate) fn take_off(home: &Path, id: &str) -> std::result::Result<(), String> {
    let mut there = false;
    edit_list(home, |t| {
        there = t.items.iter().any(|i| i.id == id && i.done == 0);
        t.items.retain(|i| i.id != id || i.done > 0);
    })
    .map_err(|e| e.to_string())?;
    if there { Ok(()) } else { Err("it isn't on the list any more".into()) }
}

/// The to-dos of their own that these words may be about: "I've called the
/// dentist, so that's done", with "call the dentist" still open.
pub fn told_done(home: &Path, said: &str) -> Vec<String> {
    let s = format!(" {} ", said.to_lowercase().replace('\u{2019}', "'"));
    const DONE: [&str; 18] = [" done", " finished", "i've ", " i have ", " we've ", " already ", " called ", " bought ", " paid ", " returned ", " sent ", " got ", " took ", " booked ", " ordered ", " brought ", " went ", " picked up "];
    const NOT_YET: [&str; 8] = ["have to ", "need to ", "n't ", " not ", "remind ", " add ", "should ", "going to "];
    if s.len() > 600 || s.trim_end().ends_with('?') || !DONE.iter().any(|d| s.contains(d)) || NOT_YET.iter().any(|d| s.contains(d)) {
        return Vec::new();
    }
    load(home).open().filter(|i| i.kind == "todo" && i.draft.is_none()).filter(|i| { let n = shares(&i.title, &s); n > 0 && n * 2 >= weighty(&i.title).len() }).map(|i| i.title.clone()).take(4).collect()
}

/// The words of a to-do that say what it is about.
fn weighty(t: &str) -> Vec<String> {
    let all: Vec<String> = t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2 && !["the", "and", "for", "with", "from", "this", "that", "today", "tomorrow", "call", "get", "make", "about", "her", "his", "our", "your"].contains(w)).map(str::to_string).collect();
    if all.is_empty() { t.to_lowercase().split_whitespace().map(str::to_string).collect() } else { all }
}

/// How many of them are in these words, whatever their ending.
fn shares(title: &str, said: &str) -> usize {
    let said: Vec<&str> = said.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    weighty(title).iter().filter(|w| { let n = w.chars().count(); let stem: String = w.chars().take(if n > 5 { n - 2 } else { n }).collect(); said.iter().any(|s| s.starts_with(stem.as_str())) }).count()
}

/// Words to match when a model wants to tick something off. Recognize common
/// completed verbs, but never infer a different subject or action from a stem.
fn completion_words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty() && !["a", "an", "the", "and", "to", "for", "with", "from",
            "of", "in", "on", "at", "my", "your", "our", "i", "we", "is", "was", "were",
            "has", "have", "had", "been", "already", "done", "finished", "completed", "complete",
            "mark", "off", "please", "today", "tomorrow"].contains(w))
        .map(|w| match w {
            "paid" | "paying" => "pay",
            "called" | "calling" => "call",
            "bought" | "buying" => "buy",
            "renewed" | "renewing" => "renew",
            "returned" | "returning" => "return",
            "sent" | "sending" => "send",
            "booked" | "booking" => "book",
            "picked" | "picking" => "pick",
            "took" | "taken" | "taking" => "take",
            "ordered" | "ordering" => "order",
            "brought" | "bringing" => "bring",
            "got" | "getting" => "get",
            "made" | "making" => "make",
            "went" | "going" => "go",
            _ => w,
        }.to_string()).collect()
}

fn completion_action(w: &str) -> bool {
    ["pay", "call", "buy", "renew", "return", "send", "book", "pick", "up", "take",
        "order", "bring", "get", "make", "go", "do", "check", "finish", "read",
        "write", "clean", "wash", "put", "move", "set", "schedule"].contains(&w)
}

/// The open item that words like "dentist call" stand for. Err: the titles,
/// when it could be more than one. Meaningful shorthand may omit words from
/// the title; it must not add a different subject or action.
pub fn open_one(t: &Today, want: &str) -> std::result::Result<Option<Item>, Vec<String>> {
    let want = want.trim().to_lowercase();
    if want.is_empty() {
        return Ok(None);
    }
    if let Some(i) = t.open().find(|i| i.title.to_lowercase() == want) {
        return Ok(Some(i.clone()));
    }
    let terms = completion_words(&want);
    if !terms.iter().any(|w| !completion_action(w)) {
        return Ok(None);
    }
    let close: Vec<&Item> = t.open().filter(|i| {
        let title = completion_words(&i.title);
        // "Paid the electricity bill" is the item "Electricity bill" too.
        let acts = title.iter().any(|w| completion_action(w));
        terms.iter().all(|w| title.contains(w) || !acts && completion_action(w))
    }).collect();
    match close.as_slice() {
        [] => Ok(None),
        [one] => Ok(Some((*one).clone())),
        // The same to-do twice: either one.
        [one, rest @ ..] if rest.iter().all(|i| i.title.eq_ignore_ascii_case(&one.title)) => Ok(Some((*one).clone())),
        more => Err(more.iter().take(6).map(|i| i.title.clone()).collect()),
    }
}

#[test]
fn a_finished_to_do_is_known_by_its_words() {
    let home = std::env::temp_dir().join(format!("discovery-told-done-{}", std::process::id()));
    let _ = fs::remove_dir_all(&home);
    for t in ["buy milk", "call the dentist", "return the drill to Tom", "pay the water bill", "pay the phone bill"] {
        add_todo(&home, t).unwrap();
    }
    for (said, want) in [
        ("I've called the dentist, so that's done.", vec!["call the dentist"]),
        ("Tom got his drill back", vec!["return the drill to Tom"]),
        ("I bought the milk already", vec!["buy milk"]),
        ("I have to call the dentist", vec![]),
        ("I haven't called the dentist", vec![]),
        ("Did I call the dentist already?", vec![]),
        ("I've finished my book", vec![]),
    ] {
        assert_eq!(told_done(&home, said), want, "{said}");
    }
    let t = load(&home);
    let one = |w: &str| open_one(&t, w).map(|i| i.map(|i| i.title));
    assert_eq!(one("dentist call"), Ok(Some("call the dentist".into())));
    assert_eq!(one("milk"), Ok(Some("buy milk".into())));
    assert_eq!(one("the water bill is paid"), Ok(Some("pay the water bill".into())));
    assert_eq!(one("bill").unwrap_err().len(), 2);
    assert_eq!((one("the car"), one("")), (Ok(None), Ok(None)));
    add_todo(&home, "Electricity bill").unwrap();
    assert_eq!(open_one(&load(&home), "paid the electricity bill").map(|i| i.map(|i| i.title)), Ok(Some("Electricity bill".into())));
    let _ = fs::remove_dir_all(&home);
}

#[test]
fn completion_does_not_guess_an_unrelated_todo() {
    use crate::localai_tools::{run, Ctx};
    let home = std::env::temp_dir().join(localai::new_id("today-match"));
    let prefs = localai::Prefs::default();
    let stop = AtomicBool::new(false);
    let cache = localai::ExtractionCache::default();
    let chat = localai::Chat::new("", "m", 1);
    let ctx = Ctx { home: &home, chat_id: &chat.id, chat: &chat, stop: &stop, prefs: &prefs,
        project: None, private: false, cache: &cache, trail: Default::default() };
    add_todo(&home, "pay the water bill").unwrap();
    add_todo(&home, "renew credit card").unwrap();
    add_todo(&home, "buy milk").unwrap();
    add_todo(&home, "call the dentist").unwrap();
    add_todo(&home, "call the phone company").unwrap();
    // A missing task is not the closest task with a different subject.
    for phrase in ["pay electricity bill", "car", "buy bread", "dentist appointment", "call", "pay", "pay credit card"] {
        let result = run(&ctx, "today_list", &json!({"action":"done", "text":phrase}));
        assert!(result.result["error"].is_string(), "{phrase}: {}", result.result);
        assert_eq!(load(&home).waiting(), 5, "{phrase} marked something done");
    }
    // Known titles and meaningful shorthand still work.
    for (phrase, title) in [("the water bill is paid", "pay the water bill"),
        ("milk", "buy milk"), ("dentist call", "call the dentist"),
        ("renew credit card", "renew credit card"), ("phone company", "call the phone company")] {
        let result = run(&ctx, "today_list", &json!({"action":"done", "text":phrase}));
        assert_eq!(result.result["done"], title, "{phrase}: {}", result.result);
    }
    assert_eq!(load(&home).waiting(), 0);
    let _ = fs::remove_dir_all(home);
}

pub fn set_done(home: &Path, id: &str, done: bool, outcome: &str) -> util::Result<()> {
    edit_list(home, |t| {
        if let Some(i) = t.items.iter_mut().find(|i| i.id == id) {
            i.done = if done { util::now_unix() } else { 0 };
            i.outcome = if done { outcome.into() } else { String::new() };
        }
    })
}

pub fn set_draft(home: &Path, id: &str, body: &str) -> util::Result<()> {
    edit_list(home, |t| {
        if let Some(d) = t.items.iter_mut().find(|i| i.id == id).and_then(|i| i.draft.as_mut()) {
            d.body = body.to_string();
        }
    })
}

/// Add a draft written in a chat, for the person to Send, Edit or Skip.
pub fn add_draft(home: &Path, title: &str, d: Draft) -> util::Result<Item> {
    let i = Item { id: localai::new_id("t"), kind: "mail".into(), title: title.trim().chars().take(120).collect(), why: "Drafted in a chat".into(), from: d.to.clone(), made: util::now_unix(), draft: Some(d), ..Default::default() };
    edit_list(home, |t| t.items.push(i.clone()))?;
    Ok(i)
}

/// Send an item's draft and mark it done.
pub fn send_item(home: &Path, id: &str) -> Result<(), String> {
    let acc = account(home);
    let t = load(home);
    let i = t.items.iter().find(|i| i.id == id).ok_or("That draft is gone.")?;
    if i.done > 0 && i.outcome == "Sent" {
        return Err("That one was already sent.".into());
    }
    let d = i.draft.clone().ok_or("That draft is gone.")?;
    // Sent, but the list couldn't be written: pressing Send again must not
    // send it twice (5.161).
    static WENT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let went = || WENT.lock().unwrap_or_else(|e| e.into_inner());
    if !went().iter().any(|x| x == id) {
        send(&acc, &d)?;
        went().push(id.to_string());
    }
    set_done(home, id, true, "Sent").map_err(|e| format!("It was sent, but the list couldn't be saved ({e}). Press Skip on it when there is room on the drive."))
}

// ---------------------------------------------------------------- the check-in

/// Switch the every-three-hours check on or off.
pub fn set_checkins(on: bool) {
    if cfg!(test) {
        return;
    }
    let verb = if on { "enable" } else { "disable" };
    let _ = Command::new("systemctl").args(["--user", verb, "--now", "discovery-ai-checkin.timer"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

/// What one check found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Found {
    pub new_mail: usize,
    pub new_items: Vec<String>,
    pub events: usize,
    pub errors: Vec<String>,
}

struct Lock(#[allow(dead_code)] fs::File);

fn lock(home: &Path, name: &str) -> Option<Lock> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    fs::create_dir_all(localai::data_dir(home)).ok()?;
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(localai::data_dir(home).join(name)).ok()?;
    // SAFETY: flock on a descriptor this function owns.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    (r == 0).then_some(Lock(f))
}

/// The ask that sorts new mail. The answer is JSON (see `sorted`).
pub fn sort_prompt(mails: &[Mail], about: &str, name: &str) -> String {
    let who = if name.trim().is_empty() { "the person".to_string() } else { name.trim().to_string() };
    let mut s = format!(
        "You look through {who}'s new email for their Today list.{}\n\
         An email needs them when a real person asks or tells them something that wants an answer or an action, or when there is a bill, a deadline, an appointment, a delivery problem, a security warning or money involved. Newsletters, adverts, receipts, social media and automatic notices don't, unless they hold a deadline or a problem.\n\
         For each email that needs them, write a short action as the title (\"Reply to Ana about Saturday\", \"Pay the water bill by Friday\"), one sentence on why, and, when a reply is wanted and you have what you need to write it, a short ready-to-send reply in their voice: friendly, plain, no subject line, no placeholders like [your name]{}. Leave reply empty when they must decide something first.\n\
         Answer with JSON only, like this: {{\"items\":[{{\"n\":1,\"title\":\"...\",\"why\":\"...\",\"reply\":\"...\"}}],\"quiet\":\"One sentence about the rest, or empty\"}}\n\
         List only emails that need them. Today is {}.\n\nThe emails:\n",
        if about.trim().is_empty() { String::new() } else { format!(" About them: {}", about.trim()) },
        if name.trim().is_empty() { String::new() } else { format!(", signed {}", name.trim().split_whitespace().next().unwrap_or("")) },
        util::fmt_time(util::now_unix(), "%A %-d %B %Y", true)
    );
    for (i, m) in mails.iter().enumerate() {
        s.push_str(&format!("\n[{}] From: {} | Subject: {}{}{}{}\n{}\n", i + 1, m.from, m.subject, if m.date.is_empty() { String::new() } else { format!(" | {}", m.date) }, if m.bulk { " | sent to a list" } else { "" }, if m.seen { " | already opened" } else { "" }, crate::library::clip(&m.text, 1500).0));
    }
    s
}

/// Read the model's answer: (mail number from 1, title, why, reply), and the quiet sentence.
pub fn sorted(answer: &str) -> Option<(Vec<(usize, String, String, String)>, String)> {
    let a = answer.find('{')?;
    let b = answer.rfind('}')?;
    let v: Value = serde_json::from_str(answer.get(a..=b)?).ok()?;
    let mut out = Vec::new();
    for x in v["items"].as_array().cloned().unwrap_or_default() {
        let n = x["n"].as_u64().or_else(|| x["n"].as_str().and_then(|s| s.trim().parse().ok())).unwrap_or(0) as usize;
        let title = x["title"].as_str().unwrap_or("").trim().to_string();
        if n == 0 || title.is_empty() {
            continue;
        }
        out.push((n, title, x["why"].as_str().unwrap_or("").trim().to_string(), x["reply"].as_str().unwrap_or("").trim().to_string()));
    }
    Some((out, v["quiet"].as_str().unwrap_or("").trim().to_string()))
}

/// Without a model: everything from a person (not a list) needs a look.
fn plain_sort(mails: &[Mail]) -> Vec<(usize, String, String, String)> {
    mails.iter().enumerate().filter(|(_, m)| !m.bulk && !m.seen).map(|(i, m)| (i + 1, format!("Read: {}", if m.subject.is_empty() { "(no subject)" } else { &m.subject }), "New mail from a person.".to_string(), String::new())).collect()
}

/// The model the sorting uses: the most capable one that fits on this
/// computer (a big brain is too slow for this), never an online one.
fn sorting_model(home: &Path) -> Option<Model> {
    let prefs = localai::load_prefs(home);
    let models = localai::models(home, &prefs);
    localai::auto_pick(&models, "plan", 2, false, localai::run_room())
}

impl Found {
    /// Was it only the connection (or Proton's Bridge, still starting)? Then
    /// it is worth another try in a moment; a wrong password is not.
    pub fn only_unreached(&self) -> bool {
        !self.errors.is_empty() && self.errors.iter().all(|e| e.contains("Is the computer online?") || e.contains("isn't answering"))
    }
}

/// Look at new mail and the calendars once and bring the Today list up to
/// date. `model_ok`: the model may sort the mail (else a plain sort).
pub fn check_in(home: &Path, model_ok: bool) -> Found {
    let mut found = Found::default();
    let Some(_me) = lock(home, "today.lock") else {
        found.errors.push("A check is already going.".into());
        return found;
    };
    let prefs = localai::load_prefs(home);
    if prefs.offline {
        found.errors.push("Local AI is set to stay offline.".into());
        return found;
    }
    let acc = account(home);
    let mut t = load(home);
    // Collect only new mail items. The current tasks, drafts and completion
    // states will come from disk when the check finishes.
    t.items.clear();
    let now = util::now_unix();
    t.error.clear();
    if !acc.calendars.is_empty() {
        let (ev, errs) = calendar(&acc, start_of_today(), 2);
        found.events = ev.len();
        if errs.is_empty() || !ev.is_empty() {
            t.events = ev;
        }
        found.errors.extend(errs);
    } else {
        t.events.clear();
    }
    if acc.has_mail() {
        let got = (|| -> Result<(u64, Vec<Mail>), String> {
            let mut m = Imap::open(&acc)?;
            m.login(&acc)?;
            let (v, uids) = new_uids(&mut m, t.last_uid, t.uid_validity, 25)?;
            let mails = fetch(&mut m, &uids)?;
            m.logout();
            Ok((v, mails))
        })();
        match got {
            Err(e) => found.errors.push(bridge_words(&acc, e)),
            Ok((v, mails)) => {
                // UIDs can start over when UIDVALIDITY changes, even if
                // the fresh search found no messages. Count every fetched
                // UID before filtering out messages we sent ourselves.
                if v != 0 && v != t.uid_validity {
                    t.uid_validity = v;
                    t.last_uid = 0;
                }
                if let Some(last) = mails.iter().map(|m| m.uid).max() {
                    t.last_uid = t.last_uid.max(last);
                }
                found.new_mail = mails.len();
                // Mail sent by the person themselves isn't for the list.
                let mine = acc.address.to_lowercase();
                let mails: Vec<Mail> = mails.into_iter().filter(|m| address_of(&m.from).to_lowercase() != mine).collect();
                let mut picks = None;
                if !mails.is_empty() && model_ok {
                    // Wait for the graphics card if a long job holds it (up to 20 minutes), never alongside.
                    let mut gpu = None;
                    for _ in 0..240 {
                        gpu = crate::localai_extras::gpu_turn(home);
                        if gpu.is_some() {
                            break;
                        }
                        std::thread::sleep(std::time::Duration::from_secs(5));
                    }
                    if gpu.is_some() {
                        if let Some(model) = sorting_model(home) {
                            // All of them have to fit in what the model keeps in mind.
                            let each = (localai::room_for(&model) * 2 / mails.len()).clamp(200, 1500);
                            let short: Vec<Mail> = mails.iter().map(|m| Mail { text: crate::library::clip(&m.text, each).0, ..m.clone() }).collect();
                            let ask = sort_prompt(&short, &prefs.about, &acc.name);
                            if let Ok(a) = localai::one_answer(home, &model, &ask, &AtomicBool::new(false)) {
                                picks = sorted(&a);
                            }
                        }
                    }
                }
                let (picks, quiet) = picks.unwrap_or_else(|| (plain_sort(&mails), String::new()));
                for (n, title, why, reply) in picks {
                    let Some(m) = mails.get(n - 1) else { continue };
                    let back = if m.reply_to.is_empty() { m.from.clone() } else { m.reply_to.clone() };
                    let draft = (!reply.is_empty()).then(|| Draft {
                        to: back,
                        subject: if m.subject.to_lowercase().starts_with("re:") { m.subject.clone() } else { format!("Re: {}", m.subject) },
                        body: reply,
                        in_reply_to: m.message_id.clone(),
                        references: m.references.clone(),
                    });
                    found.new_items.push(title.clone());
                    t.items.push(Item { id: localai::new_id("t"), kind: "mail".into(), title, why, from: name_of(&m.from), made: now, draft, ..Default::default() });
                }
                if found.new_mail > 0 {
                    t.quiet = quiet;
                }
            }
        }
    }
    t.checked = now;
    t.error = found.errors.join(" ");
    if account(home) != acc {
        return Found { errors: vec!["The connected accounts changed. Check again.".into()], ..Default::default() };
    }
    if let Err(e) = edit_list(home, |latest| {
        latest.items.append(&mut t.items);
        t.items = std::mem::take(&mut latest.items);
        *latest = t;
    }) {
        return Found { errors: vec![format!("Couldn't save the Today list: {e}")], ..Default::default() };
    }
    found
}

/// The words of a check's notice, or None when there is nothing new to tell.
pub fn notice(f: &Found) -> Option<(String, String)> {
    match f.new_items.len() {
        0 => None,
        1 => Some(("Something new needs you".into(), f.new_items[0].clone())),
        n => Some((format!("{n} new things need you"), f.new_items.iter().take(3).cloned().collect::<Vec<_>>().join("\n"))),
    }
}

/// The Today list in words, for a chat.
pub fn today_words(home: &Path) -> Value {
    let t = load(home);
    let now = util::now_unix();
    let items: Vec<Value> = t.open().map(|i| json!({ "title": i.title, "why": i.why, "from": i.from, "kind": if i.kind == "todo" { "your own to-do" } else { "from mail" }, "draft_waiting": i.draft.is_some() })).collect();
    let done: Vec<String> = t.items.iter().filter(|i| i.done > 0).map(|i| format!("{} ({})", i.title, if i.outcome.is_empty() { "done" } else { &i.outcome })).collect();
    let events: Vec<String> = t.events.iter().map(|e| format!("{}: {}{}", when_words(e, now), e.title, if e.place.is_empty() { String::new() } else { format!(" at {}", e.place) })).collect();
    json!({ "open": items, "done_today": done, "calendar": events, "last_checked": if t.checked > 0 { util::fmt_time(t.checked, "%-I:%M %p", true) } else { "never".into() }, "note": "Drafts are sent only when the person presses Send on the Today list." })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_in_a_long_conversation_has_no_line_too_long() {
        let ids: Vec<String> = (0..40).map(|i| format!("<{i:040}@mail.example.org>")).collect();
        let d = Draft { to: "a@example.org".into(), subject: "Re: x".into(), body: "hi".into(), in_reply_to: ids[39].clone(), references: ids[..39].join(" ") };
        let m = message(&Account { address: "b@example.org".into(), ..Default::default() }, &d);
        assert!(m.lines().all(|l| l.len() < 998), "{m}");
        assert_eq!(parse_mail(m.as_bytes()).references, ids.join(" "));
    }
    #[test]
    fn mail_of_every_shape_has_its_text() {
        let text = |kind: &str, body: &str| parse_mail(format!("From: a@example.org\r\nContent-Type: multipart/{kind}\r\n\r\n{body}").as_bytes()).text;
        // No headers of its own, though its first line looks like one.
        assert_eq!(text("mixed; boundary=b1", "--b1\r\n\r\nNote: hello\r\nmore\r\n--b1--\r\n"), "Note: hello\nmore");
        // Only the start of a long message was fetched.
        assert_eq!(text("alternative; boundary=b1", "--b1\r\nContent-Type: text/plain\r\n\r\nhello, a very long"), "hello, a very long");
        // The separator inside a line is only text.
        assert_eq!(text("mixed; boundary=b1", "--b1\r\n\r\nhello --b1 there\r\nmore\r\n--b1--\r\n"), "hello --b1 there\nmore");
        // One separator that begins like the other.
        let inner = "--b\r\nContent-Type: multipart/alternative; boundary=b-1\r\n\r\n--b-1\r\nContent-Type: text/html\r\n\r\n<p>page</p>\r\n--b-1\r\n\r\nplain\r\n--b-1--\r\n--b--\r\n";
        assert_eq!(text("mixed; boundary=b", inner), "plain");
        // A long separator, written in pieces.
        for b in ["boundary*0=\"b\"; boundary*1=\"1\"", "boundary*1*=%31; boundary*0*=us-ascii''b", "boundary*=us-ascii''b%31"] {
            assert_eq!(text(&format!("mixed; {b}"), "--b1\r\n\r\nhello\r\n--b1--\r\n"), "hello", "{b}");
        }
        // A ; inside quotes belongs to the value.
        assert_eq!(param("text/plain; name=\"a;charset=x\"; charset=\"utf-8\"", "charset").as_deref(), Some("utf-8"));
    }
    #[test]
    fn mail_text_is_read_from_any_kind_of_message() {
        let raw = b"From: =?UTF-8?B?QW5hIFNpbHZh?= <ana@example.com>\r\nSubject: =?utf-8?Q?Caf=C3=A9_on?=\r\n =?utf-8?Q?_Saturday?=\r\nMessage-ID: <x1@example.com>\r\nContent-Type: multipart/alternative; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nAre we still on for caf=C3=A9 at 10?=\r\n See you.\r\n> old quoted line\r\n--b1\r\nContent-Type: text/html\r\n\r\n<p>html</p>\r\n--b1--\r\n";
        let m = parse_mail(raw);
        assert_eq!(m.from, "Ana Silva <ana@example.com>");
        assert_eq!(name_of(&m.from), "Ana Silva");
        assert_eq!(address_of(&m.from), "ana@example.com");
        assert_eq!(m.subject, "Caf\u{e9} on Saturday");
        assert_eq!(m.message_id, "<x1@example.com>");
        assert_eq!(m.text, "Are we still on for caf\u{e9} at 10? See you.");
        assert!(!m.bulk);
        let html = b"Subject: News\r\nList-Unsubscribe: <mailto:x>\r\nContent-Type: text/html; charset=windows-1252\r\nContent-Transfer-Encoding: base64\r\n\r\nPHA+SXSScyBoZXJlPC9wPg==\r\n";
        let m = parse_mail(html);
        assert!(m.bulk);
        assert_eq!(m.text, "It\u{2019}s here");
    }

    #[test]
    fn what_is_sent_cannot_carry_headers_of_its_own() {
        let acc = Account { address: "me@example.com".into(), name: "Doe, Sam".into(), ..Default::default() };
        let m = message(&acc, &Draft { to: "Ana <ana@example.com>".into(), subject: "Hi\r\nBcc: x@example.com".into(), body: "See you at the caf\u{e9}".into(), ..Default::default() });
        assert!(m.contains("From: \"Doe, Sam\" <me@example.com>\r\nTo: Ana <ana@example.com>\r\n") && !m.contains("\nBcc:"), "{m}");
        let (head, body) = m.split_once("\r\n\r\n").unwrap();
        assert!(head.contains("base64"));
        assert_eq!(String::from_utf8(base64_decode(body.as_bytes())).unwrap(), "See you at the caf\u{e9}");
        assert_eq!(who("Mum <someone.else@example.com>"), "Mum (someone.else@example.com)");
        assert_eq!(who("ana@example.com"), "ana@example.com");
    }

    #[test]
    fn put_away_and_sent_mail_is_found_too() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let (mut folder, mut opened) = (String::new(), Vec::new());
            w.write_all(b"* OK hello\r\n").unwrap();
            loop {
                let mut c = String::new();
                r.read_line(&mut c).unwrap();
                let (tag, c) = c.trim_end().split_once(' ').unwrap();
                let mut out = String::new();
                if let Some(f) = c.strip_prefix("EXAMINE ") {
                    folder = f.to_string();
                    opened.push(folder.clone());
                } else if c.starts_with("LIST") {
                    out = "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren \\All) \"/\" \"All Mail\"\r\n* LIST (\\HasNoChildren \\Archive) \"/\" \"Archive\"\r\n* LIST (\\Sent) \"/\" \"Sent Items\"\r\n".into();
                } else if c.starts_with("UID SEARCH") {
                    out = "* SEARCH 4\r\n".into();
                } else if c.starts_with("UID FETCH") {
                    // The archive holds the same message as the inbox.
                    let raw = format!("From: a@example.com\r\nTo: b@example.com\r\nSubject: {}\r\nMessage-ID: <{}>\r\n\r\nHi\r\n", folder.trim_matches('"'), if folder.contains("Sent") { "two" } else { "one" });
                    out = format!("* 1 FETCH (UID 4 FLAGS () BODY[]<0> {{{}}}\r\n{raw})\r\n", raw.len());
                }
                w.write_all(format!("{out}{tag} OK\r\n").as_bytes()).unwrap();
                if c.starts_with("LOGOUT") {
                    return opened;
                }
            }
        });
        let acc = Account { address: "me@example.com".into(), password: "p".into(), imap: format!("127.0.0.1:{port}"), ..Default::default() };
        let got = search_mail(&acc, "hi", 30).unwrap();
        assert_eq!(server.join().unwrap(), ["INBOX", "\"Archive\"", "\"Sent Items\""]);
        assert_eq!(got.iter().map(|m| (m.subject.as_str(), m.to.as_str())).collect::<Vec<_>>(), [("INBOX", "b@example.com"), ("Sent Items", "b@example.com")]);
    }

    #[test]
    fn words_with_accents_are_searched_in_counted_pieces() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let mut asked = String::new();
            let mut line = || {
                let mut b = String::new();
                r.read_line(&mut b).unwrap();
                b
            };
            w.write_all(b"* OK hello\r\n").unwrap();
            loop {
                let c = line();
                let tag = c.split(' ').next().unwrap_or("").to_string();
                if c.contains("SEARCH") {
                    asked = c.clone();
                    while asked.ends_with("}\r\n") {
                        w.write_all(b"+ go on\r\n").unwrap();
                        asked.push_str(&line());
                    }
                    w.write_all(format!("* SEARCH\r\n{tag} OK\r\n").as_bytes()).unwrap();
                } else {
                    w.write_all(format!("{tag} OK\r\n").as_bytes()).unwrap();
                }
                if c.contains("LOGOUT") {
                    return asked;
                }
            }
        });
        let acc = Account { address: "me@example.com".into(), password: "p".into(), imap: format!("127.0.0.1:{port}"), ..Default::default() };
        assert_eq!(search_mail(&acc, "caf\u{e9} \"plans\"", 30), Ok(Vec::new()));
        let asked = server.join().unwrap();
        assert!(asked.contains("CHARSET UTF-8") && asked.ends_with("TEXT {5}\r\ncaf\u{e9} TEXT \"plans\"\r\n"), "{asked}");
    }

    #[test]
    fn a_bad_calendar_date_does_not_move_or_hide_other_events() {
        let from = days_from_civil(2026, 3, 1) * 86400;
        let feed = "BEGIN:VEVENT\nDTSTART:20260229T120000Z\nSUMMARY:Impossible\nEND:VEVENT\n\
                    BEGIN:VEVENT\nDTSTART:20260301T103000Z\nSUMMARY:Lunch\nEND:VEVENT";
        let events = events_in(feed, from, from + 86400);
        assert_eq!(events.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Lunch"]);
        for invalid in ["20260015", "20261301", "20260300", "20260301T10", "20260301T246000Z", "20260301T125961Z", "2026年3月1日"] {
            assert!(ical_time(invalid, "").is_none(), "{invalid}");
        }
        // Invalid weekday prefixes should not turn into "every Monday".
        let repeat = "BEGIN:VEVENT\nDTSTART:20260301T100000Z\nRRULE:FREQ=MONTHLY;BYDAY=1SU,badMO,0TU,54WE\nEND:VEVENT";
        assert_eq!(events_in(repeat, from, from + 31 * 86400).len(), 1);
        assert!(ical_time("20280229", "").unwrap().3);
        assert_eq!(ical_time("20260301t100000z", ""), ical_time("20260301T100000Z", ""));
    }

    #[test]
    fn days_and_repeating_events() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 22)), (2026, 12, 22));
        assert_eq!(weekday(days_from_civil(2026, 12, 22)), 1); // a Tuesday
        assert_eq!(days_in_month(2028, 2), 29);
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:20261222T150000Z\r\nDTEND:20261222T160000Z\r\nSUMMARY:Dentist\r\nLOCATION:Main St\\, 4\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:b\r\nDTSTART;VALUE=DATE:20261201\r\nDTEND;VALUE=DATE:20261202\r\nRRULE:FREQ=WEEKLY;BYDAY=TU,WE\r\nEXDATE;VALUE=DATE:20261223\r\nSUMMARY:Bins out\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261101T170000Z\r\nDURATION:PT30M\r\nRRULE:FREQ=MONTHLY;BYDAY=4TU\r\nSUMMARY:Book club\r\nBEGIN:VALARM\r\nSUMMARY:Not this\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:d\r\nDTSTART:20261201T090000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\nSUMMARY:Over\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:e\r\nDTSTART:20261222T200000Z\r\nSTATUS:CANCELLED\r\nSUMMARY:Off\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let from = days_from_civil(2026, 12, 22) * 86400;
        let ev = events_in(ics, from, from + 2 * 86400);
        let names: Vec<&str> = ev.iter().map(|e| e.title.as_str()).collect();
        assert!(names.contains(&"Dentist"), "{names:?}");
        assert!(names.contains(&"Book club"), "{names:?}"); // 22 Dec 2026 is the fourth Tuesday
        assert_eq!(names.iter().filter(|n| **n == "Bins out").count(), 1, "{names:?}"); // Wednesday's is left out
        assert!(!names.contains(&"Over") && !names.contains(&"Off") && !names.contains(&"Not this"));
        let d = ev.iter().find(|e| e.title == "Dentist").unwrap();
        assert_eq!(d.place, "Main St, 4");
        assert_eq!(d.end - d.start, 3600);
        assert_eq!(ev.iter().find(|e| e.title == "Book club").unwrap().end - ev.iter().find(|e| e.title == "Book club").unwrap().start, 1800);
        assert_eq!(duration("P1DT2H"), 93600);
    }

    #[test]
    fn calendars_from_outlook_and_others_are_read() {
        let from = days_from_civil(2026, 12, 1) * 86400;
        let on = |rule: &str, first: &str| -> Vec<u32> {
            let ics = format!("BEGIN:VEVENT\nDTSTART:{first}T150000Z\nRRULE:{rule}\nSUMMARY:x\nEND:VEVENT");
            events_in(&ics, from, from + 31 * 86400).iter().map(|e| civil_from_days(e.start.div_euclid(86400)).2).collect()
        };
        assert_eq!(on("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2", "20260908"), [8]);
        assert_eq!(on("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", "20260930"), [31]);
        assert_eq!(on("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=1,-1", "20260901"), [1, 31]);
        assert_eq!(on("FREQ=MONTHLY;BYDAY=TU;BYMONTHDAY=8,9,10,11,12,13,14", "20260908"), [8]);
        assert_eq!(on("FREQ=MONTHLY;BYDAY=FR;BYMONTHDAY=13", "20260213"), [] as [u32; 0]);
        assert_eq!(on("FREQ=YEARLY;BYMONTH=12;BYMONTHDAY=-1", "20251231"), [31]);
        // Every other week, Monday and Sunday, for weeks that start on a Sunday or a Monday.
        assert_eq!(on("FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=SU,MO", "20261207"), [7, 20, 21]);
        assert_eq!(on("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,MO", "20261207"), [7, 13, 21, 27]);
        assert_eq!(on("FREQ=DAILY;UNTIL=20261203", "20261201"), [1, 2, 3]);
        // The last day is the event's own, not this computer's.
        for (zone, at) in [("Pacific/Kiritimati", "003000"), ("Pacific/Kiritimati", "233000"), ("Pacific/Pago_Pago", "003000"), ("Pacific/Pago_Pago", "233000")] {
            let ics = format!("BEGIN:VEVENT\nDTSTART;TZID={zone}:20261210T{at}\nRRULE:FREQ=DAILY;UNTIL=20261212\nSUMMARY:x\nEND:VEVENT");
            assert_eq!(events_in(&ics, from, from + 31 * 86400).len(), 3, "{zone} {at}");
        }
        for z in ["\"(UTC-05:00) Eastern Time (US & Canada)\"", "Eastern Standard Time", "/freeassociation.sourceforge.net/America/New_York", "America/New_York"] {
            let ics = format!("BEGIN:VEVENT\nDTSTART;TZID={z}:20261222T100000\nDTEND;TZID={z}:20261222T110000\nSUMMARY:x\nEND:VEVENT");
            let ev = events_in(&ics, from, from + 31 * 86400);
            assert_eq!(ev.len(), 1, "{z}");
            assert_eq!(ev[0].start, days_from_civil(2026, 12, 22) * 86400 + 15 * 3600, "{z}");
        }
        assert_eq!(calendar_text(b"SUMMARY:Caf\xc3\r\n \xa9 two\r\nX:1"), "SUMMARY:Caf\u{e9} two\r\nX:1");
        assert_eq!(unescape("C:\\\\new\\, 4\\nHi"), "C:\\new, 4\nHi");
    }

    #[test]
    fn calendar_cutoffs_compare_instants_across_time_zones() {
        let from = days_from_civil(2026, 12, 22) * 86400;
        let ics = "BEGIN:VEVENT\nDTSTART;TZID=America/Denver:20261222T220000\nRRULE:FREQ=DAILY;UNTIL=20261224T045959Z\nSUMMARY:Late\nEND:VEVENT\n\
                   BEGIN:VEVENT\nDTSTART;TZID=Asia/Tokyo:20261222T090000\nRRULE:FREQ=DAILY;UNTIL=20261223T000000Z\nSUMMARY:Early\nEND:VEVENT";
        let ev = events_in(ics, from, from + 4 * 86400);
        assert_eq!(ev.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), ["Early", "Early", "Late"]);
        let trip = "BEGIN:VEVENT\nDTSTART;TZID=America/Denver:20261222T100000\nDTEND;TZID=America/New_York:20261222T160000\nEND:VEVENT";
        let ev = events_in(trip, from, from + 86400);
        assert_eq!(ev[0].end - ev[0].start, 4 * 3600);
    }

    #[test]
    fn calendar_days_end_at_local_midnight_even_when_the_clocks_change() {
        for (month, day) in [(3, 8), (11, 1)] {
            let d = days_from_civil(2026, month, day);
            let from = local_unix(d * 86400);
            let tomorrow = local_unix((d + 1) * 86400);
            assert_eq!(calendar_end(from, 1), tomorrow);
            let ics = format!("BEGIN:VEVENT\nDTSTART;VALUE=DATE:2026{month:02}{day:02}\nRRULE:FREQ=DAILY;COUNT=2\nEND:VEVENT");
            let ev = events_in(&ics, from, tomorrow);
            assert_eq!(ev.len(), 1);
            assert_eq!(ev[0].end, tomorrow);
            let spanning = ics.replace("RRULE:FREQ=DAILY;COUNT=2", "DURATION:P2D");
            assert_eq!(events_in(&spanning, from, tomorrow)[0].end, local_unix((d + 2) * 86400));
        }
        let from = days_from_civil(2026, 3, 8) * 86400;
        let ics = "BEGIN:VEVENT\nDTSTART;TZID=America/Denver:20260308T013000\nDTEND;TZID=America/Denver:20260308T033000\nEND:VEVENT";
        let ev = events_in(ics, from, from + 86400);
        assert_eq!(ev[0].end - ev[0].start, 3600);
    }

    #[test]
    fn the_models_sorting_is_read_and_tidied() {
        let (items, quiet) = sorted("Sure!\n```json\n{\"items\":[{\"n\":2,\"title\":\"Reply to Ana\",\"why\":\"She asks about Saturday.\",\"reply\":\"Yes, see you at 10.\"},{\"n\":0,\"title\":\"x\"}],\"quiet\":\"Two newsletters.\"}\n```").unwrap();
        assert_eq!(items, vec![(2, "Reply to Ana".to_string(), "She asks about Saturday.".to_string(), "Yes, see you at 10.".to_string())]);
        assert_eq!(quiet, "Two newsletters.");
        assert!(sorted("no json here").is_none());
        let p = sort_prompt(&[Mail { from: "A <a@x>".into(), subject: "Hi".into(), bulk: true, ..Default::default() }], "Lives in Denver.", "Sam Smith");
        assert!(p.contains("Sam Smith's new email") && p.contains("signed Sam") && p.contains("sent to a list") && p.contains("Lives in Denver."));
    }

    #[test]
    fn the_list_keeps_todos_and_drafts_and_tidies_done_things() {
        let h = std::env::temp_dir().join(format!("today-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&h);
        let todo = add_todo(&h, "Call the garage").unwrap();
        let d = add_draft(&h, "Reply to Ana", Draft { to: "ana@example.com".into(), subject: "Re: Hi".into(), body: "Yes!".into(), ..Default::default() }).unwrap();
        assert_eq!(load(&h).waiting(), 2);
        set_draft(&h, &d.id, "Yes, see you then.").unwrap();
        assert_eq!(load(&h).items[1].draft.as_ref().unwrap().body, "Yes, see you then.");
        set_done(&h, &todo.id, true, "").unwrap();
        assert_eq!(load(&h).waiting(), 1);
        let mut t = load(&h);
        t.items[0].done = 1; // done long ago
        t.items.push(Item { id: "old".into(), kind: "mail".into(), title: "Old".into(), made: 5, ..Default::default() });
        tidy(&mut t, util::now_unix());
        assert_eq!(t.items.len(), 1);
        assert!(notice(&Found::default()).is_none());
        let with = |e: &[&str]| Found { errors: e.iter().map(|e| e.to_string()).collect(), ..Default::default() };
        assert!(with(&["Couldn't reach the mail server. Is the computer online?"]).only_unreached());
        assert!(!with(&[]).only_unreached());
        assert!(!with(&["Couldn't reach the calendar. Is the computer online?", "The address or password wasn't accepted."]).only_unreached());
        assert_eq!(notice(&Found { new_items: vec!["Reply to Ana".into()], ..Default::default() }).unwrap().1, "Reply to Ana");
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn a_check_keeps_edits_made_while_it_waits_for_mail() {
        let h = std::env::temp_dir().join(localai::new_id("today-edits"));
        let todo = add_todo(&h, "Call").unwrap();
        let draft = add_draft(&h, "Reply", Draft { body: "Before".into(), ..Default::default() }).unwrap();
        let other = h.clone();
        let port = fake_server_during(true, Default::default(), move || {
            set_done(&other, &todo.id, true, "Done").unwrap();
            set_draft(&other, &draft.id, "After").unwrap();
            add_todo(&other, "New task").unwrap();
        });
        let account = Account { address: "me@example.org".into(), password: "right".into(), imap: format!("127.0.0.1:{port}"), ..Default::default() };
        save_account(&h, &account).unwrap();
        let found = check_in(&h, false);
        assert!(found.errors.is_empty(), "{:?}", found.errors);
        let t = load(&h);
        assert_eq!(t.items[0].outcome, "Done");
        assert_eq!(t.items[1].draft.as_ref().unwrap().body, "After");
        assert_eq!(t.items[2].title, "New task");
        assert_eq!(t.items[3].title, "Read: Saturday");
        assert_eq!(t.last_uid, 7);
        let _ = fs::remove_dir_all(&h);
    }

    #[test]
    fn an_unreadable_today_list_is_never_lost() {
        let h = std::env::temp_dir().join(localai::new_id("today-unreadable"));
        fs::create_dir_all(localai::data_dir(&h)).unwrap();
        fs::write(today_file(&h), "{").unwrap();
        add_todo(&h, "New task").unwrap();
        assert_eq!(fs::read_to_string(today_file(&h).with_extension("json.damaged")).unwrap(), "{");
        // One that can't even be opened stays as it is.
        fs::remove_file(today_file(&h)).unwrap();
        fs::create_dir(today_file(&h)).unwrap();
        assert!(add_todo(&h, "New task").is_err());
        let _ = fs::remove_dir_all(&h);
    }

    /// A pretend mail server (IMAP and SMTP) on this computer.
    fn fake_server(imap: bool, log: Arc<std::sync::Mutex<Vec<String>>>) -> u16 {
        fake_server_during(imap, log, || {})
    }

    fn fake_server_during(imap: bool, log: Arc<std::sync::Mutex<Vec<String>>>, during: impl FnOnce() + Send + 'static) -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (s, _) = l.accept().unwrap();
            during();
            let mut r = BufReader::new(s.try_clone().unwrap());
            let mut w = s;
            let raw = b"From: Ana <ana@example.com>\r\nSubject: Saturday\r\nMessage-ID: <m7@example.com>\r\n\r\nAre we still on?\r\n";
            if imap {
                w.write_all(b"* OK ready\r\n").unwrap();
            } else {
                w.write_all(b"220 hi\r\n").unwrap();
            }
            let mut data = false;
            let mut auth = false;
            loop {
                let mut line = String::new();
                if r.read_line(&mut line).unwrap_or(0) == 0 {
                    break;
                }
                log.lock().unwrap().push(line.trim_end().to_string());
                if imap {
                    let (tag, c) = line.trim_end().split_once(' ').unwrap();
                    let up = c.to_uppercase();
                    let reply: Vec<u8> = if up.starts_with("LOGIN") {
                        if c.contains("\"right\"") { format!("{tag} OK\r\n").into_bytes() } else { format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n").into_bytes() }
                    } else if up.starts_with("EXAMINE") {
                        format!("* 2 EXISTS\r\n* OK [UIDVALIDITY 9] ok\r\n{tag} OK [READ-ONLY]\r\n").into_bytes()
                    } else if up.starts_with("UID SEARCH") {
                        format!("* SEARCH 6 7\r\n{tag} OK\r\n").into_bytes()
                    } else if up.starts_with("UID FETCH") {
                        let mut v = format!("* 2 FETCH (UID 7 FLAGS () BODY[]<0> {{{}}}\r\n", raw.len()).into_bytes();
                        v.extend_from_slice(raw);
                        v.extend_from_slice(format!(")\r\n{tag} OK\r\n").as_bytes());
                        v
                    } else if up.starts_with("LOGOUT") {
                        let _ = w.write_all(format!("* BYE\r\n{tag} OK\r\n").as_bytes());
                        break;
                    } else {
                        format!("{tag} OK\r\n").into_bytes()
                    };
                    w.write_all(&reply).unwrap();
                } else if auth {
                    auth = false;
                    w.write_all(b"235 ok\r\n").unwrap();
                } else if data {
                    if line == ".\r\n" {
                        data = false;
                        w.write_all(b"250 queued\r\n").unwrap();
                    }
                } else {
                    let up = line.to_uppercase();
                    let reply = if up.starts_with("EHLO") {
                        "250-hi\r\n250 AUTH PLAIN\r\n"
                    } else if up.trim_end() == "AUTH PLAIN" {
                        auth = true;
                        "334 \r\n"
                    } else if up.starts_with("AUTH") {
                        "235 ok\r\n"
                    } else if up.starts_with("DATA") {
                        data = true;
                        "354 go\r\n"
                    } else if up.starts_with("QUIT") {
                        let _ = w.write_all(b"221 bye\r\n");
                        break;
                    } else {
                        "250 ok\r\n"
                    };
                    w.write_all(reply.as_bytes()).unwrap();
                }
            }
        });
        port
    }

    #[test]
    fn mail_that_went_out_is_never_called_unsent() {
        let home = std::env::temp_dir().join(localai::new_id("today-sent"));
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        // The list can't be written once the mail is on its way (a full drive).
        let h = home.clone();
        let smtp = fake_server_during(false, log.clone(), move || {
            let _ = fs::remove_file(today_file(&h));
            fs::create_dir_all(today_file(&h)).unwrap();
        });
        save_account(&home, &Account { address: "me@example.org".into(), password: "right".into(), imap: "127.0.0.1:1".into(), smtp: format!("127.0.0.1:{smtp}"), ..Default::default() }).unwrap();
        let i = add_draft(&home, "Rent", Draft { to: "a@example.org".into(), subject: "Rent".into(), body: "Hi".into(), ..Default::default() }).unwrap();
        let e = send_item(&home, &i.id).unwrap_err();
        assert!(e.contains("was sent") && e.contains("Skip"), "{e}");
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn mail_in_other_letters_is_read() {
        assert_eq!(decode_words("=?windows-1251?B?z/Do4uXy?="), "\u{41f}\u{440}\u{438}\u{432}\u{435}\u{442}");
        assert_eq!(decode_words("=?ISO-8859-2?Q?k=F9=F2?="), "k\u{16f}\u{148}");
        assert_eq!(decode_words("=?iso-8859-1?Q?caf=E9_=80?="), "caf\u{e9} \u{20ac}");
    }

    #[test]
    fn checkins_follow_the_current_mailbox_even_for_filtered_mail() {
        for (address, validity, last, expected) in [
            ("me@example.org", 8, 900, 1), // the server started numbering over
            ("ana@example.com", 9, 6, 0), // newest message was our own
        ] {
            let home = std::env::temp_dir().join(localai::new_id("today-cursor"));
            let port = fake_server(true, Default::default());
            let acc = Account { address: address.into(), password: "right".into(), imap: format!("127.0.0.1:{port}"), ..Default::default() };
            save_account(&home, &acc).unwrap();
            let previous = json!({ "uid_validity": validity, "last_uid": last });
            util::write_atomic(&today_file(&home), previous.to_string().as_bytes(), 0o600).unwrap();
            let found = check_in(&home, false);
            assert!(found.errors.is_empty(), "{:?}", found.errors);
            let t = load(&home);
            assert_eq!((t.uid_validity, t.last_uid), (9, 7), "{address}");
            assert_eq!(t.waiting(), expected);
            let log = Arc::new(std::sync::Mutex::new(Vec::new()));
            let port = fake_server(true, log.clone());
            let next_acc = Account { imap: format!("127.0.0.1:{port}"), ..acc };
            let mut server = Imap::open(&next_acc).unwrap();
            server.login(&next_acc).unwrap();
            let (_, next) = new_uids(&mut server, t.last_uid, t.uid_validity, 25).unwrap();
            server.logout();
            assert!(next.is_empty());
            assert!(log.lock().unwrap().iter().any(|line| line.ends_with("UID SEARCH UID 8:*")));
            let _ = fs::remove_dir_all(&home);
        }
    }

    #[test]
    fn mail_is_read_without_marking_it_and_replies_are_sent() {
        let log = Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = fake_server(true, log.clone());
        let mut acc = Account { address: "sam@example.com".into(), password: "wrong".into(), imap: format!("127.0.0.1:{port}"), smtp: String::new(), name: "Sam".into(), ..Default::default() };
        assert!(test_mail(&acc).unwrap_err().contains("didn't accept"));
        acc.password = "right".into();
        let port = fake_server(true, log.clone());
        acc.imap = format!("127.0.0.1:{port}");
        let mut m = Imap::open(&acc).unwrap();
        m.login(&acc).unwrap();
        let (v, uids) = new_uids(&mut m, 6, 9, 25).unwrap();
        assert_eq!((v, uids.clone()), (9, vec![7]));
        let mails = fetch(&mut m, &uids).unwrap();
        m.logout();
        assert_eq!(mails.len(), 1);
        assert_eq!((mails[0].uid, mails[0].subject.as_str(), mails[0].text.as_str()), (7, "Saturday", "Are we still on?"));
        let said = log.lock().unwrap().join("\n");
        assert!(said.contains("EXAMINE INBOX") && said.contains("BODY.PEEK[]") && !said.contains("STORE") && !said.contains("SELECT"), "{said}");
        // A reply, with its threading.
        let log2 = Arc::new(std::sync::Mutex::new(Vec::new()));
        let sport = fake_server(false, log2.clone());
        acc.smtp = format!("127.0.0.1:{sport}");
        let d = Draft { to: "Ana <ana@example.com>".into(), subject: "Re: Saturday".into(), body: "Yes, see you at 10.\n.\nEv".into(), in_reply_to: "<m7@example.com>".into(), references: String::new() };
        send(&acc, &d).unwrap();
        let said = log2.lock().unwrap().join("\n");
        assert!(said.contains("RCPT TO:<ana@example.com>") && said.contains("In-Reply-To: <m7@example.com>") && said.contains("Yes, see you at 10."), "{said}");
        assert!(send(&acc, &Draft { to: "not an address".into(), ..Default::default() }).is_err());
        // What the server does once it has the whole message.
        for (end, maybe) in [("quiet", true), ("gone", true), ("no", false), ("halfway", false)] {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            acc.smtp = l.local_addr().unwrap().to_string();
            let server = std::thread::spawn(move || {
                let (s, _) = l.accept().unwrap();
                let mut w = s.try_clone().unwrap();
                let mut r = BufReader::new(s);
                let mut say = |t: &str| w.write_all(format!("{t}\r\n").as_bytes()).unwrap();
                say("220 hi");
                let (mut line, mut body) = (String::new(), false);
                while r.read_line(&mut line).unwrap_or(0) > 0 {
                    match line.trim_end() {
                        "." if body && end == "quiet" => std::thread::sleep(std::time::Duration::from_secs(3)),
                        "." if body && end == "gone" => return,
                        "." if body => say("554 no"),
                        _ if body && end == "halfway" => return,
                        _ if body => {}
                        l if l.starts_with("EHLO") => say("250 hi"),
                        "DATA" => {
                            body = true;
                            say("354 go");
                        }
                        _ => say("250 ok"),
                    }
                    line.clear();
                }
            });
            // Long enough not to go out in one piece when it is cut off halfway.
            let text = if end == "halfway" { "word\n".repeat(4_000_000) } else { "Hi".into() };
            let e = send(&acc, &Draft { to: "ana@example.com".into(), body: text, ..Default::default() }).unwrap_err();
            assert_eq!(e.contains("Sent mail"), maybe, "{end}: {e}");
            server.join().unwrap();
        }
    }
}
