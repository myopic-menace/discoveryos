//! What games need from the rest of the computer (5.187).
//!
//! - COSMIC counts the keyboard and the mouse as somebody being there, and a
//!   controller as nobody: after a quarter of an hour of playing with one the
//!   screen went dark and locked, and a while later the computer slept.
//!   `controllers` runs while a controller is connected, and while it is
//!   being used asks COSMIC to leave the screen on, the way a video does.
//! - An AI model stays in the graphics card's memory for some minutes after
//!   its last answer. A game started right then got what was left.
//!   `make_room` runs while a model is in memory and takes it out once a game
//!   is running and the model has nothing to do.
//! - Local AI's night work waits until the game is over (`running`).

use crate::util;
use std::collections::BTreeMap;
use std::ffi::CString;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

// ------------------------------------------------------------ is a game running?

/// A note each launcher leaves with the games it starts.
const NOTES: [&str; 3] = ["SteamGameId=", "HEROIC_APP_NAME=", "LUTRIS_GAME_UUID="];

/// Is a game running that Steam, Heroic or Lutris started?
pub fn running() -> bool {
    running_in(Path::new("/proc"))
}

fn running_in(proc: &Path) -> bool {
    let Ok(rd) = fs::read_dir(proc) else { return false };
    rd.flatten().any(|e| {
        if !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        // Steam starts every game, its own and Windows ones, through its
        // "reaper", which lives as long as the game does.
        let words = fs::read(e.path().join("cmdline")).unwrap_or_default();
        if words.split(|b| *b == 0).any(|w| w == b"SteamLaunch") {
            return true;
        }
        // Other people's programs can't be read, and are not meant.
        let notes = fs::read(e.path().join("environ")).unwrap_or_default();
        notes.split(|b| *b == 0).any(|n| NOTES.iter().any(|s| n.len() > s.len() && n.starts_with(s.as_bytes()) && &n[s.len()..] != b"0"))
    })
}

// ------------------------------------------------------ the graphics card's memory

/// A model that did nothing for this long while a game runs makes room.
const QUIET: Duration = Duration::from_secs(30);

/// Started with each question to a model on this computer
/// (discovery-ai-room.service); ends when no model is in memory any more.
pub fn make_room() {
    use crate::localai_jam as jam;
    let base = crate::localai::OLLAMA;
    let mut last = None;
    let mut since = Instant::now();
    let mut looks = 0u32;
    let began = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(5));
        looks += 1;
        let game = running();
        // Asking the engine is the dearer look: only with a game, or now and then.
        if !game && !looks.is_multiple_of(6) {
            continue;
        }
        let here = jam::all_in_memory(base);
        if here.is_empty() {
            // A big one is still on its way in for the first minutes.
            if began.elapsed() > Duration::from_secs(180) {
                return;
            }
            continue;
        }
        let worked = jam::worked_so_far();
        if !game || still_at_it(last, worked) {
            (last, since) = (worked, Instant::now());
            continue;
        }
        if since.elapsed() >= QUIET {
            println!("a game is running: {} leaves the graphics card's memory", here.join(", "));
            for m in &here {
                jam::take_out(base, m);
            }
            (last, since) = (None, Instant::now());
        }
    }
}

/// Did it work since the last look? One tick is the program looking after itself.
fn still_at_it(before: Option<u64>, now: Option<u64>) -> bool {
    !matches!((before, now), (Some(a), Some(b)) if b >= a && b - a <= 1)
}

/// Have `make_room` watch over the model that is about to answer.
pub fn watch_the_room() {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if cfg!(test) {
        return;
    }
    let mut last = util::held(&LAST);
    if last.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return;
    }
    *last = Some(Instant::now());
    std::thread::spawn(|| util::run(&["systemctl", "--user", "start", "--no-block", "discovery-ai-room.service"]));
}

// ------------------------------------------------------------------ controllers

/// How long one press counts as somebody being there. COSMIC's own time
/// until the screen goes dark begins after that.
const HOLD: Duration = Duration::from_secs(60);
/// After a press nothing is read for this long: a game makes hundreds of
/// events a second, and one is enough.
const REST: Duration = Duration::from_secs(30);

