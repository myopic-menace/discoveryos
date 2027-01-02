//! Where things live on an installed DiscoveryOS.
//!
//! One Btrfs filesystem holds everything:
//!
//!   @sys/<version>   one complete copy of the system per version ("/")
//!   @home            /home, shared by all versions
//!   @var             /var, shared by all versions
//!   @root            /root
//!   @home-history    read-only snapshots of @home
//!
//! The boot partition (/efi) holds one unified kernel image per version in
//! EFI/Linux/discovery-<version>.efi. The boot loader starts the newest
//! version that has not failed to start.
//!
//! Every path can be redirected with an environment variable so the logic
//! can be exercised on a scratch filesystem.

use std::env;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Layout {
    /// Mount point of the top level of the Btrfs filesystem.
    pub top: PathBuf,
    /// The boot partition.
    pub esp: PathBuf,
    /// Discovery's own records (shared between versions, lives in /var).
    pub state: PathBuf,
    pub logdir: PathBuf,
    /// Scratch directory for mounts and locks.
    pub run: PathBuf,
}

fn var(name: &str, default: &str) -> PathBuf {
    env::var_os(name).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default))
}

impl Layout {
    pub fn from_env() -> Layout {
        Layout {
            top: var("DISCOVERY_TOP", "/run/discovery/top"),
            esp: var("DISCOVERY_ESP", "/efi"),
            state: var("DISCOVERY_STATE", "/var/lib/discovery"),
            logdir: var("DISCOVERY_LOGDIR", "/var/log/discovery"),
            run: var("DISCOVERY_RUN", "/run/discovery"),
        }
    }
    pub fn sys_dir(&self) -> PathBuf {
        self.top.join("@sys")
    }
    pub fn version_root(&self, id: &str) -> PathBuf {
        self.sys_dir().join(id)
    }
    pub fn entries_dir(&self) -> PathBuf {
        self.esp.join("EFI/Linux")
    }
    pub fn etc_base(&self, id: &str) -> PathBuf {
        self.state.join("etc-base").join(id)
    }
    pub fn state_file(&self) -> PathBuf {
        self.state.join("state.json")
    }
    /// A second copy of it, for when that one is damaged.
    pub fn state_copy(&self) -> PathBuf {
        self.state.join("state-copy.json")
    }
    /// Arch's news: what an update is waiting on, and what was settled (news.rs).
    pub fn news_file(&self) -> PathBuf {
        self.state.join("news.json")
    }
    pub fn lock_file(&self) -> PathBuf {
        self.run.join("lock")
    }
    pub fn stage_dir(&self) -> PathBuf {
        self.run.join("stage")
    }
    /// Read-only copies of the system taken before each package change.
    pub fn undo_dir(&self) -> PathBuf {
        self.top.join("@undo")
    }
    /// Notes about those copies.
    pub fn undo_records(&self) -> PathBuf {
        self.state.join("undo")
    }
    pub fn home_subvol(&self) -> PathBuf {
        self.top.join("@home")
    }
    pub fn home_history(&self) -> PathBuf {
        self.top.join("@home-history")
    }
}

/// True when running against a scratch filesystem: no mounting, no chroot setup.
pub fn scratch_mode() -> bool {
    env::var_os("DISCOVERY_NO_MOUNT").is_some()
}

pub fn no_efi_vars() -> bool {
    // tests/power-cut.py has a boot loader of its own to be told things.
    if scratch_mode() && env::var_os("DISCOVERY_FAKE_EFI").is_some() {
        return false;
    }
    env::var_os("DISCOVERY_NO_EFI").is_some() || !std::path::Path::new("/sys/firmware/efi/efivars").is_dir()
}

/// The program used to enter a system copy. `arch-chroot` on a real system.
pub fn chroot_program() -> String {
    env::var("DISCOVERY_CHROOT").unwrap_or_else(|_| "arch-chroot".to_string())
}

/// Names the drive shows in file managers and disk tools (build 4.2 on).
pub const FS_LABEL: &str = "DiscoveryOS";
pub const LUKS_LABEL: &str = "DiscoveryOS (locked)";
pub const ESP_LABEL: &str = "DISCOVERY";
pub const ROOT_PARTLABEL: &str = "DiscoveryOS";
pub const ESP_PARTLABEL: &str = "Discovery boot";
/// The names installs from 4.2 to 5.32 got, before the name lost its space (5.33).
pub const OLD_FS_LABEL: &str = "Discovery OS";
pub const OLD_LUKS_LABEL: &str = "Discovery OS (locked)";
pub const OLD_ROOT_PARTLABEL: &str = "Discovery OS";

/// The system partition, by its partition name (any build).
pub fn is_root_partlabel(label: &str) -> bool {
    label == ROOT_PARTLABEL || label == OLD_ROOT_PARTLABEL
}

/// The system's file system, by label (installs before 4.2 used "discovery",
/// 4.2 to 5.32 "Discovery OS" with a space).
pub fn is_fs_label(label: &str) -> bool {
    label == FS_LABEL || label == OLD_FS_LABEL || label == "discovery"
}

/// The drive lock, by label (installs before 4.2 used "discovery-locked").
pub fn is_luks_label(label: &str) -> bool {
    label == LUKS_LABEL || label == OLD_LUKS_LABEL || label == "discovery-locked"
}

pub const UKI_IN_ROOT: &str = "boot/discovery.efi";
pub const ENTRY_PREFIX: &str = "discovery-";
pub const TRIES: u32 = 3;
/// How many versions to keep besides the running one (five in all).
pub const KEEP_OTHERS: usize = 4;
