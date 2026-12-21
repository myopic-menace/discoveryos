//! Colour and motion in the terminal, in the desktop's Duskfall look, and
//! the password prompt that shows a dot for each letter (build 5.75).
//!
//! The rules everything here follows:
//!   - Words come first. Every animation ends as the same plain line a log
//!     or a pipe gets, and nothing here ever prints or hides an error.
//!   - Only on a real terminal. Output that goes to a file, a pipe or Ground
//!     Control is plain text with no escape codes at all.
//!   - NO_COLOR, DISCOVERY_PLAIN and TERM=dumb switch all of it off;
//!     `discovery animations off` keeps the colours and stops the motion.
//!   - Short: the longest flourish after a command is under half a second.

use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type Rgb = (u8, u8, u8);

/// The desktop's colours, Duskfall's since 5.120 (names kept from the
/// night-sky look): accents 1 to 3, and rose; status mint for good and done;
/// muted text; the track a bar runs in; the rare notice colour (kept for the
/// flourishes; Duskfall itself has none).
pub const SKY: Rgb = (186, 248, 240);
pub const BLUE: Rgb = (180, 192, 255);
pub const VIOLET: Rgb = (228, 192, 244);
pub const PINK: Rgb = (255, 176, 200);
pub const MINT: Rgb = (159, 255, 230);
pub const SOFT: Rgb = (174, 182, 204);
pub const TRACK: Rgb = (42, 46, 57);
pub const GOLD: Rgb = (233, 210, 156);

pub const OFF: &str = "\x1b[0m";

/// Where `discovery animations off` is kept: one word, for every account.
pub const SETTING_FILE: &str = "/etc/discovery/animations";

pub fn is_tty(fd: i32) -> bool {
    unsafe { libc::isatty(fd) == 1 }
}

/// No colours and no motion were asked for (https://no-color.org, our own
/// DISCOVERY_PLAIN, or a terminal that understands neither).
pub fn plain_env() -> bool {
    std::env::var_os("NO_COLOR").map(|v| !v.is_empty()).unwrap_or(false)
        || std::env::var_os("DISCOVERY_PLAIN").is_some()
        || std::env::var("TERM").map(|t| t == "dumb").unwrap_or(false)
}

/// Colour is fine on this output (1 = stdout, 2 = stderr).
pub fn colour(fd: i32) -> bool {
    is_tty(fd) && !plain_env()
}

/// The text console (Ctrl+Alt+F3) has sixteen colours and few symbols.
pub fn basic() -> bool {
    std::env::var("TERM").map(|t| t == "linux" || t.starts_with("vt")).unwrap_or(false)
}

/// Whether things may move. Off with `discovery animations off`, with
/// DISCOVERY_ANIMATIONS=off, and wherever colour is off.
pub fn motion_allowed() -> bool {
    if plain_env() {
        return false;
    }
    match std::env::var("DISCOVERY_ANIMATIONS").ok().as_deref() {
        Some("off") | Some("0") | Some("no") => return false,
        Some("on") => return true,
        _ => {}
    }
    !setting_is_off(std::fs::read_to_string(SETTING_FILE).ok().as_deref())
}

pub fn setting_is_off(file: Option<&str>) -> bool {
    file.map(|s| s.trim() == "off").unwrap_or(false)
}

pub fn motion(fd: i32) -> bool {
    is_tty(fd) && motion_allowed()
}

/// The escape code for a text colour ("" is never returned: callers decide
/// first whether colour is on).
pub fn fg(c: Rgb) -> String {
    if basic() {
        // Nearest of the console's own colours.
        let code = match c {
            MINT => 32,
            PINK | VIOLET => 35,
            GOLD => 33,
            SOFT | TRACK => 90,
            _ => 36,
        };
        format!("\x1b[{code}m")
    } else {
        format!("\x1b[38;2;{};{};{}m", c.0, c.1, c.2)
    }
}

fn bg(c: Rgb) -> String {
    format!("\x1b[48;2;{};{};{}m", c.0, c.1, c.2)
}

pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    (m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
}

/// The palette gradient, first colour to third, for t from 0 to 1.
pub fn gradient(t: f64) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    // Mint into periwinkle into lilac.
    if t < 0.5 {
        mix(SKY, BLUE, t * 2.0)
    } else {
        mix(BLUE, VIOLET, (t - 0.5) * 2.0)
    }
}

/// How wide and tall the terminal behind `fd` is.
pub fn size(fd: i32) -> (usize, usize) {
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col >= 20 && ws.ws_row >= 5 {
        (ws.ws_col as usize, ws.ws_row as usize)
    } else {
        (80, 24)
    }
}

// ------------------------------------------------------------------ leaving the terminal as it was

static HIDDEN_CURSOR: AtomicBool = AtomicBool::new(false);
static ALT_SCREEN: AtomicBool = AtomicBool::new(false);
static GUARD_SET: AtomicBool = AtomicBool::new(false);
static SAVED_FD: AtomicI32 = AtomicI32::new(-1);
static SAVED_TERMIOS: Mutex<Option<libc::termios>> = Mutex::new(None);

/// Ctrl+C in the middle of a drawing used to leave the cursor hidden (and
/// would leave typing invisible after a password prompt). The terminal is
/// put back first, then the program stops exactly as it would have.
extern "C" fn on_signal(sig: libc::c_int) {
    put_terminal_back();
    unsafe {
        libc::signal(sig, libc::SIG_DFL);
        libc::raise(sig);
    }
}

fn put_terminal_back() {
    // Only calls that are safe inside a signal handler: write and tcsetattr.
    let mut msg: &[u8] = b"";
    if ALT_SCREEN.swap(false, Ordering::SeqCst) {
        msg = b"\x1b[0m\x1b[?25h\x1b[?1049l";
    } else if HIDDEN_CURSOR.load(Ordering::SeqCst) {
        msg = b"\x1b[0m\x1b[?25h\n";
    }
    HIDDEN_CURSOR.store(false, Ordering::SeqCst);
    if !msg.is_empty() {
        if let Some(fd) = [2, 1].into_iter().find(|fd| unsafe { libc::isatty(*fd) } == 1) {
            unsafe { libc::write(fd, msg.as_ptr() as *const libc::c_void, msg.len()) };
        } else {
            // Output goes to a log (an upgrade): the screen itself is /dev/tty.
            let fd = unsafe { libc::open(c"/dev/tty".as_ptr(), libc::O_WRONLY | libc::O_NOCTTY) };
            if fd >= 0 {
                unsafe {
                    libc::write(fd, msg.as_ptr() as *const libc::c_void, msg.len());
                    libc::close(fd);
                }
            }
        }
    }
    let fd = SAVED_FD.swap(-1, Ordering::SeqCst);
    if fd >= 0 {
        if let Ok(g) = SAVED_TERMIOS.try_lock() {
            if let Some(t) = g.as_ref() {
                unsafe { libc::tcsetattr(fd, libc::TCSANOW, t) };
            }
        }
    }
}

/// Call before hiding the cursor or changing how keys are read.
pub fn guard_terminal() {
    if GUARD_SET.swap(true, Ordering::SeqCst) {
        return;
    }
    for sig in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        unsafe {
            // A signal someone chose to ignore (nohup) stays ignored.
            let old = libc::signal(sig, on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t);
            if old == libc::SIG_IGN {
                libc::signal(sig, libc::SIG_IGN);
            }
        }
    }
}

pub fn cursor_hidden(hidden: bool) {
    if hidden {
        guard_terminal();
    }
    HIDDEN_CURSOR.store(hidden, Ordering::SeqCst);
}

// ------------------------------------------------------------------ small flourishes