const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const HATS: std::ops::RangeInclusive<u16> = 0x10..=0x17;

/// What a controller's sticks and triggers were at when they last moved.
#[derive(Default)]
struct Axes(BTreeMap<u16, (i32, i32)>);

impl Axes {
    /// Does this event come from a hand? Sticks that are worn or lie at a
    /// slant tremble all the time; that alone must not keep the screen on.
    fn by_hand(&mut self, kind: u16, code: u16, value: i32) -> bool {
        match kind {
            EV_KEY => value == 1,
            EV_ABS if HATS.contains(&code) => value != 0,
            EV_ABS => {
                let Some((range, at)) = self.0.get_mut(&code) else { return false };
                let far = (i64::from(value) - i64::from(*at)).abs() > i64::from(*range) / 4;
                if far {
                    *at = value;
                }
                far
            }
            _ => false,
        }
    }
}

struct Pad {
    file: fs::File,
    axes: Axes,
}

/// _IOR('E', 0x40 + axis, struct input_absinfo): where it is, its least, its most.
fn axis(fd: i32, code: u16) -> Option<(i32, i32)> {
    let mut a = [0i32; 6];
    let request = (2u64 << 30) | ((std::mem::size_of_val(&a) as u64) << 16) | (0x45 << 8) | (0x40 + u64::from(code));
    // SAFETY: the kernel writes one input_absinfo (six numbers), which fits `a`.
    let got = unsafe { libc::ioctl(fd, request as _, a.as_mut_ptr()) };
    let range = a[2].checked_sub(a[1])?;
    (got >= 0 && range > 0).then_some((range, a[0]))
}

impl Pad {
    fn open(path: &Path) -> Option<Pad> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path).ok()?;
        let axes = Axes((0..0x40).filter(|c| !HATS.contains(c)).filter_map(|c| Some((c, axis(file.as_raw_fd(), c)?))).collect());
        Some(Pad { file, axes })
    }

    /// Read what came. None: it was unplugged.
    fn used(&mut self) -> Option<bool> {
        const ONE: usize = std::mem::size_of::<libc::input_event>();
        let mut hand = false;
        let mut buf = [0u8; ONE * 64];
        loop {
            match self.file.read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => {
                    for e in buf[..n].chunks_exact(ONE) {
                        // The time comes first; kind, code and value end it.
                        let e = &e[ONE - 8..];
                        let (kind, code) = (u16::from_ne_bytes([e[0], e[1]]), u16::from_ne_bytes([e[2], e[3]]));
                        hand |= self.axes.by_hand(kind, code, i32::from_ne_bytes([e[4], e[5], e[6], e[7]]));
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Some(hand),
                Err(_) => return None,
            }
        }
    }
}

/// The controllers that are connected, by udev's own notes about each device.
fn connected(sys: &Path, notes: &Path) -> Vec<String> {
    let Ok(rd) = fs::read_dir(sys) else { return Vec::new() };
    rd.flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let number = util::read_opt(&e.path().join("dev")).filter(|_| name.starts_with("event"))?;
            let said = util::read_opt(&notes.join(format!("c{}", number.trim())))?;
            said.lines().any(|l| l == "E:ID_INPUT_JOYSTICK=1").then_some(name)
        })
        .collect()
}

