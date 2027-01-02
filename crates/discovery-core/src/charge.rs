//! The limit on charging: a battery kept at 80% wears much slower than one
//! kept full. COSMIC's battery menu has a switch for it, which only speaks to
//! System76's own service; `discovery charge-limit --serve` answers in its
//! place (crates/discovery/src/charge_bus.rs).
//!
//! Two ways to set it, the first that the computer knows:
//! - Framework's own command to the chip that charges the battery, the one
//!   its BIOS and its framework_tool use. The BIOS sets its own limit again at
//!   every start, so a limit picked here is set again after it.
//!   (The kernel's general driver for that chip, cros_charge-control, stays
//!   out of Framework laptops on purpose, and before Linux 7.4 loading it
//!   wiped the limit set in the BIOS.)
//! - The kernel's charge_control_end_threshold (ThinkPads, ASUS and others).

use crate::util::{self, Result};
use std::path::{Path, PathBuf};

pub const STATE: &str = "var/lib/discovery/charge-limit";
/// What the switch sets, as COSMIC words it.
pub const LIMIT: u8 = 80;

/// Where charging starts again and where it stops, in percent.
pub type Limits = (u8, u8);

/// The chip on a Framework's board that minds the battery.
pub trait Chip {
    fn get(&self) -> Option<Limits>;
    fn set(&self, limits: Limits) -> Result<()>;
}

pub struct Framework;

const CHARGE_LIMIT: u32 = 0x3E03;
const SET: u8 = 0x02;
const GET: u8 = 0x08;

/// The kernel's struct cros_ec_command_v2, with room for the answer.
#[repr(C)]
struct Command {
    version: u32,
    command: u32,
    outsize: u32,
    insize: u32,
    result: u32,
    data: [u8; 256],
}

impl Framework {
    fn ask(data: &[u8]) -> Result<Vec<u8>> {
        use std::os::fd::AsRawFd;
        /// _IOWR(0xEC, 0, 20 bytes: the struct without its data).
        const XCMD: libc::c_ulong = 0xC014_EC00;
        let f = std::fs::File::open("/dev/cros_ec")?;
        let mut c = Command { version: 0, command: CHARGE_LIMIT, outsize: data.len() as u32, insize: 256, result: 0xFF, data: [0; 256] };
        c.data[..data.len()].copy_from_slice(data);
        // SAFETY: the kernel reads `outsize` and writes at most `insize` bytes behind the header, and `data` has room for both.
        let n = unsafe { libc::ioctl(f.as_raw_fd(), XCMD as _, &mut c as *mut Command) };
        if n < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        if c.result != 0 {
            crate::bail!("the battery's chip answered {}", c.result);
        }
        Ok(c.data[..(n as usize).min(256)].to_vec())
    }
}

impl Chip for Framework {
    fn get(&self) -> Option<Limits> {
        // The answer names the upper limit first.
        match Self::ask(&[GET, 0xFF, 0xFF]).ok()?[..] {
            [end, start, ..] if (1..=100).contains(&end) => Some((start, end)),
            _ => None,
        }
    }
    fn set(&self, (start, end): Limits) -> Result<()> {
        Self::ask(&[SET, end, start]).map(|_| ())
    }
}

pub struct Charging<'a> {
    /// "/" but in tests.
    pub root: &'a Path,
    /// /sys/class/power_supply
    pub supplies: PathBuf,
    /// Only on a Framework.
    pub chip: Option<&'a dyn Chip>,
}

impl Charging<'static> {
    pub fn here() -> Self {
        let framework = util::read_opt(Path::new("/sys/class/dmi/id/sys_vendor")).is_some_and(|v| v.trim() == "Framework");
        Charging {
            root: Path::new("/"),
            supplies: std::env::var_os("DISCOVERY_POWER_SUPPLY").map(PathBuf::from).unwrap_or_else(|| "/sys/class/power_supply".into()),
            chip: framework.then_some(&Framework as &dyn Chip),
        }
    }
}

