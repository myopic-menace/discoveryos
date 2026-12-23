//! "DiscoveryOS" in the computer's own startup menu (the firmware's list).
//!
//! The installer and Repair mode work on the installed system from outside,
//! through arch-chroot. bootctl takes that for a container (systemd 258 and
//! later): it left the firmware alone without an error, and told to do it
//! anyway it wrote an entry that names no partition. So nothing said
//! "DiscoveryOS" in the menu, and a computer with Windows went on starting
//! Windows. Here the entry is made from outside, with efibootmgr (5.144).

use crate::bail;
use crate::util::{self, Result};

pub const LABEL: &str = "DiscoveryOS";
const LOADER: &str = "\\EFI\\systemd\\systemd-bootx64.efi";
const NO_PARTITION: &str = "00000000-0000-0000-0000-000000000000";

/// Put "DiscoveryOS" first in the firmware's list, starting the boot loader
/// on the startup partition `esp_dev` (such as /dev/nvme0n1p1). An entry for
/// the same partition is replaced; those of other drives and systems stay.
pub fn add(esp_dev: &str) -> Result<()> {
    let ask = |what: &str| util::run_ok(&["lsblk", "-ndpo", what, esp_dev]).map(|o| o.trim().to_string());
    let (disk, number, id) = (ask("PKNAME")?, ask("PARTN")?, ask("PARTUUID")?.to_lowercase());
    if disk.is_empty() || number.is_empty() || id.is_empty() {
        bail!("{esp_dev} is not a partition of a drive");
    }
    for old in ours(&util::run_ok(&["efibootmgr", "-v"])?, &id) {
        let _ = util::run(&["efibootmgr", "-q", "-b", &old, "-B"]);
    }
    util::run_ok(&["efibootmgr", "-q", "-c", "-d", &disk, "-p", &number, "-L", LABEL, "-l", LOADER])?;
    if !listed(&util::run_ok(&["efibootmgr", "-v"])?, &id) {
        bail!("it was accepted but is not in the list");
    }
    Ok(())
}

/// Remove the "DiscoveryOS" entries of partitions that are being erased, so
/// that installing again does not leave a second one that starts nothing.
pub fn forget(partition_ids: &[String]) {
    for id in partition_ids {
        let Ok(list) = util::run_ok(&["efibootmgr", "-v"]) else { return };
        for old in ours(&list, &id.to_lowercase()) {
            let _ = util::run(&["efibootmgr", "-q", "-b", &old, "-B"]);
        }
    }
}

/// Whether the firmware's list starts the boot loader on `esp_dev`. An entry
/// left by an earlier installation, on a partition that is gone, does not
/// count, whatever it is called. None when it can't be told.
pub fn present(esp_dev: &str) -> Option<bool> {
    let id = util::run_ok(&["lsblk", "-ndpo", "PARTUUID", esp_dev]).ok()?.trim().to_lowercase();
    let list = util::run_ok(&["efibootmgr", "-v"]).ok()?;
    (!id.is_empty()).then(|| starts_ours(&list, &id))
}

fn starts_ours(list: &str, id: &str) -> bool {
    list.lines().any(|l| {
        let low = l.to_lowercase();
        l.starts_with("Boot") && low.contains(id) && (low.contains("\\efi\\systemd\\systemd-boot") || low.contains("discovery"))
    })
}

/// The device of a mounted startup partition. It is mounted when first used,
/// so findmnt can list the automount before it.
pub fn device_of(esp: &std::path::Path) -> Result<String> {
    let _ = std::fs::read_dir(esp);
    let out = util::run_ok(&["findmnt", "-nvo", "SOURCE", util::path_str(esp)])?;
    match device_line(&out) {
        Some(dev) => Ok(dev),
        None => bail!("the startup partition is not mounted at {}", esp.display()),
    }
}

fn device_line(findmnt: &str) -> Option<String> {
    findmnt.lines().map(str::trim).rfind(|l| l.starts_with("/dev/")).map(str::to_string)
}

/// Numbers of the entries that are this installation's own or name no partition.
fn ours(list: &str, id: &str) -> Vec<String> {
    list.lines()
        .filter_map(|l| {
            let (number, rest) = l.strip_prefix("Boot")?.split_at_checked(4)?;
            let low = rest.to_lowercase();
            let label = rest.trim_start_matches('*').trim_start();
            let named = [LABEL, "Fallback DiscoveryOS"].iter().any(|n| label.strip_prefix(n).is_some_and(|r| r.starts_with(['\t', ' '])));
            let own = low.contains("\\efi\\systemd\\systemd-boot") && (low.contains(id) || low.contains(NO_PARTITION));
            (number.bytes().all(|b| b.is_ascii_hexdigit()) && named && own).then(|| number.to_string())
        })
        .collect()
}

fn listed(list: &str, id: &str) -> bool {
    list.lines().any(|l| l.starts_with("Boot") && l.contains(LABEL) && l.to_lowercase().contains(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "BootCurrent: 0001\nTimeout: 0 seconds\nBootOrder: 0007,0008,0000,0001\n\
        Boot0000* Windows Boot Manager\tHD(1,GPT,aaaaaaaa-0000-4000-8000-000000000001,0x800,0x32000)/\\EFI\\Microsoft\\Boot\\bootmgfw.efi\n\
        Boot0005* DiscoveryOS\tHD(1,GPT,cccccccc-0000-4000-8000-000000000003,0x800,0x200000)/\\EFI\\systemd\\systemd-bootx64.efi\n\
        Boot0007* DiscoveryOS\tHD(0,GPT,00000000-0000-0000-0000-000000000000,0x0,0x0)/\\EFI\\systemd\\systemd-bootx64.efi\n\
        Boot0008* Fallback DiscoveryOS\tHD(0,GPT,00000000-0000-0000-0000-000000000000,0x0,0x0)/\\EFI\\systemd\\systemd-boot-fallbackx64.efi\n\
        Boot000A* DiscoveryOS\tHD(1,GPT,BBBBBBBB-0000-4000-8000-000000000002,0x800,0x200000)/\\EFI\\systemd\\systemd-bootx64.efi\n";

    #[test]
    fn only_our_own_entries_are_replaced() {
        assert_eq!(ours(LIST, "bbbbbbbb-0000-4000-8000-000000000002"), ["0007", "0008", "000A"], "not Windows, not the other drive's");
        assert_eq!(ours("Boot0001* DiscoveryOS Beta\nBootOrder: 0001\n", "b"), Vec::<String>::new());
    }

    #[test]
    fn an_entry_without_a_partition_does_not_count() {
        assert!(listed(LIST, "bbbbbbbb-0000-4000-8000-000000000002"));
        assert!(!listed(LIST, "dddddddd-0000-4000-8000-000000000004"));
    }

    #[test]
    fn a_name_on_another_partition_does_not_count() {
        assert!(starts_ours(LIST, "bbbbbbbb-0000-4000-8000-000000000002"));
        assert!(starts_ours("Boot0001* Linux Boot Manager\tHD(1,GPT,AB12)/\\EFI\\systemd\\systemd-bootx64.efi", "ab12"), "whatever it is called");
        assert!(!starts_ours(LIST, "dddddddd-0000-4000-8000-000000000004"));
        assert!(!starts_ours(LIST, "aaaaaaaa-0000-4000-8000-000000000001"), "Windows on the same partition is not ours");
    }

    #[test]
    fn the_device_is_found_behind_an_automount() {
        assert_eq!(device_line("systemd-1\n/dev/nvme0n1p1\n").as_deref(), Some("/dev/nvme0n1p1"));
        assert_eq!(device_line("systemd-1\n"), None);
    }
}