/// Runs while a controller is connected (72-discovery-controllers.rules).
pub fn controllers() {
    let (sys, notes, dev) = (Path::new("/sys/class/input"), Path::new("/run/udev/data"), Path::new("/dev/input"));
    let Some(news) = told_of(dev) else { return };
    let mut pads: BTreeMap<String, Pad> = BTreeMap::new();
    let mut awake: Option<(Awake, Instant)> = None;
    let mut alone: Option<Instant> = None;
    loop {
        let now = connected(sys, notes);
        pads.retain(|n, _| now.contains(n));
        for n in now {
            if !pads.contains_key(&n) {
                // One that may not be opened yet says so again when it may.
                if let Some(p) = Pad::open(&dev.join(&n)) {
                    pads.insert(n, p);
                }
            }
        }
        // Gone for good? One that only lost its connection comes back soon.
        if pads.is_empty() && alone.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(20) {
            return;
        }
        if !pads.is_empty() {
            alone = None;
        }
        // Until something is plugged in or out.
        loop {
            let left = awake.as_ref().map(|(_, until)| until.saturating_duration_since(Instant::now()));
            if left.is_some_and(|l| l.is_zero()) {
                awake = None;
                continue;
            }
            let wait = if pads.is_empty() { Some(Duration::from_secs(5)) } else { left };
            let ready = wait_for(news.as_raw_fd(), pads.values().map(|p| p.file.as_raw_fd()).collect(), wait);
            if ready.first() == Some(&true) {
                break;
            }
            if pads.is_empty() {
                break;
            }
            let (mut hand, mut lost) = (false, false);
            for (p, _) in pads.values_mut().zip(&ready[1..]).filter(|(_, r)| **r) {
                match p.used() {
                    Some(h) => hand |= h,
                    None => lost = true,
                }
            }
            if lost {
                break;
            }
            if hand {
                let until = Instant::now() + HOLD;
                awake = match awake.take() {
                    Some((a, _)) => Some((a, until)),
                    None => Awake::new("Controller", "A controller is being used").map(|a| (a, until)),
                };
                if wait_for(news.as_raw_fd(), Vec::new(), Some(REST))[0] {
                    break;
                }
            } else if ready[1..].contains(&true) {
                // Only trembling: no need to follow every bit of it.
                std::thread::sleep(Duration::from_millis(250));
            }
        }
        // udev takes a moment to write its notes and let the person in.
        std::thread::sleep(Duration::from_millis(700));
        let mut old = [0u8; 4096];
        // SAFETY: reads at most the size of `old` into it; never waits (IN_NONBLOCK).
        while unsafe { libc::read(news.as_raw_fd(), old.as_mut_ptr().cast(), old.len()) } > 0 {}
    }
}

/// The kernel tells of devices that come, go or may be opened now.
fn told_of(dir: &Path) -> Option<OwnedFd> {
    use std::os::unix::ffi::OsStrExt;
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: a fresh descriptor, owned from here on; the path is a C string.
    unsafe {
        let fd = libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK);
        let fd = (fd >= 0).then(|| OwnedFd::from_raw_fd(fd))?;
        (libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), libc::IN_CREATE | libc::IN_DELETE | libc::IN_ATTRIB) >= 0).then_some(fd)
    }
}

/// Which of these have something to read: `first`, then the others.
fn wait_for(first: i32, others: Vec<i32>, at_most: Option<Duration>) -> Vec<bool> {
    let mut p: Vec<libc::pollfd> = std::iter::once(first).chain(others).map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 }).collect();
    let ms = at_most.map_or(-1, |d| d.as_millis().saturating_add(1).min(i32::MAX as u128) as i32);
    // SAFETY: `p` holds as many entries as said.
    if unsafe { libc::poll(p.as_mut_ptr(), p.len() as libc::nfds_t, ms) } < 0 {
        std::thread::sleep(Duration::from_millis(250));
        return vec![false; p.len()];
    }
    p.iter().map(|p| p.revents != 0).collect()
}

// --------------------------------------------------------- "leave the screen on"

/// While this lives COSMIC leaves the screen on: the standard request video
/// players make (org.freedesktop.ScreenSaver). It holds for as long as the
/// one who asked stays on the line, so no command line tool can make it, and
/// systemd-inhibit only stops the sleep, not the dark screen and the lock.
pub struct Awake {
    _line: UnixStream,
}

impl Awake {
    pub fn new(who: &str, why: &str) -> Option<Awake> {
        let asked = Self::ask(&session_bus()?, who, why);
        match asked {
            Ok(line) => Some(Awake { _line: line }),
            Err(e) => {
                eprintln!("the screen can't be kept on: {e}");
                None
            }
        }
    }

