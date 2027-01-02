# How DiscoveryOS works

A short tour of what sits under the desktop. The owner's guide (Ground Control › Help and guide, or `data/guide.html`) covers everyday use.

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
loader goes back to the previous version by itself and you are told. Nobody
has to touch the computer for that: a version that stops, hangs or crashes
restarts by itself until its tries are used up (`discovery health`, the
kernel's `panic=30`, `initrd/start-problem`). One whose desktop falls shut
three times right after signing in is written off the same way
(`discovery desk-watch`).

**After a power cut.** Btrfs keeps files whole, but its list of the very last
writes can be damaged, and then the drive does not open. The startup image
notices exactly that and clears the list; Repair on the USB stick does the
same, puts a damaged superblock back from its copies, and opens a drive that
is worse off for reading only, so files can be copied. The record of versions
(`state.json`) has a copy beside it and is made anew from the drive when both
are damaged. A damaged startup image on the startup partition (the boot
loader would pass over it without a word) is written again from its version.

**Drive lock.** The drive is encrypted with LUKS2 using your password. The
unlock screen uses the keyboard layout chosen in the installer. Three designs
are included; Orbit is the default.

**Bringing a computer back.** Each backup also writes
`about-this-computer.json` beside the files: the apps and use cases, other
apps and packages that were added, and DiscoveryOS's own harmless settings
(look, wallpaper, mouse buttons, which folders are backed up). Passwords and
keys are never in that file. When a drive with a backup, or a locked one, is
plugged in, the installer has one more step that offers it. The files are
copied last, when DiscoveryOS is finished and checked, so nothing that happens
there can fail an installation. What is on the drive is not trusted: it is
opened read-only and copied with the new account's own rights, links as links,
without devices, owners or set-user marks, and a file that is there already is
never replaced. What is left is written down in
`/var/lib/discovery/bring-back.json` and `discovery-bring-back.service` carries
on whenever the drive is plugged in. Backups to that drive wait until then, and
go on in the old computer's folder. The code is `bringback.rs`; the tests are
`tests/bring-back.sh` and part 5 of `tests/install.sh`.

**Local AI's instructions.** The request and the pre-reading of a chat both
use the same system-prompt builder in `localai.rs`. Local models labelled
9B or smaller (including E-labelled sizes) use a shorter instruction template
with the same trust boundary and source requirements. It is a way of saving
room, not a guarantee of answer quality; unknown, online and expert models
use the usual template. Instructions to use the calculator, create files or
load skills are only included when the model supports tools and the relevant
group is on. The tool dispatcher still enforces permissions independently.
Project facts and saved preferences are handled as before.
