# How DiscoveryOS works

A short tour of what sits under the desktop. The owner's guide (Ground Control › Guide and what's new, or `data/guide.html`) covers everyday use.

**One drive, several versions.** The system drive is one Btrfs filesystem:

    @sys/<version>   a complete copy of the system, one per version
    @home  @var  @root   shared by all versions
    @home-history    hourly read-only copies of @home, kept for a week

The boot partition holds one file per version (kernel, startup image and
settings together). The boot loader, systemd-boot, starts the newest version
that has not failed.

**Updating.** `discovery update` snapshots the running version, updates the
snapshot with pacman, builds its startup file and checks it. Nothing in the
running system changes. At shutdown, settings changed in the meantime (a new
Wi-Fi network, a new password) are carried over and the new version becomes
the one that starts next.

**Safety net.** A new version gets three attempts. It counts as good once the
sign-in screen has stayed up for twenty seconds. If it never does, the boot
loader goes back to the previous version by itself and you are told.

**Drive lock.** The drive is encrypted with LUKS2 using your password. The
unlock screen uses the keyboard layout chosen in the installer. Three designs
are included; Orbit is the default.