    fn ask(bus: &Path, who: &str, why: &str) -> std::io::Result<UnixStream> {
        let mut s = UnixStream::connect(bus)?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        s.set_write_timeout(Some(Duration::from_secs(10)))?;
        // SAFETY: only asks for this account's number.
        let me: String = unsafe { libc::getuid() }.to_string().bytes().map(|b| format!("{b:02x}")).collect();
        s.write_all(format!("\0AUTH EXTERNAL {me}\r\n").as_bytes())?;
        let mut said = Vec::new();
        while !said.ends_with(b"\r\n") && said.len() < 512 {
            let mut b = [0u8];
            s.read_exact(&mut b)?;
            said.push(b[0]);
        }
        let no = |w: &str| std::io::Error::other(w.to_string());
        if !said.starts_with(b"OK ") {
            return Err(no("the session bus refused"));
        }
        s.write_all(b"BEGIN\r\n")?;
        s.write_all(&call(1, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "Hello", &[]))?;
        s.write_all(&call(2, "org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver", "Inhibit", &[who, why]))?;
        // Until the answer to the second one.
        loop {
            let mut head = [0u8; 16];
            s.read_exact(&mut head)?;
            let n = |i: usize| if head[0] == b'l' { u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]) } else { u32::from_be_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]) } as usize;
            let (body, fields) = (n(4), n(12));
            let rest = fields.next_multiple_of(8) + body;
            if rest > 1 << 20 {
                return Err(no("an answer that makes no sense"));
            }
            let mut more = vec![0u8; rest];
            s.read_exact(&mut more)?;
            let to_second = answers(&more[..fields], head[0] == b'l') == Some(2);
            match head[1] {
                2 if to_second => return Ok(s),
                3 => return Err(no("COSMIC doesn't answer")),
                _ => {}
            }
        }
    }
}

/// Which call an answer is for: field 5 of the header, a number.
fn answers(fields: &[u8], little: bool) -> Option<u32> {
    // Each field starts at a multiple of 8: its kind, then what it is ("u").
    fields.chunks(8).find(|c| c.len() == 8 && c[..4] == [5, 1, b'u', 0]).map(|c| {
        let v = [c[4], c[5], c[6], c[7]];
        if little { u32::from_le_bytes(v) } else { u32::from_be_bytes(v) }
    })
}

fn session_bus() -> Option<PathBuf> {
    let said = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    let named = said.split(';').find_map(|a| a.strip_prefix("unix:path=")).map(|p| PathBuf::from(p.split(',').next().unwrap_or(p)));
    named.or_else(|| Some(util::runtime_dir().join("bus"))).filter(|p| p.exists())
}