/// Print a line of good news. On a terminal a glint of light runs across it
/// once (a quarter of a second); what stays on screen, and what a log or a
/// pipe gets, is the plain line.
pub fn shine(text: &str) {
    let body = text.trim_start_matches('\n');
    let lead = &text[..text.len() - body.len()];
    let chars: Vec<char> = body.chars().collect();
    let (cols, _) = size(1);
    if !motion(1) || basic() || chars.is_empty() || body.contains('\n') || chars.len() + 1 >= cols {
        println!("{text}");
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "{lead}");
    let frames = 11usize;
    let reach = 4.0;
    for f in 0..frames {
        let at = -reach + (chars.len() as f64 + 2.0 * reach) * f as f64 / (frames - 1) as f64;
        let mut line = String::from("\r");
        let mut lit = false;
        for (i, ch) in chars.iter().enumerate() {
            let d = (i as f64 - at).abs();
            if d < reach && *ch != ' ' {
                let c = mix(gradient(i as f64 / chars.len() as f64), (255, 255, 255), 1.0 - d / reach);
                line.push_str(&format!("\x1b[1m{}{ch}", fg(c)));
                lit = true;
            } else {
                if lit {
                    line.push_str(OFF);
                    lit = false;
                }
                line.push(*ch);
            }
        }
        line.push_str(OFF);
        let _ = out.write_all(line.as_bytes());
        let _ = out.flush();
        std::thread::sleep(Duration::from_millis(18));
    }
    let _ = writeln!(out, "\r\x1b[2K{body}");
}

/// A shooting star crosses the line the cursor is on and is gone again:
/// nothing is left on screen. For the end of a long piece of work.
pub fn shooting_star(out: &mut dyn Write, cols: usize) {
    if cols < 30 || basic() {
        return;
    }
    let span = cols.min(72) - 4;
    let tail = 12usize;
    let frames = 16usize;
    for f in 0..=frames {
        // Starts fast and eases out, as they do.
        let t = f as f64 / frames as f64;
        let head = ((1.0 - (1.0 - t).powi(2)) * (span + tail) as f64) as usize;
        let mut line = String::from("\r\x1b[2K  ");
        for x in 0..span {
            if x > head || head - x > tail {
                line.push(' ');
                continue;
            }
            let back = head - x;
            if back == 0 {
                line.push_str(&format!("\x1b[1m{}✦{OFF}", fg((255, 255, 255))));
            } else {
                let fade = 1.0 - back as f64 / tail as f64;
                let c = mix((20, 24, 38), gradient(back as f64 / tail as f64), fade);
                line.push_str(&format!("{}{}", fg(c), if back < 4 { '━' } else if back < 8 { '─' } else { '·' }));
            }
        }
        line.push_str(OFF);
        let _ = out.write_all(line.as_bytes());
        let _ = out.flush();
        std::thread::sleep(Duration::from_millis(17));
    }
    let _ = out.write_all(b"\r\x1b[2K");
    let _ = out.flush();
}

/// "Thinking…" while an answer is on its way: a turning moon and a soft
/// light moving through the words, on stderr. Gone without a trace when the
/// answer (or an error) arrives.
pub struct Spinner {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Spinner {
    /// Without a terminal on stderr, or with animations off, the first of
    /// `words` is printed once as a plain line, as before.
    pub fn start(words: &'static [&'static str]) -> Spinner {
        let stop = Arc::new(AtomicBool::new(false));
        if !motion(2) || basic() {
            if is_tty(2) {
                let (dim, off) = if colour(2) { ("\x1b[2m", OFF) } else { ("", "") };
                eprintln!("{dim}{}\u{2026}{off}", words[0]);
            }
            return Spinner { stop, thread: None };
        }
        cursor_hidden(true);
        let flag = stop.clone();
        let thread = std::thread::spawn(move || {
            let began = Instant::now();
            let mut err = std::io::stderr();
            let _ = err.write_all(b"\x1b[?25l");
            while !flag.load(Ordering::SeqCst) {
                let ms = began.elapsed().as_millis() as usize;
                let word = words[(ms / 3200) % words.len()];
                let moon = ["◐", "◓", "◑", "◒"][(ms / 160) % 4];
                let chars: Vec<char> = word.chars().chain("\u{2026}".chars()).collect();
                let at = (ms as f64 / 70.0) % (chars.len() as f64 + 10.0) - 4.0;
                let mut line = format!("\r\x1b[2K{}{moon}{OFF} ", fg(SKY));
                for (i, ch) in chars.iter().enumerate() {
                    let d = (i as f64 - at).abs();
                    let c = if d < 4.0 { mix(SOFT, (255, 255, 255), 1.0 - d / 4.0) } else { SOFT };
                    line.push_str(&format!("{}{ch}", fg(c)));
                }
                line.push_str(OFF);
                let _ = err.write_all(line.as_bytes());
                let _ = err.flush();
                std::thread::sleep(Duration::from_millis(60));
            }
            let _ = err.write_all(b"\r\x1b[2K\x1b[?25h");
            let _ = err.flush();
            cursor_hidden(false);
        });
        Spinner { stop, thread: Some(thread) }
    }

    pub fn stop(mut self) {
        self.end();
    }

    fn end(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Spinner {
    fn drop(&mut self) {
        self.end();
    }
}

// ------------------------------------------------------------------ a few lines that redraw in place

/// A block of lines at the bottom of what has been printed, drawn again and
/// again in place. Nothing is assumed about where on the screen it is: the
/// cursor only ever moves up by the lines this drew itself.
#[derive(Default)]
pub struct Region {
    drawn: usize,
}

impl Region {
    /// Draw `lines` over what was drawn last time. Each must fit the width
    /// of the terminal (a wrapped line would throw the count off).
    pub fn draw(&mut self, out: &mut dyn Write, lines: &[String]) {
        let mut s = String::new();
        if self.drawn > 1 {
            s.push_str(&format!("\x1b[{}A", self.drawn - 1));
        }
        s.push('\r');
        if lines.len() < self.drawn {
            s.push_str("\x1b[J");
        }
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                s.push('\n');
            }
            s.push_str("\r\x1b[2K");
            s.push_str(l);
        }
        let _ = out.write_all(s.as_bytes());
        let _ = out.flush();
        self.drawn = lines.len();
    }

    /// Take it off the screen; the cursor is left where its first line began.
    pub fn clear(&mut self, out: &mut dyn Write) {
        let mut s = String::new();
        if self.drawn > 1 {
            s.push_str(&format!("\x1b[{}A", self.drawn - 1));
        }
        s.push_str("\r\x1b[J");
        let _ = out.write_all(s.as_bytes());
        let _ = out.flush();
        self.drawn = 0;
    }
}

/// The strip of sky under a progress bar: a small ship crossing from one
/// world to another as the work goes on, with stars drifting past it. Three
/// lines; `from` and `to` are written under the two worlds (may be empty).
pub struct Voyage {
    pub from: String,
    pub to: String,
    /// (where along the strip at the start, line, columns a second, how bright)
    stars: Vec<(f64, usize, f64, u8)>,
}

pub const VOYAGE_LINES: usize = 3;

impl Voyage {
    pub fn new(from: &str, to: &str) -> Voyage {
        let mut rng = Rng::new();
        let stars = (0..34).map(|_| (rng.f(), rng.below(VOYAGE_LINES), 1.5 + rng.f().powi(2) * 9.0, rng.below(3) as u8)).collect();
        Voyage { from: from.to_string(), to: to.to_string(), stars }
    }

