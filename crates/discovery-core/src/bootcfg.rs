//! The few files that tell one system version who it is and how to start.

use crate::bail;
use crate::deploy;
use crate::util::{self, Day, Result};
use std::fs;
use std::path::Path;

/// Kernel command line for a version.
pub fn cmdline(luks_uuid: Option<&str>, fs_uuid: &str, id: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(u) = luks_uuid {
        parts.push(format!("rd.luks.name={u}=discovery"));
        // tries=0: a wrong password is asked for again, however often. After
        // three, systemd gave up, and the unlock screen said "Starting" for
        // good (5.149).
        parts.push(format!("rd.luks.options={u}=discard,tries=0"));
    }
    parts.push(format!("root=UUID={fs_uuid}"));
    parts.push(format!("rootflags=subvol=@sys/{id}"));
    // plymouth.use-simpledrm: draw the unlock screen on the display the firmware
    // set up, instead of waiting for the graphics driver. Without it the
    // password is often asked for before the driver is ready, and the plain
    // text prompt appears in place of the designed screen. On AMD and Intel
    // computers write_identity takes it out again and starts the driver
    // first instead (gpu.rs, 5.44): the hand-over from the firmware display
    // made the ring flash and the screen go dark for a few seconds.
    // plymouth.ignore-serial-consoles: a serial port that the kernel also
    // writes its messages to (common in virtual machines) otherwise forces
    // the plain text screen.
    parts.push("rw quiet splash plymouth.use-simpledrm plymouth.ignore-serial-consoles loglevel=3 rd.udev.log_level=3 systemd.show_status=auto vt.global_cursor_default=0".into());
    come_back(&(parts.join(" ") + "\n"))
}

/// A version whose kernel or first program stops for good restarts the
/// computer after half a minute. That uses up one of the three tries of an
/// update that does not start, so the version before comes back by itself;
/// until 5.179 the screen stayed dark until someone held the power button,
/// three times over.
fn come_back(text: &str) -> String {
    let mut out = text.trim_end().to_string();
    for (name, value) in [("panic=", "30"), ("systemd.crash_action=", "reboot")] {
        // One the person chose stays.
        if !out.split_whitespace().any(|t| t.starts_with(name)) {
            out.push_str(&format!(" {name}{value}"));
        }
    }
    out + "\n"
}

/// Point an existing command line at another version, leaving everything else alone.
pub fn retarget_cmdline(text: &str, id: &str) -> Result<String> {
    let mut found = false;
    let tokens: Vec<String> = text
        .split_whitespace()
        .map(|tok| {
            if let Some(flags) = tok.strip_prefix("rootflags=") {
                let new: Vec<String> = flags
                    .split(',')
                    .map(|f| {
                        if f.starts_with("subvol=") {
                            found = true;
                            format!("subvol=@sys/{id}")
                        } else {
                            f.to_string()
                        }
                    })
                    .collect();
                format!("rootflags={}", new.join(","))
            } else {
                tok.to_string()
            }
        })
        .collect();
    if !found {
        bail!("the startup settings have no 'rootflags=subvol=' entry to update");
    }
    Ok(tokens.join(" ") + "\n")
}

/// Add or remove one unlock option (such as "tpm2-device=auto") for the
/// locked drive, leaving the rest of the startup settings alone.
pub fn set_luks_option(text: &str, option: &str, on: bool) -> Result<String> {
    let mut found = false;
    let tokens: Vec<String> = text
        .split_whitespace()
        .map(|tok| {
            let Some(rest) = tok.strip_prefix("rd.luks.options=") else { return tok.to_string() };
            let Some((uuid, opts)) = rest.split_once('=') else { return tok.to_string() };
            found = true;
            let mut list: Vec<&str> = opts.split(',').filter(|o| !o.is_empty() && *o != option).collect();
            if on {
                list.insert(0, option);
            }
            format!("rd.luks.options={uuid}={}", list.join(","))
        })
        .collect();
    if !found {
        bail!("the startup settings have no locked drive to change");
    }
    Ok(tokens.join(" ") + "\n")
}

/// Computers installed before 5.149 get endless tries at the password too.
fn endless_tries(text: &str) -> String {
    let asks = |t: &str| t.strip_prefix("rd.luks.options=").is_some_and(|o| !o.contains("tries="));
    if text.split_whitespace().any(asks) {
        if let Ok(new) = set_luks_option(text, "tries=0", true) {
            return new;
        }
    }
    text.to_string()
}

/// The name and version the boot menu shows and sorts by.
pub fn os_release_boot(id: &str) -> String {
    format!(
        "NAME=\"DiscoveryOS\"\nPRETTY_NAME=\"DiscoveryOS ({})\"\nID=discovery\nID_LIKE=arch\nVERSION_ID={id}\nIMAGE_ID=discovery\nIMAGE_VERSION={id}\n",
        deploy::id_when(id)
    )
}

