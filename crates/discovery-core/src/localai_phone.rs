//! Local AI from the person's phone: a contact in SimpleX Chat that their
//! own models answer. SimpleX's own library (an add-on, fetched only when
//! asked for) carries the messages. It opens no port on this computer, needs
//! no account, and only a phone that scanned an invitation made here can
//! write to it.
//!
//! One program holds the connection: `discovery ai phone run`, a user
//! service that is on only while Settings › Phone is. The window and the
//! command line never touch SimpleX themselves. They read `state.json` and
//! leave what they want in `asks/`:
//!
//!   phone/simplex_*    SimpleX's own two databases
//!   phone/state.json   linked phones, the invitation on show, what went wrong
//!   phone/waiting.json questions not answered yet, so a restart loses none
//!   phone/asks/        what the window or another part of Local AI wants done
//!   phone/files/       files on their way in

use crate::localai::{self, Chat, Event, Model, Msg};
use crate::localai_actions as act;
use crate::localai_addons as addons;
use crate::util::{self, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

const SERVICE: &str = "discovery-ai-phone.service";
/// An invitation works once, and only this long.
const LINK_SECS: i64 = 15 * 60;
/// Files bigger than a chat takes are not fetched.
const MOST_BYTES: u64 = 50 << 20;
/// SimpleX refuses a message over about 15 KB, 13 KB when it is encrypted
/// the newest way. Measured as it is sent (JSON).
const MOST_MESSAGE: usize = 11_000;
/// What SimpleX itself keeps of the conversation on this computer. The chat
/// is kept with Local AI's others.
const KEEP_SECS: u32 = 7 * 86_400;
/// A picture without words waits this long for the question that belongs to it.
const WORDS_FOLLOW: i64 = 10;
/// An answer that takes longer than this says that it is still coming.
const SLOW: Duration = Duration::from_secs(120);
/// Most results sent on their own that are kept for the next question.
const MOST_TOLD: usize = 3;
/// A file that doesn't arrive holds up the questions after it this long at most.
const FILE_SECS: i64 = 10 * 60;

const HELLO: &str = "Hi! I'm Local AI on your computer, and your own models answer here. Ask me anything, or send a photo, a file or a voice message.\n\n/new starts a fresh chat\n/stop stops an answer\n/help shows this again\n\nI can only answer while your computer is on and awake. Otherwise your message waits for it.";

// ---------------------------------------------------------------- what is kept

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub address: String,
    pub made: i64,
    /// SimpleX's number for the invitation, to take it back.
    #[serde(default)]
    pub id: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Phone {
    /// SimpleX's number for the contact.
    pub id: i64,
    pub name: String,
    pub since: i64,
    /// The Local AI chat its messages go into ("" = a new one next time).
    #[serde(default)]
    pub chat: String,
    /// The plan it was asked about (when it was made), so "yes" can only
    /// ever mean the plan that was shown there last.
    #[serde(default)]
    pub plan: i64,
    /// That plan, once something else was sent there after it: a "yes" may be
    /// meant for that, so the plan is shown again before it is done (5.160).
    #[serde(default)]
    pub plan_before: i64,
    /// What was sent there since its last question (a job's result, a timer):
    /// its name and its words, so "do the second one" is understood (5.159).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub told: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub link: Option<Link>,
    #[serde(default)]
    pub phones: Vec<Phone>,
    /// Phones that were removed (SimpleX's numbers): what still comes from
    /// one, because SimpleX couldn't let go of it, is never answered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<i64>,
    #[serde(default)]
    pub error: String,
    /// The person's own SimpleX servers (none = the ones SimpleX comes with).
    #[serde(default)]
    pub servers: Vec<String>,
}

/// What another program wants the service to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "do")]
enum Ask {
    Link,
    Unlink,
    Remove { id: i64 },
    Servers { list: Vec<String> },
    Say { #[serde(default)] title: String, text: String, #[serde(default)] files: Vec<PathBuf> },
}

/// A message that has not been answered yet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Waiting {
    phone: i64,
    /// SimpleX's number for the message, which goes up.
    item: i64,
    #[serde(default)]
    text: String,
    /// The earlier message it replies to.
    #[serde(default)]
    quote: String,
    #[serde(default)]
    file: Option<PathBuf>,
    #[serde(default)]
    voice: bool,
    at: i64,
    /// How often answering it was begun: one that brings the program down
    /// is given up on, instead of being tried for good.
    #[serde(default)]
    tries: u8,
}

pub fn dir(home: &Path) -> PathBuf {
    localai::data_dir(home).join("phone")
}

pub fn state(home: &Path) -> State {
    crate::localai_mend::object(&dir(home).join("state.json"))
}

fn read_json<T: serde::de::DeserializeOwned>(p: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(p).ok()?).ok()
}

fn write_json<T: Serialize>(p: &Path, v: &T) -> Result<()> {
    util::write_atomic(p, &serde_json::to_vec_pretty(v)?, 0o600)
}

/// Its folders, for the person alone.
fn make_dirs(home: &Path) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    for d in ["asks", "files"] {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(dir(home).join(d))?;
    }
    Ok(())
}

fn lock(home: &Path) -> Option<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    let f = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(dir(home).join("running.lock")).ok()?;
    // SAFETY: flock on a descriptor this function owns; closing it lets go.
    let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    (r == 0).then_some(f)
}

/// Is the service running right now?
pub fn running(home: &Path) -> bool {
    dir(home).join("running.lock").exists() && lock(home).is_none()
}

// ---------------------------------------------------------------- for the window, and for the rest of Local AI

/// Switch it on or off, now and at every sign-in.
pub fn set_on(on: bool) {
    if cfg!(test) {
        return;
    }
    let verb = if on { "enable" } else { "disable" };
    let _ = Command::new("systemctl").args(["--user", verb, "--now", SERVICE]).stdout(Stdio::null()).stderr(Stdio::null()).status();
}

fn ask(home: &Path, a: &Ask) -> Result<()> {
    make_dirs(home)?;
    write_json(&dir(home).join("asks").join(format!("{}.json", localai::new_id("a"))), a)
}

/// Ask for a new invitation; it appears in `state` a moment later.
pub fn new_link(home: &Path) -> Result<()> {
    ask(home, &Ask::Link)
}

pub fn drop_link(home: &Path) -> Result<()> {
    ask(home, &Ask::Unlink)
}

/// This phone can't write to Local AI any more.
pub fn remove(home: &Path, id: i64) -> Result<()> {
    ask(home, &Ask::Remove { id })
}

pub fn set_servers(home: &Path, typed: &str) -> std::result::Result<Vec<String>, String> {
    let list = servers_in(typed)?;
    ask(home, &Ask::Servers { list: list.clone() }).map_err(|e| e.0)?;
    Ok(list)
}

/// The servers in what was typed: smp:// carry messages, xftp:// carry files.
fn servers_in(typed: &str) -> std::result::Result<Vec<String>, String> {
    let list: Vec<String> = typed.split([' ', '\n', '\t', ',', ';']).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect();
    for s in &list {
        let rest = s.strip_prefix("smp://").or_else(|| s.strip_prefix("xftp://"));
        if !rest.is_some_and(|r| r.split_once('@').is_some_and(|(key, host)| key.len() > 20 && !host.is_empty()) && !r.contains(['"', '\\'])) {
            return Err(format!("\u{201c}{s}\u{201d} isn't a SimpleX server address. They look like smp://KEY@your.server or xftp://KEY@your.server."));
        }
    }
    Ok(list)
}

/// Send something to every linked phone, such as the result of a job that
/// was asked for (`title` says what it is). False when there is no phone to
/// send it to.
pub fn tell(home: &Path, title: &str, text: &str, files: &[PathBuf]) -> bool {
    let p = localai::load_prefs(home);
    p.phone && !p.offline && !state(home).phones.is_empty() && ask(home, &Ask::Say { title: title.into(), text: text.into(), files: files.to_vec() }).is_ok()
}

// ---------------------------------------------------------------- SimpleX's library

/// The way to SimpleX: a command and its answer, and what happens meanwhile.
trait Line: Send + Sync {
    fn cmd(&self, command: &str) -> std::result::Result<Value, String>;
    fn next(&self, wait: Duration) -> Option<Value>;
}

type Tell = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type Hear = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_char;
type Close = unsafe extern "C" fn(*mut c_void) -> *mut c_char;

struct Simplex {
    at: *mut c_void,
    send: Tell,
    receive: Hear,
    close: Close,
}

// SAFETY: the controller is a handle into the library's own runtime, which
// takes commands from any thread, also while another waits for events.
unsafe impl Send for Simplex {}
unsafe impl Sync for Simplex {}

/// A string the library made, taken over.
fn taken(p: *mut c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the library returns zero-ended strings that are ours to free.
    unsafe {
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        libc::free(p.cast());
        s
    }
}

/// The library's file, once the add-on is there.
fn library(home: &Path) -> PathBuf {
    addons::phone_library(home)
}