/// One D-Bus call whose arguments are all words.
fn call(serial: u32, to: &str, path: &str, interface: &str, member: &str, args: &[&str]) -> Vec<u8> {
    fn pad(b: &mut Vec<u8>, to: usize) {
        b.resize(b.len().next_multiple_of(to), 0);
    }
    fn words(b: &mut Vec<u8>, w: &str) {
        pad(b, 4);
        b.extend((w.len() as u32).to_le_bytes());
        b.extend(w.as_bytes());
        b.push(0);
    }
    let mut body = Vec::new();
    args.iter().for_each(|a| words(&mut body, a));
    let mut fields = Vec::new();
    for (code, kind, w) in [(1u8, b'o', path), (2, b's', interface), (3, b's', member), (6, b's', to)] {
        pad(&mut fields, 8);
        fields.extend([code, 1, kind, 0]);
        words(&mut fields, w);
    }
    if !args.is_empty() {
        pad(&mut fields, 8);
        fields.extend([8, 1, b'g', 0, args.len() as u8]);
        fields.extend("s".repeat(args.len()).as_bytes());
        fields.push(0);
    }
    let mut m = vec![b'l', 1, 0, 1];
    m.extend((body.len() as u32).to_le_bytes());
    m.extend(serial.to_le_bytes());
    m.extend((fields.len() as u32).to_le_bytes());
    m.extend(fields);
    pad(&mut m, 8);
    m.extend(body);
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("discovery-games-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn games_are_told_from_other_programs() {
        let d = tmp("run");
        let put = |pid: &str, cmd: &str, env: &str| {
            fs::create_dir_all(d.join(pid)).unwrap();
            fs::write(d.join(pid).join("cmdline"), cmd.replace(' ', "\0")).unwrap();
            fs::write(d.join(pid).join("environ"), env.replace(' ', "\0")).unwrap();
        };
        put("10", "/home/al/.local/share/Steam/ubuntu12_32/steam -srt-logger-opened", "HOME=/home/al SteamGameId=0 LUTRIS_GAME_UUID=");
        put("11", "grep -r SteamLaunchers", "HOME=/home/al");
        assert!(!running_in(&d), "Steam itself is no game");
        put("12", "/home/al/.local/share/Steam/ubuntu12_32/reaper SteamLaunch AppId=1145360 -- hades", "HOME=/home/al");
        assert!(running_in(&d));
        fs::remove_dir_all(d.join("12")).unwrap();
        put("13", "wineserver", "HOME=/home/al HEROIC_APP_NAME=Quail");
        assert!(running_in(&d));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_hand_is_told_from_a_trembling_stick() {
        let mut a = Axes([(0u16, (65_535, 0)), (2, (255, 0))].into());
        for v in [300, -900, 2_000, -2_000, 0] {
            assert!(!a.by_hand(EV_ABS, 0, v));
        }
        assert!(a.by_hand(EV_ABS, 0, 30_000) && !a.by_hand(EV_ABS, 0, 30_200), "pushed, then held");
        assert!(a.by_hand(EV_ABS, 0, 100), "let go");
        assert!(!a.by_hand(EV_ABS, 2, 40) && a.by_hand(EV_ABS, 2, 255));
        assert!(a.by_hand(EV_KEY, 0x130, 1) && !a.by_hand(EV_KEY, 0x130, 0));
        assert!(a.by_hand(EV_ABS, 0x10, -1) && !a.by_hand(EV_ABS, 0x10, 0));
        // An axis that says nothing about itself, and the end of each report.
        assert!(!a.by_hand(EV_ABS, 5, 9_999) && !a.by_hand(0, 0, 0));
    }

    #[test]
    fn controllers_are_found_by_udevs_notes() {
        let d = tmp("pads");
        for (n, number, note) in [("event3", "13:67", "E:ID_INPUT_MOUSE=1"), ("event7", "13:71", "E:ID_INPUT=1\nE:ID_INPUT_JOYSTICK=1\nG:uaccess"), ("js0", "13:0", "E:ID_INPUT_JOYSTICK=1")] {
            fs::create_dir_all(d.join("sys").join(n)).unwrap();
            fs::create_dir_all(d.join("notes")).unwrap();
            fs::write(d.join("sys").join(n).join("dev"), format!("{number}\n")).unwrap();
            fs::write(d.join("notes").join(format!("c{number}")), format!("{note}\n")).unwrap();
        }
        assert_eq!(connected(&d.join("sys"), &d.join("notes")), ["event7"]);
        let _ = fs::remove_dir_all(&d);
    }

    /// Asked for real, where there is a D-Bus to ask (python3-dbus or not):
    /// the bus itself checks that the call is well formed.
    #[test]
    fn the_screen_is_asked_for_in_words_the_bus_understands() {
        let d = tmp("bus");
        let conf = d.join("bus.conf");
        let sock = d.join("s");
        fs::write(&conf, format!("<busconfig><type>session</type><listen>unix:path={}</listen><auth>EXTERNAL</auth><policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/><allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>", sock.display())).unwrap();
        let Ok(mut bus) = std::process::Command::new("dbus-daemon").arg("--nofork").arg(format!("--config-file={}", conf.display())).spawn() else {
            eprintln!("no dbus-daemon here: not tried");
            return;
        };
        for _ in 0..100 {
            if sock.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let said = Awake::ask(&sock, "Controller", "A controller is being used").map(|_| ());
        let _ = bus.kill();
        let _ = bus.wait();
        let _ = fs::remove_dir_all(&d);
        // Understood, and nobody there by that name.
        assert_eq!(said.unwrap_err().to_string(), "COSMIC doesn't answer");
    }
}
