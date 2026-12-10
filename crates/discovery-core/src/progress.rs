//! The update screen in a terminal: one line per finished step, and a live
//! bar with a percentage for the step in progress.
//!
//! It draws on the terminal itself (/dev/tty), so it also works when the
//! program's output goes to a log, as in 'discovery upgrade'. Without a
//! terminal (the weekly background update, Ground Control) it is off, and the
//! steps are printed as plain lines instead.

use crate::flair;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::Mutex;
use std::time::Instant;

struct Screen {
    tty: File,
    /// For Ground Control: plain "@progress" lines on stdout instead of a drawing.
    lines: bool,
    /// Overall percentage reached so far, and the span of the current step.
    pct: f64,
    from: f64,
    to: f64,
    label: String,
    detail: String,
    step_started: Instant,
    drawn: String,
    /// Colours, and whether the light on the bar moves (see flair.rs).
    pal: Pal,
    motion: bool,
    began: Instant,
}

static SCREEN: Mutex<Option<Screen>> = Mutex::new(None);

/// The colours of the screen; all empty when colour was switched off
/// (NO_COLOR), so the same lines are drawn without any.
#[derive(Clone, Default)]
struct Pal {
    accent: String, // sky blue, as in the logo
    soft: String,
    good: String,
    bad: String,
    track: String,
    bold: &'static str,
    off: &'static str,
    on: bool,
}

fn pal() -> Pal {
    if flair::plain_env() {
        return Pal::default();
    }
    Pal { accent: flair::fg(flair::SKY), soft: flair::fg(flair::SOFT), good: flair::fg(flair::MINT), bad: "\x1b[31m".into(), track: flair::fg(flair::TRACK), bold: "\x1b[1m", off: "\x1b[0m", on: true }
}

/// The heading: a box whose edge runs from sky blue through violet to pink,
/// the colours of the desktop.
fn heading(p: &Pal, title: &str) -> String {
    let width = 46;
    let edge = |left: char, right: char| -> String {
        if !p.on || flair::basic() {
            return format!("{}{left}{}{right}{}", p.accent, "─".repeat(width), p.off);
        }
        let mut s = String::new();
        for (i, ch) in std::iter::once(left).chain(std::iter::repeat('─').take(width)).chain(std::iter::once(right)).enumerate() {
            s.push_str(&flair::fg(flair::gradient(i as f64 / (width + 1) as f64)));
            s.push(ch);
        }
        s + p.off
    };
    let (l, r) = if p.on && !flair::basic() { (flair::fg(flair::gradient(0.0)), flair::fg(flair::gradient(1.0))) } else { (p.accent.clone(), p.accent.clone()) };
    format!(
        "\n  {top}\n  {l}│{off}  {accent}✦{off}  {bold}DiscoveryOS{off}  {soft}·{off}  {title:<w$}{r}│{off}\n  {bottom}\n\n",
        top = edge('╭', '╮'),
        bottom = edge('╰', '╯'),
        off = p.off,
        accent = p.accent,
        bold = p.bold,
        soft = p.soft,
        w = width - 21,
    )
}

/// How much of the whole update each step takes, roughly, in percent.
const STEPS: &[(&str, f64, f64)] = &[
    ("Waiting for the package manager", 0.0, 1.0),
    ("Checking for updates", 0.0, 3.0),
    ("Making a copy of the system", 3.0, 8.0),
    ("Downloading and installing updates", 8.0, 82.0),
    ("Adding the DiscoveryOS files", 82.0, 85.0),
    ("Removing what was added", 8.0, 82.0),
    ("Building the startup image", 85.0, 95.0),
    ("Checking the new version", 95.0, 97.0),
    ("Signing the startup image", 97.0, 99.0),
    ("Adding new packages", 0.0, 100.0),
];

fn stdout_is_tty() -> bool {
    unsafe { libc::isatty(1) == 1 }
}