impl Simplex {
    fn open(home: &Path) -> std::result::Result<Simplex, String> {
        let file = library(home);
        let path = CString::new(file.display().to_string()).map_err(|e| e.to_string())?;
        // File names with letters outside English need a UTF-8 locale, and a
        // service may have none at all.
        if ["LC_ALL", "LC_CTYPE", "LANG"].iter().all(|v| std::env::var_os(v).is_none()) {
            std::env::set_var("LC_CTYPE", "C.UTF-8");
        }
        let why = |what: &str| {
            // SAFETY: dlerror returns a string it owns, or nothing.
            let e = unsafe { libc::dlerror() };
            let e = if e.is_null() { String::new() } else { unsafe { CStr::from_ptr(e) }.to_string_lossy().into_owned() };
            format!("SimpleX's program couldn't be {what} ({e}).")
        };
        // SAFETY: the file was checked against its checksum when it was
        // fetched; the functions have the types its own header gives them.
        unsafe {
            let lib = libc::dlopen(path.as_ptr(), libc::RTLD_NOW);
            if lib.is_null() {
                return Err(why("opened"));
            }
            let find = |name: &CStr| {
                let p = libc::dlsym(lib, name.as_ptr());
                if p.is_null() { Err(why("used")) } else { Ok(p) }
            };
            let init: unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char) = std::mem::transmute(find(c"hs_init_with_rtsopts")?);
            let start: unsafe extern "C" fn(*const c_char, *const c_char, *const c_char, *mut *mut c_void) -> *mut c_char = std::mem::transmute(find(c"chat_migrate_init")?);
            let send: Tell = std::mem::transmute(find(c"chat_send_cmd")?);
            let receive: Hear = std::mem::transmute(find(c"chat_recv_msg_wait")?);
            let close: Close = std::mem::transmute(find(c"chat_close_store")?);
            // Its runtime keeps these for as long as the program lives.
            let mut args: Vec<*mut c_char> = ["simplex", "+RTS", "-A16m", "-H16m", "-xn", "--install-signal-handlers=no"].iter().map(|a| CString::new(*a).unwrap_or_default().into_raw()).collect();
            let mut n = args.len() as c_int;
            args.push(std::ptr::null_mut());
            init(&mut n, Box::leak(Box::new(args.leak().as_mut_ptr())));
            let place = CString::new(dir(home).join("simplex").display().to_string()).map_err(|e| e.to_string())?;
            let mut at = std::ptr::null_mut();
            let said = taken(start(place.as_ptr(), c"".as_ptr(), c"yesUp".as_ptr(), &mut at));
            if serde_json::from_str::<Value>(&said).ok().is_none_or(|v| v["type"] != "ok") || at.is_null() {
                return Err(format!("SimpleX couldn't open what it kept ({said})."));
            }
            Ok(Simplex { at, send, receive, close })
        }
    }
}

impl Line for Simplex {
    fn cmd(&self, command: &str) -> std::result::Result<Value, String> {
        let c = CString::new(command.replace('\0', "")).map_err(|e| e.to_string())?;
        // SAFETY: the controller lives as long as `self`.
        let said = taken(unsafe { (self.send)(self.at, c.as_ptr()) });
        let mut v: Value = serde_json::from_str(&said).map_err(|e| e.to_string())?;
        if v["result"].is_object() {
            return Ok(v["result"].take());
        }
        Err(v["error"].to_string())
    }

    fn next(&self, wait: Duration) -> Option<Value> {
        // SAFETY: as above.
        let said = taken(unsafe { (self.receive)(self.at, wait.as_micros() as c_int) });
        let mut v: Value = serde_json::from_str(&said).ok()?;
        v["result"].is_object().then(|| v["result"].take())
    }
}

impl Drop for Simplex {
    fn drop(&mut self) {
        // SAFETY: nothing uses the controller after this.
        taken(unsafe { (self.close)(self.at) });
    }
}

// ---------------------------------------------------------------- the service

/// Everything the two halves share: the one that listens and the one that answers.
struct Desk {
    home: PathBuf,
    line: Box<dyn Line>,
    user: i64,
    inner: Mutex<Inner>,
    more: Condvar,
    /// The program is ending.
    over: AtomicBool,
}

#[derive(Default)]
struct Inner {
    state: State,
    waiting: Vec<Waiting>,
    /// Files being fetched: phone, SimpleX's number for the file, since when.
    coming: Vec<(i64, i64, i64)>,
    /// The phone being answered, and how to stop that.
    answering: Option<(i64, Arc<AtomicBool>)>,
}

static ENDED: AtomicBool = AtomicBool::new(false);

extern "C" fn end(_: c_int) {
    ENDED.store(true, Ordering::Relaxed);
}

/// The service (`discovery ai phone run`): stays until it is told to end or
/// the switch is turned off.
pub fn run(home: &Path) -> std::result::Result<(), String> {
    let on = || {
        let p = localai::load_prefs(home);
        p.phone && !p.offline
    };
    if !on() {
        return Ok(());
    }
    if !library(home).exists() {
        return Err("SimpleX isn't here yet. Get it in Local AI \u{203a} Settings \u{203a} Phone.".into());
    }
    make_dirs(home).map_err(|e| e.0)?;
    let Some(_lock) = lock(home) else { return Err("It is already running.".into()) };
    let desk = match Desk::open(home) {
        Ok(d) => Arc::new(d),
        Err(e) => {
            let mut s = state(home);
            s.error = e.clone();
            let _ = write_json(&dir(home).join("state.json"), &s);
            return Err(e);
        }
    };
    // SAFETY: the handler only sets a flag.
    unsafe {
        let f = end as extern "C" fn(c_int);
        libc::signal(libc::SIGTERM, f as libc::sighandler_t);
        libc::signal(libc::SIGINT, f as libc::sighandler_t);
    }
    let worker = {
        let d = desk.clone();
        std::thread::spawn(move || d.answer_all())
    };
    let mut looked = Instant::now();
    while !ENDED.load(Ordering::Relaxed) {
        if let Some(e) = desk.line.next(Duration::from_secs(1)) {
            desk.happened(&e);
        }
        desk.look_around();
        if looked.elapsed().as_secs() >= 10 {
            looked = Instant::now();
            if !on() || worker.is_finished() {
                break;
            }
        }
    }
    desk.over.store(true, Ordering::Relaxed);
    if let Some((_, stop)) = &desk.inner().answering {
        stop.store(true, Ordering::Relaxed);
    }
    desk.more.notify_all();
    let broke = worker.join().is_err();
    desk.unlink();
    let _ = desk.line.cmd("/_stop");
    if broke { Err("Answering stopped unexpectedly. Switch it off and on again in Settings \u{203a} Phone.".into()) } else { Ok(()) }
}

impl Desk {
    fn open(home: &Path) -> std::result::Result<Desk, String> {
        let line = Simplex::open(home)?;
        let desk = Desk::start(home, Box::new(line))?;
        // Our own servers are set once it runs, and again each time, so that
        // a set-up that was cut short is made good.
        let own = desk.inner().state.servers.clone();
        if !own.is_empty() {
            desk.use_servers(&own)?;
        }
        Ok(desk)
    }

    fn start(home: &Path, line: Box<dyn Line>) -> std::result::Result<Desk, String> {
        let user = match line.cmd("/u") {
            Ok(v) => v["user"]["userId"].as_i64().unwrap_or(1),
            Err(_) => {
                let profile = json!({
                    "displayName": "Local AI", "fullName": "", "peerType": "bot",
                    "preferences": {
                        "calls": {"allow": "no"}, "voice": {"allow": "yes"}, "files": {"allow": "always"},
                        "commands": [
                            {"type": "command", "keyword": "new", "label": "Start a fresh chat"},
                            {"type": "command", "keyword": "stop", "label": "Stop the answer"},
                            {"type": "command", "keyword": "help", "label": "What can I do here?"},
                        ],
                    },
                });
                let v = line.cmd(&format!("/_create user {}", json!({ "profile": profile, "pastTimestamp": false, "userChatRelay": false, "clientService": false })))?;
                v["user"]["userId"].as_i64().unwrap_or(1)
            }
        };
        line.cmd("/_start main=on")?;
        line.cmd(&format!("/_files_folder {}", dir(home).join("files").display()))?;
        let _ = line.cmd(&format!("/_ttl {user} {KEEP_SECS}"));
        let mut state = state(home);
        state.error.clear();
        // Which phones there are is SimpleX's to say.
        if let Ok(v) = line.cmd(&format!("/_contacts {user}")) {
            let there: Vec<i64> = v["contacts"].as_array().into_iter().flatten().filter_map(|c| c["contactId"].as_i64()).collect();
            state.phones.retain(|p| there.contains(&p.id));
        }
        let waiting = crate::localai_mend::list(&dir(home).join("waiting.json"));
        let desk = Desk { home: home.to_path_buf(), line, user, inner: Mutex::new(Inner { state, waiting, ..Default::default() }), more: Condvar::new(), over: AtomicBool::new(false) };
        // An invitation from last time is no use to anybody now.
        desk.unlink();
        desk.cut_off();
        desk.save();
        Ok(desk)
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self) {
        let _ = write_json(&dir(&self.home).join("state.json"), &self.inner().state);
    }

    fn change(&self, how: impl FnOnce(&mut State)) {
        how(&mut self.inner().state);
        self.save();
    }

    fn keep_waiting(&self, inner: &Inner) {
        let _ = write_json(&dir(&self.home).join("waiting.json"), &inner.waiting);
    }

    // ------------------------------------------------------ listening

    /// What others left to be done, an invitation that ran out, and files that never came.
    fn look_around(&self) {
        let mut asks: Vec<PathBuf> = fs::read_dir(dir(&self.home).join("asks")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        asks.sort();
        for p in asks {
            let old = fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 300);
            let a: Option<Ask> = read_json(&p);
            let _ = fs::remove_file(&p);
            match a {
                // Nobody is looking at the window any more.
                Some(Ask::Link) if old => {}
                Some(Ask::Link) => self.link(),
                Some(Ask::Unlink) => self.unlink(),
                Some(Ask::Remove { id }) => self.forget(id),
                Some(Ask::Servers { list }) => {
                    let r = self.use_servers(&list);
                    self.change(|s| match r {
                        Ok(()) => {
                            s.servers = list;
                            s.error.clear();
                        }
                        Err(e) => s.error = format!("SimpleX didn't take those servers ({e})."),
                    });
                }
                Some(Ask::Say { title, text, files }) => {
                    let phones: Vec<i64> = self.inner().state.phones.iter().map(|p| p.id).collect();
                    for id in phones {
                        self.say(id, &for_phone(&text));
                        files.iter().for_each(|f| self.hand_over(id, f));
                        self.change_phone(id, |p| {
                            if p.plan != 0 {
                                (p.plan_before, p.plan) = (p.plan, 0);
                            }
                            p.told.push((title.clone(), crate::library::clip(&text, 8000).0));
                            let more = p.told.len().saturating_sub(MOST_TOLD);
                            p.told.drain(..more);
                        });
                    }
                }
                None => {}
            }
        }
        let now = util::now_unix();
        if self.inner().state.link.as_ref().is_some_and(|l| now - l.made > LINK_SECS || now < l.made) {
            self.unlink();
        }
        self.inner().coming.retain(|c| (0..FILE_SECS).contains(&(now - c.2)));
    }

