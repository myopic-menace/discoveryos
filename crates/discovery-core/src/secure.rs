//! Secure Boot with the owner's own keys, and unlocking the drive with a PIN
//! held by the computer's security chip (TPM). The signing itself is done by
//! `sbctl`; this module decides what to sign and when.

use crate::deploy;
use crate::layout::Layout;
use crate::util::{self, Context, Result};
use crate::bail;
use std::fs;
use std::path::{Path, PathBuf};

const EFI_GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// Programs inside a system version that the boot loader or firmware updater
/// install from. A copy named "<file>.signed" is used when it exists.
const LOADER_COPIES: [&str; 2] = ["usr/lib/systemd/boot/efi/systemd-bootx64.efi", "usr/lib/fwupd/efi/fwupdx64.efi"];
/// The boot loader's places on the boot partition.
const LOADERS_ON_ESP: [&str; 2] = ["EFI/systemd/systemd-bootx64.efi", "EFI/BOOT/BOOTX64.EFI"];

fn sbctl() -> String {
    std::env::var("DISCOVERY_SBCTL").unwrap_or_else(|_| "sbctl".to_string())
}

pub fn keys_dir() -> PathBuf {
    std::env::var_os("DISCOVERY_SBKEYS").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/var/lib/sbctl/keys"))
}

/// True once this computer has its own Secure Boot keys. From then on every
/// startup image is signed.
pub fn keys_exist() -> bool {
    keys_dir().join("db/db.key").is_file()
}

/// The value of an on/off firmware setting: four attribute bytes, then one data byte.
pub fn efi_flag(bytes: &[u8]) -> Option<bool> {
    bytes.get(4).map(|b| *b == 1)
}

fn efi_var(name: &str) -> Option<bool> {
    fs::read(format!("/sys/firmware/efi/efivars/{name}-{EFI_GLOBAL}")).ok().and_then(|b| efi_flag(&b))
}

/// The firmware accepts new Secure Boot keys only in "setup mode".
pub fn setup_mode() -> Option<bool> {
    efi_var("SetupMode")
}

pub fn secure_boot_on() -> Option<bool> {
    efi_var("SecureBoot")
}

pub fn sign(file: &Path) -> Result<()> {
    util::run_ok(&[&sbctl(), "sign", util::path_str(file)])?;
    // sbctl writes the signed file over the unsigned one and leaves it to the
    // system to put that on the drive, up to half a minute later. The callers
    // go on at once to move the file into place or to note the update as
    // ready, so a power cut in that half minute left a startup image that was
    // cut short. On the drive first.
    fs::File::open(file).and_then(|f| f.sync_all()).ctx("the signed startup file could not be written to the drive")?;
    Ok(())
}

/// Sign a file the computer starts from. The signing tool writes over the
/// file it is given, and a power cut in that second left a startup image (or
/// the boot loader itself) cut short; on a new computer it is the only one.
/// So a copy is signed and put in its place whole. Without room for a copy
/// it is signed as it is.
fn sign_beside(file: &Path) -> Result<()> {
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let copy = file.with_file_name(format!(".{name}.new"));
    let room = file.parent().and_then(|d| util::free_bytes(d).ok()).unwrap_or(0);
    if room < fs::metadata(file).map(|m| m.len()).unwrap_or(0) + (4 << 20) || util::copy_flush_rename(file, &copy).is_err() {
        return sign(file);
    }
    let done = sign(&copy).and_then(|_| if util::same_bytes(file, &copy) { fs::remove_file(&copy).map_err(Into::into) } else { util::move_into_place(&copy, file) });
    if done.is_err() {
        let _ = fs::remove_file(&copy);
    }
    done
}

/// Make signed copies of the boot loader and firmware updater inside one
/// system version. Missing files are skipped; failures are only logged,
/// because the copy already on the boot partition keeps working.
pub fn sign_loader_copies(root: &Path) {
    for rel in LOADER_COPIES {
        let src = root.join(rel);
        if !src.is_file() {
            continue;
        }
        let out = PathBuf::from(format!("{}.signed", src.display()));
        if let Err(e) = util::run_ok(&[&sbctl(), "sign", "-o", util::path_str(&out), util::path_str(&src)]) {
            util::log(&format!("could not make a signed copy of /{rel}: {e}"));
        }
    }
}

/// Every file on the boot partition that the firmware starts or may start.
pub fn boot_files(l: &Layout) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = LOADERS_ON_ESP.iter().map(|r| l.esp.join(r)).filter(|p| p.is_file()).collect();
    v.extend(deploy::entries(l).into_iter().map(|e| e.file));
    v
}