/// Switch the screen on if there is a terminal to draw on. `title` heads it;
/// an empty title continues an earlier screen without a new heading.
pub fn start(title: &str) -> bool {
    if std::env::var_os("DISCOVERY_PLAIN").is_some()
        || std::env::var("TERM").map(|t| t == "dumb").unwrap_or(false)
    {
        return false;
    }
    let Ok(mut tty) = OpenOptions::new().write(true).open("/dev/tty") else {
        return false;
    };
    let pal = pal();
    let motion = pal.on && flair::motion_allowed() && !flair::basic();
    if !title.is_empty() {
        let _ = write!(tty, "{}", heading(&pal, title));
    }
    let _ = write!(tty, "\x1b[?25l"); // hide the cursor while the bar moves
    // Ctrl+C puts the cursor back before the program stops.
    flair::cursor_hidden(true);
    let every = std::time::Duration::from_millis(if motion { 90 } else { 250 });
    std::thread::spawn(move || loop {
        std::thread::sleep(every);
        if !active() {
            break;
        }
        tick();
    });
    *SCREEN.lock().unwrap() = Some(Screen {
        tty,
        lines: false,
        pct: 0.0,
        from: 0.0,
        to: 0.0,
        label: String::new(),
        detail: String::new(),
        step_started: Instant::now(),
        drawn: String::new(),
        pal,
        motion,
        began: Instant::now(),
    });
    true
}

/// The same progress as lines a program can read, one per change:
///   @step LABEL            a step begins
///   @progress PCT\tDETAIL  how far the whole run is (0 to 100)
///   @done LABEL\tTIME      a step finished
/// Used by Ground Control ('discovery update --progress-lines').
pub fn start_lines() -> bool {
    let Ok(out) = OpenOptions::new().write(true).open("/dev/stdout") else {
        return false;
    };
    *SCREEN.lock().unwrap() = Some(Screen {
        tty: out,
        lines: true,
        pct: 0.0,
        from: 0.0,
        to: 0.0,
        label: String::new(),
        detail: String::new(),
        step_started: Instant::now(),
        drawn: String::new(),
        pal: Pal::default(),
        motion: false,
        began: Instant::now(),
    });
    true
}

pub fn active() -> bool {
    SCREEN.lock().map(|g| g.is_some()).unwrap_or(false)
}

fn secs(t: Instant) -> String {
    let s = t.elapsed().as_secs();
    if s >= 60 {
        format!("{}m {:02}s", s / 60, s % 60)
    } else {
        format!("{s}s")
    }
}

fn close_step(s: &mut Screen) {
    if s.label.is_empty() {
        return;
    }
    if s.lines {
        let _ = writeln!(s.tty, "@done {}\t{}", s.label, secs(s.step_started));
        s.drawn.clear();
        s.pct = s.pct.max(s.to);
        return;
    }
    let _ = write!(s.tty, "\r\x1b[2K  {}✓{} {:<44} {}{}{}\n", s.pal.good, s.pal.off, s.label, s.pal.soft, secs(s.step_started), s.pal.off);
    s.drawn.clear();
    s.pct = s.pct.max(s.to);
}