    fn link(&self) {
        self.unlink();
        let made = self.line.cmd(&format!("/_connect {}", self.user));
        self.change(|s| match made {
            Ok(v) => {
                let l = &v["connLinkInvitation"];
                let address = l["connShortLink"].as_str().or(l["connFullLink"].as_str()).unwrap_or_default().to_string();
                s.link = Some(Link { address, made: util::now_unix(), id: v["connection"]["pccConnId"].as_i64().unwrap_or(0) });
                s.error.clear();
            }
            Err(e) => {
                eprintln!("no invitation: {e}");
                s.error = "SimpleX's servers couldn't be reached to make a code. Check the internet connection and try again.".into();
            }
        });
    }

    fn unlink(&self) {
        let Some(l) = self.inner().state.link.take() else { return };
        // Once a phone has used it, it is no longer an invitation and this does nothing.
        let _ = self.line.cmd(&format!("/_delete :{} full", l.id));
        self.save();
    }

    fn forget(&self, id: i64) {
        let r = self.line.cmd(&format!("/_delete @{id} full"));
        let mut inner = self.inner();
        if let Err(e) = r {
            eprintln!("couldn't remove phone {id}: {e}");
            if !inner.state.removed.contains(&id) {
                inner.state.removed.push(id);
            }
        }
        inner.waiting.retain(|w| w.phone != id);
        inner.coming.retain(|c| c.0 != id);
        if let Some((_, stop)) = inner.answering.as_ref().filter(|a| a.0 == id) {
            stop.store(true, Ordering::Relaxed);
        }
        inner.state.phones.retain(|p| p.id != id);
        self.keep_waiting(&inner);
        drop(inner);
        self.save();
    }

    /// The person's own servers instead of SimpleX's, or back again (none).
    fn use_servers(&self, own: &[String]) -> std::result::Result<(), String> {
        let usual_file = dir(&self.home).join("usual-servers.json");
        let mut now = self.line.cmd(&format!("/_servers {}", self.user))?["userServers"].take();
        // Which of SimpleX's servers it had picked at first, to go back to them.
        let usual: Value = read_json(&usual_file).unwrap_or_else(|| now.clone());
        write_json(&usual_file, &usual).map_err(|e| e.0)?;
        let kinds = ["smpServers", "xftpServers"];
        let was_on = |server: &Value| usual.as_array().into_iter().flatten().flat_map(|o| kinds.iter().flat_map(|k| o[*k].as_array().into_iter().flatten())).any(|s| s["server"] == *server && s["enabled"] == true);
        for o in now.as_array_mut().into_iter().flatten() {
            for k in kinds {
                for s in o[k].as_array_mut().into_iter().flatten() {
                    if s["preset"] == true {
                        s["enabled"] = was_on(&s["server"]).into();
                    } else {
                        s["deleted"] = true.into();
                    }
                }
            }
        }
        self.line.cmd(&format!("/_servers {} {now}", self.user))?;
        for kind in ["smp", "xftp"] {
            let mine: Vec<&str> = own.iter().filter(|s| s.starts_with(&format!("{kind}://"))).map(String::as_str).collect();
            if !mine.is_empty() {
                self.line.cmd(&format!("/{kind} {}", mine.join(" ")))?;
            }
        }
        Ok(())
    }

    fn happened(&self, e: &Value) {
        let phone = |c: &Value| c["contactId"].as_i64();
        match e["type"].as_str().unwrap_or_default() {
            "contactConnecting" => {
                // The code was scanned: it is spent.
                // Its number may be one that was used before.
                let id = phone(&e["contact"]);
                self.change(|s| {
                    s.link = None;
                    s.removed.retain(|r| Some(*r) != id);
                });
            }
            "contactConnected" => {
                if let Some(id) = phone(&e["contact"]) {
                    self.known(&e["contact"]);
                    self.change(|s| s.link = None);
                    self.say(id, HELLO);
                }
            }
            "contactDeletedByContact" => {
                if let Some(id) = phone(&e["contact"]) {
                    self.forget(id);
                }
            }
            "contactUpdated" => self.known(&e["toContact"]),
            "newChatItems" => e["chatItems"].as_array().into_iter().flatten().for_each(|i| self.arrived(i, false)),
            // Put right or taken back on the phone before its turn came.
            "chatItemUpdated" => {
                let i = &e["chatItemUpdate"];
                let text = i["chatItem"]["content"]["msgContent"]["text"].as_str();
                if let (Some(item), Some(text), "directRcv") = (i["chatItem"]["meta"]["itemId"].as_i64(), text, i["chatItem"]["chatDir"]["type"].as_str().unwrap_or_default()) {
                    let mut inner = self.inner();
                    if let Some(w) = inner.waiting.iter_mut().find(|w| w.item == item && w.tries == 0) {
                        w.text = text.trim().to_string();
                        self.keep_waiting(&inner);
                    }
                }
            }
            "chatItemsDeleted" => {
                let gone: Vec<i64> = e["chatItemDeletions"].as_array().into_iter().flatten().filter_map(|d| d["deletedChatItem"]["chatItem"]["meta"]["itemId"].as_i64()).collect();
                self.let_go(|w| gone.contains(&w.item) && w.tries == 0);
            }
            "rcvFileComplete" => self.arrived(&e["chatItem"], true),
            t if t.starts_with("rcvFile") && ["Error", "Cancelled", "Warning"].iter().any(|w| t.contains(w)) && t != "rcvFileWarning" => {
                let item = [&e["chatItem"], &e["chatItem_"]].into_iter().find(|i| i.is_object());
                let (Some(id), Some(f)) = (item.and_then(|i| phone(&i["chatInfo"]["contact"])), item.and_then(|i| i["chatItem"]["file"]["fileId"].as_i64())) else { return };
                self.inner().coming.retain(|c| c.1 != f);
                self.more.notify_all();
                self.say(id, "That file didn't arrive. Please send it again.");
            }
            _ => {}
        }
    }

    /// A plan that got its yes from a phone, and the computer went off in the
    /// middle: that phone hears how far it came, and is asked about the rest.
    fn cut_off(&self) {
        let phones: Vec<(i64, String)> = self.inner().state.phones.iter().filter(|p| !p.chat.is_empty()).map(|p| (p.id, p.chat.clone())).collect();
        for c in crate::localai_cut::cut_off(&self.home, &|chat| phones.iter().any(|p| p.1 == chat), SIGN) {
            for (id, _) in phones.iter().filter(|p| p.1 == c.chat) {
                // The yes that started it is answered with this.
                self.let_go(|w| w.phone == *id && w.tries > 0);
                self.say(*id, &for_phone(&c.words));
                if let Some(p) = c.rest.as_ref().filter(|p| from_afar(p)) {
                    self.change_phone(*id, |ph| ph.plan = p.made);
                    self.say(*id, &plan_words(p));
                }
            }
        }
    }

    /// These are not answered after all, and what came with them goes. Gives how many.
    fn let_go(&self, which: impl Fn(&Waiting) -> bool) -> usize {
        let mut inner = self.inner();
        let (gone, stay): (Vec<Waiting>, Vec<Waiting>) = std::mem::take(&mut inner.waiting).into_iter().partition(|w| which(w));
        inner.waiting = stay;
        if !gone.is_empty() {
            self.keep_waiting(&inner);
        }
        drop(inner);
        for f in gone.iter().filter_map(|w| w.file.as_ref()) {
            let _ = fs::remove_file(f);
        }
        gone.len()
    }

    /// A phone writes: it is one of ours, since nobody gets this far without
    /// an invitation made here.
    fn known(&self, contact: &Value) {
        let Some(id) = contact["contactId"].as_i64().filter(|id| !self.inner().state.removed.contains(id)) else { return };
        let name: String = contact["profile"]["displayName"].as_str().unwrap_or("Phone").chars().filter(|c| !c.is_control()).take(40).collect();
        let same = self.inner().state.phones.iter().any(|p| p.id == id && p.name == name);
        if !same {
            self.change(|s| match s.phones.iter_mut().find(|p| p.id == id) {
                Some(p) => p.name = name,
                None => s.phones.push(Phone { id, name, since: util::now_unix(), ..Default::default() }),
            });
        }
    }