    /// The three lines `secs` into the work, with `done` (0 to 1) of it
    /// behind the ship, each exactly `width` characters wide before colour.
    /// `burst` (0 to 1) is the moment of arrival: the far world lights up.
    pub fn lines(&self, secs: f64, done: f64, width: usize, burst: f64) -> Vec<String> {
        let width = width.max(24);
        let mut cells: Vec<Vec<(char, Rgb)>> = vec![vec![(' ', (0, 0, 0)); width]; VOYAGE_LINES];
        // Stars slide to the left, the near ones faster: the ship is moving.
        for (start, row, speed, kind) in &self.stars {
            let x = (start * width as f64 - secs * speed).rem_euclid(width as f64) as usize;
            let twinkle = 0.6 + 0.4 * (secs * (1.0 + speed * 0.3) + start * 40.0).sin();
            let (ch, c) = match kind {
                0 => ('.', mix((30, 36, 58), (150, 165, 200), twinkle * (speed / 10.5).max(0.35))),
                1 => ('·', mix((30, 36, 58), (200, 215, 255), twinkle * (speed / 10.5).max(0.45))),
                _ => (if twinkle > 0.85 { '✦' } else { '·' }, mix((40, 44, 70), (255, 240, 215), twinkle)),
            };
            cells[*row][x] = (ch, c);
        }
        let (home, far) = (2usize, width - 3);
        let ship = home + 2 + ((far - home - 4) as f64 * done.clamp(0.0, 1.0)).round() as usize;
        // The way still to go, faintly dotted.
        for x in (ship + 2..far - 1).step_by(2) {
            cells[1][x] = ('·', (58, 70, 100));
        }
        // What is behind: a trail in the desktop's colours, brightest at the ship.
        let tail = (ship - home - 1).min(14);
        for back in 1..=tail {
            let fade = 1.0 - back as f64 / (tail + 1) as f64;
            let flick = if back <= 2 && ((secs * 14.0) as usize + back) % 2 == 0 { 0.25 } else { 0.0 };
            let c = mix((24, 28, 46), mix(gradient(back as f64 / 14.0), GOLD, if back <= 2 { 0.6 } else { 0.0 }), (fade + flick).min(1.0));
            cells[1][ship - back] = (if back <= 3 { '━' } else if back <= 8 { '─' } else { '·' }, c);
        }
        cells[1][home] = ('●', SKY);
        // The far world pulses gently, and shines when the ship comes in.
        let pulse = 0.65 + 0.35 * (secs * 2.2).sin();
        cells[1][far] = ('◉', mix(mix((90, 50, 80), PINK, pulse), (255, 255, 255), burst));
        if burst > 0.0 {
            let rays = [(-1i64, -1i64, '✦'), (1, -1, '·'), (-2, 0, '·'), (2, 0, '✧'), (-1, 1, '·'), (1, 1, '✦')];
            for (dx, dy, ch) in rays {
                let (x, y) = (far as i64 + dx * (1 + (burst * 2.0) as i64), 1 + dy);
                if x >= 0 && (x as usize) < width && (0..VOYAGE_LINES as i64).contains(&y) {
                    cells[y as usize][x as usize] = (ch, mix(GOLD, (255, 255, 255), burst));
                }
            }
        } else {
            cells[1][ship] = ('✦', (255, 255, 255));
        }
        // Names under the two worlds.
        for (i, ch) in self.from.chars().enumerate() {
            if home.saturating_sub(1) + i < width / 2 {
                cells[2][home.saturating_sub(1) + i] = (ch, SOFT);
            }
        }
        let n = self.to.chars().count();
        let begin = (far + 2).saturating_sub(n).min(width.saturating_sub(n));
        for (i, ch) in self.to.chars().enumerate() {
            if begin + i < width && begin + i > width / 2 {
                cells[2][begin + i] = (ch, mix(SOFT, PINK, 0.5 + burst * 0.5));
            }
        }
        cells
            .iter()
            .map(|row| {
                let mut line = String::from("  ");
                let mut last = (0, 0, 0);
                for (ch, c) in row {
                    if *ch != ' ' && *c != last {
                        line.push_str(&fg(*c));
                        last = *c;
                    }
                    line.push(*ch);
                }
                line.push_str(OFF);
                line
            })
            .collect()
    }
}

/// The few seconds after a new build is in: fireworks over seven lines, and
/// then they are gone again, leaving the screen as it was. A terminal only.
pub fn celebrate() -> bool {
    if !motion(1) || basic() {
        return false;
    }
    let (cols, rows) = size(1);
    if cols < 50 || rows < 14 {
        return false;
    }
    let (w, h) = (cols.min(78) - 4, 7usize);
    let mut rng = Rng::new();
    // (when it goes off, x, y, colour)
    let bursts: Vec<(f64, f64, f64, Rgb)> = (0..5).map(|i| (i as f64 * 0.17, w as f64 * (0.14 + 0.18 * i as f64 + rng.f() * 0.06), 1.6 + rng.f() * 2.2, [SKY, PINK, GOLD, VIOLET, MINT][i])).collect();
    // (burst, direction, speed)
    let sparks: Vec<(usize, f64, f64)> = (0..bursts.len()).flat_map(|b| (0..18).map(move |k| (b, k))).map(|(b, k)| (b, k as f64 / 18.0 * std::f64::consts::TAU + rng.f() * 0.3, 0.6 + rng.f() * 0.6)).collect();
    cursor_hidden(true);
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(b"\x1b[?25l");
    let mut region = Region::default();
    let began = Instant::now();
    loop {
        let t = began.elapsed().as_secs_f64();
        if t > 1.5 {
            break;
        }
        let mut cells = vec![vec![(' ', (0u8, 0u8, 0u8)); w]; h];
        for (b, dir, speed) in &sparks {
            let (at, bx, by, colour) = bursts[*b];
            let age = t - at;
            if !(0.0..0.8).contains(&age) {
                continue;
            }
            // Out from the middle, slowing, and sinking a little.
            let reach = (1.0 - (-age * 5.0).exp()) * speed;
            let (x, y) = (bx + dir.cos() * reach * 9.0, by + dir.sin() * reach * 2.6 + age * age * 2.0);
            if x >= 0.0 && y >= 0.0 && (x as usize) < w && (y as usize) < h {
                let fade = 1.0 - age / 0.8;
                cells[y as usize][x as usize] = (if fade > 0.7 { '✦' } else if fade > 0.4 { '*' } else { '·' }, mix((20, 24, 40), mix(colour, (255, 255, 255), (fade - 0.6).max(0.0) * 2.0), fade.sqrt()));
            }
        }
        let lines: Vec<String> = cells
            .iter()
            .map(|row| {
                let mut line = String::from("  ");
                for (ch, c) in row {
                    if *ch != ' ' {
                        line.push_str(&fg(*c));
                    }
                    line.push(*ch);
                }
                line + OFF
            })
            .collect();
        region.draw(&mut out, &lines);
        std::thread::sleep(Duration::from_millis(33));
    }
    region.clear(&mut out);
    let _ = out.write_all(b"\x1b[?25h");
    let _ = out.flush();
    cursor_hidden(false);
    true
}

// ------------------------------------------------------------------ passwords with dots

/// What a hidden prompt does with each key: keeps the letters to itself and
/// says how many dots to add or rub out.
#[derive(Default)]
pub struct Masked {
    bytes: Vec<u8>,
    /// In the middle of an arrow or function key (they send several bytes).
    escape: u8,
    pub done: bool,
}

#[derive(Debug, PartialEq)]
pub enum Dots {
    Add,
    Remove(usize),
    Nothing,
}

impl Masked {
    pub fn letters(&self) -> usize {
        self.bytes.iter().filter(|b| (**b & 0xC0) != 0x80).count()
    }

    pub fn key(&mut self, b: u8) -> Dots {
        // Arrow keys, Home, F-keys: "ESC [ … letter" or "ESC O letter". They
        // are not part of a password and must not leave stray letters in it.
        match self.escape {
            1 => {
                self.escape = if b == b'[' || b == b'O' { 2 } else { 0 };
                return Dots::Nothing;
            }
            2 => {
                if (0x40..=0x7e).contains(&b) {
                    self.escape = 0;
                }
                return Dots::Nothing;
            }
            _ => {}
        }
        match b {
            b'\n' | b'\r' => {
                self.done = true;
                Dots::Nothing
            }
            // Ctrl+D ends it too, as it does for an ordinary line.
            0x04 => {
                self.done = true;
                Dots::Nothing
            }
            0x1b => {
                self.escape = 1;
                Dots::Nothing
            }
            // Backspace: one whole letter, however many bytes it took.
            0x7f | 0x08 => {
                if self.bytes.is_empty() {
                    return Dots::Nothing;
                }
                while let Some(last) = self.bytes.pop() {
                    if (last & 0xC0) != 0x80 {
                        break;
                    }
                }
                Dots::Remove(1)
            }
            // Ctrl+U: start again.
            0x15 => {
                let n = self.letters();
                self.bytes.clear();
                if n == 0 {
                    Dots::Nothing
                } else {
                    Dots::Remove(n)
                }
            }
            b if b < 0x20 && b != b'\t' => Dots::Nothing,
            b => {
                self.bytes.push(b);
                // One dot per letter: the later bytes of "é" add none.
                if (b & 0xC0) != 0x80 {
                    Dots::Add
                } else {
                    Dots::Nothing
                }
            }
        }
    }