/// Sign everything that takes part in starting the computer.
pub fn sign_everything(l: &Layout) -> Result<usize> {
    let files = boot_files(l);
    // Nothing to sign means the boot partition is not what it should be;
    // saying "all signed" (or handing keys to the firmware) would be wrong.
    if !LOADERS_ON_ESP.iter().any(|r| l.esp.join(r).is_file()) {
        bail!("the boot loader was not found on the boot partition, so nothing was signed. 'sudo discovery fix boot-entry' puts it back");
    }
    if deploy::entries(l).iter().all(|e| e.staged) {
        bail!("no startup image was found on the boot partition, so nothing was signed");
    }
    for f in &files {
        sign_beside(f).ctx("a startup file could not be signed")?;
    }
    for id in deploy::list_ids(l) {
        sign_loader_copies(&l.version_root(&id));
    }
    Ok(files.len())
}

/// What `sbctl verify FILE` answers for a file signed with this computer's
/// keys. It also ends well (exit 0) for one that "is not signed", "is not a
/// valid EFI binary" (cut short) or "does not exist", so only its yes counts.
fn says_signed(o: &util::Output) -> bool {
    o.code == 0 && o.out.contains(" is signed")
}

fn is_signed(file: &Path) -> bool {
    util::run(&[&sbctl(), "verify", util::path_str(file)]).map(|o| says_signed(&o)).unwrap_or(false)
}

/// Startup files that are not signed with this computer's keys.
pub fn unsigned(l: &Layout) -> Vec<PathBuf> {
    boot_files(l).into_iter().filter(|f| !is_signed(f)).collect()
}

/// Create this computer's keys (once), give them to the firmware together
/// with Microsoft's, and sign everything. The firmware must be in setup mode.
pub fn enroll(l: &Layout, say: &mut dyn FnMut(&str)) -> Result<usize> {
    if setup_mode() != Some(true) {
        bail!("the computer's firmware is not in Secure Boot setup mode. Ground Control \u{203a} Settings \u{203a} Secure Boot takes you through it");
    }
    if !keys_exist() {
        say("Creating this computer's Secure Boot keys");
        util::run_ok(&[&sbctl(), "create-keys"]).ctx("the keys could not be created")?;
    }
    // On the drive before the firmware gets them: after a power cut it would
    // otherwise trust keys this computer no longer has, and no later update
    // could be signed.
    util::run_ok(&["sync", "-f", util::path_str(&keys_dir())]).ctx("the keys could not be written to the drive")?;
    // Some firmware marks its key storage read-only until told otherwise.
    if let Ok(rd) = fs::read_dir("/sys/firmware/efi/efivars") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if ["PK-", "KEK-", "db-"].iter().any(|p| name.starts_with(p)) {
                let _ = util::run(&["chattr", "-i", util::path_str(&e.path())]);
            }
        }
    }
    // Sign first: once the firmware has the keys it may refuse anything
    // unsigned, so a failed signature must stop the work before that.
    say("Signing the startup files");
    let n = sign_everything(l)?;
    say("Giving the keys to the firmware (with Microsoft's, which some graphics cards and docks need)");
    util::run_ok(&[&sbctl(), "enroll-keys", "-m"]).ctx("the firmware did not accept the keys")?;
    Ok(n)
}

// ------------------------------------------------------------------ PIN unlock

/// A version 2 security chip is needed for PIN unlock.
pub fn tpm_present() -> bool {
    fs::read_to_string("/sys/class/tpm/tpm0/tpm_version_major").map(|s| s.trim() == "2").unwrap_or(false)
}

/// The locked drive section, found from the startup settings.
pub fn locked_device(cmdline: &str) -> Option<String> {
    cmdline
        .split_whitespace()
        .find_map(|t| t.strip_prefix("rd.luks.name="))
        .and_then(|rest| rest.split('=').next())
        .map(|uuid| format!("/dev/disk/by-uuid/{uuid}"))
}

/// Add a PIN, kept by the security chip, as a second way to unlock the
/// drive. The password keeps working. Tied to the Secure Boot state, so a
/// tampered startup makes the chip refuse and the password is asked for.
/// (`--wipe-slot=tpm2` takes an earlier PIN out only after the new one is in,
/// so a try that fails leaves the earlier one working.)
pub fn enroll_pin(device: &str, password: &str, pin: &str) -> Result<()> {
    let o = util::run_env(
        &["systemd-cryptenroll", "--wipe-slot=tpm2", "--tpm2-device=auto", "--tpm2-with-pin=yes", "--tpm2-pcrs=7", device],
        &[("PASSWORD", password), ("NEWPIN", pin)],
        None,
    )?;
    if o.code != 0 {
        bail!("{}", pin_failure(&o.err));
    }
    Ok(())
}

