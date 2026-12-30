//! Where the mouse is, and what the box with the keyboard says, while the
//! person shows something once (discovery_core::localai_show).
//!
//! Wayland tells no app where the mouse is outside its own windows. The one
//! way is the protocol that recorders use to draw the mouse into a film
//! (ext-image-copy-capture's cursor session), which COSMIC has: it tells the
//! place alone, and no picture is asked for here. What is written comes from
//! the app itself, as a screen reader gets it. The keyboard is never read.
//! All of it begins with Start and ends with Done.

use crate::names::{self, At, THING};
use cosmic::cctk::screencopy::{CaptureCursorSession, CaptureFrame, CaptureSession, CaptureSource, FailureReason, Formats, Frame, ScreencopyCursorSessionData, ScreencopyCursorSessionDataExt, ScreencopyHandler, ScreencopyState};
use cosmic::cctk::sctk::output::{OutputHandler, OutputState};
use cosmic::cctk::sctk::registry::{ProvidesRegistryState, RegistryState};
use cosmic::cctk::wayland_client::globals::registry_queue_init;
use cosmic::cctk::wayland_client::protocol::{wl_callback, wl_output::WlOutput, wl_pointer, wl_seat};
use cosmic::cctk::wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use cosmic::cctk::{delegate_screencopy, sctk};
use discovery_core::localai_names::{tidy, whole};
use discovery_core::localai_show::{self, is_secret, Focus, Sight};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::blocking::MessageIterator;
use zbus::zvariant::OwnedValue;

/// Local AI's window can tell of the mouse and the boxes from now on.
pub fn ready() {
    localai_show::told_by(Box::new(Here(Mutex::new(None))));
}

struct Here(Mutex<Option<Watching>>);

struct Watching {
    over: Arc<AtomicBool>,
    mouse: Arc<Mutex<Option<(i32, i32)>>>,
    boxes: Option<Arc<Boxes>>,
    wake: (Connection, QueueHandle<Pointer>),
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Sight for Here {
    fn begin(&self) -> bool {
        self.end();
        let over = Arc::new(AtomicBool::new(false));
        let mouse = Arc::new(Mutex::new(None));
        let Some(wake) = follow_mouse(over.clone(), mouse.clone()) else { return false };
        // Without a word from the apps the pictures have to do.
        let boxes = Boxes::follow(over.clone());
        *held(&self.0) = Some(Watching { over, mouse, boxes, wake });
        true
    }

    fn mouse(&self) -> Option<(i32, i32)> {
        *held(&held(&self.0).as_ref()?.mouse)
    }

    fn focus(&self) -> Option<Focus> {
        let boxes = held(&self.0).as_ref()?.boxes.clone()?;
        boxes.now()
    }

    fn end(&self) {
        if let Some(w) = held(&self.0).take() {
            w.over.store(true, Ordering::Relaxed);
            // The thread waits for news of the mouse: this is some.
            w.wake.0.display().sync(&w.wake.1, ());
            let _ = w.wake.0.flush();
            if let Some(b) = w.boxes {
                let _ = b.ear.bus.clone().close();
            }
        }
    }
}

// ---------------------------------------------------------------- the mouse

struct Pointer {
    outputs: OutputState,
    registry: RegistryState,
    copies: ScreencopyState,
    mouse: Arc<Mutex<Option<(i32, i32)>>>,
}

/// Goes with each screen's session: which screen it is.
struct On {
    data: ScreencopyCursorSessionData,
    screen: WlOutput,
}

impl ScreencopyCursorSessionDataExt for On {
    fn screencopy_cursor_session_data(&self) -> &ScreencopyCursorSessionData {
        &self.data
    }
}

fn follow_mouse(over: Arc<AtomicBool>, mouse: Arc<Mutex<Option<(i32, i32)>>>) -> Option<(Connection, QueueHandle<Pointer>)> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Pointer>(&conn).ok()?;
    let qh = queue.handle();
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&qh, 1..=1, ()).ok()?;
    let copying = globals.contents().with_list(|l| ["ext_image_copy_capture_manager_v1", "ext_output_image_capture_source_manager_v1"].iter().all(|w| l.iter().any(|g| g.interface == *w)));
    if !copying {
        return None;
    }
    let mut p = Pointer { outputs: OutputState::new(&globals, &qh), registry: RegistryState::new(&globals), copies: ScreencopyState::new(&globals, &qh), mouse };
    // The screens, and where each one is.
    queue.roundtrip(&mut p).ok()?;
    queue.roundtrip(&mut p).ok()?;
    let pointer = seat.get_pointer(&qh, ());
    let sessions: Vec<CaptureCursorSession> = p.outputs.outputs().filter_map(|o| p.copies.capturer().create_cursor_session(&CaptureSource::Output(o.clone()), &pointer, &qh, On { data: Default::default(), screen: o }).ok()).collect();
    if sessions.is_empty() {
        return None;
    }
    queue.roundtrip(&mut p).ok()?;
    let wake = (conn, qh);
    std::thread::spawn(move || {
        let _keep = sessions;
        while !over.load(Ordering::Relaxed) && queue.blocking_dispatch(&mut p).is_ok() {}
        *held(&p.mouse) = None;
    });
    Some(wake)
}