fn columns(tty: &File) -> usize {
    use std::os::fd::AsRawFd;
    let mut ws: libc::winsize = unsafe { std::mem::zeroed() };
    if unsafe { libc::ioctl(tty.as_raw_fd(), libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col >= 40 {
        ws.ws_col as usize
    } else {
        80
    }
}

fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else if max <= 1 {
        String::new()
    } else {
        text.chars().take(max - 1).collect::<String>() + "…"
    }
}

fn draw(s: &mut Screen) {
    if s.lines {
        let line = format!("@progress {}\t{}", s.pct.clamp(0.0, 100.0) as u32, s.detail);
        if line != s.drawn {
            let _ = writeln!(s.tty, "{line}");
            let _ = s.tty.flush();
            s.drawn = line;
        }
        return;
    }
    let cols = columns(&s.tty);
    let w: usize = if cols >= 100 { 26 } else { 16 };
    let pct = s.pct.clamp(0.0, 100.0);
    let Pal { accent, soft, track, bold, off, .. } = s.pal.clone();
    // A thin line: the part done runs from sky blue towards pink on a dim
    // track, and a small light travels along it while the work goes on.
    let halves = ((pct / 100.0) * w as f64 * 2.0).round() as usize;
    let used = halves / 2 + halves % 2;
    let mut bar = String::new();
    if s.pal.on && !flair::basic() {
        let glint = (s.began.elapsed().as_millis() / 55) as usize % (used + 14);
        for i in 0..used {
            let mut c = flair::gradient(i as f64 / w as f64 * 0.8);
            let d = glint.abs_diff(i);
            if s.motion && d < 3 {
                c = flair::mix(c, (255, 255, 255), 0.75 - d as f64 * 0.25);
            }
            bar.push_str(&flair::fg(c));
            bar.push(if i + 1 == used && halves % 2 == 1 { '╸' } else { '━' });
        }
    } else {
        bar.push_str(&accent);
        bar.push_str(&"━".repeat(halves / 2));
        if halves % 2 == 1 {
            bar.push('╸');
        }
    }
    bar.push_str(&format!("{track}{}{off}", "━".repeat(w.saturating_sub(used))));
    // "  ◐ label ▕bar▏ 100%  detail", kept to one line so it can be redrawn.
    let label_w = s
        .label
        .chars()
        .count()
        .min(44)
        .min(cols.saturating_sub(w + 14));
    let label = cut(&s.label, label_w);
    let spin = ["◐", "◓", "◑", "◒"][(s.step_started.elapsed().as_millis() / 250 % 4) as usize];
    let line = if s.to <= s.from {
        // A step with no known length: just the spinner and what it does.
        let room = cols.saturating_sub(1 + 4 + label_w + 2);
        let detail = if room >= 8 {
            cut(&s.detail, room)
        } else {
            String::new()
        };
        format!("  {accent}{spin}{off} {label}  {soft}{detail}{off}")
    } else {
        let room = cols.saturating_sub(1 + 4 + label_w + 1 + w + 2 + 5 + 2);
        let detail = if room >= 8 {
            cut(&s.detail, room)
        } else {
            String::new()
        };
        format!("  {accent}{spin}{off} {label:<label_w$} {bar} {bold}{:>3}%{off}  {soft}{detail}{off}", pct as u32)
    };
    if line != s.drawn {
        let _ = write!(s.tty, "\r\x1b[2K{line}");
        let _ = s.tty.flush();
        s.drawn = line;
    }
}

/// A new step begins. Without the screen it is printed as a plain line.
pub fn step(label: &str) {
    let mut g = SCREEN.lock().unwrap();
    // Plain lines go to the program's output unless that is the very terminal
    // the screen draws on (they would only repeat it). Logs keep them.
    if g.is_none() || (!stdout_is_tty() && !g.as_ref().map(|s| s.lines).unwrap_or(false)) {
        if flair::colour(1) {
            println!("\x1b[1m{label}\x1b[0m");
        } else {
            println!("{label}");
        }
    }
    let Some(s) = g.as_mut() else { return };
    close_step(s);
    if s.lines {
        let _ = writeln!(s.tty, "@step {label}");
    }
    match STEPS.iter().find(|(name, _, _)| label.starts_with(name)) {
        Some((_, from, to)) => {
            s.from = from.max(s.pct);
            s.to = to.max(s.from);
            s.pct = s.from;
        }
        None => {
            // Not part of the bar (apps from Flathub, for example).
            s.from = s.pct;
            s.to = s.pct;
        }
    }
    s.label = label.to_string();
    s.detail.clear();
    s.step_started = Instant::now();
    draw(s);
}

/// How far the current step is (0 to 1), and a few words on what it does now.
pub fn within(frac: f64, detail: &str) {
    let mut g = SCREEN.lock().unwrap();
    let Some(s) = g.as_mut() else { return };
    let p = s.from + (s.to - s.from) * frac.clamp(0.0, 1.0);
    // Never backwards: a bar that shrinks looks broken.
    if p > s.pct {
        s.pct = p;
    }
    if !detail.is_empty() {
        s.detail = detail.to_string();
    }
    draw(s);
}

/// Redraw (the spinner turns even when nothing is reported).
pub fn tick() {
    if let Some(s) = SCREEN.lock().unwrap().as_mut() {
        draw(s);
    }
}

/// The last step is done, or the work stopped. `ok` false leaves the step
/// marked as not finished.
pub fn finish(ok: bool) {
    let mut g = SCREEN.lock().unwrap();
    let Some(mut s) = g.take() else { return };
    if s.lines {
        if ok {
            s.pct = 100.0;
            close_step(&mut s);
            let _ = writeln!(s.tty, "@progress 100\t");
        }
        let _ = s.tty.flush();
        return;
    }
    if ok {
        s.pct = 100.0;
        close_step(&mut s);
        // The work is done: a shooting star crosses the next line and is
        // gone (a quarter of a second, and never after something failed).
        if s.motion {
            let cols = columns(&s.tty);
            flair::shooting_star(&mut s.tty, cols);
        }
    } else if !s.label.is_empty() {
        let _ = write!(s.tty, "\r\x1b[2K  {}✗{} {}\n", s.pal.bad, s.pal.off, s.label);
    }
    let _ = write!(s.tty, "\x1b[?25h");
    let _ = s.tty.flush();
    flair::cursor_hidden(false);
    drop(g);
    drop_typed_keys();
}

/// Show a message on the terminal even when the program's output goes
/// elsewhere (used for the error that stopped an update).
pub fn to_terminal(msg: &str) {
    if stdout_is_tty() && unsafe { libc::isatty(2) == 1 } {
        return; // the normal error message reaches the terminal already
    }
    if let Ok(mut tty) = OpenOptions::new().write(true).open("/dev/tty") {
        let _ = writeln!(tty, "\n{msg}");
    }
}

/// Throw away keys typed while the screen was busy, so they are not run as
/// a command afterwards (a "y" typed at a question that was already
/// answered used to end up as "bash: y: command not found").
pub fn drop_typed_keys() {
    if let Ok(f) = OpenOptions::new().read(true).open("/dev/tty") {
        use std::os::fd::AsRawFd;
        unsafe {
            libc::tcflush(f.as_raw_fd(), libc::TCIFLUSH);
        }
    }
}

// ------------------------------------------------------------------ pacman

/// Reads pacman's plain output (no progress bars) and turns it into how far
/// along it is. Downloads are measured by the bytes arriving in the cache.
#[derive(Default)]
pub struct PacmanWatch {
    pub phase: Phase,
    pub packages: usize,
    pub download_bytes: u64,
    downloads_started: usize,
    pub hooks: usize,
    pub last: String,
}

#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub enum Phase {
    #[default]
    Preparing,
    Downloading,
    Checking,
    Installing,
    Hooks,
}