    pub fn text(self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// Ask for a password or key: nothing typed is shown, but each letter adds a
/// dot, so it is plain that the keys are arriving. Backspace takes one away.
/// Returned exactly as typed, without the Enter. Without a keyboard on
/// stdin (a script feeding it) the line is simply read.
pub fn read_masked(prompt: &str) -> String {
    use std::io::Read;
    eprint!("{prompt}");
    let _ = std::io::stderr().flush();
    let mut old: libc::termios = unsafe { std::mem::zeroed() };
    if !is_tty(0) || unsafe { libc::tcgetattr(0, &mut old) } != 0 {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        return line.trim_end_matches(['\n', '\r']).to_string();
    }
    guard_terminal();
    *SAVED_TERMIOS.lock().unwrap() = Some(old);
    SAVED_FD.store(0, Ordering::SeqCst);
    let mut quiet = old;
    // Key by key, unseen; Ctrl+C still stops the program.
    quiet.c_lflag &= !(libc::ECHO | libc::ICANON);
    quiet.c_cc[libc::VMIN] = 1;
    quiet.c_cc[libc::VTIME] = 0;
    unsafe { libc::tcsetattr(0, libc::TCSANOW, &quiet) };
    // Dots go where the prompt went. If nobody can see stderr, none are drawn.
    let show = is_tty(2);
    let dot = if basic() { "*" } else { "\u{2022}" };
    let mut m = Masked::default();
    let mut stdin = std::io::stdin().lock();
    let mut one = [0u8; 1];
    while !m.done {
        match stdin.read(&mut one) {
            Ok(1) => {}
            _ => break,
        }
        let change = m.key(one[0]);
        if show {
            match change {
                Dots::Add => eprint!("{dot}"),
                Dots::Remove(n) => eprint!("{}", "\x08 \x08".repeat(n)),
                Dots::Nothing => {}
            }
            let _ = std::io::stderr().flush();
        }
    }
    unsafe { libc::tcsetattr(0, libc::TCSANOW, &old) };
    SAVED_FD.store(-1, Ordering::SeqCst);
    eprintln!();
    m.text()
}

// ------------------------------------------------------------------ the moon and the calendar

const SYNODIC: f64 = 29.530_588_853;

/// How far through its month the moon is (0 = new, 0.5 = full), from a time
/// in seconds since 1970. Good to a few hours, which is all a picture needs.
pub fn moon_age(unix: i64) -> f64 {
    // A new moon: 6 January 2000, 18:14 UTC.
    let days = unix as f64 / 86_400.0 - 10_962.76;
    (days / SYNODIC).rem_euclid(1.0)
}

pub fn moon_lit(age: f64) -> f64 {
    (1.0 - (age * std::f64::consts::TAU).cos()) / 2.0
}

pub fn moon_name(age: f64) -> &'static str {
    match age {
        a if !(0.017..0.983).contains(&a) => "new moon",
        a if a < 0.233 => "waxing crescent",
        a if a < 0.267 => "first quarter",
        a if a < 0.483 => "waxing gibbous",
        a if a < 0.517 => "full moon",
        a if a < 0.733 => "waning gibbous",
        a if a < 0.767 => "last quarter",
        _ => "waning crescent",
    }
}

/// Whole days until the next full moon (0 = tonight).
pub fn days_to_full(age: f64) -> u32 {
    ((0.5 - age).rem_euclid(1.0) * SYNODIC).round() as u32 % 30
}

/// Is this point of the moon's disc in sunlight? x and y run from -1 to 1,
/// as seen from the northern half of the Earth (waxing light on the right).
fn moon_point_lit(age: f64, x: f64, y: f64) -> bool {
    let limb = (1.0 - y * y).max(0.0).sqrt();
    let edge = (age * std::f64::consts::TAU).cos() * limb;
    if age < 0.5 {
        x > edge
    } else {
        x < -edge
    }
}

/// A line for a few days of the year, shown by `discovery version`.
pub fn on_this_day(month: u32, day: u32) -> Option<&'static str> {
    Some(match (month, day) {
        (1, 1) => "A new orbit around the Sun begins today. Happy New Year.",
        (2, 14) => "On this day in 1990 Voyager 1 looked back and photographed Earth as a pale blue dot.",
        (3, 14) => "Pi Day: 3.14159 26535 89793…",
        (4, 12) => "On this day in 1961 Yuri Gagarin became the first person to orbit the Earth.",
        (5, 4) => "May the Fourth be with you.",
        (5, 25) => "Towel Day. Do you know where yours is?",
        (7, 20) => "On this day in 1969 people first walked on the Moon.",
        (8, 25) => "On this day in 2012 Voyager 1 left the Sun's neighbourhood for interstellar space.",
        (9, 5) => "On this day in 1977 Voyager 1 set out. It is still sending word home.",
        (10, 4) => "On this day in 1957 Sputnik became the first satellite, and the space age began.",
        (12, 21) => "Around today is the longest night of the year in the north: the best one for stars.",
        (12, 24) => "On this day in 1968 Apollo 8 saw the Earth rise over the Moon.",
        _ => return None,
    })
}

// ------------------------------------------------------------------ the full-screen pieces

struct Rng(u64);

impl Rng {
    fn new() -> Rng {
        let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1);
        Rng(n | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// From 0 up to (not including) 1.
    fn f(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.f() * n as f64) as usize
    }
}

/// The whole terminal, borrowed: the other screen (so what was there comes
/// back untouched), no cursor, keys read one at a time.
struct Stage {
    old: Option<libc::termios>,
    cols: usize,
    rows: usize,
    began: Instant,
}

impl Stage {
    /// None when there is no terminal to draw on or motion is off.
    fn enter() -> Option<Stage> {
        if !motion(1) || basic() {
            return None;
        }
        let (cols, rows) = size(1);
        if cols < 40 || rows < 12 {
            return None;
        }
        guard_terminal();
        let mut old: libc::termios = unsafe { std::mem::zeroed() };
        let have = is_tty(0) && unsafe { libc::tcgetattr(0, &mut old) } == 0;
        if have {
            *SAVED_TERMIOS.lock().unwrap() = Some(old);
            SAVED_FD.store(0, Ordering::SeqCst);
            let mut raw = old;
            raw.c_lflag &= !(libc::ECHO | libc::ICANON);
            raw.c_cc[libc::VMIN] = 0;
            raw.c_cc[libc::VTIME] = 0;
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &raw) };
        }
        ALT_SCREEN.store(true, Ordering::SeqCst);
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(b"\x1b[?1049h\x1b[?25l\x1b[2J");
        let _ = out.flush();
        Some(Stage { old: have.then_some(old), cols, rows, began: Instant::now() })
    }

    fn t(&self) -> f64 {
        self.began.elapsed().as_secs_f64()
    }

    /// Wait for the next frame. True when a key was pressed (time to leave),
    /// or when the piece has no keyboard and has run for a while.
    fn key_within(&mut self, ms: u64) -> bool {
        if self.old.is_none() {
            std::thread::sleep(Duration::from_millis(ms));
            return self.t() > 8.0;
        }
        let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
        if unsafe { libc::poll(&mut p, 1, ms as i32) } > 0 {
            let mut buf = [0u8; 32];
            let n = unsafe { libc::read(0, buf.as_mut_ptr() as *mut libc::c_void, buf.len()) };
            // A closed terminal reads as nothing, for ever: leave then too.
            return n != 0 || p.revents & (libc::POLLHUP | libc::POLLERR) != 0;
        }
        false
    }

    /// True when the window changed size since the last look.
    fn resized(&mut self) -> bool {
        let now = size(1);
        if now != (self.cols, self.rows) {
            (self.cols, self.rows) = now;
            return true;
        }
        false
    }

    fn show(&self, frame: &str) {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(b"\x1b[H");
        let _ = out.write_all(frame.as_bytes());
        let _ = out.write_all(OFF.as_bytes());
        let _ = out.flush();
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(old) = self.old {
            unsafe { libc::tcsetattr(0, libc::TCSANOW, &old) };
            // Keys pressed to leave are not typed into the shell afterwards.
            unsafe { libc::tcflush(0, libc::TCIFLUSH) };
        }
        SAVED_FD.store(-1, Ordering::SeqCst);
        ALT_SCREEN.store(false, Ordering::SeqCst);
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(b"\x1b[0m\x1b[?25h\x1b[?1049l");
        let _ = out.flush();
    }
}

