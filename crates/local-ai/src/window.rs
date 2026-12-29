//! Local AI's own window, put away and brought back (5.158).
//!
//! A Wayland window may minimize itself but never bring itself back: only the
//! desktop's own taskbar may. COSMIC has a protocol for such taskbars, open to
//! every app outside a sandbox, and Local AI uses it on its own window alone:
//! out of the way while it works on the screen, back when it's done. Where
//! that protocol is missing the functions say false, and the window is closed
//! and opened again instead, as before.

use cosmic::cctk::cosmic_protocols::toplevel_info::v1::client::zcosmic_toplevel_handle_v1::{State, ZcosmicToplevelHandleV1};
use cosmic::cctk::cosmic_protocols::toplevel_management::v1::client::zcosmic_toplevel_manager_v1::{ZcosmicToplelevelManagementCapabilitiesV1 as Can, ZcosmicToplevelManagerV1};
use cosmic::cctk::sctk::output::{OutputHandler, OutputState};
use cosmic::cctk::sctk::registry::{ProvidesRegistryState, RegistryState};
use cosmic::cctk::toplevel_info::{ToplevelInfo, ToplevelInfoHandler, ToplevelInfoState};
use cosmic::cctk::toplevel_management::{ToplevelManagerHandler, ToplevelManagerState};
use cosmic::cctk::wayland_client::globals::registry_queue_init;
use cosmic::cctk::wayland_client::protocol::{wl_output::WlOutput, wl_seat};
use cosmic::cctk::wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use cosmic::cctk::wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1;
use cosmic::cctk::{delegate_toplevel_info, delegate_toplevel_manager, sctk};
use std::sync::Mutex;

/// The title of the one window this is about (the small window for
/// highlighted words is Local AI's too, and stays where it is).
pub const TITLE: &str = "Local AI";

/// What is needed to move the window, and how it stands.
struct Hold {
    conn: Connection,
    manager: ZcosmicToplevelManagerV1,
    seat: wl_seat::WlSeat,
    window: Option<(ExtForeignToplevelHandleV1, ZcosmicToplevelHandleV1)>,
    down: bool,
    /// The window the person was in last, of whatever app.
    last: Option<(ExtForeignToplevelHandleV1, ZcosmicToplevelHandleV1)>,
    can: bool,
}

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);

fn with<T>(f: impl FnOnce(&mut Hold) -> Option<T>) -> Option<T> {
    f(HOLD.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?)
}

/// Is the window minimized, by whomever?
pub fn is_down() -> bool {
    with(|h| Some(h.down && h.window.is_some())).unwrap_or(false)
}

/// Can the window be minimized and brought back here?
pub fn can() -> bool {
    with(|h| (h.can && h.window.is_some()).then_some(())).is_some()
}

/// Minimize the window. False: it can't be, here.
pub fn put_down() -> bool {
    with(|h| {
        let (_, w) = h.window.as_ref().filter(|_| h.can)?;
        h.manager.set_minimized(w);
        h.conn.flush().ok()
    })
    .is_some()
}

/// Bring the window back, in front and with the keyboard. False: it can't be, here.
pub fn bring_up() -> bool {
    with(|h| {
        let (_, w) = h.window.as_ref().filter(|_| h.can)?;
        h.manager.unset_minimized(w);
        h.manager.activate(w, &h.seat);
        h.conn.flush().ok()
    })
    .is_some()
}

/// Give the keyboard back to the window the person was in last. The panel
/// keeps it after its popup is gone, and a job's keys would go nowhere.
pub fn back_to_last() {
    with(|h| {
        let (_, w) = h.last.as_ref().filter(|_| h.can)?;
        h.manager.activate(w, &h.seat);
        h.conn.flush().ok()
    });
}