/// Parts of the "Downloading and installing updates" step, in its own 0..1.
const P_DOWNLOAD: (f64, f64) = (0.04, 0.50);
const P_CHECK: (f64, f64) = (0.50, 0.55);
const P_INSTALL: (f64, f64) = (0.55, 0.80);
const P_HOOKS: (f64, f64) = (0.80, 1.0);

fn span(r: (f64, f64), f: f64) -> f64 {
    r.0 + (r.1 - r.0) * f.clamp(0.0, 1.0)
}

/// "(3/12) upgrading firefox" -> (3, 12, "upgrading firefox")
fn counted(line: &str) -> Option<(usize, usize, &str)> {
    let rest = line.trim_start().strip_prefix('(')?;
    let (nums, text) = rest.split_once(')')?;
    let (a, b) = nums.split_once('/')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, text.trim()))
}

fn size_in_bytes(text: &str) -> Option<u64> {
    let mut it = text.split_whitespace();
    let n: f64 = it.next()?.parse().ok()?;
    let mult = match it.next()? {
        "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((n * mult) as u64)
}

pub fn mb(bytes: u64) -> String {
    format!("{:.0} MB", bytes as f64 / 1_000_000.0)
}

impl PacmanWatch {
    /// Takes one line of output. Returns (fraction of the step, detail) when
    /// it says something about progress.
    pub fn line(&mut self, line: &str) -> Option<(f64, String)> {
        let t = line.trim();
        if t.is_empty() {
            return None;
        }
        self.last = t.to_string();
        if let Some(n) = t
            .strip_prefix("Packages (")
            .and_then(|r| r.split_once(')'))
            .and_then(|(n, _)| n.parse().ok())
        {
            self.packages = n;
            return Some((0.03, format!("{n} packages to update")));
        }
        if let Some(v) = t.strip_prefix("Total Download Size:") {
            self.download_bytes = size_in_bytes(v.trim()).unwrap_or(0);
            return None;
        }
        if t.starts_with(":: Retrieving packages") {
            self.phase = Phase::Downloading;
            return Some((P_DOWNLOAD.0, "downloading".into()));
        }
        if t.ends_with(" downloading...") && self.phase == Phase::Downloading {
            self.downloads_started += 1;
            if self.download_bytes == 0 && self.packages > 0 {
                let f = self.downloads_started as f64 / self.packages as f64;
                return Some((
                    span(P_DOWNLOAD, f),
                    format!("{} of {} packages", self.downloads_started, self.packages),
                ));
            }
            return None;
        }
        if t.starts_with(":: Processing package changes") {
            self.phase = Phase::Installing;
            return Some((P_INSTALL.0, "installing".into()));
        }
        if t.starts_with(":: Running post-transaction hooks") {
            self.phase = Phase::Hooks;
            return Some((P_HOOKS.0, "finishing touches".into()));
        }
        if let Some((a, b, text)) = counted(t) {
            let f = a as f64 / b.max(1) as f64;
            let word = text.split_whitespace().next().unwrap_or("");
            match self.phase {
                Phase::Preparing | Phase::Downloading | Phase::Checking
                    if matches!(word, "checking" | "loading") =>
                {
                    self.phase = Phase::Checking;
                    return Some((span(P_CHECK, f), "checking the packages".into()));
                }
                Phase::Installing => {
                    let name = text.split_whitespace().nth(1).unwrap_or(text);
                    return Some((span(P_INSTALL, f), format!("{a} of {b}: {name}")));
                }
                Phase::Hooks => {
                    self.hooks = b;
                    let what = if text.contains("initcpio")
                        || text.contains("mkinitcpio")
                        || text.contains("kernel")
                    {
                        "building the startup image".to_string()
                    } else {
                        format!("{a} of {b}")
                    };
                    return Some((span(P_HOOKS, f), what));
                }
                _ => {}
            }
        }
        None
    }

    /// The download part, from the bytes that have arrived.
    pub fn downloaded(&self, bytes: u64) -> Option<(f64, String)> {
        if self.phase != Phase::Downloading || self.download_bytes == 0 {
            return None;
        }
        let f = bytes as f64 / self.download_bytes as f64;
        Some((
            span(P_DOWNLOAD, f),
            format!(
                "{} of {}",
                mb(bytes.min(self.download_bytes)),
                mb(self.download_bytes)
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_pacman_run() {
        let mut w = PacmanWatch::default();
        let out = "resolving dependencies...\nlooking for conflicting packages...\n\nPackages (5) firefox-161.0.1-1  mbedtls3-3.6.8-1\n\nTotal Download Size:    98.50 MiB\nTotal Installed Size:  340.82 MiB\n\n:: Proceed with installation? [Y/n] \n:: Retrieving packages...\n firefox-161.0.1-1-x86_64 downloading...\n(5/5) checking keys in keyring\n(5/5) checking package integrity\n:: Processing package changes...\n(1/5) upgrading firefox\n(5/5) upgrading sdl3\n:: Running post-transaction hooks...\n(1/4) Arming ConditionNeedsUpdate...\n(3/4) Updating linux initcpios...\n";
        let mut fracs = Vec::new();
        for l in out.lines() {
            if let Some((f, _)) = w.line(l) {
                fracs.push(f);
            }
        }
        assert_eq!(w.packages, 5);
        assert_eq!(w.download_bytes, (98.5 * 1024.0 * 1024.0) as u64);
        assert!(fracs.windows(2).all(|p| p[1] >= p[0]), "{fracs:?}");
        assert!(*fracs.last().unwrap() > 0.9);
        assert_eq!(w.phase, Phase::Hooks);
        let half = w.downloaded(w.download_bytes / 2);
        assert!(half.is_none(), "downloads are over by now");
    }

    #[test]
    fn download_bytes_give_the_fraction() {
        let mut w = PacmanWatch::default();
        w.line("Total Download Size:    100.00 MiB");
        w.line(":: Retrieving packages...");
        let (f, d) = w.downloaded(50 * 1024 * 1024).unwrap();
        assert!((f - span(P_DOWNLOAD, 0.5)).abs() < 1e-9);
        assert_eq!(d, "52 MB of 105 MB");
    }
}