/// Write everything that differs between two versions of the same install.
pub fn write_identity(root: &Path, id: &str, pin: Day) -> Result<()> {
    let etc = root.join("etc");
    fs::create_dir_all(etc.join("discovery"))?;
    util::write_atomic(&etc.join("discovery/version"), format!("{id}\n").as_bytes(), 0o644)?;
    util::write_atomic(&etc.join("discovery/pin"), format!("{}\n", pin.slash()).as_bytes(), 0o644)?;
    util::write_atomic(&etc.join("discovery/os-release-boot"), os_release_boot(id).as_bytes(), 0o644)?;
    util::write_atomic(&etc.join("pacman.d/mirrorlist"), deploy::mirrorlist_for(pin, deploy::fast_mirror(root).as_deref()).as_bytes(), 0o644)?;
    let cl = etc.join("kernel/cmdline");
    let text = fs::read_to_string(&cl).map_err(|e| format!("cannot read {}: {e}", cl.display()))?;
    // AppArmor follows the new version's own packages and switch (build 5.1).
    let text = crate::apparmor::cmdline_for(root, &come_back(&endless_tries(&retarget_cmdline(&text, id)?)));
    // The graphics driver starts first where it can, so the unlock screen
    // does not flash and go dark (5.44). Follows this computer's graphics.
    let sys = std::env::var_os("DISCOVERY_SYS").map(std::path::PathBuf::from).unwrap_or_else(|| "/sys".into());
    let text = crate::gpu::apply(root, &sys, &text)?;
    util::write_atomic(&cl, text.as_bytes(), 0o644)?;
    // The plain text password prompt types the same letters as the unlock
    // screen and the desktop (5.87). Done here, before the startup image is
    // built from this version's /etc.
    if let Some((old, new)) = crate::keyboard::sync_console_keymap(root) {
        util::log(&format!("text console keyboard set to {new} (was {old}), to match the desktop's layout"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmdline_forms() {
        let c = cmdline(Some("1111-2222"), "aaaa-bbbb", "20261203.141502");
        assert!(c.starts_with("rd.luks.name=1111-2222=discovery rd.luks.options=1111-2222=discard,tries=0 root=UUID=aaaa-bbbb rootflags=subvol=@sys/20261203.141502 rw quiet"));
        let plain = cmdline(None, "aaaa-bbbb", "20261203.141502");
        assert!(plain.starts_with("root=UUID=aaaa-bbbb rootflags=subvol=@sys/20261203.141502 "));
    }

    #[test]
    fn retarget() {
        let c = cmdline(Some("u"), "f", "20261203.141502");
        let r = retarget_cmdline(&c, "20270101.000000").unwrap();
        assert!(r.contains("rootflags=subvol=@sys/20270101.000000 "));
        assert!(!r.contains("20261203"));
        assert!(r.contains("rd.luks.name=u=discovery"));
        let multi = retarget_cmdline("root=UUID=f rootflags=compress=zstd,subvol=@sys/20261203.141502,noatime rw", "20270101.000000").unwrap();
        assert_eq!(multi, "root=UUID=f rootflags=compress=zstd,subvol=@sys/20270101.000000,noatime rw\n");
        assert!(retarget_cmdline("root=/dev/sda2 rw", "x").is_err());
    }

    #[test]
    fn unlock_options() {
        let c = cmdline(Some("u"), "f", "20261203.141502");
        let on = set_luks_option(&c, "tpm2-device=auto", true).unwrap();
        assert!(on.contains("rd.luks.options=u=tpm2-device=auto,discard,tries=0 "));
        assert_eq!(set_luks_option(&on, "tpm2-device=auto", true).unwrap(), on);
        assert_eq!(set_luks_option(&on, "tpm2-device=auto", false).unwrap(), c);
        assert!(set_luks_option("root=UUID=f rw", "tpm2-device=auto", true).is_err());
    }

    #[test]
    fn wrong_passwords_are_asked_again() {
        let old = "rd.luks.name=u=discovery rd.luks.options=u=tpm2-device=auto,discard root=UUID=f rootflags=subvol=@sys/x rw\n";
        let new = endless_tries(old);
        assert!(new.contains("rd.luks.options=u=tries=0,tpm2-device=auto,discard "), "{new}");
        assert_eq!(endless_tries(&new), new);
        for alone in ["root=UUID=f rootflags=subvol=@sys/x rw\n", "rd.luks.options=u=tries=5 rw\n", "rd.luks.name=u=discovery rw\n"] {
            assert_eq!(endless_tries(alone), alone);
        }
    }

    #[test]
    fn boot_name() {
        let o = os_release_boot("20261203.141502");
        assert!(o.contains("IMAGE_VERSION=20261203.141502\n"));
        assert!(o.contains("ID=discovery\n"));
        assert!(o.contains("PRETTY_NAME=\"DiscoveryOS ("));
    }
}