impl Charging<'_> {
    /// The laptop's batteries the kernel can limit.
    fn batteries(&self) -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(&self.supplies) else { return Vec::new() };
        rd.flatten().map(|e| e.path()).filter(|p| crate::policy::system_battery_at(p) && p.join("charge_control_end_threshold").exists()).collect()
    }

    /// The limits now. None: this computer has none that can be set.
    pub fn get(&self) -> Option<Limits> {
        if let Some(l) = self.chip.and_then(|c| c.get()) {
            return Some(l);
        }
        let number = |p: PathBuf| util::read_opt(&p).and_then(|t| t.trim().parse::<u8>().ok());
        self.batteries().iter().find_map(|b| Some((number(b.join("charge_control_start_threshold")).unwrap_or(0), number(b.join("charge_control_end_threshold"))?)))
    }

    /// Stop charging at `limits.1`, and start again at `limits.0` where the
    /// computer knows such a thing.
    fn put(&self, limits: Limits) -> Result<()> {
        if let Some((chip, now)) = self.chip.and_then(|c| Some((c, c.get()?))) {
            // Its lower limit stays as it is, as framework_tool does it.
            chip.set((if now.0 < limits.1 { now.0 } else { 0 }, limits.1))?;
            return match chip.get() {
                Some((_, end)) if end == limits.1 => Ok(()),
                _ => crate::bail!("the battery's chip did not take the limit"),
            };
        }
        let found = self.batteries();
        if found.is_empty() {
            crate::bail!("this computer has no limit on charging that can be set from here (its BIOS may have one)");
        }
        for b in found {
            let (start, end) = (b.join("charge_control_start_threshold"), b.join("charge_control_end_threshold"));
            let write = |p: &Path, n: u8| std::fs::write(p, n.to_string());
            // The lower one may never pass the upper: which goes first depends
            // on the way. One of the two tries does it.
            let first = write(&start, limits.0);
            write(&end, limits.1)?;
            if first.is_err() && start.exists() {
                let _ = write(&start, limits.0);
            }
        }
        Ok(())
    }

    /// The person's pick: done now, and again after every start.
    pub fn set(&self, limits: Limits) -> Result<()> {
        if limits.0 >= limits.1 || limits.1 > 100 || limits.1 < 20 {
            crate::bail!("{} to {} is not a limit a battery can have", limits.0, limits.1);
        }
        self.put(limits)?;
        util::write_atomic(&self.root.join(STATE), format!("{} {}\n", limits.0, limits.1).as_bytes(), 0o644)
    }

    /// At a start: the pick once more, as the BIOS has set its own by then.
    /// Without a pick the BIOS's stays. True when something was set.
    pub fn again(&self) -> Result<bool> {
        let Some(t) = util::read_opt(&self.root.join(STATE)) else { return Ok(false) };
        let mut n = t.split_whitespace().filter_map(|w| w.parse::<u8>().ok());
        let (Some(start), Some(end)) = (n.next(), n.next()) else { return Ok(false) };
        if start >= end || !(20..=100).contains(&end) || self.get().is_some_and(|now| now.1 == end) {
            return Ok(false);
        }
        self.put((start, end)).map(|()| true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Pretend(Cell<Limits>, bool);
    impl Chip for Pretend {
        fn get(&self) -> Option<Limits> {
            (!self.1).then(|| self.0.get())
        }
        fn set(&self, l: Limits) -> Result<()> {
            self.0.set(l);
            Ok(())
        }
    }

    fn place(name: &str) -> PathBuf {
        let t = std::env::temp_dir().join(format!("discovery-charge-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(t.join("ps/BAT0")).unwrap();
        std::fs::create_dir_all(t.join("var/lib/discovery")).unwrap();
        std::fs::write(t.join("ps/BAT0/type"), "Battery\n").unwrap();
        t
    }

    #[test]
    fn the_bios_limit_stays_until_one_is_picked_here() {
        let t = place("framework");
        let chip = Pretend(Cell::new((0, 60)), false);
        let c = Charging { root: &t, supplies: t.join("ps"), chip: Some(&chip) };
        assert_eq!(c.get(), Some((0, 60)));
        assert!(!c.again().unwrap(), "nothing was picked here");
        c.set((70, 80)).unwrap();
        assert_eq!(chip.0.get(), (0, 80));
        // A restart: the BIOS sets its own again, and the pick comes after it.
        chip.0.set((0, 60));
        assert!(c.again().unwrap());
        assert_eq!(chip.0.get(), (0, 80));
        assert!(!c.again().unwrap(), "already so");
        // Switched off: full, also after a restart.
        c.set((90, 100)).unwrap();
        chip.0.set((0, 60));
        assert!(c.again().unwrap());
        assert_eq!(c.get(), Some((0, 100)));
        // A lower limit above the new upper one gives way.
        chip.0.set((85, 90));
        c.set((70, 80)).unwrap();
        assert_eq!(chip.0.get(), (0, 80));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn other_laptops_through_the_kernel() {
        let t = place("kernel");
        let silent = Pretend(Cell::new((0, 0)), true);
        let c = Charging { root: &t, supplies: t.join("ps"), chip: Some(&silent) };
        assert_eq!(c.get(), None);
        assert!(c.set((70, 80)).is_err() && !t.join(STATE).exists());
        std::fs::write(t.join("ps/BAT0/charge_control_end_threshold"), "100\n").unwrap();
        assert_eq!(c.get(), Some((0, 100)));
        c.set((70, 80)).unwrap();
        assert_eq!(c.get(), Some((70, 80)));
        for bad in [(80, 80), (90, 80), (0, 10), (0, 101)] {
            assert!(c.set(bad).is_err(), "{bad:?}");
        }
        // A mouse's battery is not the laptop's.
        std::fs::write(t.join("ps/BAT0/scope"), "Device\n").unwrap();
        assert_eq!(c.get(), None);
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn a_damaged_note_sets_nothing() {
        let t = place("note");
        let chip = Pretend(Cell::new((0, 100)), false);
        let c = Charging { root: &t, supplies: t.join("ps"), chip: Some(&chip) };
        for n in ["", "80", "x y", "80 70", "0 300", "0 5"] {
            std::fs::write(t.join(STATE), n).unwrap();
            assert!(!c.again().unwrap(), "{n}");
        }
        assert_eq!(chip.0.get(), (0, 100));
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn the_kernels_struct() {
        // 20 bytes of header, as the number of the call (0xC014EC00) says.
        assert_eq!(std::mem::offset_of!(Command, data), 20);
    }
}
