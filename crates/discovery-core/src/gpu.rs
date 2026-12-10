//! Start the graphics driver early, so the unlock screen appears once (5.44).
//!
//! Before 5.44 the unlock screen was drawn on the plain display the firmware
//! leaves behind (plymouth.use-simpledrm). When the real graphics driver
//! loaded a moment later it took that display away and set the screen up
//! again: the ring flashed, the screen went dark for a few seconds (longer on
//! big Radeon cards and on HDMI screens), then the ring came back.
//!
//! Now, on a computer whose graphics are all handled by a driver we know
//! (AMD, Intel), that driver is loaded at the very start of the startup image
//! and the unlock screen waits for it, so the ring is drawn once, already on
//! the real driver. Any other computer (NVIDIA's own driver, virtual
//! machines, something new) keeps the old way, which always shows the
//! designed screen even if the driver is slow.

use crate::util::{self, Result};
use std::fs;
use std::path::Path;

/// The startup image settings file this writes (in each system version).
pub const CONF: &str = "etc/mkinitcpio.conf.d/discovery-gpu.conf";
pub const SIMPLEDRM: &str = "plymouth.use-simpledrm";

/// Drivers that are safe and quick to load at the start of the startup image.
const EARLY: &[&str] = &["amdgpu", "xe", "i915", "radeon"];

/// The graphics drivers to load early, or None when this computer should keep
/// drawing the unlock screen on the firmware's display. `sys` is normally /sys.
pub fn early_modules(sys: &Path) -> Option<Vec<String>> {
    let rd = fs::read_dir(sys.join("bus/pci/devices")).ok()?;
    let mut mods: Vec<String> = Vec::new();
    let mut any = false;
    for dev in rd.flatten().map(|e| e.path()) {
        let class = util::read_opt(&dev.join("class")).unwrap_or_default();
        // 0x03xxxx: a display controller (VGA, 3D, other).
        if !class.trim().starts_with("0x03") {
            continue;
        }
        any = true;
        let driver = fs::read_link(dev.join("driver")).ok()?;
        let name = driver.file_name()?.to_str()?.to_string();
        if !EARLY.contains(&name.as_str()) {
            return None;
        }
        if !mods.contains(&name) {
            mods.push(name);
        }
    }
    (any && !mods.is_empty()).then_some(mods)
}

/// The startup image settings for these drivers.
pub fn conf_text(mods: &[String]) -> String {
    format!(
        "# DiscoveryOS (5.44): start the graphics driver first, so the unlock screen\n\
         # is drawn once on it instead of flashing and going dark while it loads.\n\
         # Written for this computer's graphics at each install and update.\n\
         MODULES+=({})\n",
        mods.join(" ")
    )
}

/// The kernel command line with or without the firmware-display fallback.
pub fn set_cmdline(text: &str, early: bool) -> String {
    let mut toks: Vec<&str> = text.split_whitespace().filter(|t| *t != SIMPLEDRM).collect();
    if !early {
        // Back where it was: right after "splash".
        match toks.iter().position(|t| *t == "splash") {
            Some(i) => toks.insert(i + 1, SIMPLEDRM),
            None => toks.push(SIMPLEDRM),
        }
    }
    toks.join(" ") + "\n"
}

/// Set up the system version at `root` for the graphics in `sys`, and return
/// its command line to match.
pub fn apply(root: &Path, sys: &Path, cmdline: &str) -> Result<String> {
    let conf = root.join(CONF);
    match early_modules(sys) {
        Some(mods) => {
            if let Some(dir) = conf.parent() {
                fs::create_dir_all(dir)?;
            }
            util::write_atomic(&conf, conf_text(&mods).as_bytes(), 0o644)?;
            Ok(set_cmdline(cmdline, true))
        }
        None => {
            let _ = fs::remove_file(&conf);
            Ok(set_cmdline(cmdline, false))
        }
    }
}

/// What `discovery doctor` and reports say about it.
pub fn describe(sys: &Path) -> String {
    match early_modules(sys) {
        Some(m) => format!("graphics driver started early for the unlock screen ({})", m.join(", ")),
        None => "unlock screen drawn on the firmware display until the graphics driver is ready".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    fn dev(sys: &Path, addr: &str, class: &str, driver: Option<&str>) {
        let d = sys.join("bus/pci/devices").join(addr);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("class"), format!("{class}\n")).unwrap();
        if let Some(drv) = driver {
            let target = sys.join("bus/pci/drivers").join(drv);
            fs::create_dir_all(&target).unwrap();
            symlink(&target, d.join("driver")).unwrap();
        }
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("discovery-gpu-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn desktop_with_two_radeons() {
        let s = tmp("desk");
        dev(&s, "0000:03:00.0", "0x030000", Some("amdgpu"));
        dev(&s, "0000:7c:00.0", "0x030000", Some("amdgpu"));
        dev(&s, "0000:00:14.0", "0x0c0330", Some("xhci_hcd"));
        assert_eq!(early_modules(&s), Some(vec!["amdgpu".to_string()]));
    }

    #[test]
    fn intel_laptop() {
        let s = tmp("lap");
        dev(&s, "0000:00:02.0", "0x030000", Some("xe"));
        assert_eq!(early_modules(&s), Some(vec!["xe".to_string()]));
    }

    #[test]
    fn nvidia_or_unbound_or_vm_keep_the_old_way() {
        let s = tmp("nv");
        dev(&s, "0000:00:02.0", "0x030000", Some("i915"));
        dev(&s, "0000:01:00.0", "0x030200", Some("nvidia"));
        assert_eq!(early_modules(&s), None);
        let s = tmp("unbound");
        dev(&s, "0000:01:00.0", "0x030000", None);
        assert_eq!(early_modules(&s), None);
        let s = tmp("vm");
        dev(&s, "0000:00:01.0", "0x030000", Some("virtio-pci"));
        assert_eq!(early_modules(&s), None);
        assert_eq!(early_modules(&tmp("none")), None);
    }

    #[test]
    fn command_line_both_ways() {
        let old = "root=UUID=a rw quiet splash plymouth.use-simpledrm plymouth.ignore-serial-consoles loglevel=3\n";
        let early = set_cmdline(old, true);
        assert_eq!(early, "root=UUID=a rw quiet splash plymouth.ignore-serial-consoles loglevel=3\n");
        assert_eq!(set_cmdline(&early, true), early);
        assert_eq!(set_cmdline(&early, false), old);
        assert_eq!(set_cmdline(old, false), old);
    }

    #[test]
    fn apply_writes_and_removes() {
        let s = tmp("apply-sys");
        let root = tmp("apply-root");
        dev(&s, "0000:03:00.0", "0x030000", Some("amdgpu"));
        let cl = apply(&root, &s, "rw splash plymouth.use-simpledrm\n").unwrap();
        assert_eq!(cl, "rw splash\n");
        assert!(fs::read_to_string(root.join(CONF)).unwrap().contains("MODULES+=(amdgpu)"));
        let s2 = tmp("apply-sys2");
        let cl = apply(&root, &s2, &cl).unwrap();
        assert_eq!(cl, "rw splash plymouth.use-simpledrm\n");
        assert!(!root.join(CONF).exists());
    }
}
