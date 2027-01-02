//! Bring a window that is open already to the front (5.187).
//!
//! On Wayland only the desktop's own taskbar may do that. COSMIC has a
//! protocol for such taskbars, and Local AI uses it the same way on its own
//! window. Where it is missing nothing happens, and the window stays as it was.

use cosmic::cctk::cosmic_protocols::toplevel_info::v1::client::zcosmic_toplevel_handle_v1::State;
use cosmic::cctk::cosmic_protocols::toplevel_management::v1::client::zcosmic_toplevel_manager_v1::ZcosmicToplelevelManagementCapabilitiesV1 as Can;
use cosmic::cctk::sctk::output::{OutputHandler, OutputState};
use cosmic::cctk::sctk::registry::{ProvidesRegistryState, RegistryState};
use cosmic::cctk::toplevel_info::{ToplevelInfoHandler, ToplevelInfoState};
use cosmic::cctk::toplevel_management::{ToplevelManagerHandler, ToplevelManagerState};
use cosmic::cctk::wayland_client::globals::registry_queue_init;
use cosmic::cctk::wayland_client::protocol::{wl_output::WlOutput, wl_seat};
use cosmic::cctk::wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use cosmic::cctk::wayland_protocols::ext::foreign_toplevel_list::v1::client::ext_foreign_toplevel_handle_v1::ExtForeignToplevelHandleV1;
use cosmic::cctk::{delegate_toplevel_info, delegate_toplevel_manager, sctk};

/// The app's window, out of its minimized state too. It takes a moment: not
/// to be called where the window is drawn.
pub fn bring(app: &str) -> bool {
    look(app).is_some()
}

fn look(app: &str) -> Option<()> {
    let conn = Connection::connect_to_env().ok()?;
    let (globals, mut queue) = registry_queue_init::<Windows>(&conn).ok()?;
    let qh = queue.handle();
    let registry = RegistryState::new(&globals);
    let manager = ToplevelManagerState::try_new(&registry, &qh)?;
    let info = ToplevelInfoState::try_new(&registry, &qh).filter(|i| i.cosmic_toplevel_info.is_some())?;
    let seat = globals.bind::<wl_seat::WlSeat, _, _>(&qh, 1..=1, ()).ok()?;
    let mut w = Windows { outputs: OutputState::new(&globals, &qh), registry, info, manager, can: false };
    // The list comes at once, how each window is only when the desktop gets
    // to it: two seconds at most.
    for _ in 0..50 {
        queue.roundtrip(&mut w).ok()?;
        if w.can && w.info.toplevels().any(|t| t.app_id == app) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    let found = w.info.toplevels().find(|t| w.can && t.app_id == app)?;
    let window = found.cosmic_toplevel.as_ref()?;
    if found.state.contains(&State::Minimized) {
        w.manager.manager.unset_minimized(window);
    }
    w.manager.manager.activate(window, &seat);
    // Heard by the desktop before this connection closes.
    queue.roundtrip(&mut w).ok().map(|_| ())
}

struct Windows {
    outputs: OutputState,
    registry: RegistryState,
    info: ToplevelInfoState,
    manager: ToplevelManagerState,
    can: bool,
}

impl ToplevelInfoHandler for Windows {
    fn toplevel_info_state(&mut self) -> &mut ToplevelInfoState {
        &mut self.info
    }
    fn new_toplevel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ExtForeignToplevelHandleV1) {}
    fn update_toplevel(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ExtForeignToplevelHandleV1) {}
    fn toplevel_closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &ExtForeignToplevelHandleV1) {}
}

impl ToplevelManagerHandler for Windows {
    fn toplevel_manager_state(&mut self) -> &mut ToplevelManagerState {
        &mut self.manager
    }
    fn capabilities(&mut self, _: &Connection, _: &QueueHandle<Self>, can: Vec<WEnum<Can>>) {
        self.can = can.contains(&WEnum::Value(Can::Activate));
    }
}

impl ProvidesRegistryState for Windows {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    sctk::registry_handlers!(OutputState);
}

// Only so that the news about screens has somewhere to go.
impl OutputHandler for Windows {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}
}

impl Dispatch<wl_seat::WlSeat, ()> for Windows {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: <wl_seat::WlSeat as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

sctk::delegate_output!(Windows);
sctk::delegate_registry!(Windows);
delegate_toplevel_info!(Windows);
delegate_toplevel_manager!(Windows);