/// From the screen's own dots to points of the desktop.
fn on_desktop(at: (i32, i32), dots: (i32, i32), place: (i32, i32), size: (i32, i32)) -> (i32, i32) {
    let k = |a: i32, dots: i32, size: i32| if dots > 0 { (a as f64 * size as f64 / dots as f64).round() as i32 } else { a };
    (place.0 + k(at.0, dots.0, size.0), place.1 + k(at.1, dots.1, size.1))
}

impl ScreencopyHandler for Pointer {
    fn screencopy_state(&mut self) -> &mut ScreencopyState {
        &mut self.copies
    }
    fn cursor_position(&mut self, _: &Connection, _: &QueueHandle<Self>, s: &CaptureCursorSession, x: i32, y: i32) {
        let Some(i) = s.data::<On>().and_then(|on| self.outputs.info(&on.screen)) else { return };
        let (Some(place), Some(size)) = (i.logical_position, i.logical_size) else { return };
        let mode = i.modes.iter().find(|m| m.current).map(|m| m.dimensions).unwrap_or(size);
        // A screen that stands upright still counts its dots lying down.
        let dots = if (mode.0 > mode.1) == (size.0 > size.1) { mode } else { (mode.1, mode.0) };
        *held(&self.mouse) = Some(on_desktop((x, y), dots, place, size));
    }
    // No picture is ever asked for.
    fn init_done(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &CaptureSession, _: &Formats) {}
    fn stopped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &CaptureSession) {}
    fn ready(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &CaptureFrame, _: Frame) {}
    fn failed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &CaptureFrame, _: WEnum<FailureReason>) {}
}

impl ProvidesRegistryState for Pointer {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    sctk::registry_handlers!(OutputState);
}