    /// A message, or the file that came with one.
    fn arrived(&self, i: &Value, whole: bool) {
        let (contact, it) = (&i["chatInfo"]["contact"], &i["chatItem"]);
        if i["chatInfo"]["type"] != "direct" || it["chatDir"]["type"] != "directRcv" || it["content"]["type"] != "rcvMsgContent" {
            return;
        }
        let (Some(phone), Some(item)) = (contact["contactId"].as_i64(), it["meta"]["itemId"].as_i64()) else { return };
        if self.inner().state.removed.contains(&phone) {
            return;
        }
        self.known(contact);
        let said = &it["content"]["msgContent"];
        let text = said["text"].as_str().unwrap_or_default().trim().to_string();
        let mut w = Waiting { phone, item, text, voice: said["type"] == "voice", at: util::now_unix(), ..Default::default() };
        w.quote = crate::library::clip(it["quotedItem"]["content"]["text"].as_str().unwrap_or_default().trim(), 4000).0;
        if let Some(file) = it["file"]["fileId"].as_i64() {
            if !whole {
                // It asks for the file, and the message waits until it is here.
                if it["file"]["fileSize"].as_u64().unwrap_or(0) > MOST_BYTES {
                    return self.say(phone, "That file is over 50 MB, too big for me. Please send a smaller one.");
                }
                self.nod(phone, item);
                match self.line.cmd(&format!("/freceive {file} approved_relays=on encrypt=off")) {
                    Ok(_) => self.inner().coming.push((phone, file, util::now_unix())),
                    Err(e) => {
                        eprintln!("file not fetched: {e}");
                        self.say(phone, "That file couldn't be fetched. Please send it again.");
                    }
                }
                return;
            }
            self.inner().coming.retain(|c| c.1 != file);
            let name = it["file"]["fileSource"]["filePath"].as_str().map(Path::new).and_then(Path::file_name);
            w.file = name.map(|n| dir(&self.home).join("files").join(n));
        } else if said["type"] == "text" || said["type"] == "link" {
            if command(&w.text) == Some("stop") {
                let stopped = {
                    let inner = self.inner();
                    let a = inner.answering.as_ref().filter(|a| a.0 == phone);
                    a.map(|a| a.1.store(true, Ordering::Relaxed)).is_some()
                };
                // The ones after it that still wait for their turn as well:
                // whoever says stop doesn't want three more answers.
                let left = self.let_go(|w| w.phone == phone && w.item < item && w.tries == 0);
                if left > 0 {
                    self.say(phone, &if left == 1 { "Stopped. I left out a message that was still waiting too.".to_string() } else { format!("Stopped. I left out {left} messages that were still waiting too.") });
                } else if !stopped {
                    self.say(phone, "Nothing is being answered right now.");
                }
                return;
            }
            self.nod(phone, item);
        } else {
            return self.say(phone, "I can't open that kind of message. Text, photos, files and voice messages work.");
        }
        let mut inner = self.inner();
        if !inner.waiting.iter().any(|x| x.item == item) {
            inner.waiting.push(w);
            self.keep_waiting(&inner);
        }
        self.more.notify_all();
    }

    // ------------------------------------------------------ sending

    /// A thumbs up on a message: it is here, the answer is coming.
    fn nod(&self, phone: i64, item: i64) {
        let _ = self.line.cmd(&format!("/_reaction @{phone} {item} on {}", json!({"type": "emoji", "emoji": "\u{1f44d}"})));
    }

    fn say(&self, phone: i64, text: &str) {
        for part in parts(text) {
            let m = json!([{ "msgContent": {"type": "text", "text": part}, "mentions": {} }]);
            if let Err(e) = self.line.cmd(&format!("/_send @{phone} json {m}")) {
                eprintln!("not sent: {e}");
            }
        }
    }

    fn hand_over(&self, phone: i64, file: &Path) {
        let content = match small_picture(file) {
            Some(p) => json!({"type": "image", "text": "", "image": p}),
            None => json!({"type": "file", "text": ""}),
        };
        let m = json!([{ "fileSource": {"filePath": file}, "msgContent": content, "mentions": {} }]);
        if let Err(e) = self.line.cmd(&format!("/_send @{phone} json {m}")) {
            eprintln!("file not sent: {e}");
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            self.say(phone, &format!("I made {name}, but it couldn't be sent. It is in this chat on your computer."));
        }
    }

    // ------------------------------------------------------ answering

