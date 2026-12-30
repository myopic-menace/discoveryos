//! Reads what the window in front tells a screen reader: its buttons, links
//! and boxes with their names and places (AT-SPI, over D-Bus). Local AI uses
//! it while it works on the screen, to press a button by its name
//! (discovery_core::localai_names). Apps only make the list while somebody
//! listens, so listening starts with the first look of a job and ends with it.

use discovery_core::localai_names::{self, kind_of, tidy, whole, Named, Names};
use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use zbus::blocking::{connection::Builder, Connection};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue};

<<<<<<< HEAD
pub(crate) const THING: &str = "org.a11y.atspi.Accessible";
pub(crate) const REGISTRY: &str = "org.a11y.atspi.Registry";
=======
const THING: &str = "org.a11y.atspi.Accessible";
const REGISTRY: &str = "org.a11y.atspi.Registry";
>>>>>>> origin/main

/// A long page has thousands of parts. After this long, or this many, what
/// was found so far has to do.
const LONGEST: Duration = Duration::from_millis(1500);
const MOST_SEEN: usize = 4000;
/// More than the model is told of; the rest is sorted out later.
const MOST_KEPT: usize = 400;

/// Bits of a thing's state.
const ACTIVE: u32 = 1;
const CHECKED: u32 = 4;
const PRESSED: u32 = 20;
const SELECTED: u32 = 23;
const FOCUSED: u32 = 12;
const SENSITIVE: u32 = 24;
const SHOWING: u32 = 25;

<<<<<<< HEAD
pub(crate) type At = (String, OwnedObjectPath);