/// Follow the window for as long as Local AI runs. `moved` hears each time it
/// was minimized (true) or came back (false), whoever did it.
pub fn follow(moved: impl FnMut(bool) + Send + 'static) {
    std::thread::spawn(move || {
        let _ = watch(Box::new(moved));
        // The desktop is gone, or has no such protocol.
        *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = None;
    });
}

fn watch(moved: Box<dyn FnMut(bool) + Send>) -> Option<()> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Watch>(&conn).ok()?;
    let qh = queue.handle();
    let registry = RegistryState::new(&globals);
    let manager = ToplevelManagerState::try_new(&registry, &qh)?;
    let info = ToplevelInfoState::try_new(&registry, &qh).filter(|i| i.cosmic_toplevel_info.is_some())?;
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&qh, 1..=1, ()).ok()?;
    let hold = Hold { conn: conn.clone(), manager: manager.manager.clone(), seat, window: None, last: None, down: false, can: false };
    let mut w = Watch { outputs: OutputState::new(&globals, &qh), info, registry, manager, moved };
    *HOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(hold);
    loop {
        queue.blocking_dispatch(&mut w).ok()?;
    }
}

struct Watch {
    outputs: OutputState,
    registry: RegistryState,
    info: ToplevelInfoState,
    manager: ToplevelManagerState,
    moved: Box<dyn FnMut(bool) + Send>,
}

impl Watch {
    fn seen(&mut self, t: &ExtForeignToplevelHandleV1) {
        let Some(ToplevelInfo { app_id, title, state, cosmic_toplevel: Some(handle), .. }) = self.info.info(t) else { return };
        let mine = app_id == crate::app::APP_ID && title == TITLE;
        let down = state.contains(&State::Minimized);
        let active = state.contains(&State::Activated);
        let changed = with(|h| {
            if active {
                h.last = Some((t.clone(), handle.clone()));
            }
            let known = h.window.as_ref().is_some_and(|(k, _)| k == t);
            if !known {
                if mine {
                    h.window = Some((t.clone(), handle.clone()));
                    h.down = down;
                }
                return None;
            }
            (std::mem::replace(&mut h.down, down) != down).then_some(())
        });
        if changed.is_some() {
            (self.moved)(down);
        }
    }
}

impl ToplevelInfoHandler for Watch {
    fn toplevel_info_state(&mut self) -> &mut ToplevelInfoState {
        &mut self.info
    }
    fn new_toplevel(&mut self, _: &Connection, _: &QueueHandle<Self>, t: &ExtForeignToplevelHandleV1) {
        self.seen(t);
    }
    fn update_toplevel(&mut self, _: &Connection, _: &QueueHandle<Self>, t: &ExtForeignToplevelHandleV1) {
        self.seen(t);
    }
    fn toplevel_closed(&mut self, _: &Connection, _: &QueueHandle<Self>, t: &ExtForeignToplevelHandleV1) {
        with(|h| {
            if h.window.as_ref().is_some_and(|(k, _)| k == t) {
                h.window = None;
                h.down = false;
            }
            h.last.take_if(|(k, _)| k == t);
            Some(())
        });
    }
}

impl ToplevelManagerHandler for Watch {
    fn toplevel_manager_state(&mut self) -> &mut ToplevelManagerState {
        &mut self.manager
    }
    fn capabilities(&mut self, _: &Connection, _: &QueueHandle<Self>, can: Vec<WEnum<Can>>) {
        let all = [Can::Minimize, Can::Activate].iter().all(|c| can.contains(&WEnum::Value(*c)));
        with(|h| {
            h.can = all;
            Some(())
        });
    }
}

impl ProvidesRegistryState for Watch {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    sctk::registry_handlers!(OutputState);
}

// Only so that the window's news about screens has somewhere to go.
impl OutputHandler for Watch {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl Dispatch<wl_seat::WlSeat, ()> for Watch {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: <wl_seat::WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

sctk::delegate_output!(Watch);
sctk::delegate_registry!(Watch);
delegate_toplevel_info!(Watch);
delegate_toplevel_manager!(Watch);
