//! Answers for com.system76.PowerDaemon on the system bus, with the limit on
//! charging and nothing else, so that the switch in COSMIC's battery menu
//! works. COSMIC asks it for the power mode too, is told there is no such
//! thing here, and goes on to power-profiles-daemon as before.
//! Started by the bus when somebody asks, and gone half a minute later.
//! Who may ask: /usr/share/dbus-1/system.d/com.system76.PowerDaemon.conf.

use discovery_core::charge::Charging;
use discovery_core::util::{self, Result};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NAME: &str = "com.system76.PowerDaemon";
const QUIET: u64 = 30;

struct Limit {
    began: Instant,
    asked: Arc<AtomicU64>,
}

impl Limit {
    fn note(&self) {
        self.asked.store(self.began.elapsed().as_secs(), Ordering::Relaxed);
    }
}

#[zbus::interface(name = "com.system76.PowerDaemon")]
impl Limit {
    fn get_charge_thresholds(&self) -> zbus::fdo::Result<(u8, u8)> {
        self.note();
        Charging::here().get().ok_or_else(|| zbus::fdo::Error::NotSupported("this computer has no limit on charging that can be set".into()))
    }

    fn set_charge_thresholds(&self, thresholds: (u8, u8)) -> zbus::fdo::Result<()> {
        self.note();
        Charging::here().set(thresholds).map_err(|e| {
            eprintln!("charge limit: {e}");
            zbus::fdo::Error::Failed(e.to_string())
        })
    }
}

pub fn serve() -> Result<u8> {
    let (began, asked) = (Instant::now(), Arc::new(AtomicU64::new(0)));
    let bus = |e: zbus::Error| util::Error(format!("the system bus: {e}"));
    let _on = zbus::blocking::connection::Builder::system()
        .and_then(|b| b.name(NAME))
        .and_then(|b| b.serve_at("/com/system76/PowerDaemon", Limit { began, asked: asked.clone() }))
        .and_then(|b| b.build())
        .map_err(bus)?;
    while began.elapsed().as_secs() < asked.load(Ordering::Relaxed) + QUIET {
        std::thread::sleep(Duration::from_secs(5));
    }
    Ok(0)
}