/// Why the PIN could not be set up, from what systemd-cryptenroll wrote. A
/// mistyped drive password is the usual reason, and its own words for that
/// ("Password from environment variable $PASSWORD did not work: Operation
/// not permitted") say little to the person who typed it. The old PIN, if
/// there was one, is still in place: it is only removed once the new one is in.
pub fn pin_failure(err: &str) -> String {
    if err.contains("PASSWORD") && err.contains("did not work") {
        return "that was not the drive password, so the PIN was not set up. Nothing was changed.".to_string();
    }
    format!("the PIN could not be set up: {}", err.trim().lines().last().unwrap_or("unknown reason"))
}

pub fn remove_pin(device: &str) -> Result<()> {
    util::run_ok(&["systemd-cryptenroll", "--wipe-slot=tpm2", device]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn firmware_flags() {
        assert_eq!(efi_flag(&[6, 0, 0, 0, 1]), Some(true));
        assert_eq!(efi_flag(&[6, 0, 0, 0, 0]), Some(false));
        assert_eq!(efi_flag(&[6, 0, 0]), None);
    }

    #[test]
    fn finds_the_locked_device() {
        let c = "rd.luks.name=1111-2222=discovery rd.luks.options=1111-2222=discard root=UUID=f rootflags=subvol=@sys/x rw";
        assert_eq!(locked_device(c).as_deref(), Some("/dev/disk/by-uuid/1111-2222"));
        assert_eq!(locked_device("root=UUID=f rw"), None);
    }

    #[test]
    fn a_signed_file_counts_only_once_it_is_on_the_drive() {
        // "true" stands in for sbctl: it signs nothing and says all went well.
        std::env::set_var("DISCOVERY_SBCTL", "true");
        let d = std::env::temp_dir().join(format!("discovery-sign-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("a.efi"), "image").unwrap();
        assert!(sign(&d.join("a.efi")).is_ok());
        // Said to be signed, but there is no file to put on the drive: not signed.
        let gone = sign(&d.join("gone.efi")).unwrap_err().to_string();
        assert!(gone.contains("could not be written to the drive"), "{gone}");
        // A file in use is never written over: a copy is signed (the stand-in
        // looks at the file in use while it signs) and takes its place whole.
        let tool = d.join("sbctl");
        fs::write(&tool, "#!/bin/sh\n[ \"$(cat \"${0%/*}/b.efi\")\" = image ] || exit 3\nprintf ' signed' >> \"$2\"\n").unwrap();
        fs::set_permissions(&tool, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::env::set_var("DISCOVERY_SBCTL", &tool);
        fs::write(d.join("b.efi"), "image").unwrap();
        sign_beside(&d.join("b.efi")).unwrap();
        assert_eq!(fs::read_to_string(d.join("b.efi")).unwrap(), "image signed");
        // A signature that fails leaves the file as it was, and no copy.
        assert!(sign_beside(&d.join("b.efi")).is_err());
        assert_eq!(fs::read_to_string(d.join("b.efi")).unwrap(), "image signed");
        assert!(!d.join(".b.efi.new").exists());
        std::env::remove_var("DISCOVERY_SBCTL");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn only_a_clear_yes_counts_as_signed() {
        let said = |code: i32, out: &str, err: &str| says_signed(&util::Output { code, out: out.into(), err: err.into() });
        assert!(said(0, "\u{2713} /efi/EFI/Linux/discovery-1.efi is signed\n", ""));
        assert!(!said(0, "\u{2717} /efi/EFI/Linux/discovery-1.efi is not signed\n", ""));
        // sbctl ends well for these too; the first is an image cut short.
        assert!(!said(0, "", "/efi/EFI/Linux/discovery-1.efi is not a valid EFI binary\n"));
        assert!(!said(0, "", "\u{203c} /efi/EFI/Linux/discovery-1.efi does not exist\n"));
        assert!(!said(0, "", ""));
        assert!(!said(1, "", "no signature by this key"));
    }

    #[test]
    fn a_wrong_drive_password_is_said_in_plain_words() {
        let wrong = pin_failure("Password from environment variable $PASSWORD did not work: Operation not permitted\n");
        assert!(wrong.starts_with("that was not the drive password"), "{wrong}");
        assert!(!wrong.contains('$'));
        // Anything else keeps the tool's own last line.
        assert_eq!(pin_failure("Preparing…\nFailed to seal to TPM2: State not recoverable\n"), "the PIN could not be set up: Failed to seal to TPM2: State not recoverable");
        assert_eq!(pin_failure(""), "the PIN could not be set up: unknown reason");
    }
}