/// One character cell of a frame.
#[derive(Clone, Copy)]
struct Cell {
    ch: char,
    fg: Rgb,
    bg: Rgb,
}

struct Frame {
    cols: usize,
    rows: usize,
    cells: Vec<Cell>,
}

impl Frame {
    fn new(cols: usize, rows: usize, bg: Rgb) -> Frame {
        Frame { cols, rows, cells: vec![Cell { ch: ' ', fg: (255, 255, 255), bg }; cols * rows] }
    }
    fn put(&mut self, x: i64, y: i64, ch: char, fg: Rgb) {
        if x >= 0 && y >= 0 && (x as usize) < self.cols && (y as usize) < self.rows {
            let c = &mut self.cells[y as usize * self.cols + x as usize];
            c.ch = ch;
            c.fg = fg;
        }
    }
    fn text(&mut self, x: i64, y: i64, s: &str, fg: Rgb) {
        for (i, ch) in s.chars().enumerate() {
            self.put(x + i as i64, y, ch, fg);
        }
    }
    fn bg_at(&self, x: i64, y: i64) -> Rgb {
        if x >= 0 && y >= 0 && (x as usize) < self.cols && (y as usize) < self.rows {
            self.cells[y as usize * self.cols + x as usize].bg
        } else {
            (0, 0, 0)
        }
    }
    /// As escape codes, changing colour only where it changes.
    fn render(&self) -> String {
        let mut s = String::with_capacity(self.cells.len() * 6);
        let (mut f, mut b) = ((0, 0, 0), (0, 0, 0));
        for y in 0..self.rows {
            if y > 0 {
                s.push_str("\r\n");
            }
            for x in 0..self.cols {
                let c = self.cells[y * self.cols + x];
                if (x == 0 && y == 0) || c.bg != b {
                    s.push_str(&bg(c.bg));
                    b = c.bg;
                }
                if c.ch != ' ' && ((x == 0 && y == 0) || c.fg != f || f == (0, 0, 0)) {
                    s.push_str(&fg(c.fg));
                    f = c.fg;
                }
                s.push(c.ch);
            }
        }
        s
    }
}

const NIGHT_TOP: Rgb = (6, 8, 20);
const NIGHT_LOW: Rgb = (16, 24, 48);

struct Star {
    x: usize,
    y: usize,
    kind: u8,
    phase: f64,
    speed: f64,
    tint: Rgb,
}

fn scatter_stars(rng: &mut Rng, cols: usize, rows: usize, one_in: usize) -> Vec<Star> {
    (0..cols * rows / one_in)
        .map(|_| {
            let k = rng.f();
            Star {
                x: rng.below(cols),
                y: rng.below(rows),
                kind: if k < 0.5 { 0 } else if k < 0.82 { 1 } else if k < 0.95 { 2 } else { 3 },
                phase: rng.f() * std::f64::consts::TAU,
                speed: 0.6 + rng.f() * 2.4,
                tint: [(200, 220, 255), (235, 235, 240), (255, 228, 196), (190, 170, 255), (160, 220, 255)][rng.below(5)],
            }
        })
        .collect()
}

fn draw_star(f: &mut Frame, s: &Star, t: f64) {
    let wave = 0.5 + 0.5 * (t * s.speed + s.phase).sin();
    let (ch, strength) = match s.kind {
        0 => ('.', 0.25 + 0.35 * wave),
        1 => ('·', 0.35 + 0.5 * wave),
        2 => (if wave > 0.75 { '+' } else { '·' }, 0.45 + 0.55 * wave),
        _ => (if wave > 0.8 { '✦' } else if wave > 0.45 { '✧' } else { '·' }, 0.55 + 0.45 * wave),
    };
    let under = f.bg_at(s.x as i64, s.y as i64);
    f.put(s.x as i64, s.y as i64, ch, mix(under, s.tint, strength));
}

/// `discovery sky`: the night sky, with tonight's real moon, until a key is pressed.
pub fn sky(unix: i64) -> bool {
    let Some(mut stage) = Stage::enter() else { return false };
    let mut rng = Rng::new();
    let age = moon_age(unix);
    let mut stars = scatter_stars(&mut rng, stage.cols, stage.rows, 16);
    // (x, y, per-frame dx, dy, frames lived, frames to live)
    let mut meteor: Option<(f64, f64, f64, f64, usize, usize)> = None;
    let mut next_meteor = 1.2;
    loop {
        if stage.resized() {
            stars = scatter_stars(&mut rng, stage.cols, stage.rows, 16);
        }
        let (cols, rows) = (stage.cols, stage.rows);
        if cols < 40 || rows < 12 {
            break;
        }
        let t = stage.t();
        let mut f = Frame::new(cols, rows, NIGHT_TOP);
        // The sky: darker overhead, a little light near the horizon, and a
        // faint band of the Milky Way running across it.
        // Two shades to a character (upper and lower half), so it fades smoothly.
        let shade = |x: usize, half: usize| -> Rgb {
            let down = half as f64 / (rows * 2) as f64;
            let across = x as f64 / cols as f64;
            let centre = 0.18 + across * 0.5 + 0.05 * (across * 7.0).sin();
            let band = (1.0 - (down - centre).abs() / 0.16).max(0.0).powi(2) * 0.5;
            let c = mix(mix(NIGHT_TOP, NIGHT_LOW, down.powf(1.6)), (58, 40, 96), band);
            // In steps of two, so neighbours share a colour and less is sent.
            (c.0 & !1, c.1 & !1, c.2 & !1)
        };
        for y in 0..rows {
            for x in 0..cols {
                let (top, low) = (shade(x, y * 2), shade(x, y * 2 + 1));
                f.cells[y * cols + x] = if top == low { Cell { ch: ' ', fg: top, bg: low } } else { Cell { ch: '▀', fg: top, bg: low } };
            }
        }
        for s in &stars {
            draw_star(&mut f, s, t);
        }
        // The moon, two dots of light to each character so it is round.
        let r = if rows >= 30 && cols >= 100 { 9.0 } else if rows >= 20 { 7.0 } else { 5.0 };
        let (mx, my) = (cols as f64 - r - 8.0, r + 3.0);
        for y in 0..rows {
            for x in 0..cols {
                let mut px = [None, None];
                for (half, slot) in px.iter_mut().enumerate() {
                    let (dx, dy) = ((x as f64 + 0.5 - mx) / r, (y as f64 * 2.0 + half as f64 + 0.5 - my) / r);
                    let d2 = dx * dx + dy * dy;
                    let under = f.cells[y * cols + x].bg;
                    *slot = Some(if d2 <= 1.0 {
                        if moon_point_lit(age, dx, dy) {
                            // A few darker seas, always in the same places.
                            let sea = ((dx * 3.1 + 0.4).sin() * (dy * 2.7 - 0.8).cos() + (dx * 5.3 - dy * 4.1).sin() * 0.5) > 0.55;
                            let face = if sea { (198, 196, 186) } else { (238, 234, 216) };
                            mix(face, (255, 250, 230), (1.0 - d2) * 0.25)
                        } else {
                            mix(under, (70, 78, 104), 0.5)
                        }
                    } else if d2 < 2.4 {
                        // Its glow, stronger the fuller it is.
                        mix(under, (120, 130, 170), (2.4 - d2) / 1.4 * 0.28 * (0.3 + moon_lit(age)))
                    } else {
                        under
                    });
                }
                let (top, low) = (px[0].unwrap(), px[1].unwrap());
                let c = &mut f.cells[y * cols + x];
                if top != c.bg || low != c.bg {
                    *c = Cell { ch: '▀', fg: top, bg: low };
                }
            }
        }
        // Hills along the bottom.
        for x in 0..cols {
            let xf = x as f64;
            let h = 3.2 + 1.8 * (xf * 0.045 + 1.0).sin() + 1.1 * (xf * 0.13).sin() + 0.5 * (xf * 0.31 + 2.0).sin();
            for y in 0..rows {
                let (top_in, low_in) = ((rows * 2 - y * 2) as f64 <= h, (rows * 2 - y * 2 - 1) as f64 <= h);
                let c = &mut f.cells[y * cols + x];
                let ground = (3, 4, 10);
                if top_in && low_in {
                    *c = Cell { ch: ' ', fg: ground, bg: ground };
                } else if low_in {
                    *c = Cell { ch: '▄', fg: ground, bg: c.bg };
                }
            }
        }
        // A satellite, steady and slow.
        let sat = (t * 2.2) % (cols as f64 + 40.0) - 20.0;
        f.put(sat as i64, 2 + (sat * 0.06) as i64, '·', if (t * 1.5) as u64 % 2 == 0 { (255, 255, 255) } else { (150, 160, 180) });
        // Shooting stars, every few seconds.
        if meteor.is_none() && t > next_meteor {
            let right = rng.f() < 0.5;
            let x = if right { rng.f() * cols as f64 * 0.5 } else { cols as f64 * (0.5 + rng.f() * 0.5) };
            meteor = Some((x, 1.0 + rng.f() * rows as f64 * 0.35, if right { 2.6 } else { -2.6 }, 0.55 + rng.f() * 0.3, 0, 12 + rng.below(8)));
            next_meteor = t + 2.5 + rng.f() * 5.0;
        }
        if let Some((x, y, dx, dy, lived, life)) = meteor {
            let fade_out = 1.0 - (lived as f64 / life as f64).powi(3);
            for back in (0..14).rev() {
                let (tx, ty) = (x - dx * back as f64 * 0.5, y - dy * back as f64 * 0.5);
                let under = f.bg_at(tx as i64, ty as i64);
                let strength = (1.0 - back as f64 / 14.0) * fade_out;
                let ch = if back == 0 { '✦' } else if back < 5 { '━' } else if back < 9 { '─' } else { '·' };
                f.put(tx as i64, ty as i64, ch, mix(under, if back == 0 { (255, 255, 255) } else { gradient(back as f64 / 14.0) }, strength));
            }
            meteor = (lived + 1 < life).then_some((x + dx, y + dy, dx, dy, lived + 1, life));
        }
        let words = format!("✦ Tonight: {}, {:.0}% lit  ·  any key to come back", moon_name(age), moon_lit(age) * 100.0);
        if words.chars().count() + 4 < cols {
            f.text(2, rows as i64 - 1, &words, (110, 122, 150));
        }
        stage.show(&f.render());
        if stage.key_within(80) || t > 600.0 {
            break;
        }
    }
    true
}

