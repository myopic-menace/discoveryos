//! Which windows are open and which one has the keyboard, for Local AI's "Use
//! the computer" (build 5.159). The desktop tells the app (crates/local-ai,
//! window.rs), which hands it on here: before, this was guessed from the last
//! step, and words could land in the wrong window.

use std::sync::OnceLock;

/// An open window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Win {
    /// Stays the same for as long as the window is open.
    pub id: String,
    /// The app's own id ("org.mozilla.firefox").
    pub app: String,
    pub title: String,
    /// It has the keyboard.
    pub front: bool,
    /// Minimized.
    pub down: bool,
    /// Its place on the desktop, in points, where that is known.
    pub place: Option<(i32, i32, i32, i32)>,
    /// It is a terminal: nothing is typed there.
    pub terminal: bool,
    /// It is a browser: a file chosen there goes out.
    pub web: bool,
    /// It isn't an app a person opens, but something one put up: the window
    /// for choosing a file, a question.
    pub dialog: bool,
}

/// What can tell of the windows, and bring one to the front.
pub trait Windows: Send + Sync {
    /// None: the desktop doesn't say.
    fn open(&self) -> Option<Vec<Win>>;
    fn bring(&self, id: &str) -> bool;
}

static HERE: OnceLock<Box<dyn Windows>> = OnceLock::new();

/// The app says who tells of the windows.
pub fn told_by(w: Box<dyn Windows>) {
    let _ = HERE.set(w);
}

pub fn open() -> Option<Vec<Win>> {
    HERE.get()?.open()
}

/// Bring a window to the front, with the keyboard, and wait until it is.
pub fn bring(id: &str) -> bool {
    let Some(h) = HERE.get().filter(|h| h.bring(id)) else { return false };
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        if h.open().is_some_and(|w| w.iter().any(|w| w.id == id && w.front)) {
            return true;
        }
    }
    false
}
