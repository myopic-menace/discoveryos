//! "DiscoveryOS: Recovery" in the startup menu. It starts the running
//! version's own startup image, and early in startup a small service sees
//! which menu entry was picked (systemd-boot tells it) and opens the
//! recovery menu in place of the sign-in screen. Nothing is passed on the
//! kernel command line, so this works with Secure Boot on as well.

use crate::deploy;
use crate::layout::Layout;
use crate::util::{self, Result};
use std::fs;
use std::path::PathBuf;

/// The menu entry's file name, which systemd-boot reports back as picked.
pub const ENTRY_NAME: &str = "discovery-recovery.conf";
const LOADER_GUID: &str = "4a67b082-0a4c-41cf-b6c7-440b29bb8c4f";

pub fn entry_file(l: &Layout) -> PathBuf {
    l.esp.join("loader/entries").join(ENTRY_NAME)
}

/// The entry's text. `efi` is the startup image's place on the boot partition
/// ("/EFI/Linux/discovery-….efi"). The sort key puts it after the versions.
pub fn entry_text(efi: &str) -> String {
    format!("# Written by DiscoveryOS. Opens the recovery menu with the version below.\ntitle DiscoveryOS: Recovery\nsort-key discovery-recovery\nefi {efi}\n")
}

/// The startup image the entry starts: the running version, once it has
/// proven itself (its file name no longer counts tries).
pub fn target_efi(l: &Layout) -> Option<String> {
    let booted = deploy::booted_id().ok()?;
    let e = deploy::entries(l).into_iter().find(|e| e.id == booted && e.tries_left.is_none() && !e.staged)?;
    Some(format!("/EFI/Linux/{}", e.file.file_name()?.to_string_lossy()))
}

/// The entry points at a startup image that is still there.
pub fn entry_ok(l: &Layout) -> bool {
    let Some(text) = util::read_opt(&entry_file(l)) else { return false };
    text.lines()
        .find_map(|line| line.strip_prefix("efi "))
        .map(|p| l.esp.join(p.trim().trim_start_matches('/')).is_file())
        .unwrap_or(false)
}

/// Write or refresh the entry. True when it changed.
pub fn write_entry(l: &Layout) -> Result<bool> {
    let Some(efi) = target_efi(l) else { return Ok(false) };
    let file = entry_file(l);
    let text = entry_text(&efi);
    if util::read_opt(&file).as_deref() == Some(text.as_str()) {
        return Ok(false);
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    util::write_atomic(&file, text.as_bytes(), 0o644)?;
    Ok(true)
}

/// A firmware text value: four attribute bytes, then UTF-16 ending in a zero.
pub fn efi_text(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = bytes.get(4..)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|u| *u != 0).collect();
    String::from_utf16(&units).ok()
}

/// The menu entry picked at this startup, as systemd-boot reported it.
pub fn picked_entry() -> Option<String> {
    let dir = std::env::var("DISCOVERY_EFIVARS").unwrap_or_else(|_| "/sys/firmware/efi/efivars".into());
    efi_text(&fs::read(format!("{dir}/LoaderEntrySelected-{LOADER_GUID}")).ok()?)
}

/// Recovery was picked in the startup menu.
pub fn picked() -> bool {
    picked_entry().map(|e| e == ENTRY_NAME).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entry_reads_back() {
        let t = entry_text("/EFI/Linux/discovery-20261204.120000.efi");
        assert!(t.contains("\nefi /EFI/Linux/discovery-20261204.120000.efi\n"));
        assert!(t.contains("sort-key discovery-recovery"));
        assert!(!t.contains("options"), "the image's own command line is used, so Secure Boot does not refuse it");
    }

    #[test]
    fn firmware_text() {
        let mut b = vec![6, 0, 0, 0];
        for u in ENTRY_NAME.encode_utf16().chain([0]) {
            b.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(efi_text(&b).as_deref(), Some(ENTRY_NAME));
        assert_eq!(efi_text(&[1, 2]), None);
    }
}