/// A drawing in braille dots: eight to a character, so curves are smooth.
struct Dots2 {
    cols: usize,
    rows: usize,
    bits: Vec<u8>,
    tint: Vec<(Rgb, u8)>,
}

impl Dots2 {
    fn new(cols: usize, rows: usize) -> Dots2 {
        Dots2 { cols, rows, bits: vec![0; cols * rows], tint: vec![((0, 0, 0), 0); cols * rows] }
    }
    /// Light the dot at (x, y), counted in dots; `rank` decides whose colour
    /// a shared character takes.
    fn dot(&mut self, x: f64, y: f64, c: Rgb, rank: u8) {
        if x < 0.0 || y < 0.0 {
            return;
        }
        let (px, py) = (x as usize, y as usize);
        let (cx, cy) = (px / 2, py / 4);
        if cx >= self.cols || cy >= self.rows {
            return;
        }
        const BIT: [[u8; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
        let i = cy * self.cols + cx;
        self.bits[i] |= BIT[py % 4][px % 2];
        if rank >= self.tint[i].1 {
            self.tint[i] = (c, rank);
        }
    }
    fn disc(&mut self, cx: f64, cy: f64, r: f64, c: Rgb, rank: u8) {
        let n = r.ceil() as i64;
        for dy in -n..=n {
            for dx in -n..=n {
                if ((dx * dx + dy * dy) as f64) <= r * r + 0.3 {
                    self.dot(cx + dx as f64, cy + dy as f64, c, rank);
                }
            }
        }
    }
    fn onto(&self, f: &mut Frame) {
        for y in 0..self.rows {
            for x in 0..self.cols {
                let b = self.bits[y * self.cols + x];
                if b != 0 {
                    f.put(x as i64, y as i64, char::from_u32(0x2800 + b as u32).unwrap_or(' '), self.tint[y * self.cols + x].0);
                }
            }
        }
    }
}

/// `discovery orbit`: a small solar system turning, until a key is pressed.
pub fn orbit() -> bool {
    let Some(mut stage) = Stage::enter() else { return false };
    let mut rng = Rng::new();
    let mut stars = scatter_stars(&mut rng, stage.cols, stage.rows, 40);
    // (size of the orbit, size of the planet in dots, colour, where it starts)
    let planets: [(f64, f64, Rgb, f64); 5] = [(0.20, 1.0, (203, 213, 225), 0.3), (0.36, 1.6, GOLD, 2.1), (0.54, 1.8, SKY, 4.0), (0.74, 2.6, VIOLET, 1.2), (0.96, 2.0, PINK, 5.2)];
    loop {
        if stage.resized() {
            stars = scatter_stars(&mut rng, stage.cols, stage.rows, 40);
        }
        let (cols, rows) = (stage.cols, stage.rows);
        if cols < 40 || rows < 12 {
            break;
        }
        let t = stage.t();
        let mut f = Frame::new(cols, rows, NIGHT_TOP);
        for s in &stars {
            draw_star(&mut f, s, t);
        }
        let mut d = Dots2::new(cols, rows);
        let (w, h) = ((cols * 2) as f64, (rows * 4) as f64);
        let (cx, cy) = (w / 2.0, h / 2.0);
        // Seen from a little above: wide, flattened circles that fit the window.
        let rx = (w / 2.0 - 4.0).min((h / 2.0 - 5.0) / 0.42);
        let ry = rx * 0.42;
        for (size, _, _, _) in planets {
            let steps = (size * rx * 1.6) as usize;
            for i in 0..steps {
                let a = i as f64 / steps as f64 * std::f64::consts::TAU;
                d.dot(cx + a.cos() * rx * size, cy + a.sin() * ry * size, (44, 54, 78), 1);
            }
        }
        // The sun, with a slow pulse.
        d.disc(cx, cy, 3.6 + 0.5 * (t * 1.4).sin(), GOLD, 9);
        for (i, (size, big, colour, start)) in planets.iter().enumerate() {
            // Inner planets go round faster, as real ones do.
            let speed = 0.5 / size.powf(1.5);
            let a = start + t * speed;
            // A fading trail behind each one.
            for back in 1..36 {
                let ta = a - back as f64 * 0.012 / size.sqrt();
                d.dot(cx + ta.cos() * rx * size, cy + ta.sin() * ry * size, mix(*colour, (30, 36, 56), back as f64 / 36.0), 2 + ((36 - back) / 9) as u8);
            }
            let (px, py) = (cx + a.cos() * rx * size, cy + a.sin() * ry * size);
            d.disc(px, py, *big, *colour, 8);
            if i == 2 {
                // The blue one has a moon.
                let ma = t * 3.1;
                d.dot(px + ma.cos() * 6.0, py + ma.sin() * 3.0, (226, 232, 240), 7);
            }
            if i == 3 {
                // And the violet one has a ring.
                for k in 0..28 {
                    let ra = k as f64 / 28.0 * std::f64::consts::TAU;
                    d.dot(px + ra.cos() * 6.0, py + ra.sin() * 1.6, (196, 181, 253), 6);
                }
            }
        }
        d.onto(&mut f);
        let words = "✦ Orbit  ·  any key to come back";
        f.text(2, rows as i64 - 1, words, (110, 122, 150));
        stage.show(&f.render());
        if stage.key_within(50) || t > 600.0 {
            break;
        }
    }
    true
}

const ROCKET: [&str; 9] = ["    ▲    ", "   ╱ ╲   ", "  ╱   ╲  ", "  │ ◉ │  ", "  │   │  ", "  │ ✦ │  ", " ╱│   │╲ ", "╱_│___│_╲", "   ╲▼╱   "];

/// `discovery liftoff`: a countdown and a launch, about five seconds.
pub fn liftoff() -> bool {
    let Some(mut stage) = Stage::enter() else { return false };
    let mut rng = Rng::new();
    let (cols, rows) = (stage.cols, stage.rows);
    let stars = scatter_stars(&mut rng, cols, rows * 3, 30);
    let mid = cols as i64 / 2;
    let ground = rows as i64 - 2;
    let mut smoke: Vec<(f64, f64, f64, f64, f64)> = Vec::new();
    loop {
        let t = stage.t();
        let mut f = Frame::new(cols, rows, NIGHT_TOP);
        // After ignition (t = 3) the rocket climbs, slowly, then not slowly.
        let up = if t > 3.2 { (t - 3.2).powf(2.4) * 9.0 } else { 0.0 };
        // The view follows it once it is half way up the window.
        let camera = (up - rows as f64 * 0.4).max(0.0);
        for y in 0..rows {
            let c = mix(NIGHT_TOP, NIGHT_LOW, ((y as f64 - camera * 0.2).max(0.0) / rows as f64).powf(1.6));
            for x in 0..cols {
                f.cells[y * cols + x].bg = c;
            }
        }
        for s in &stars {
            let y = (s.y as f64 - rows as f64 * 2.0 + camera * 0.6) as i64;
            if y >= 0 && y < ground {
                draw_star(&mut f, &Star { x: s.x, y: y as usize, kind: s.kind, phase: s.phase, speed: s.speed, tint: s.tint }, t);
            }
        }
        let gy = ground + camera as i64;
        for x in 0..cols as i64 {
            f.put(x, gy, '▁', (71, 85, 105));
            f.put(x, gy + 1, '░', (30, 41, 59));
        }
        // The tower beside the pad.
        for k in 0..11 {
            f.put(mid - 9, gy - k, '╫', (71, 85, 105));
        }
        let base = gy - 1 - up as i64 + camera as i64 - camera as i64;
        let top = base - ROCKET.len() as i64 + 1;
        // A shudder while the engines build.
        let shake = if (2.6..3.2).contains(&t) { (rng.below(3) as i64) - 1 } else { 0 };
        for (i, row) in ROCKET.iter().enumerate() {
            for (j, ch) in row.chars().enumerate() {
                if ch != ' ' {
                    let c = match ch {
                        '◉' => SKY,
                        '✦' => GOLD,
                        '▲' => PINK,
                        _ => (226, 232, 240),
                    };
                    f.put(mid - 4 + j as i64 + shake, top + i as i64, ch, c);
                }
            }
        }
        if t > 2.6 {
            // Flame: white at the nozzle, then yellow, orange, red.
            let long = if t < 3.2 { 2 } else { 4 + rng.below(4) };
            for k in 0..long {
                let wide = (1 + k / 2).min(2) as i64;
                for dx in -wide..=wide {
                    if rng.f() < 0.8 {
                        let c = [(255, 255, 240), (253, 224, 71), (251, 146, 60), (239, 68, 68)][(k * 4 / long.max(1)).min(3)];
                        f.put(mid + dx + shake, base + 1 + k as i64, ['█', '▓', '▒', '░'][(k * 4 / long.max(1)).min(3)], c);
                    }
                }
            }
            if up < rows as f64 {
                for _ in 0..3 {
                    smoke.push((mid as f64, gy as f64 - 1.0, (rng.f() - 0.5) * 3.4, -rng.f() * 0.25, 0.0));
                }
            }
        }
        smoke.retain_mut(|p| {
            p.0 += p.2;
            p.1 += p.3;
            p.4 += 1.0;
            p.4 < 26.0
        });
        for p in &smoke {
            let ch = if p.4 < 8.0 { '▓' } else if p.4 < 16.0 { '▒' } else { '░' };
            f.put(p.0 as i64, p.1 as i64, ch, mix((203, 213, 225), NIGHT_LOW, p.4 / 26.0));
        }
        let count = if t < 3.0 { format!("T minus {}", 3 - t as u32) } else if t < 4.4 { "Liftoff".to_string() } else { String::new() };
        f.text(mid - count.chars().count() as i64 / 2, 2, &count, if t < 3.0 { (226, 232, 240) } else { GOLD });
        stage.show(&f.render());
        if stage.key_within(45) || top + (ROCKET.len() as i64) + 10 < 0 || t > 9.0 {
            break;
        }
    }
    true
}

/// `discovery warp`: two seconds at the speed of light.
pub fn warp() -> bool {
    let Some(mut stage) = Stage::enter() else { return false };
    let mut rng = Rng::new();
    // (direction, distance from the middle, colour)
    let mut stars: Vec<(f64, f64, Rgb)> = (0..150).map(|_| (rng.f() * std::f64::consts::TAU, rng.f().powi(2), mix((180, 210, 255), (255, 255, 255), rng.f()))).collect();
    loop {
        stage.resized();
        let (cols, rows) = (stage.cols, stage.rows);
        let t = stage.t();
        let mut f = Frame::new(cols, rows, (2, 3, 10));
        let (cx, cy) = (cols as f64 / 2.0, rows as f64 / 2.0);
        let reach = (cx * cx + cy * cy * 4.0).sqrt();
        // Slow, then all at once.
        let push = 1.0 + 0.02 + (t / 2.4).powi(3) * 0.5;
        for s in stars.iter_mut() {
            let before = s.1;
            s.1 = s.1 * push + 0.0015;
            let streak = if s.0.cos().abs() > 0.92 { '─' } else if s.0.sin().abs() > 0.92 { '│' } else if (s.0.cos() > 0.0) == (s.0.sin() > 0.0) { '╲' } else { '╱' };
            let steps = (((s.1 - before) * reach) as usize).clamp(1, 60);
            for k in 0..steps {
                let r = before + (s.1 - before) * k as f64 / steps as f64;
                let (x, y) = (cx + s.0.cos() * r * reach, cy + s.0.sin() * r * reach * 0.5);
                let ch = if steps == 1 { '·' } else { streak };
                f.put(x as i64, y as i64, ch, mix((20, 28, 60), s.2, (r * 2.5 + 0.15).min(1.0) * (0.4 + 0.6 * k as f64 / steps as f64)));
            }
            if s.1 > 1.1 {
                *s = (rng.f() * std::f64::consts::TAU, 0.01 + rng.f() * 0.05, s.2);
            }
        }
        if t > 2.3 {
            // The flash on arrival.
            let white = mix((2, 3, 10), (235, 245, 255), ((t - 2.3) / 0.2).min(1.0));
            for c in f.cells.iter_mut() {
                c.bg = white;
            }
        }
        stage.show(&f.render());
        if stage.key_within(33) || t > 2.55 {
            break;
        }
    }
    true
}

/// `discovery moon`: tonight's moon as a small picture (or one plain line).
pub fn moon(unix: i64) {
    let age = moon_age(unix);
    let lit = moon_lit(age) * 100.0;
    let until = days_to_full(age);
    let next = match until {
        0 => "The moon is full tonight.".to_string(),
        1 => "Full moon tomorrow.".to_string(),
        n => format!("Full moon in {n} days."),
    };
    let name = moon_name(age);
    let name = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
    if !colour(1) || basic() {
        println!("{name}, {lit:.0}% lit. {next}");
        return;
    }
    let r = 6.0;
    println!();
    for y in 0..6 {
        let mut line = String::from("   ");
        for x in 0..14 {
            let mut px = [None, None];
            for (half, slot) in px.iter_mut().enumerate() {
                let (dx, dy) = ((x as f64 + 0.5 - 7.0) / r, (y as f64 * 2.0 + half as f64 + 0.5 - 6.0) / r);
                if dx * dx + dy * dy <= 1.0 {
                    *slot = Some(if moon_point_lit(age, dx, dy) { (238, 234, 216) } else { (58, 64, 86) });
                }
            }
            match (px[0], px[1]) {
                (Some(a), Some(b)) => line.push_str(&format!("{}{}▀{OFF}", fg(a), bg(b))),
                (Some(a), None) => line.push_str(&format!("{}▀{OFF}", fg(a))),
                (None, Some(b)) => line.push_str(&format!("{}▄{OFF}", fg(b))),
                (None, None) => line.push(' '),
            }
        }
        match y {
            2 => line.push_str(&format!("   \x1b[1m{name}{OFF}")),
            3 => line.push_str(&format!("   {}{lit:.0}% lit. {next}{OFF}", fg(SOFT))),
            _ => {}
        }
        println!("{line}");
    }
    println!();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(keys: &[u8]) -> (String, i64) {
        let mut m = Masked::default();
        let mut dots = 0i64;
        for k in keys {
            match m.key(*k) {
                Dots::Add => dots += 1,
                Dots::Remove(n) => dots -= n as i64,
                Dots::Nothing => {}
            }
            if m.done {
                break;
            }
        }
        (m.text(), dots)
    }

    #[test]
    fn a_dot_for_each_letter_and_none_for_other_keys() {
        assert_eq!(typed(b"hunter2\n"), ("hunter2".to_string(), 7));
        // Backspace takes one letter and one dot; at the start it does nothing.
        assert_eq!(typed(b"\x7f\x7fab\x7fc\n"), ("ac".to_string(), 2));
        // Letters of more than one byte are one dot, and go in one backspace.
        assert_eq!(typed("pä€ß\n".as_bytes()), ("pä€ß".to_string(), 4));
        assert_eq!(typed("aé\x7f\x7fb\n".as_bytes()), ("b".to_string(), 1));
        // Ctrl+U starts again.
        assert_eq!(typed(b"wrong\x15right\r"), ("right".to_string(), 5));
        // Arrow keys, Home and F5 leave nothing behind.
        assert_eq!(typed(b"a\x1b[Db\x1b[1~c\x1b[15~d\x1bOPe\n"), ("abcde".to_string(), 5));
        // Spaces are part of a password, at either end too.
        assert_eq!(typed(b" a b \n"), (" a b ".to_string(), 5));
        // Nothing after Enter is taken.
        assert_eq!(typed(b"one\ntwo\n"), ("one".to_string(), 3));
        assert_eq!(typed(b"\n"), (String::new(), 0));
    }

    #[test]
    fn the_moon_is_where_the_almanac_says() {
        let at = |y: i64, m: i64, d: i64, h: i64| {
            // Days since 1970 for a date (the usual civil-calendar sum).
            let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
            let days = 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 + (153 * m2 + 2) / 5 + d - 1 - 719_468;
            days * 86_400 + h * 3600
        };
        // Full moons: 1 Jan 2018 02:24, 13 Nov 2024 21:29 UTC; new: 2 Jul 2019 19:16.
        assert!((moon_age(at(2018, 1, 2, 2)) - 0.5).abs() < 0.03);
        assert!((moon_age(at(2024, 11, 15, 21)) - 0.5).abs() < 0.03);
        let new = moon_age(at(2019, 7, 2, 19));
        assert!(!(0.03..0.97).contains(&new), "{new}");
        assert_eq!(moon_name(0.0), "new moon");
        assert_eq!(moon_name(0.5), "full moon");
        assert_eq!(moon_name(0.25), "first quarter");
        assert_eq!(moon_name(0.9), "waning crescent");
        assert_eq!(days_to_full(0.5), 0);
        assert_eq!(days_to_full(0.0), 15);
        assert!((moon_lit(0.5) - 1.0).abs() < 1e-9 && moon_lit(0.0) < 1e-9);
        // Waxing: the right-hand side is lit. Waning: the left.
        assert!(moon_point_lit(0.25, 0.5, 0.0) && !moon_point_lit(0.25, -0.5, 0.0));
        assert!(moon_point_lit(0.75, -0.5, 0.0) && !moon_point_lit(0.75, 0.5, 0.0));
        assert!(moon_point_lit(0.5, -0.9, 0.0) && moon_point_lit(0.5, 0.9, 0.0));
    }

    #[test]
    fn colours_blend_and_the_switch_reads_one_word() {
        assert_eq!(gradient(0.0), SKY);
        assert_eq!(gradient(0.5), BLUE);
        assert_eq!(gradient(1.0), VIOLET);
        assert_eq!(mix((0, 0, 0), (200, 100, 50), 0.5), (100, 50, 25));
        assert!(setting_is_off(Some("off\n")));
        assert!(!setting_is_off(Some("on\n")) && !setting_is_off(None) && !setting_is_off(Some("")));
        assert!(on_this_day(7, 20).is_some() && on_this_day(7, 21).is_none());
    }

    fn without_colour(s: &str) -> String {
        let mut out = String::new();
        let mut it = s.chars();
        while let Some(c) = it.next() {
            if c == '\x1b' {
                for e in it.by_ref() {
                    if e.is_ascii_alphabetic() {
                        break;
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn the_voyage_fits_its_width_and_the_ship_moves_forward() {
        let v = Voyage::new("5.75", "5.81");
        let mut before = 0;
        for step in 0..=20 {
            let lines = v.lines(step as f64 * 0.7, step as f64 / 20.0, 60, 0.0);
            assert_eq!(lines.len(), VOYAGE_LINES);
            for l in &lines {
                // Two spaces of margin, then exactly the width asked for.
                assert_eq!(without_colour(l).chars().count(), 62, "{l:?}");
            }
            let middle = without_colour(&lines[1]);
            // The ship is the star with its trail right behind it (other stars drift by).
            let ship = middle.find("━✦").map(|at| middle[..at].chars().count() as i64).unwrap_or(-1);
            assert!(ship >= 0, "no ship at step {step}: {middle}");
            assert!(ship >= before, "the ship went backwards at step {step}: {middle}");
            before = ship;
            assert!(middle.contains('●') && middle.contains('◉'), "{middle}");
            let names = without_colour(&lines[2]);
            assert!(names.contains("5.75") && names.contains("5.81"), "{names}");
        }
        // Narrow, wide, no names, and the arrival: nothing out of bounds.
        for w in [10, 24, 25, 61, 200] {
            for burst in [0.0, 0.5, 1.0] {
                let lines = Voyage::new("", "").lines(3.3, 1.0, w, burst);
                assert_eq!(without_colour(&lines[0]).chars().count(), w.max(24) + 2);
            }
        }
        let long = Voyage::new("a very long name for where it starts from", "and another long one for the far end of it");
        assert_eq!(without_colour(&long.lines(1.0, 0.5, 40, 0.0)[2]).chars().count(), 42);
    }

    #[test]
    fn a_region_moves_up_only_by_what_it_drew() {
        let mut out: Vec<u8> = Vec::new();
        let mut r = Region::default();
        r.draw(&mut out, &["a".to_string(), "b".to_string(), "c".to_string()]);
        assert_eq!(String::from_utf8_lossy(&out), "\r\r\x1b[2Ka\n\r\x1b[2Kb\n\r\x1b[2Kc");
        out.clear();
        r.draw(&mut out, &["x".to_string()]);
        assert_eq!(String::from_utf8_lossy(&out), "\x1b[2A\r\x1b[J\r\x1b[2Kx");
        out.clear();
        r.clear(&mut out);
        assert_eq!(String::from_utf8_lossy(&out), "\r\x1b[J");
        out.clear();
        r.clear(&mut out);
        r.draw(&mut out, &["y".to_string(), "z".to_string()]);
        out.clear();
        r.clear(&mut out);
        assert_eq!(String::from_utf8_lossy(&out), "\x1b[1A\r\x1b[J");
    }

    #[test]
    fn a_frame_is_as_wide_and_tall_as_asked() {
        let mut f = Frame::new(10, 3, (1, 2, 3));
        f.text(8, 1, "abcd", (9, 9, 9));
        f.put(-1, 0, 'x', (9, 9, 9));
        f.put(0, 99, 'x', (9, 9, 9));
        let plain: String = {
            // Take the escape codes out again.
            let s = f.render();
            let mut out = String::new();
            let mut it = s.chars();
            while let Some(c) = it.next() {
                if c == '\x1b' {
                    for e in it.by_ref() {
                        if e == 'm' {
                            break;
                        }
                    }
                } else {
                    out.push(c);
                }
            }
            out
        };
        assert_eq!(plain, "          \r\n        ab\r\n          ");
        let mut d = Dots2::new(4, 2);
        d.dot(0.0, 0.0, SKY, 1);
        d.dot(1.0, 3.0, PINK, 2);
        d.dot(99.0, 0.0, SKY, 1);
        d.dot(-1.0, 0.0, SKY, 1);
        assert_eq!(d.bits[0], 0x01 | 0x80);
        assert_eq!(d.tint[0].0, PINK);
    }
}