impl OutputHandler for Pointer {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl Dispatch<wl_seat::WlSeat, ()> for Pointer {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: <wl_seat::WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_pointer::WlPointer, ()> for Pointer {
    fn event(_: &mut Self, _: &wl_pointer::WlPointer, _: <wl_pointer::WlPointer as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}
impl Dispatch<wl_callback::WlCallback, ()> for Pointer {
    fn event(_: &mut Self, _: &wl_callback::WlCallback, _: <wl_callback::WlCallback as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

sctk::delegate_output!(Pointer);
sctk::delegate_registry!(Pointer);
delegate_screencopy!(Pointer);

// ---------------------------------------------------------------- the boxes

/// The box that has the keyboard, as its app tells it.
struct Boxes {
    ear: names::Ear,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    at: Option<At>,
    focus: Option<Focus>,
    read: Option<Instant>,
}

const PASSWORD: u32 = 40;
const TERMINAL: u32 = 60;
const EDITABLE: u32 = 7;
const FOCUSED: u32 = 12;
/// Longer texts are read this far.
const MOST_READ: i32 = 6000;

impl Boxes {
    fn follow(over: Arc<AtomicBool>) -> Option<Arc<Boxes>> {
        let ear = names::listen().ok()?;
        let _ = ear.bus.call_method(Some(names::REGISTRY), "/org/a11y/atspi/registry", Some(names::REGISTRY), "RegisterEvent", &("object:text-changed", Vec::<String>::new(), ""));
        let rule = zbus::MatchRule::builder().msg_type(zbus::message::Type::Signal).interface("org.a11y.atspi.Event.Object").ok()?.build();
        let news = MessageIterator::for_match_rule(rule, &ear.bus, Some(512)).ok()?;
        let b = Arc::new(Boxes { ear, now: Default::default() });
        let me = b.clone();
        std::thread::spawn(move || {
            for m in news {
                if over.load(Ordering::Relaxed) {
                    return;
                }
                if let Ok(m) = m {
                    me.heard(&m);
                }
            }
        });
        Some(b)
    }

    fn heard(&self, m: &zbus::Message) {
        let h = m.header();
        let (Some(who), Some(path), Some(member)) = (h.sender(), h.path(), h.member()) else { return };
        let at: At = (who.to_string(), path.to_owned().into());
        let body = m.body();
        // What was typed stands in some of these too; only the kind is read.
        let Ok((kind, on, _, _, _)) = body.deserialize::<(String, i32, i32, OwnedValue, OwnedValue)>().or_else(|_| body.deserialize::<(String, i32, i32, OwnedValue, std::collections::HashMap<String, OwnedValue>)>().map(|(a, b, c, d, _)| (a, b, c, d, OwnedValue::from(0u32)))) else { return };
        match member.as_str() {
            "StateChanged" if kind == "focused" && on == 1 => {
                let f = self.look(&at);
                let mut n = held(&self.now);
                (n.at, n.focus, n.read) = (Some(at), f, Some(Instant::now()));
            }
            "StateChanged" if kind == "focused" => {
                let mut n = held(&self.now);
                if n.at.as_ref() == Some(&at) {
                    *n = Now::default();
                }
            }
            "TextChanged" => {
                if held(&self.now).at.as_ref() == Some(&at) {
                    self.again(&at);
                }
            }
            _ => {}
        }
    }

    /// What this box is, and what it says. A password box is known by its
    /// kind or its name before anything in it is asked for.
    fn look(&self, at: &At) -> Option<Focus> {
        let role: u32 = self.ear.ask(at, THING, "GetRole", &())?;
        let name = self.ear.name(at).unwrap_or_default();
        let secret = role == PASSWORD || is_secret(&whole(&name));
        let state = self.ear.state(at);
        if !secret && (role == TERMINAL || state >> EDITABLE & 1 == 0) {
            return None;
        }
        let id = format!("{}{}", at.0, at.1.as_str());
        Some(Focus { id, name: tidy(&name), text: if secret { None } else { self.text(at) }, secret })
    }

    fn text(&self, at: &At) -> Option<String> {
        // Browsers give nothing at all when asked for more than there is.
        const TEXT: &str = "org.a11y.atspi.Text";
        let long: Option<OwnedValue> = self.ear.ask(at, "org.freedesktop.DBus.Properties", "Get", &(TEXT, "CharacterCount"));
        let long = long.and_then(|v| i32::try_from(v).ok()).map_or(-1, |n| n.min(MOST_READ));
        let t: String = self.ear.ask(at, TEXT, "GetText", &(0i32, long))?;
        Some(t.chars().filter(|c| *c != '\u{fffc}').take(MOST_READ as usize).collect())
    }

    /// Read it once more, unless it is a password box now, or was one.
    fn again(&self, at: &At) {
        let secret = held(&self.now).focus.as_ref().is_none_or(|f| f.secret);
        let f = if secret { None } else { self.look(at) };
        let mut n = held(&self.now);
        if n.at.as_ref() == Some(at) {
            n.read = Some(Instant::now());
            if !secret {
                n.focus = f;
            }
        }
    }

    fn now(&self) -> Option<Focus> {
        let old = {
            let n = held(&self.now);
            n.at.clone().filter(|_| n.read.is_none_or(|r| r.elapsed() > Duration::from_millis(500)))
        };
        // Some apps don't tell of each change.
        if let Some(at) = old {
            if self.ear.state(&at) >> FOCUSED & 1 == 1 {
                self.again(&at);
            } else {
                held(&self.now).read = Some(Instant::now());
            }
        }
        held(&self.now).focus.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_on_a_screen_becomes_one_on_the_desktop() {
        assert_eq!(on_desktop((1720, 700), (3440, 1440), (0, 0), (3440, 1440)), (1720, 700));
        assert_eq!(on_desktop((1920, 1080), (3840, 2160), (3440, 100), (1920, 1080)), (4400, 640));
    }
}