pub(crate) struct Ear {
    pub(crate) bus: Connection,
=======
type At = (String, OwnedObjectPath);

struct Ear {
    bus: Connection,
>>>>>>> origin/main
    /// Where each thing of the last list is, by its number, with its name.
    last: Vec<(At, String)>,
    window: Option<At>,
    /// The part of it that is the window on the screen: where it begins, and
    /// its size.
    shown: (i32, i32, i32, i32),
    /// It has only just begun to listen: apps need a moment.
    new: bool,
}

struct Reader(Mutex<Option<Ear>>);

/// Local AI's window can tell of names from now on.
pub fn ready() {
    localai_names::told_by(Box::new(Reader(Mutex::new(None))));
}

<<<<<<< HEAD
pub(crate) fn listen() -> zbus::Result<Ear> {
=======
fn listen() -> zbus::Result<Ear> {
>>>>>>> origin/main
    let session = Connection::session()?;
    let addr: String = session.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.a11y.Bus"), "GetAddress", &())?.body().deserialize()?;
    let bus = Builder::address(addr.as_str())?.method_timeout(Duration::from_millis(700)).build()?;
    // Somebody listens: that is what makes apps tell. It ends by itself when
    // this connection does.
    for what in ["window:activate", "object:state-changed:focused", "document:load-complete"] {
        let _ = bus.call_method(Some(REGISTRY), "/org/a11y/atspi/registry", Some(REGISTRY), "RegisterEvent", &(what, Vec::<String>::new(), ""));
    }
    Ok(Ear { bus, last: Vec::new(), window: None, shown: (0, 0, 0, 0), new: true })
}

impl Ear {
<<<<<<< HEAD
    pub(crate) fn ask<B: serde::Serialize + DynamicType, T: serde::de::DeserializeOwned + zbus::zvariant::Type>(&self, at: &At, iface: &str, method: &str, body: &B) -> Option<T> {
        self.bus.call_method(Some(at.0.as_str()), at.1.as_str(), Some(iface), method, body).ok()?.body().deserialize::<T>().ok()
    }
    pub(crate) fn name(&self, at: &At) -> Option<String> {
=======
    fn ask<B: serde::Serialize + DynamicType, T: serde::de::DeserializeOwned + zbus::zvariant::Type>(&self, at: &At, iface: &str, method: &str, body: &B) -> Option<T> {
        self.bus.call_method(Some(at.0.as_str()), at.1.as_str(), Some(iface), method, body).ok()?.body().deserialize::<T>().ok()
    }
    fn name(&self, at: &At) -> Option<String> {
>>>>>>> origin/main
        let v: OwnedValue = self.ask(at, "org.freedesktop.DBus.Properties", "Get", &(THING, "Name"))?;
        String::try_from(v).ok()
    }
    fn inside(&self, at: &At) -> Vec<At> {
        self.ask(at, THING, "GetChildren", &()).unwrap_or_default()
    }
<<<<<<< HEAD
    pub(crate) fn state(&self, at: &At) -> u64 {
=======
    fn state(&self, at: &At) -> u64 {
>>>>>>> origin/main
        let s: Vec<u32> = self.ask(at, THING, "GetState", &()).unwrap_or_default();
        s.first().copied().unwrap_or(0) as u64 | (s.get(1).copied().unwrap_or(0) as u64) << 32
    }
    /// Its place in its window.
    fn place(&self, at: &At) -> Option<(i32, i32, i32, i32)> {
        let ((x, y, w, h),): ((i32, i32, i32, i32),) = self.ask(at, "org.a11y.atspi.Component", "GetExtents", &(1u32,))?;
        Some((x, y, w, h))
    }

    /// The window with the keyboard, by its own word and by its title.
    fn window(&self, title: &str) -> Option<At> {
        let root: At = (REGISTRY.into(), OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root").ok()?);
        let want = plain(title);
        for app in self.inside(&root) {
            for w in self.inside(&app) {
                if self.state(&w) >> ACTIVE & 1 == 1 && self.name(&w).is_some_and(|n| plain(&n) == want) {
                    return Some(w);
                }
            }
        }
        None
    }

<<<<<<< HEAD
    /// The part of this window that shows on the screen: a shadow can be
    /// counted in, and then it is the part inside of just that size.
    fn fitting(&self, window: &At, size: (i32, i32)) -> Option<(i32, i32, i32, i32)> {
        let whole = self.place(window)?;
        let near = |p: &(i32, i32, i32, i32)| (p.2 - size.0).abs() <= 2 && (p.3 - size.1).abs() <= 2;
        if near(&whole) || whole.2 <= size.0 || whole.3 <= size.1 {
            return Some(whole);
        }
        let (mut todo, mut asked) = (std::collections::VecDeque::from([window.clone()]), 0);
        while let Some(at) = todo.pop_front() {
            for next in self.inside(&at) {
                asked += 1;
                if asked > 80 {
                    return Some(whole);
                }
                if let Some(p) = self.place(&next).filter(near) {
                    return Some(p);
                }
                todo.push_back(next);
            }
        }
        Some(whole)
    }

=======
>>>>>>> origin/main
    /// The things at a place, the innermost first: down to the last one that
    /// says it lies there, and up again through what holds it.
    fn under(&self, x: f64, y: f64) -> Option<(Vec<Named>, (i32, i32))> {
        const PLACE: &str = "org.a11y.atspi.Component";
        let window = self.window.clone()?;
        let (l, t, wide, high) = self.shown;
        let (px, py) = (l + (x * wide as f64) as i32, t + (y * high as f64) as i32);
        let began = Instant::now();
        let mut at = window.clone();
        for _ in 0..60 {
            let Some((next,)) = self.ask::<_, (At,)>(&at, PLACE, "GetAccessibleAtPoint", &(px, py, 1u32)) else { break };
            if next == at || next.1.as_str().ends_with("/null") || began.elapsed() > LONGEST {
                break;
            }
            at = next;
        }
        let mut out = Vec::new();
        for _ in 0..60 {
            if began.elapsed() > LONGEST {
                break;
            }
            // Alerts, dialogs and the windows that ask are told as such.
            let role: u32 = self.ask(&at, THING, "GetRole", &()).unwrap_or(0);
            if let Some(kind) = if matches!(role, 2 | 16) { Some(localai_names::ASKS) } else { kind_of(role) } {
                let all = self.name(&at).unwrap_or_default();
                out.push(Named { n: 0, kind, name: tidy(&all), whole: whole(&all), ..Default::default() });
            }
            if at == window {
                break;
            }
            let up: Option<OwnedValue> = self.ask(&at, "org.freedesktop.DBus.Properties", "Get", &(THING, "Parent"));
            match up.and_then(|v| At::try_from(v).ok()) {
                Some(p) if !p.1.as_str().ends_with("/null") => at = p,
                _ => break,
            }
        }
        Some((out, (wide, high)))
    }

    fn list(&mut self, title: &str, shown: (i32, i32)) -> Option<(Vec<Named>, (i32, i32))> {
        self.last.clear();
        self.window = None;
        let window = self.window(title)?;
        let mut whole_window = self.place(&window)?;
        let near = |p: (i32, i32, i32, i32)| (p.2 - shown.0).abs() <= 2 && (p.3 - shown.1).abs() <= 2;
        let mut found = near(whole_window) || whole_window.2 <= shown.0 || whole_window.3 <= shown.1;
        let (mut out, mut last) = (Vec::new(), Vec::new());
        let (began, mut seen) = (Instant::now(), HashSet::new());
        let mut todo = vec![window.clone()];
        while let Some(at) = todo.pop() {
            if began.elapsed() > LONGEST || seen.len() > MOST_SEEN || out.len() >= MOST_KEPT {
                break;
            }
            if !seen.insert(at.clone()) {
                continue;
            }
            let state = self.state(&at);
            // What doesn't show is left out with everything in it, such as
            // the pages of the other tabs.
            if at != window && state >> SHOWING & 1 == 0 {
                continue;
            }
            let role: u32 = self.ask(&at, THING, "GetRole", &()).unwrap_or(0);
            let kind = kind_of(role);
            // Bigger than it shows: the shadow is counted in. The part inside
            // of just the right size is the window.
            let place = if kind.is_some() || !found { self.place(&at) } else { None };
            if let Some(p) = place.filter(|p| !found && near(*p)) {
                (whole_window, found) = (p, true);
            }
            if let (Some(kind), Some((x, y, w, h))) = (kind, place) {
                let all = self.name(&at).unwrap_or_default();
                let name = tidy(&all);
                let is = |b: u32| state >> b & 1 == 1;
                let on = match kind {
                    "tick box" | "choice" => Some(is(CHECKED)),
                    "switch" => Some(is(CHECKED) || is(PRESSED)),
                    "tab" | "row" => Some(is(SELECTED)),
                    _ => None,
                };
                out.push(Named { n: out.len() + 1, kind, name: name.clone(), whole: whole(&all), chosen: is(FOCUSED), on, off: !is(SENSITIVE), place: (x, y, w, h) });
                last.push((at.clone(), name));
            }
            // The first is to be next, so that the list goes down the page.
            todo.extend(self.inside(&at).into_iter().rev());
        }
        let (l, t, wide, high) = whole_window;
        for n in &mut out {
            n.place.0 -= l;
            n.place.1 -= t;
        }
        self.last = last;
        self.window = Some(window);
        self.shown = whole_window;
        Some((out, (wide, high)))
    }
}

/// Titles as both tell them: without marks for direction, and dots.
fn plain(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

impl Names for Reader {
    fn begin(&self) {
        let mut hold = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if hold.is_none() {
            *hold = listen().ok();
        }
    }

    fn read(&self, title: &str, shown: (i32, i32)) -> Option<(Vec<Named>, (i32, i32))> {
        self.begin();
        let mut hold = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let ear = hold.as_mut()?;
        let new = std::mem::take(&mut ear.new);
        let got = ear.list(title, shown);
        if new && got.as_ref().is_none_or(|g| g.0.is_empty()) {
            // Apps take a moment to begin telling.
            std::thread::sleep(Duration::from_millis(900));
            return ear.list(title, shown);
        }
        got
    }

    fn again(&self, n: usize) -> Option<((i32, i32, i32, i32), (i32, i32))> {
        let hold = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let ear = hold.as_ref()?;
        let (at, name) = ear.last.get(n.checked_sub(1)?)?;
        if ear.state(at) >> SHOWING & 1 == 0 || tidy(&ear.name(at)?) != *name {
            return None;
        }
        let (l, t, w, h) = ear.shown;
        let p = ear.place(at)?;
        Some(((p.0 - l, p.1 - t, p.2, p.3), (w, h)))
    }

    fn under(&self, x: f64, y: f64) -> Option<(Vec<Named>, (i32, i32))> {
        let hold = self.0.lock().unwrap_or_else(|e| e.into_inner());
        hold.as_ref().and_then(|e| e.under(x, y))
    }

<<<<<<< HEAD
    fn follow(&self, title: &str, size: (i32, i32)) {
        // Finding the window takes a moment; what is asked meanwhile needn't
        // wait for it, so it is looked for on an ear of its own.
        let bus = {
            let mut hold = self.0.lock().unwrap_or_else(|e| e.into_inner());
            if hold.is_none() {
                *hold = listen().ok();
            }
            let Some(ear) = hold.as_mut() else { return };
            (ear.window, ear.last) = (None, Vec::new());
            ear.bus.clone()
        };
        let own = Ear { bus, last: Vec::new(), window: None, shown: (0, 0, 0, 0), new: false };
        let Some((window, shown)) = own.window(title).and_then(|w| Some((w.clone(), own.fitting(&w, size)?))) else { return };
        if let Some(ear) = self.0.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            (ear.window, ear.shown) = (Some(window), shown);
        }
    }

=======
>>>>>>> origin/main
    fn rest(&self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}