    fn answer_all(&self) {
        while !self.over.load(Ordering::Relaxed) {
            let next = {
                let mut inner = self.inner();
                let next = next_turn(&inner.waiting, &inner.coming, util::now_unix());
                if next.is_empty() {
                    let _ = self.more.wait_timeout(inner, Duration::from_secs(2));
                    continue;
                }
                let items: Vec<i64> = next.iter().map(|w| w.item).collect();
                inner.waiting.iter_mut().filter(|w| items.contains(&w.item)).for_each(|w| w.tries += 1);
                self.keep_waiting(&inner);
                next
            };
            let phone = next[0].phone;
            if next.iter().any(|w| w.tries >= 3) {
                self.say(phone, "Something went wrong with that message each time, so I left it. Please ask in another way.");
            } else {
                let stop = Arc::new(AtomicBool::new(false));
                self.inner().answering = Some((phone, stop.clone()));
                let done = (Mutex::new(false), Condvar::new());
                let r = std::thread::scope(|s| {
                    // A big model can take minutes, and a phone that shows
                    // nothing for so long looks broken.
                    s.spawn(|| {
                        let over = done.0.lock().unwrap_or_else(|e| e.into_inner());
                        let (over, _) = done.1.wait_timeout_while(over, SLOW, |o| !*o).unwrap_or_else(|e| e.into_inner());
                        if !*over && !stop.load(Ordering::Relaxed) {
                            self.say(phone, "Still working on it. This one takes a while; /stop ends it.");
                        }
                    });
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.turn(phone, &next, &stop)));
                    *done.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    done.1.notify_all();
                    r
                });
                self.inner().answering = None;
                if r.is_err() {
                    self.say(phone, "Something went wrong while answering that. Please try again.");
                }
                // Cut off because the program ends: it is answered next time.
                if self.over.load(Ordering::Relaxed) && stop.load(Ordering::Relaxed) {
                    // The computer went off in the middle: no fault of the question.
                    let mut inner = self.inner();
                    inner.waiting.iter_mut().filter(|w| next.iter().any(|n| n.item == w.item)).for_each(|w| w.tries = w.tries.saturating_sub(1));
                    self.keep_waiting(&inner);
                    return;
                }
            }
            let mut inner = self.inner();
            inner.waiting.retain(|w| !next.iter().any(|n| n.item == w.item));
            self.keep_waiting(&inner);
            drop(inner);
            for f in next.iter().filter_map(|w| w.file.as_ref()) {
                let _ = fs::remove_file(f);
            }
        }
    }

    fn phone(&self, id: i64) -> Option<Phone> {
        self.inner().state.phones.iter().find(|p| p.id == id).cloned()
    }

    fn change_phone(&self, id: i64, how: impl FnOnce(&mut Phone)) {
        self.change(|s| s.phones.iter_mut().filter(|p| p.id == id).take(1).for_each(how_once(how)));
    }

    /// One question from a phone (with the pictures and files sent just
    /// before it), answered.
    fn turn(&self, id: i64, asked: &[Waiting], stop: &Arc<AtomicBool>) {
        let home = &self.home;
        let Some(phone) = self.phone(id) else { return };
        // Voice messages are heard first: a spoken "yes" is a yes.
        let mut said: Vec<String> = Vec::new();
        for w in asked {
            match &w.file {
                Some(f) if w.voice => match self.hear(id, f, stop) {
                    Some(t) => said.push(t),
                    None => return,
                },
                _ if w.voice || w.text.is_empty() => {}
                _ => said.push(w.text.clone()),
            }
        }
        let words = said.join("\n");
        match command(&words) {
            Some("new") => {
                self.change_phone(id, |p| (p.chat, p.plan, p.told) = (String::new(), 0, Vec::new()));
                return self.say(id, "A fresh chat. What would you like to know?");
            }
            Some("stop") => return self.say(id, "Nothing is being answered right now."),
            Some(_) => return self.say(id, HELLO),
            None => {}
        }
        // Yes or no to the plan that was shown here last, and to no other.
        let plan = act::pending(home, &phone.chat).filter(|p| phone.plan != 0 && p.made == phone.plan);
        let before = act::pending(home, &phone.chat).filter(|p| phone.plan == 0 && phone.plan_before != 0 && p.made == phone.plan_before && from_afar(p));
        if phone.plan != 0 || phone.plan_before != 0 {
            self.change_phone(id, |p| (p.plan, p.plan_before) = (0, 0));
        }
        // Something else was sent there after the plan: which of the two the
        // yes is for can't be known, so the plan is shown once more.
        if let (Some(p), Some(true)) = (&before, yes_or_no(&words)) {
            self.change_phone(id, |ph| ph.plan = p.made);
            return self.say(id, &plan_words(p));
        }
        if let (Some(shown), Some(yes)) = (&plan, yes_or_no(&words).filter(|_| asked.len() == 1 && (asked[0].file.is_none() || asked[0].voice))) {
            if !yes {
                act::drop_plan(home, &phone.chat);
                return self.say(id, "Alright, nothing was done.");
            }
            let _awake = util::KeepAwake::new("Local AI", "Doing what you asked from your phone");
            let mut done = act::report(&act::carry_out(home, &phone.chat, shown));
            let joined = self.join(&phone.chat, vec![Msg { user: false, text: done.clone(), by: format!("Done after your OK{SIGN}"), at: util::now_unix(), ..Default::default() }], None);
            if joined == Some(false) {
                done.push_str(NOT_SAVED);
            }
            return self.say(id, &for_phone(&done));
        }

        let _awake = util::KeepAwake::new("Local AI", "Answering a message from your phone");
        let prefs = localai::load_prefs(home);
        let before = Some(&phone.chat).filter(|c| !c.is_empty()).and_then(|c| localai::load_chat(home, c));
        let mut chat = before.clone().unwrap_or_else(|| Chat::new("", "", prefs.default_effort));
        // What was sent there on its own since then belongs to the talk.
        // Each has its time, as all from here do: an open window tells answers
        // with the same words apart by it ("Done." twice).
        let (now, n) = (util::now_unix(), phone.told.len() as i64);
        let told: Vec<Msg> = phone.told.iter().enumerate().flat_map(|(i, (title, text))| [Msg { not_theirs: true, ..Msg::ask(if title.is_empty() { "What's new?" } else { title.as_str() }) }, Msg { user: false, text: text.clone(), by: format!("Sent to your phone{SIGN}"), at: now - n + i as i64, ..Default::default() }]).collect();
        chat.msgs.extend(told.iter().cloned());
        let mut q = Msg::ask(words);
        for w in asked {
            let Some(f) = w.file.as_ref().filter(|_| !w.voice) else { continue };
            match localai::attach(home, &chat.id, f) {
                Ok(a) => q.attachments.push(a),
                Err(e) => self.say(id, &format!("I couldn't take that file: {}", e.0)),
            }
        }
        if q.text.is_empty() {
            q.text = match q.attachments.as_slice() {
                [] => return,
                [a] if a.image => "What is in this picture?".into(),
                l if l.iter().all(|a| a.image) => "What is in these pictures?".into(),
                [_] => "What is in this file? Sum it up.".into(),
                _ => "What is in these files? Sum them up.".into(),
            };
        }
        if chat.title.is_empty() {
            chat.title = localai::title_of(&q);
        }
        // A reply to one message in particular says which.
        if let Some(quote) = asked.iter().map(|w| w.quote.as_str()).find(|t| !t.is_empty()) {
            q.text = format!("{}\n\n(In reply to this message: \u{201c}{quote}\u{201d})", q.text);
        }
        chat.msgs.push(q.clone());

        if !localai::wait_for_ollama(120) {
            return self.say(id, "Local AI's engine isn't running on your computer right now, so I can't answer. Restarting the computer brings it back.");
        }
        let models = localai::models(home, &prefs);
        let model = match model_for(&models, &chat, &prefs.default_model) {
            Ok(m) => m,
            Err(why) => return self.say(id, why),
        };
        let mut ask = chat.clone();
        ask.phone = true;
        // From afar nobody sees what happens on the screen, so these two stay
        // off however they are set on the computer.
        for g in ["computer", "terminal"] {
            if !ask.tools_off.iter().any(|x| x == g) {
                ask.tools_off.push(g.into());
            }
        }
        let had_plan = act::pending(home, &chat.id).map(|p| p.made);
        let mut a = Msg { user: false, by: format!("{}{SIGN}", model.label()), at: q.at, ..Default::default() };
        let mut wrong = None;
        let (mut corrected, reader) = (ask.clone(), model.clone());
        localai::run(&localai::Request { home: home.clone(), chat: ask, model, carry_on: false }, stop, &mut |e| match e {
            Event::Text(t) => a.text.push_str(&t),
            Event::TakeBack(t) => a.take_back(&t),
            Event::Tool(t) => a.tools.push(t),
            Event::File(f) => a.add_file(f, None),
            Event::FileInstead(old, f) => a.add_file(f, Some(&old)),
            Event::Source(s) => a.sources.push(s),
            Event::Summary(s, n) => (chat.summary, chat.summary_upto) = (s, n),
            Event::Done(e) => wrong = e,
            _ => {}
        });
        if self.over.load(Ordering::Relaxed) && stop.load(Ordering::Relaxed) {
            return;
        }
        a.stopped = stop.load(Ordering::Relaxed);
        a.error = wrong.clone().unwrap_or_default();
        let mut said = for_phone(&a.text);
        if a.stopped {
            said.push_str("\n\n(Stopped.)");
        } else if let Some(e) = &wrong {
            said.push_str(&format!("\n\n{e}"));
        } else if said.trim().is_empty() && a.files.is_empty() {
            said = "I have no answer to that. Please ask in another way.".into();
        }

        // The chat may have been carried on at the computer meanwhile, or deleted.
        let files: Vec<PathBuf> = a.files.iter().map(PathBuf::from).filter(|f| f.is_file()).collect();
        corrected.msgs.push(a.clone());
        let mut kept = true;
        if before.is_some() {
            let joined = self.join(&chat.id, told.into_iter().chain([q, a]).collect(), Some((chat.summary.clone(), chat.summary_upto)));
            kept = joined.is_some();
            if joined == Some(false) {
                said.push_str(NOT_SAVED);
            }
        } else {
            chat.msgs.push(a);
            chat.updated = util::now_unix();
            if localai::save_chat(home, &chat).is_err() {
                said.push_str(NOT_SAVED);
            }
        }
        let plan = act::pending(home, &chat.id).filter(|p| Some(p.made) != had_plan);
        if let Some(p) = &plan {
            said.push_str("\n\n");
            said.push_str(&plan_words(p));
        }
        self.change_phone(id, |p| {
            p.chat = if kept { chat.id.clone() } else { String::new() };
            p.plan = plan.filter(from_afar).map_or(0, |p| p.made);
            // What came while this was answered waits for the next question.
            p.told.retain(|t| !phone.told.contains(t));
        });
        self.say(id, said.trim());
        files.iter().for_each(|f| self.hand_over(id, f));
        // They put the answer before this one right: that is for next time too.
        if let Ok(Some(c)) = crate::localai_corrections::learn(home, &prefs, &corrected, Some(&reader), stop) {
            self.say(id, &format!("Noted: {}", crate::localai_corrections::to_them(&c.rule)));
        }
    }

    /// Put these at the end of a saved chat. None when it is gone, else
    /// whether that could be saved.
    fn join(&self, chat: &str, new: Vec<Msg>, summary: Option<(String, usize)>) -> Option<bool> {
        let _turn = localai::chat_turn(&self.home);
        let mut c = localai::load_chat(&self.home, chat)?;
        if let Some((words, upto)) = summary.filter(|s| s.1 > c.summary_upto) {
            (c.summary, c.summary_upto) = (words, upto);
        }
        c.msgs.extend(new);
        c.updated = util::now_unix();
        Some(localai::save_chat(&self.home, &c).is_ok())
    }

    /// What a voice message says. The person sees it too, to know they were
    /// heard right.
    fn hear(&self, id: i64, file: &Path, stop: &AtomicBool) -> Option<String> {
        if !crate::localai_voice::ready(&self.home) {
            self.say(id, "I can't hear voice messages yet. Get the voice on your computer first: Local AI \u{203a} Settings \u{203a} Voice.");
            return None;
        }
        let heard = crate::localai_sound::write_down(&self.home, file, stop, &mut |_| {});
        crate::localai_sound::forget(file);
        match heard.map(|t| spoken(&t)) {
            Ok(t) if !t.is_empty() => {
                self.say(id, &format!("I heard: _{t}_"));
                Some(t)
            }
            Ok(_) => {
                self.say(id, "I couldn't make out any words in that voice message.");
                None
            }
            Err(e) => {
                self.say(id, &e);
                None
            }
        }
    }
}

const NOT_SAVED: &str = "\n\n(This chat couldn't be saved on your computer. Is its drive full?)";

/// How answers from here are signed, so an open window takes them in.
const SIGN: &str = " \u{00b7} phone";

/// `FnOnce` where only one is ever taken.
fn how_once<T>(how: impl FnOnce(&mut T)) -> impl FnMut(&mut T) {
    let mut how = Some(how);
    move |x| {
        if let Some(h) = how.take() {
            h(x)
        }
    }
}

/// The words without the times a written-down recording has.
fn spoken(written: &str) -> String {
    let words = written.lines().map(|l| {
        let l = l.trim();
        match l.strip_prefix('[').and_then(|r| r.split_once(']')) {
            Some((t, rest)) if t.chars().all(|c| c.is_ascii_digit() || c == ':') => rest.trim(),
            _ => l,
        }
    });
    words.filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

/// What to answer next: the oldest question of a phone whose files are all
/// here, with the pictures and files sent just before it. Empty = nothing yet.
fn next_turn(waiting: &[Waiting], coming: &[(i64, i64, i64)], now: i64) -> Vec<Waiting> {
    let mut all: Vec<&Waiting> = waiting.iter().collect();
    all.sort_by_key(|w| w.item);
    let mut seen = Vec::new();
    for first in &all {
        if seen.contains(&first.phone) || coming.iter().any(|c| c.0 == first.phone) {
            continue;
        }
        seen.push(first.phone);
        let mut turn: Vec<Waiting> = Vec::new();
        let mut complete = false;
        for w in all.iter().filter(|w| w.phone == first.phone) {
            if command(&w.text).is_some() && !turn.is_empty() {
                // "/new" after a photo doesn't ask anything about it.
                complete = true;
                break;
            }
            turn.push((*w).clone());
            if w.voice || !w.text.is_empty() {
                complete = true;
                break;
            }
        }
        let quiet = turn.last().map_or(0, |w| now - w.at);
        if complete || !(0..WORDS_FOLLOW).contains(&quiet) {
            return turn;
        }
    }
    Vec::new()
}

/// "/new", "/stop" and "/help".
fn command(text: &str) -> Option<&'static str> {
    let t = text.trim().to_lowercase();
    let t = t.trim_end_matches(['.', '!', '?']);
    match t {
        "/new" | "new chat" => Some("new"),
        "/stop" | "stop" => Some("stop"),
        "/help" | "/start" => Some("help"),
        _ => None,
    }
}

fn yes_or_no(text: &str) -> Option<bool> {
    let t = text.trim().to_lowercase();
    match t.trim_end_matches(['.', '!', ',']).trim_end_matches(" please") {
        "yes" | "y" | "yep" | "yeah" | "ok" | "okay" | "do it" | "yes, do it" | "go ahead" | "sure" | "\u{1f44d}" => Some(true),
        "no" | "n" | "nope" | "not now" | "no, thanks" | "no thanks" | "don't" | "cancel" | "\u{1f44e}" => Some(false),
        _ => None,
    }
}

/// Can this plan be carried out after a yes from the phone?
fn from_afar(p: &act::Plan) -> bool {
    !p.steps.iter().any(|s| s.action == "run_command" || s.action == crate::localai_fix::STEP)
}

