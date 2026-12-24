//! A desktop notice with one button that does something (5.149).
//!
//! COSMIC draws no button of its own: pressing the notice, on screen or later
//! in the panel's list, is the button. So the words of every notice must say
//! what pressing it does.

use std::io::BufRead;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Pressed,
    /// Closed by the person, or taken back after nobody answered.
    Closed,
    /// The desktop did not take it: it can be tried another time.
    NotShown,
}

/// Text from outside (a device's or an app's name) for one line of a notice:
/// no control or direction characters, at most `max` letters.
pub fn one_line(s: &str, max: usize) -> String {
    let hidden = |c: char| matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffc}' | '\u{e0000}'..='\u{e007f}' | '\u{fffd}');
    let t: String = s.chars().take(4096).filter(|c| !hidden(*c)).map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() <= max {
        return t;
    }
    let cut: String = t.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// The body of a notice may hold markup: these letters are shown as they are.
pub fn no_markup(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Show a notice and wait for the answer. After `wait` it is taken back, so
/// none is left in the list that no longer does anything. `body` is markup.
/// `shown` runs once the desktop has it, before the answer: signing out while
/// it waits must not make it come back.
pub fn ask(icon: &str, title: &str, body: &str, button: &str, wait: Duration, shown: impl FnOnce()) -> Answer {
    let child = Command::new("notify-send")
        .args(["-a", "DiscoveryOS", "-i", icon, "-p", "-w", "-A", &format!("yes={button}"), "--", title, body])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return Answer::NotShown };
    let Some(out) = child.stdout.take() else { return Answer::NotShown };
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for l in std::io::BufReader::new(out).lines().map_while(|l| l.ok()) {
            let _ = tx.send(l.trim().to_string());
        }
    });
    // First the notice's number, then the button once it is pressed.
    let id = match rx.recv_timeout(Duration::from_secs(30)).ok().and_then(|l| l.parse::<u32>().ok()) {
        Some(id) => id,
        None => {
            let _ = child.kill();
            let _ = child.wait();
            return Answer::NotShown;
        }
    };
    shown();
    let answer = match rx.recv_timeout(wait) {
        Ok(l) if l == "yes" => Answer::Pressed,
        Ok(_) | Err(mpsc::RecvTimeoutError::Disconnected) => Answer::Closed,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            let _ = crate::util::run(&[
                "gdbus", "call", "--session", "--dest", "org.freedesktop.Notifications", "--object-path", "/org/freedesktop/Notifications",
                "--method", "org.freedesktop.Notifications.CloseNotification", &id.to_string(),
            ]);
            let _ = child.kill();
            Answer::Closed
        }
    };
    let _ = child.wait();
    answer
}

/// Start a program of the person's desktop on its own, so it stays when the
/// service that asked for it ends. With a unit name, a second one while the
/// first is still there is refused.
pub fn start(unit: Option<&str>, argv: &[&str]) -> bool {
    let name = unit.map(|u| format!("--unit={u}"));
    let mut a = vec!["systemd-run", "--user", "--quiet", "--collect"];
    a.extend(name.as_deref());
    a.push("--");
    a.extend_from_slice(argv);
    crate::util::run(&a).map(|o| o.code == 0).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_outside_are_harmless() {
        assert_eq!(one_line("HP LaserJet 4", 40), "HP LaserJet 4");
        assert_eq!(one_line("a\n\u{1b}[31mb\u{202e}c\u{200b}\0 d", 40), "a [31mbc d");
        let long = one_line(&"x".repeat(100_000), 40);
        assert_eq!(long.chars().count(), 40);
        assert!(long.ends_with('\u{2026}'));
        assert_eq!(one_line("\u{202e}\n", 40), "");
        assert_eq!(no_markup("<a href='x'>A&B</a>"), "&lt;a href='x'&gt;A&amp;B&lt;/a&gt;");
    }
}
