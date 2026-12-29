//! Moving the pointer for Local AI's "Use the computer" (build 5.159).
//!
//! ydotool's own way to a place goes by the top left corner of the screen
//! each time. On the way there the pointer crosses other windows: with "focus
//! follows the pointer" on they take the keyboard, menus that open on hover
//! change, and something being dragged is dragged through the corner. So the
//! corner is used only when it isn't known where the pointer is; after that
//! it goes straight there, in a few small moves, as a hand does.

use std::sync::Mutex;
use std::time::Duration;

/// Sends the moves and presses (ydotool, or a stand-in in tests).
pub type Send<'a> = &'a dyn Fn(&[&str]) -> Result<(), String>;

/// Where the pointer is, when that's known.
#[derive(Default)]
pub struct Pointer(Mutex<Option<(i32, i32)>>);

/// The moves from one place to another, slower at the end.
pub fn way(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let (dx, dy) = ((to.0 - from.0) as f64, (to.1 - from.1) as f64);
    let far = dx.hypot(dy);
    if far < 1.0 {
        return vec![];
    }
    let n = (far / 90.0).ceil().clamp(2.0, 10.0) as i32;
    let (mut out, mut at) = (Vec::new(), (0, 0));
    for i in 1..=n {
        let t = 1.0 - (1.0 - i as f64 / n as f64).powi(2);
        let next = ((dx * t).round() as i32, (dy * t).round() as i32);
        if next != at {
            out.push((next.0 - at.0, next.1 - at.1));
        }
        at = next;
    }
    out
}

fn pause(ms: u64) {
    if !cfg!(test) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

impl Pointer {
    /// The person moved their mouse, or it may be elsewhere for another reason.
    pub fn lost(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn go(&self, send: Send, to: (i32, i32)) -> Result<(), String> {
        let mut at = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let from = at.take();
        match from {
            None => send(&["mousemove", "--absolute", "-x", &to.0.to_string(), "-y", &to.1.to_string()])?,
            Some(from) => {
                let mut moves = way(from, to);
                if moves.is_empty() {
                    // Something new may have come up under it, which only
                    // notices a pointer that moves.
                    let d = if to.0 > 1 { -1 } else { 1 };
                    moves = vec![(d, 0), (-d, 0)];
                }
                for (dx, dy) in moves {
                    send(&["mousemove", "-x", &dx.to_string(), "-y", &dy.to_string()])?;
                    pause(8);
                }
            }
        }
        *at = Some(to);
        Ok(())
    }

    /// Press the button here, move there, let go. Apps begin a drag only once
    /// the pointer has moved a little with the button down, and take what is
    /// dropped only when it has come to rest over them.
    pub fn drag(&self, send: Send, from: (i32, i32), to: (i32, i32)) -> Result<(), String> {
        self.go(send, from)?;
        pause(120);
        send(&["click", "0x40"])?;
        pause(180);
        let nudge = |a: i32, b: i32| (b - a).signum() * (b - a).abs().min(6);
        let near = (from.0 + nudge(from.0, to.0), from.1 + nudge(from.1, to.1));
        let went = self.go(send, near).and_then(|()| {
            pause(80);
            self.go(send, to)
        });
        pause(250);
        // Let go whatever happened, or the button stays down.
        send(&["click", "0x80"]).and(went)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn it_goes_straight_there_and_arrives() {
        for (a, b) in [((0, 0), (1919, 1079)), ((500, 500), (497, 503)), ((900, 20), (30, 1400)), ((5, 5), (6, 5))] {
            let w = way(a, b);
            assert_eq!(w.iter().fold(a, |p, d| (p.0 + d.0, p.1 + d.1)), b);
            assert!(w.len() <= 10 && !w.contains(&(0, 0)));
        }
        assert!(way((7, 7), (7, 7)).is_empty());
    }

    #[test]
    fn a_drag_never_passes_the_corner_and_always_lets_go() {
        let sent = RefCell::new(Vec::<String>::new());
        let send = |a: &[&str]| {
            sent.borrow_mut().push(a.join(" "));
            Ok(())
        };
        let p = Pointer::default();
        p.drag(&send, (100, 100), (400, 300)).unwrap();
        let s = sent.borrow().clone();
        assert_eq!((s[0].as_str(), s[1].as_str(), s.last().unwrap().as_str()), ("mousemove --absolute -x 100 -y 100", "click 0x40", "click 0x80"));
        assert!(s[2..].iter().all(|l| !l.contains("absolute")));
        assert_eq!(s[2], "mousemove -x 5 -y 5");
        // It broke halfway: the button comes up, and the next move is by the corner.
        sent.borrow_mut().clear();
        p.lost();
        let bad = |a: &[&str]| {
            sent.borrow_mut().push(a.join(" "));
            if a.contains(&"0x40") || a[0] == "click" || sent.borrow().len() < 4 { Ok(()) } else { Err("gone".to_string()) }
        };
        assert!(p.drag(&bad, (100, 100), (400, 300)).is_err());
        assert_eq!(sent.borrow().last().unwrap(), "click 0x80");
        sent.borrow_mut().clear();
        p.go(&send, (9, 9)).unwrap();
        assert!(sent.borrow()[0].contains("--absolute"));
    }
}