fn plan_words(p: &act::Plan) -> String {
    // With what a step holds: a yes is for that too.
    let within = |s: &act::Step| act::inside(s).map(|t| {
        let all = t.chars().count();
        let start: String = t.chars().take(700).map(|c| if act::hidden(c) { '\u{fffd}' } else { c }).collect();
        format!("\n\u{201c}{start}\u{201d}{}", if all > 700 { format!(" \u{2026} and {} more letters, to read on your computer", all - 700) } else { String::new() })
    });
    let steps: String = p.steps.iter().map(|s| format!("\n\u{2022} {}{}", act::words(s), within(s).unwrap_or_default())).collect();
    let end = if from_afar(p) { "Shall I do it? Answer *yes* or *no*." } else { if p.steps.iter().any(|s| s.action == crate::localai_fix::STEP) { "It changes something on the computer, so it needs your OK there, in this chat." } else { "It runs a command, so it needs your OK at the computer, in this chat." } };
    format!("*Here is what I would do:*{steps}\n\n{end}")
}

/// The model that answers a phone: the one picked for new chats when it runs
/// on this computer, or else the best one here. Never an online one.
fn model_for(models: &[Model], chat: &Chat, picked: &str) -> std::result::Result<Model, &'static str> {
    if !models.iter().any(|m| !m.online) {
        return Err("There is no model on your computer yet. Get one in Local AI \u{203a} Settings \u{203a} Models.");
    }
    let picture = chat.msgs.last().is_some_and(|m| m.attachments.iter().any(|a| a.image));
    if picture && !models.iter().any(|m| !m.online && m.vision) {
        return Err("None of the models on your computer can see pictures. Get one marked \u{201c}Sees pictures\u{201d} in Local AI \u{203a} Settings \u{203a} Models.");
    }
    if let Some(m) = models.iter().find(|m| m.id == picked && !m.online && (m.vision || !picture)) {
        return Ok(m.clone());
    }
    // Answers from here are signed "· phone"; the last model is found by its name alone.
    let mut plain = chat.clone();
    plain.msgs.iter_mut().for_each(|m| m.by = m.by.trim_end_matches(SIGN).to_string());
    localai::auto_for(models, &plain, localai::run_room(), localai::model_room()).ok_or("No model on your computer could take that.")
}

/// A small copy of a picture, which SimpleX shows until the real one is there.
fn small_picture(file: &Path) -> Option<String> {
    let whole = image::open(file).ok()?;
    for (side, quality) in [(512, 70), (384, 60), (256, 50), (128, 40)] {
        let mut jpg = Vec::new();
        let small = whole.thumbnail(side, side).to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, quality).encode_image(&small).ok()?;
        // The message has to fit with it inside.
        if jpg.len() * 4 / 3 < 10_000 {
            return Some(format!("data:image/jpg;base64,{}", base64(&jpg)));
        }
    }
    None
}

fn base64(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as usize) << 16 | (*c.get(1).unwrap_or(&0) as usize) << 8 | *c.get(2).unwrap_or(&0) as usize;
        for i in 0..4 {
            out.push(if i <= c.len() { ABC[n >> (18 - 6 * i) & 63] as char } else { '=' });
        }
    }
    out
}

/// An answer in as many messages as it needs, cut between lines where it can be.
fn parts(text: &str) -> Vec<String> {
    let long = |s: &str| serde_json::to_string(s).map_or(usize::MAX, |j| j.len());
    let (mut out, mut now, mut size) = (Vec::new(), String::new(), 0);
    let mut add = |piece: &str| {
        let n = long(piece);
        if size + n > MOST_MESSAGE && !now.trim().is_empty() {
            out.push(std::mem::take(&mut now).trim_end().to_string());
            size = 0;
        }
        now.push_str(piece);
        size += n;
    };
    for l in text.trim().split_inclusive('\n') {
        if long(l) <= MOST_MESSAGE {
            add(l);
            continue;
        }
        // A line too long for one message, cut between words or, at worst, letters.
        let mut some = String::new();
        for w in l.split_inclusive(' ') {
            for c in w.chars() {
                some.push(c);
                if some.len() > 1000 {
                    add(&std::mem::take(&mut some));
                }
            }
            add(&std::mem::take(&mut some));
        }
    }
    if !now.trim().is_empty() {
        out.push(now.trim_end().to_string());
    }
    out
}

/// Markdown the way SimpleX writes it: *bold* with one star, _italic_ with
/// lines under, no headings, and tables as lists, which fit a phone.
fn for_phone(md: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let (mut code, mut head): (bool, Option<Vec<String>>) = (false, None);
    let md = crate::localai_math::plain(md);
    let lines: Vec<&str> = md.trim().lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.starts_with("```") || t.starts_with("~~~") {
            code = !code;
            continue;
        }
        if code {
            out.push((*l).to_string());
            continue;
        }
        let cells = |t: &str| -> Vec<String> {
            // "\\|" is a line in a cell, not its end.
            t.replace("\\|", "\u{6}").trim_matches('|').split('|').map(|c| inline(c.trim()).replace('\u{6}', "|")).collect()
        };
        let rule = |t: &str| t.contains('-') && t.starts_with(['|', ':', '-']) && t.contains('|') && t.chars().all(|c| "|-: ".contains(c));
        if t.starts_with('|') && t.len() > 1 {
            if rule(t) {
                continue;
            }
            match &head {
                None if lines.get(i + 1).is_some_and(|n| rule(n.trim())) => head = Some(cells(t)),
                h => {
                    let c = cells(t);
                    let mut s = format!("\u{2022} *{}*", c[0].trim_matches('*'));
                    let named = |j: usize| h.as_ref().and_then(|h| h.get(j)).filter(|n| !n.is_empty() && c.len() > 2).map(|n| format!("{}: ", n.trim_matches('*'))).unwrap_or_default();
                    let rest: Vec<String> = c.iter().enumerate().skip(1).filter(|(_, x)| !x.is_empty()).map(|(j, x)| format!("{}{x}", named(j))).collect();
                    if !rest.is_empty() {
                        s.push_str(&format!(": {}", rest.join(", ")));
                    }
                    out.push(s);
                }
            }
            continue;
        }
        head = None;
        if ["---", "***", "___"].contains(&t) {
            continue;
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&hashes) && t[hashes..].starts_with(' ') {
            out.push(format!("*{}*", inline(t[hashes..].trim()).replace('*', "")));
            continue;
        }
        let indent = &l[..l.len() - l.trim_start().len()];
        match t.strip_prefix("* ").or_else(|| t.strip_prefix("- ")).or_else(|| t.strip_prefix("+ ")) {
            Some(item) => out.push(format!("{indent}\u{2022} {}", inline(item))),
            None => out.push(format!("{indent}{}", inline(t))),
        }
    }
    out.join("\n").trim().to_string()
}

/// Bold, italic and links inside a line; `code` is left alone.
fn inline(s: &str) -> String {
    let mut out = String::new();
    for (i, piece) in s.split('`').enumerate() {
        if i > 0 {
            out.push('`');
        }
        if i % 2 == 1 {
            out.push_str(piece);
            continue;
        }
        // "\\*" is a star and no italics: kept aside until the end.
        let mut piece = piece.to_string();
        if piece.contains('\\') {
            for (from, to) in [("\\*", "\u{2}"), ("\\_", "\u{3}"), ("\\[", "\u{4}"), ("\\]", "\u{5}"), ("\\$", "$"), ("\\-", "-"), ("\\+", "+"), ("\\=", "="), ("\\<", "<"), ("\\>", ">"), ("\\~", "~"), ("\\#", "#"), ("\\|", "|")] {
                piece = piece.replace(from, to);
            }
        }
        let piece = links(&piece).replace("**", "\u{1}").replace("__", "\u{1}");
        // What is still one star on both sides was italic.
        let mut c = piece.chars().peekable();
        let mut open = false;
        let mut before = ' ';
        while let Some(x) = c.next() {
            let next = c.peek().copied().unwrap_or(' ');
            let it = x == '*' && if open { !before.is_whitespace() } else { !next.is_whitespace() && !before.is_alphanumeric() && c.clone().any(|y| y == '*') };
            out.push(match x {
                '\u{1}' => '*',
                _ if it => {
                    open = !open;
                    '_'
                }
                x => x,
            });
            before = x;
        }
    }
    out.replace('\u{2}', "*").replace('\u{3}', "_").replace('\u{4}', "[").replace('\u{5}', "]")
}

/// "[words](address)" as "words (address)", which every SimpleX shows.
fn links(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(a) = rest.find('[') {
        let found = rest[a..].find("](").and_then(|m| rest[a + m + 2..].find(')').map(|e| (a + m, a + m + 2 + e)));
        let Some((m, e)) = found.filter(|(m, _)| !rest[a + 1..*m].contains('[')) else {
            out.push_str(&rest[..=a]);
            rest = &rest[a + 1..];
            continue;
        };
        let (words, to) = (&rest[a + 1..m], &rest[m + 2..e]);
        out.push_str(rest[..a].trim_end_matches('!'));
        out.push_str(&if words == to || words.is_empty() { to.to_string() } else { format!("{words} ({to})") });
        rest = &rest[e + 1..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SimpleX as far as the service can tell: it remembers what it was told.
    #[derive(Default)]
    struct Pretend(Arc<Mutex<Vec<String>>>);

    impl Line for Pretend {
        fn cmd(&self, c: &str) -> std::result::Result<Value, String> {
            self.0.lock().unwrap().push(c.to_string());
            Ok(match c.split(' ').next().unwrap() {
                "/u" => json!({"user": {"userId": 1}}),
                "/_contacts" => json!({"contacts": [{"contactId": 3}]}),
                "/_connect" => json!({"connLinkInvitation": {"connFullLink": "simplex:/long", "connShortLink": "https://s.example/i#abc"}, "connection": {"pccConnId": 7}}),
                "/_servers" => json!({"userServers": [{"smpServers": [{"server": "smp://theirs@a", "preset": true, "enabled": true, "deleted": false}, {"server": "smp://old@b", "preset": false, "enabled": true, "deleted": false}], "xftpServers": []}]}),
                _ => json!({"type": "cmdOk"}),
            })
        }
        fn next(&self, _: Duration) -> Option<Value> {
            None
        }
    }

    fn desk(name: &str) -> (Desk, Arc<Mutex<Vec<String>>>) {
        let home = std::env::temp_dir().join(format!("discovery-phone-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        make_dirs(&home).unwrap();
        write_json(&dir(&home).join("state.json"), &State { phones: vec![Phone { id: 3, name: "Pixel".into(), ..Default::default() }, Phone { id: 4, name: "gone".into(), ..Default::default() }], ..Default::default() }).unwrap();
        let told = Arc::new(Mutex::new(Vec::new()));
        (Desk::start(&home, Box::new(Pretend(told.clone()))).unwrap(), told)
    }

    fn message(id: i64, item: i64, content: Value, file: Value) -> Value {
        json!({"type": "newChatItems", "chatItems": [{
            "chatInfo": {"type": "direct", "contact": {"contactId": id, "profile": {"displayName": "Pixel"}}},
            "chatItem": {"chatDir": {"type": "directRcv"}, "meta": {"itemId": item}, "content": {"type": "rcvMsgContent", "msgContent": content}, "file": file},
        }]})
    }

    #[test]
    fn a_message_waits_its_turn_and_survives_a_restart() {
        let (d, told) = desk("waits");
        assert_eq!(d.inner().state.phones.len(), 1, "a phone SimpleX no longer knows goes");
        d.happened(&message(3, 20, json!({"type": "text", "text": "hello"}), Value::Null));
        d.happened(&message(3, 20, json!({"type": "text", "text": "hello"}), Value::Null));
        assert_eq!(d.inner().waiting.len(), 1);
        assert!(told.lock().unwrap().iter().any(|c| c.starts_with("/_reaction @3 20 on")));
        // What the other side did, and other kinds of chat, are no questions.
        let mut e = message(3, 21, json!({"type": "text", "text": "x"}), Value::Null);
        e["chatItems"][0]["chatItem"]["chatDir"]["type"] = "directSnd".into();
        d.happened(&e);
        e["chatItems"][0]["chatInfo"]["type"] = "group".into();
        d.happened(&e);
        let again = Desk::start(&d.home, Box::new(Pretend::default())).unwrap();
        assert_eq!(again.inner().waiting.len(), 1);
        assert_eq!(again.inner().waiting[0].text, "hello");
        let _ = fs::remove_dir_all(&d.home);
    }

    /// One bad spot in what is kept must not bring back a phone that was
    /// removed, nor lose the person's own servers or what waits for an answer.
    #[test]
    fn damaged_notes_keep_what_can_still_be_read() {
        let (d, _) = desk("damaged");
        d.change(|s| (s.removed, s.servers) = (vec![9], vec!["smp://mine@home".into()]));
        d.happened(&message(3, 20, json!({"type": "text", "text": "hello"}), Value::Null));
        d.happened(&message(3, 21, json!({"type": "text", "text": "there"}), Value::Null));
        for (f, from, to) in [("state.json", "\"since\": 0", "\"since\": x"), ("waiting.json", "\"item\": 21", "\"item\": \u{0}1")] {
            let p = dir(&d.home).join(f);
            let t = fs::read_to_string(&p).unwrap();
            assert!(t.contains(from), "{t}");
            fs::write(&p, t.replacen(from, to, 1)).unwrap();
        }
        let again = Desk::start(&d.home, Box::new(Pretend::default())).unwrap();
        let i = again.inner();
        assert_eq!((i.state.removed.clone(), i.state.servers.clone()), (vec![9], vec!["smp://mine@home".to_string()]));
        assert_eq!(i.waiting.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), ["hello"]);
        drop(i);
        // A message from the removed one is still never answered.
        again.happened(&message(9, 22, json!({"type": "text", "text": "me again"}), Value::Null));
        assert_eq!(again.inner().waiting.len(), 1);
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn stop_reaches_the_answer_being_written_at_once() {
        let (d, told) = desk("stop");
        d.happened(&message(3, 5, json!({"type": "text", "text": "/stop"}), Value::Null));
        assert!(told.lock().unwrap().last().unwrap().contains("Nothing is being answered"));
        let stop = Arc::new(AtomicBool::new(false));
        d.inner().answering = Some((3, stop.clone()));
        d.happened(&message(3, 6, json!({"type": "text", "text": "Stop!"}), Value::Null));
        assert!(stop.load(Ordering::Relaxed) && d.inner().waiting.is_empty());
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn stop_takes_the_waiting_ones_along_and_a_change_of_mind_counts() {
        let (d, told) = desk("mind");
        for (item, t) in [(5, "one"), (6, "two"), (7, "tree")] {
            d.happened(&message(3, item, json!({"type": "text", "text": t}), Value::Null));
        }
        // The first is being answered; the last is put right, the second taken back.
        d.inner().waiting[0].tries = 1;
        d.inner().answering = Some((3, Arc::default()));
        let edit = |item: i64, t: &str| json!({"type": "chatItemUpdated", "chatItemUpdate": message(3, item, json!({"type": "text", "text": t}), Value::Null)["chatItems"][0]});
        d.happened(&edit(7, "three"));
        d.happened(&edit(5, "too late"));
        d.happened(&json!({"type": "chatItemsDeleted", "chatItemDeletions": [{"deletedChatItem": message(3, 6, Value::Null, Value::Null)["chatItems"][0]}]}));
        assert_eq!(d.inner().waiting.iter().map(|w| w.text.clone()).collect::<Vec<_>>(), ["one", "three"]);
        d.happened(&message(3, 8, json!({"type": "text", "text": "/stop"}), Value::Null));
        assert_eq!(d.inner().waiting.len(), 1, "the one being answered ends by itself");
        assert!(told.lock().unwrap().last().unwrap().contains("left out a message"));
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn what_was_sent_there_is_part_of_the_talk() {
        let (d, _) = desk("told");
        for n in 0..5 {
            ask(&d.home, &Ask::Say { title: format!("Job {n}"), text: "Done.".into(), files: vec![] }).unwrap();
            d.look_around();
        }
        assert_eq!(state(&d.home).phones[0].told.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["Job 2", "Job 3", "Job 4"]);
        d.turn(3, &[Waiting { phone: 3, item: 1, text: "/new".into(), ..Default::default() }], &Arc::default());
        assert!(d.phone(3).unwrap().told.is_empty(), "a fresh chat knows nothing of it");
        let mut e = message(3, 9, json!({"type": "text", "text": "and this?"}), Value::Null);
        e["chatItems"][0]["chatItem"]["quotedItem"] = json!({"content": {"type": "text", "text": "The bill is due Friday."}});
        d.happened(&e);
        assert_eq!(d.inner().waiting[0].quote, "The bill is due Friday.");
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn a_file_is_fetched_first_and_a_huge_one_is_refused() {
        let (d, told) = desk("file");
        d.happened(&message(3, 8, json!({"type": "image", "text": ""}), json!({"fileId": 2, "fileSize": 60 << 20})));
        assert!(told.lock().unwrap().last().unwrap().contains("over 50 MB"));
        let mut e = message(3, 9, json!({"type": "image", "text": ""}), json!({"fileId": 3, "fileSize": 1000}));
        d.happened(&e);
        assert!(told.lock().unwrap().iter().any(|c| c.starts_with("/freceive 3 ")));
        assert_eq!(d.inner().coming.len(), 1);
        assert!(d.inner().waiting.is_empty());
        // A name that tries to climb out stays in the folder.
        e["chatItems"][0]["chatItem"]["file"]["fileSource"] = json!({"filePath": "../../photo.jpg"});
        d.happened(&json!({"type": "rcvFileComplete", "chatItem": e["chatItems"][0]}));
        assert!(d.inner().coming.is_empty());
        assert_eq!(d.inner().waiting[0].file, Some(dir(&d.home).join("files/photo.jpg")));
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn an_invitation_is_spent_once_scanned_and_taken_back_when_dropped() {
        let (d, told) = desk("link");
        new_link(&d.home).unwrap();
        d.look_around();
        assert_eq!(state(&d.home).link.unwrap().address, "https://s.example/i#abc");
        drop_link(&d.home).unwrap();
        d.look_around();
        assert!(state(&d.home).link.is_none());
        assert_eq!(told.lock().unwrap().iter().filter(|c| *c == "/_delete :7 full").count(), 1);
        new_link(&d.home).unwrap();
        d.look_around();
        d.inner().state.link.as_mut().unwrap().made -= LINK_SECS + 1;
        d.look_around();
        assert!(state(&d.home).link.is_none(), "it runs out");
        d.happened(&json!({"type": "contactConnected", "contact": {"contactId": 9, "profile": {"displayName": "Tablet"}}}));
        assert_eq!(state(&d.home).phones.last().unwrap().name, "Tablet");
        assert!(told.lock().unwrap().last().unwrap().contains("I'm Local AI"));
        remove(&d.home, 9).unwrap();
        d.look_around();
        assert_eq!(state(&d.home).phones.len(), 1);
        // One that SimpleX couldn't let go of is not answered any more, until
        // its number belongs to a phone that scanned a new code.
        d.change(|s| s.removed.push(9));
        d.happened(&json!({"type": "newChatItems", "chatItems": [message(9, 50, json!({"type": "text", "text": "hi"}), Value::Null)]}));
        assert!(state(&d.home).phones.iter().all(|p| p.id != 9) && d.inner().waiting.is_empty());
        d.happened(&json!({"type": "contactConnecting", "contact": {"contactId": 9}}));
        assert!(state(&d.home).removed.is_empty());
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn own_servers_take_the_place_of_simplexs() {
        let (d, told) = desk("servers");
        let a = "smp://0123456789012345678901234567890123456789012=@my.server";
        assert!(servers_in("my.server").is_err() && servers_in("smp://x@y").is_err());
        assert_eq!(servers_in(&format!(" {a}\n")).unwrap(), [a]);
        set_servers(&d.home, a).unwrap();
        d.look_around();
        assert_eq!(state(&d.home).servers, [a]);
        let t = told.lock().unwrap().clone();
        assert_eq!(t.last().unwrap(), &format!("/smp {a}"));
        assert!(t[t.len() - 2].contains("\"deleted\":true"), "the one from before goes");
        drop(t);
        set_servers(&d.home, "").unwrap();
        d.look_around();
        assert!(state(&d.home).servers.is_empty() && told.lock().unwrap().last().unwrap().contains("\"enabled\":true"));
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn a_picture_and_the_question_after_it_are_one_turn() {
        let w = |phone, item, text: &str, file: bool, at| Waiting { phone, item, text: text.into(), file: file.then(|| "/f".into()), at, ..Default::default() };
        let items = |t: Vec<Waiting>| t.iter().map(|w| w.item).collect::<Vec<_>>();
        let pic = w(1, 1, "", true, 100);
        assert!(next_turn(std::slice::from_ref(&pic), &[], 105).is_empty(), "words may follow");
        assert_eq!(items(next_turn(std::slice::from_ref(&pic), &[], 111)), [1], "or not");
        let two = [w(1, 2, "what is it?", false, 103), pic.clone(), w(1, 3, "and this?", false, 104)];
        assert_eq!(items(next_turn(&two, &[], 105)), [1, 2]);
        assert!(next_turn(&two, &[(1, 9, 100)], 105).is_empty(), "a file is still coming");
        assert_eq!(items(next_turn(&[pic.clone(), w(2, 5, "hi", false, 104)], &[], 105)), [5], "another phone doesn't wait for it");
        assert_eq!(items(next_turn(&[pic, w(1, 2, "/new", false, 104)], &[], 105)), [1]);
        assert_eq!(items(next_turn(&[w(1, 2, "/new", false, 104), w(1, 3, "hi", false, 104)], &[], 105)), [2]);
    }

    #[test]
    fn formulas_reach_a_phone_in_plain_signs() {
        assert_eq!(for_phone("$x_i \\times 2 = a*b$, **so** $-5$ is \\$5"), "x_i \u{d7} 2 = a*b, *so* $-5$ is $5");
    }

    #[test]
    fn answers_are_written_the_way_simplex_shows_them() {
        assert_eq!(for_phone("## The **plan**\n\nDo *this* and __that__, 2 * 3 * 4, `a*b*`.\n* one\n- two\n---\nSee [the page](https://a.b/c)."), "*The plan*\n\nDo _this_ and *that*, 2 * 3 * 4, `a*b*`.\n\u{2022} one\n\u{2022} two\nSee the page (https://a.b/c).");
        assert_eq!(for_phone("| Name | Price | Size |\n|---|---|---|\n| Tea | 3 | big |\n| **Milk** | 2 | |"), "\u{2022} *Tea*: Price: 3, Size: big\n\u{2022} *Milk*: Price: 2");
        assert_eq!(for_phone("| a | b |\n|---|---|\n| $|x|$ | 1 |\n\nand $|y|$"), "\u{2022} *|x|*: 1\n\nand |y|");
        assert_eq!(for_phone("```rust\nlet a = b[0] * *c;\n```\nok"), "let a = b[0] * *c;\nok");
        assert_eq!(links("a [b] c ![pic](x.png) [y](z)"), "a [b] c pic (x.png) y (z)");
        assert_eq!(for_phone("snake_case and a*b stay, don't [x](y"), "snake_case and a*b stay, don't [x](y");
    }

    #[test]
    fn a_long_answer_goes_in_pieces_that_fit() {
        let long = format!("{}\n\n{}", "\u{201c}words\u{201d} and more \"quotes\"\n".repeat(1500), "x".repeat(30_000));
        let p = parts(&long);
        assert!(p.len() > 4 && p.iter().all(|x| serde_json::to_string(x).unwrap().len() <= MOST_MESSAGE + 200), "{:?}", p.iter().map(String::len).collect::<Vec<_>>());
        assert_eq!(p.concat().replace('\n', ""), long.replace('\n', ""));
        assert_eq!(parts("short"), ["short"]);
        assert!(parts("  \n").is_empty());
    }

    #[test]
    fn yes_means_only_the_plan_that_was_shown() {
        assert_eq!((yes_or_no("Yes please!"), yes_or_no("Do it."), yes_or_no("No thanks"), yes_or_no("yes, but later")), (Some(true), Some(true), Some(false), None));
        let step = |a: &str| act::Step { action: a.into(), ..Default::default() };
        let p = act::Plan { steps: vec![step("make_folder"), step("run_command")], ..Default::default() };
        assert!(!from_afar(&p) && plan_words(&p).contains("at the computer"));
        assert!(plan_words(&act::Plan { steps: vec![step("make_folder")], ..Default::default() }).ends_with("*yes* or *no*."));
        // A yes with no plan shown here is a question like any other, so it
        // never carries out one that was made at the computer.
        let (d, said_to) = desk("yes");
        let mut c = Chat::new("", "", 1);
        c.msgs.push(Msg::ask("make a folder"));
        localai::save_chat(&d.home, &c).unwrap();
        act::propose(&d.home, &c.id, &act::Plan { summary: "x".into(), steps: vec![step("add_todo")], made: 5 }).unwrap();
        d.change_phone(3, |p| (p.chat, p.plan) = (c.id.clone(), 4));
        let w = |t: &str| Waiting { phone: 3, item: 1, text: t.into(), ..Default::default() };
        // A job's result came after the plan: the yes may be for that, so
        // the plan is shown again, and only the next yes does it.
        d.change_phone(3, |p| p.plan = 5);
        ask(&d.home, &Ask::Say { title: "News".into(), text: "Shall I look for more?".into(), files: Vec::new() }).unwrap();
        d.look_around();
        d.turn(3, &[w("yes")], &Arc::default());
        assert!(act::pending(&d.home, &c.id).is_some() && said_to.lock().unwrap().last().unwrap().contains("what I would do"));
        assert_eq!(d.phone(3).unwrap().plan, 5);
        d.change_phone(3, |p| p.plan = 5);
        d.turn(3, &[w("no")], &Arc::default());
        assert!(act::pending(&d.home, &c.id).is_none(), "no drops it");
        assert_eq!(d.phone(3).unwrap().plan, 0);
        let _ = fs::remove_dir_all(&d.home);
    }

    /// The same plan done twice reads the same. A window that has the chat
    /// open took the second for the first, and its next save wiped it.
    #[test]
    fn a_window_keeps_the_second_of_two_answers_that_read_the_same() {
        let (d, _) = desk("twice");
        let step = act::Step { action: "add_todo".into(), ..Default::default() };
        let mut c = Chat::new("", "", 1);
        c.msgs.push(Msg::ask("note it"));
        localai::save_chat(&d.home, &c).unwrap();
        let mut window = localai::load_chat(&d.home, &c.id).unwrap();
        for made in [5, 6] {
            act::propose(&d.home, &c.id, &act::Plan { summary: "x".into(), steps: vec![step.clone()], made }).unwrap();
            d.change_phone(3, |p| (p.chat, p.plan) = (c.id.clone(), made));
            d.turn(3, &[Waiting { phone: 3, item: made, text: "yes".into(), ..Default::default() }], &Arc::default());
            assert!(localai::take_in_jobs(&mut window, &localai::load_chat(&d.home, &c.id).unwrap(), false), "{made}");
            std::thread::sleep(Duration::from_millis(1100));
        }
        assert_eq!(window.msgs, localai::load_chat(&d.home, &c.id).unwrap().msgs);
        assert_eq!(window.msgs.len(), 3);
        let _ = fs::remove_dir_all(&d.home);
    }

    #[test]
    fn an_online_model_never_answers_a_phone() {
        let m = |id: &str, online: bool, vision: bool| Model { id: id.into(), name: id.into(), online, vision, bytes: 1 << 30, tools: true, ..Default::default() };
        let mut c = Chat::new("", "", 1);
        c.msgs.push(Msg::ask("hi"));
        assert!(model_for(&[m("cloud", true, true)], &c, "cloud").is_err());
        let here = [m("cloud", true, true), m("small", false, false)];
        assert_eq!(model_for(&here, &c, "cloud").unwrap().id, "small");
        c.msgs[0].attachments.push(localai::Attachment { image: true, ..Default::default() });
        assert!(model_for(&here, &c, "small").unwrap_err().contains("see pictures"));
    }

    #[test]
    fn a_picture_gets_a_small_copy_that_fits() {
        let d = std::env::temp_dir().join(format!("discovery-phone-pic-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let f = d.join("a.png");
        image::RgbImage::from_fn(900, 700, |x, y| image::Rgb([(x * y % 251) as u8, (x % 256) as u8, (y * 7 % 256) as u8])).save(&f).unwrap();
        let s = small_picture(&f).unwrap();
        assert!(s.starts_with("data:image/jpg;base64,/9j/") && s.len() < 11_000, "{}", s.len());
        fs::write(d.join("a.txt"), "x").unwrap();
        assert!(small_picture(&d.join("a.txt")).is_none());
        assert_eq!((base64(b"a"), base64(b"ab"), base64(b"abc")), ("YQ==".into(), "YWI=".into(), "YWJj".into()));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_voice_message_reads_as_plain_words() {
        assert_eq!(spoken("[0:00] Hello there.\n[1:02] How are you?"), "Hello there. How are you?");
        assert_eq!(spoken("[note] kept"), "[note] kept");
    }
}
